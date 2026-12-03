import QuartzCore
import SwiftUI

/// The Shape seek bar with the loading wave (DESIGN part 22, WAVE-APPS.md, the owner's demo):
/// the known shape, then dots; while the playing item's sound is being downloaded a soft bell
/// about 5 dots wide runs over the dots from the end of the known shape to the bar's end, again
/// and again, at a steady speed (one pass in 1 to 2 s), each dot under it rising to a short line
/// (at its peak 40 % of the bar's height) and brightening a little. New bars rise from the dots
/// to their heights (220 ms, ease-out, one after another from the left, the whole part in about
/// 400 ms); bars that were there do not move. When the loading ends, the wave fades (200 ms).
///
/// Frames only while the wave or a rise shows (`TimelineView` paused otherwise), and only this
/// view draws anew. Reduce motion: no wave, new bars fade in (150 ms).
struct LoadingShapeSeek: View {
    private var store: Store { .shared }
    let heights: [Float]
    /// How much of the shape is known, 0 to 1 (1: whole).
    let knownUntil: Double
    /// The sound is being downloaded now (and the shape is not whole).
    let loading: Bool
    /// When each bar became known (`CACurrentMediaTime`, staggered), 0 for bars known before.
    let rises: [Double]
    let fraction: Double
    let lit: Color
    let dim: Color
    let scrub: (Double?) -> Void
    @State private var animating = false
    @State private var stoppedAt: Double?

    /// The dots' height, as the bar's waiting form.
    static let dot: Float = 0.14
    private static let rise = 0.22
    private static let fadeIn = 0.15
    private static let fadeOut = 0.2

    var body: some View {
        let motion = store.motion
        let lastRise = rises.max() ?? 0
        GeometryReader { geo in
            TimelineView(.animation(paused: !animating)) { timeline in
                Canvas { context, size in
                    _ = timeline.date
                    draw(&context, size: size, now: CACurrentMediaTime(), motion: motion)
                }
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { value in scrub(min(max(0, value.location.x / max(geo.size.width, 1)), 1)) }
                .onEnded { _ in scrub(nil) })
        }
        // Frames while the wave runs or new bars rise, then none.
        .task(id: "\(loading)|\(lastRise)|\(motion)") {
            if loading && motion {
                stoppedAt = nil
                animating = true
                return
            }
            if !loading, animating, stoppedAt == nil { stoppedAt = CACurrentMediaTime() }
            let now = CACurrentMediaTime()
            let riseLeft = lastRise > 0 ? max(0, lastRise + (motion ? Self.rise : Self.fadeIn) - now) : 0
            let left = max(riseLeft, stoppedAt.map { max(0, $0 + Self.fadeOut - now) } ?? 0)
            guard left > 0 else { animating = false; return }
            animating = true
            try? await Task.sleep(for: .seconds(left + 0.05))
            if !Task.isCancelled { animating = false; stoppedAt = nil }
        }
    }

    private func draw(_ context: inout GraphicsContext, size: CGSize, now: Double, motion: Bool) {
        let count = heights.count
        guard count > 0 else { return }
        let step = size.width / CGFloat(count)
        let known = knownUntil * Double(count)
        // The wave: its centre runs from the known end to the bar's end, again and again.
        let unknown = max(0, Double(count) - known)
        let fade: Double = {
            guard motion, unknown > 0 else { return 0 }
            if loading { return 1 }
            guard let stoppedAt else { return 0 }
            return max(0, 1 - (now - stoppedAt) / Self.fadeOut)
        }()
        var centre = -100.0
        if fade > 0 {
            let pass = min(2, max(1, unknown / 46))
            let phase = now.truncatingRemainder(dividingBy: pass) / pass
            centre = known - 3 + phase * (unknown + 6)
        }
        for i in 0..<count {
            let x = Double(i) + 0.5
            let isKnown = x <= known
            var h = CGFloat(Self.dot)
            var shine = 0.0
            var barAlpha = 1.0
            if isKnown {
                let target = CGFloat(heights[i])
                let start = i < rises.count ? rises[i] : 0
                if start > 0, now < start + (motion ? Self.rise : Self.fadeIn) {
                    if motion {
                        let t = max(0, min(1, (now - start) / Self.rise))
                        let eased = 1 - pow(1 - t, 3)
                        h = CGFloat(Self.dot) + (target - CGFloat(Self.dot)) * CGFloat(eased)
                    } else {
                        // Reduce motion: the bar fades in over its dot.
                        barAlpha = max(0, min(1, (now - start) / Self.fadeIn))
                        drawBar(&context, i: i, step: step, size: size, h: CGFloat(Self.dot), played: x / Double(count) <= fraction, alpha: 1 - barAlpha)
                        h = target
                    }
                } else if start > now {
                    h = CGFloat(Self.dot)
                } else {
                    h = target
                }
            } else if fade > 0 {
                // A soft bell about 5 dots wide.
                let d = (x - centre) / 1.3
                let bell = exp(-d * d) * fade
                h = CGFloat(Self.dot) + CGFloat(0.40 - Double(Self.dot)) * CGFloat(bell)
                shine = bell
            }
            drawBar(&context, i: i, step: step, size: size, h: h, played: x / Double(count) <= fraction, alpha: barAlpha)
            if shine > 0.01 {
                let hh = max(2, h * size.height)
                let rect = CGRect(x: CGFloat(i) * step + step * 0.18, y: (size.height - hh) / 2, width: step * 0.64, height: hh)
                context.fill(Path(roundedRect: rect, cornerRadius: step * 0.32), with: .color(.white.opacity(0.3 * shine)))
            }
        }
    }

    private func drawBar(_ context: inout GraphicsContext, i: Int, step: CGFloat, size: CGSize, h: CGFloat, played: Bool, alpha: Double) {
        guard alpha > 0.001 else { return }
        let hh = max(2, h * size.height)
        let rect = CGRect(x: CGFloat(i) * step + step * 0.18, y: (size.height - hh) / 2, width: step * 0.64, height: hh)
        context.fill(Path(roundedRect: rect, cornerRadius: step * 0.32), with: .color((played ? lit : dim).opacity(alpha)))
    }
}

extension LoadingShapeSeek {
    /// The start times for the bars that became known when the known part grew from `old` to
    /// `new` (0 to 1) over `count` bars: one after another from the left, the whole part in about
    /// 400 ms (each bar's own rise 220 ms).
    static func rises(_ before: [Double], count: Int, from old: Double, to new: Double, now: Double) -> [Double] {
        var next = before.count == count ? before : [Double](repeating: 0, count: count)
        let a = Int((old * Double(count)).rounded(.down)), b = Int((new * Double(count)).rounded(.down))
        guard b > a else { return next }
        let span = Double(b - a)
        for i in a..<min(b, count) {
            next[i] = now + (Double(i - a) / max(1, span)) * 0.18
        }
        return next
    }
}
