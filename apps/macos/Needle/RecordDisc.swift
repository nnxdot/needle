import SwiftUI

/// What the hand does to the Record look's record (DJ mode).
enum ScratchPhase {
    /// The hand took the record.
    case began
    /// It turned the record this many seconds of sound from where it took it (back is below 0).
    case moved(Double)
    /// It let go.
    case ended
}

/// The big player's Record look, as on Android (and so on every system): the whole cover, round,
/// turning once in 12 seconds while `spinning`, with fine dark grooves and a soft sheen over it,
/// the label's hole in the middle, and the cream arm at the top right, as on Needle's icon.
///
/// DJ mode (the core's `deck`): while the mouse holds the record, the cover turns with it around
/// the middle and the sound follows (`onScratch`): clockwise forwards, the other way back, one
/// turn 1.8 s of sound (33⅓ turns a minute); let go, the core brings the sound back to its speed.
/// Only while `canScratch` (not a video, an Apple Music song, or bit-perfect output); else the
/// record only turns and the drag is the player's own . The arm rests on the
/// record while `playing` and swings off it while paused; a tap on it (`onArm`) plays or
/// pauses, and for VoiceOver it is the Play / Pause button. Without `motion` the arm moves at
/// once (the sound still slows and speeds up).
struct RecordDisc<Label: View>: View {
    let side: CGFloat
    let spinning: Bool
    var playing = false
    var canScratch = false
    var motion = true
    var onArm: ((Bool) -> Void)?
    var onScratch: ((ScratchPhase) -> Void)?
    @ViewBuilder let label: () -> Label

    /// Degrees the hand has turned the cover, kept after it lets go (it turns on from there).
    @State private var turn: Double = 0
    /// The hand on the record: the angle it was last at, and the turn when it took it.
    @State private var hand: (last: Double, from: Double, turned: Double)?
    /// The arm as tapped, until the player says so.
    @State private var asked: Bool?

    private static var cream: Color { Color(red: 0xF2 / 255, green: 0xE8 / 255, blue: 0xD6 / 255) }
    /// Lifted, the arm swings this far off the record (degrees, against the clock).
    private static var lifted: Double { -48 }
    private static var turnSeconds: Double { 1.8 }

    var body: some View {
        let down = asked ?? playing
        ZStack {
            Group {
                // The shadow: a soft dark glow behind the record, a little lower.
                Circle()
                    .fill(RadialGradient(stops: [.init(color: .black.opacity(0.55), location: 0.55), .init(color: .clear, location: 1)],
                                         center: .center, startRadius: 0, endRadius: side * 0.48))
                    .frame(width: side * 0.96, height: side * 0.96)
                    .offset(y: 18)
                RecordSpin(on: spinning && hand == nil, period: 12) {
                    label()
                        .frame(width: side, height: side)
                        .clipShape(Circle())
                        .rotationEffect(.degrees(turn))
                }
                // Round grooves look the same at any turn: they stay, with the sheen.
                grooves
                // The label's hole.
                Circle().fill(.black.opacity(0.55)).frame(width: 34, height: 34)
                Circle().fill(Color(red: 0x0F / 255, green: 0x0E / 255, blue: 0x0D / 255)).frame(width: 10, height: 10)
            }
            .accessibilityHidden(true)
            .contentShape(Circle())
            .gesture(canScratch ? scratch : nil)
            arm
                .rotationEffect(.degrees(down ? 0 : Self.lifted), anchor: UnitPoint(x: 1.06 / 1.2, y: 0.14 / 1.2))
                .animation(motion ? .easeOut(duration: 0.3) : nil, value: down)
        }
        .frame(width: side, height: side)
        .onChange(of: playing) { asked = nil }
    }

    /// The hand on the record: the cover follows it 1:1, and the sound with it.
    private var scratch: some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { drag in
                let middle = CGPoint(x: side / 2, y: side / 2)
                let (dx, dy) = (drag.location.x - middle.x, drag.location.y - middle.y)
                guard var held = hand else {
                    let (sx, sy) = (drag.startLocation.x - middle.x, drag.startLocation.y - middle.y)
                    hand = (atan2(sy, sx), turn, 0)
                    onScratch?(.began)
                    return
                }
                // Too near the middle, the angle means nothing.
                guard dx * dx + dy * dy > 64 else { return }
                let angle = atan2(dy, dx)
                var step = angle - held.last
                if step > .pi { step -= 2 * .pi }
                if step < -.pi { step += 2 * .pi }
                held.last = angle
                held.turned += step
                hand = held
                turn = held.from + held.turned * 180 / .pi
                onScratch?(.moved(held.turned / (2 * .pi) * Self.turnSeconds))
            }
            .onEnded { _ in
                if hand != nil { onScratch?(.ended) }
                hand = nil
            }
    }

    /// Fourteen fine dark rings from near the edge in to the label, and a diagonal sheen.
    private var grooves: some View {
        Canvas { context, size in
            let r = size.width / 2
            let middle = CGPoint(x: r, y: r)
            var k: CGFloat = 0.95
            while k > 0.36 {
                let ring = CGRect(x: middle.x - r * k, y: middle.y - r * k, width: 2 * r * k, height: 2 * r * k)
                context.stroke(Path(ellipseIn: ring), with: .color(.black.opacity(0.16)), lineWidth: 1.2)
                k -= 0.045
            }
            context.fill(Path(ellipseIn: CGRect(origin: .zero, size: size)),
                         with: .linearGradient(Gradient(colors: [.white.opacity(0.14), .clear, .white.opacity(0.08)]),
                                               startPoint: .zero, endPoint: CGPoint(x: size.width, y: size.height)))
        }
        .frame(width: side, height: side)
        .allowsHitTesting(false)
    }

    /// The arm: cream, from its pivot at the top right to the outer grooves, with its shadow. A
    /// tap on it plays or pauses (the line along it, a finger wide, is what can be tapped).
    private var arm: some View {
        // Drawn with room around the record: the pivot reaches a little past its edge.
        let w = side
        let inset = CGPoint(x: w * 0.1, y: w * 0.1)
        let pivot = CGPoint(x: inset.x + w * 0.96, y: inset.y + w * 0.04)
        let tip = CGPoint(x: inset.x + w * 0.73, y: inset.y + w * 0.30)
        let down = asked ?? playing
        return Canvas { context, _ in
            var shadow = Path()
            shadow.move(to: CGPoint(x: pivot.x, y: pivot.y + 6))
            shadow.addLine(to: CGPoint(x: tip.x, y: tip.y + 6))
            context.stroke(shadow, with: .color(.black.opacity(0.3)), style: StrokeStyle(lineWidth: w * 0.035, lineCap: .round))
            var line = Path()
            line.move(to: pivot)
            line.addLine(to: tip)
            context.stroke(line, with: .color(Self.cream), style: StrokeStyle(lineWidth: w * 0.03, lineCap: .round))
            context.fill(Path(ellipseIn: CGRect(x: pivot.x - w * 0.045, y: pivot.y - w * 0.045, width: w * 0.09, height: w * 0.09)), with: .color(Self.cream))
            context.fill(Path(ellipseIn: CGRect(x: pivot.x - w * 0.018, y: pivot.y - w * 0.018, width: w * 0.036, height: w * 0.036)),
                         with: .color(Color(red: 0x1B / 255, green: 0x18 / 255, blue: 0x16 / 255)))
        }
        .frame(width: w * 1.2, height: w * 1.2)
        .contentShape(Path { path in
            path.move(to: pivot)
            path.addLine(to: tip)
        }.strokedPath(StrokeStyle(lineWidth: max(44, w * 0.12), lineCap: .round)))
        .onTapGesture {
            guard let onArm else { return }
            asked = !down
            onArm(!down)
        }
        .accessibilityElement()
        .accessibilityLabel(down ? "Pause" : "Play")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { if let onArm { asked = !down; onArm(!down) } }
        .allowsHitTesting(onArm != nil)
    }
}

/// Turns its content slowly, as a record on a turntable, while `on`.
struct RecordSpin<Content: View>: View {
    let on: Bool
    /// Seconds for one turn.
    var period: Double = 12
    /// Frames a second, at most.
    var rate: Double = 30
    @ViewBuilder let content: () -> Content
    /// When it began turning this time; nil while still.
    @State private var start: Date?
    /// The turn before this time.
    @State private var held: Double = 0

    var body: some View {
        // Still while paused, and while the main window cannot be seen.
        TimelineView(.animation(minimumInterval: 1 / rate, paused: !on || !Store.shared.mainVisible)) { context in
            // From the state alone, so the frame on which `on` changes does not jump.
            let turned = held + (start.map { max(0, context.date.timeIntervalSince($0)) } ?? 0) * 360 / period
            content().rotationEffect(.degrees(turned))
        }
        .onChange(of: on, initial: true) { _, now in
            if now {
                if start == nil { start = Date() }
            } else if let began = start {
                held += Date().timeIntervalSince(began) * 360 / period
                start = nil
            }
        }
    }
}
