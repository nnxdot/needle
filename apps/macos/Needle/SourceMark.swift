import SwiftUI

/// The mark of where a song, album, artist or playlist is from (DESIGN part 7), drawn where the
/// server mark was, at its size, in the quiet ink of the line it sits on. Files on this device
/// have none.
///
/// - A music server: the server mark of today.
/// - Apple Music: `SourceMark.appleMusicPlaceholder`, a plain stand-in until the coordinator has
///   checked Apple's rules for its own mark (Apple's logo is never drawn here).
/// - A plugin: the one-colour SVG path it brings (checked by the core), in the line's ink; with
///   none, the plain plugin mark.
struct SourceMark: View {
    let source: SongSource
    /// The line's font size the mark matches (rows: caption2; headers: a little larger).
    var size: CGFloat = 11

    /// The name of the stand-in for Apple Music's mark: one place to change it.
    static let appleMusicPlaceholder = "music.note"

    var body: some View {
        Group {
            switch Self.kind(of: source) {
            case .server: Image(systemName: "server.rack").font(.system(size: size))
            case .apple: Image(systemName: Self.appleMusicPlaceholder).font(.system(size: size, weight: .semibold))
            case .plugin(let path):
                if let shape = path.flatMap(MarkPath.init) {
                    shape.fill(style: FillStyle(eoFill: false)).frame(width: size * 1.05, height: size * 1.05)
                } else {
                    Image(systemName: "puzzlepiece.extension").font(.system(size: size))
                }
            }
        }
        .accessibilityLabel("From \(source.name)")
    }

    enum Kind: Equatable {
        case server, apple
        case plugin(String?)
    }

    static func kind(of source: SongSource) -> Kind {
        switch source.kind {
        case "built_in" where source.id == "apple-music": .apple
        case "built_in", "catalogue": .plugin(source.mark)
        default: .server
        }
    }

    /// A source with a catalogue (Apple Music, a plugin), not a music server.
    static func isCatalogue(_ source: SongSource?) -> Bool {
        source?.kind == "built_in" || source?.kind == "catalogue"
    }
}

/// A plugin's mark: SVG path data (M, L, H, V, C, S, Q, T, A, Z, either case), scaled to fit.
struct MarkPath: Shape {
    let commands: [(Character, [CGFloat])]

    init?(_ data: String) {
        guard let parsed = Self.parse(data), !parsed.isEmpty else { return nil }
        commands = parsed
    }

    func path(in rect: CGRect) -> Path {
        let raw = Self.build(commands)
        let box = raw.boundingRect
        guard box.width > 0 || box.height > 0 else { return raw }
        let scale = min(rect.width / max(box.width, 0.001), rect.height / max(box.height, 0.001))
        let dx = rect.midX - box.midX * scale, dy = rect.midY - box.midY * scale
        return raw.applying(CGAffineTransform(a: scale, b: 0, c: 0, d: scale, tx: dx, ty: dy))
    }

    // MARK: Reading

    static func parse(_ data: String) -> [(Character, [CGFloat])]? {
        var out: [(Character, [CGFloat])] = []
        let chars = Array(data)
        var i = 0
        var command: Character?
        var numbers: [CGFloat] = []
        func flush() { if let c = command { out.append((c, numbers)) }; numbers = [] }
        while i < chars.count {
            let c = chars[i]
            if "MmLlHhVvCcSsQqTtAaZz".contains(c) {
                flush()
                command = c
                i += 1
            } else if c == " " || c == "," || c == "\n" || c == "\t" || c == "\r" {
                i += 1
            } else if c == "-" || c == "+" || c == "." || c.isNumber {
                // Arc flags are one digit each and may touch what follows ("0 011 1").
                if let cmd = command, "Aa".contains(cmd), [3, 4].contains(numbers.count % 7), c == "0" || c == "1" {
                    numbers.append(c == "1" ? 1 : 0)
                    i += 1
                    continue
                }
                var j = i
                var text = ""
                if chars[j] == "-" || chars[j] == "+" { text.append(chars[j]); j += 1 }
                var dot = false, exp = false
                while j < chars.count {
                    let d = chars[j]
                    if d.isNumber { text.append(d) }
                    else if d == ".", !dot, !exp { dot = true; text.append(d) }
                    else if (d == "e" || d == "E"), !exp { exp = true; text.append(d)
                        if j + 1 < chars.count, chars[j + 1] == "-" || chars[j + 1] == "+" { j += 1; text.append(chars[j]) }
                    } else { break }
                    j += 1
                }
                guard let value = Double(text) else { return nil }
                numbers.append(CGFloat(value))
                i = j
            } else {
                return nil
            }
        }
        flush()
        return out
    }

    private static func build(_ commands: [(Character, [CGFloat])]) -> Path {
        var path = Path()
        var current = CGPoint.zero, start = CGPoint.zero
        var lastControl: CGPoint?, lastQuad: CGPoint?
        for (command, n) in commands {
            let rel = command.isLowercase
            switch command.uppercased().first! {
            case "M":
                var k = 0
                while k + 1 < n.count {
                    let p = CGPoint(x: (rel ? current.x : 0) + n[k], y: (rel ? current.y : 0) + n[k + 1])
                    if k == 0 { path.move(to: p); start = p } else { path.addLine(to: p) }
                    current = p
                    k += 2
                }
                lastControl = nil; lastQuad = nil
            case "L":
                var k = 0
                while k + 1 < n.count {
                    let p = CGPoint(x: (rel ? current.x : 0) + n[k], y: (rel ? current.y : 0) + n[k + 1])
                    path.addLine(to: p); current = p; k += 2
                }
                lastControl = nil; lastQuad = nil
            case "H":
                for x in n { current = CGPoint(x: (rel ? current.x : 0) + x, y: current.y); path.addLine(to: current) }
                lastControl = nil; lastQuad = nil
            case "V":
                for y in n { current = CGPoint(x: current.x, y: (rel ? current.y : 0) + y); path.addLine(to: current) }
                lastControl = nil; lastQuad = nil
            case "C":
                var k = 0
                while k + 5 < n.count {
                    let b = rel ? current : .zero
                    let c1 = CGPoint(x: b.x + n[k], y: b.y + n[k + 1]), c2 = CGPoint(x: b.x + n[k + 2], y: b.y + n[k + 3])
                    let p = CGPoint(x: b.x + n[k + 4], y: b.y + n[k + 5])
                    path.addCurve(to: p, control1: c1, control2: c2)
                    current = p; lastControl = c2; k += 6
                }
                lastQuad = nil
            case "S":
                var k = 0
                while k + 3 < n.count {
                    let b = rel ? current : .zero
                    let c1 = lastControl.map { CGPoint(x: 2 * current.x - $0.x, y: 2 * current.y - $0.y) } ?? current
                    let c2 = CGPoint(x: b.x + n[k], y: b.y + n[k + 1])
                    let p = CGPoint(x: b.x + n[k + 2], y: b.y + n[k + 3])
                    path.addCurve(to: p, control1: c1, control2: c2)
                    current = p; lastControl = c2; k += 4
                }
                lastQuad = nil
            case "Q":
                var k = 0
                while k + 3 < n.count {
                    let b = rel ? current : .zero
                    let c = CGPoint(x: b.x + n[k], y: b.y + n[k + 1])
                    let p = CGPoint(x: b.x + n[k + 2], y: b.y + n[k + 3])
                    path.addQuadCurve(to: p, control: c)
                    current = p; lastQuad = c; k += 4
                }
                lastControl = nil
            case "T":
                var k = 0
                while k + 1 < n.count {
                    let b = rel ? current : .zero
                    let c = lastQuad.map { CGPoint(x: 2 * current.x - $0.x, y: 2 * current.y - $0.y) } ?? current
                    let p = CGPoint(x: b.x + n[k], y: b.y + n[k + 1])
                    path.addQuadCurve(to: p, control: c)
                    current = p; lastQuad = c; k += 2
                }
                lastControl = nil
            case "A":
                var k = 0
                while k + 6 < n.count {
                    let b = rel ? current : .zero
                    let p = CGPoint(x: b.x + n[k + 5], y: b.y + n[k + 6])
                    arc(&path, from: current, to: p, rx: n[k], ry: n[k + 1], angle: n[k + 2], large: n[k + 3] != 0, sweep: n[k + 4] != 0)
                    current = p; k += 7
                }
                lastControl = nil; lastQuad = nil
            case "Z":
                path.closeSubpath()
                current = start
                lastControl = nil; lastQuad = nil
            default: break
            }
        }
        return path
    }

    /// An SVG arc as cubic curves (the endpoint form turned to the centre form).
    private static func arc(_ path: inout Path, from p0: CGPoint, to p1: CGPoint, rx: CGFloat, ry: CGFloat, angle: CGFloat, large: Bool, sweep: Bool) {
        var rx = abs(rx), ry = abs(ry)
        guard rx > 0, ry > 0, p0 != p1 else { path.addLine(to: p1); return }
        let phi = angle * .pi / 180
        let (cosP, sinP) = (cos(phi), sin(phi))
        let dx = (p0.x - p1.x) / 2, dy = (p0.y - p1.y) / 2
        let x1 = cosP * dx + sinP * dy, y1 = -sinP * dx + cosP * dy
        let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry)
        if lambda > 1 { rx *= sqrt(lambda); ry *= sqrt(lambda) }
        let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
        let den = rx * rx * y1 * y1 + ry * ry * x1 * x1
        var factor = sqrt(max(0, num / den))
        if large == sweep { factor = -factor }
        let cx1 = factor * rx * y1 / ry, cy1 = -factor * ry * x1 / rx
        let cx = cosP * cx1 - sinP * cy1 + (p0.x + p1.x) / 2
        let cy = sinP * cx1 + cosP * cy1 + (p0.y + p1.y) / 2
        func angleOf(_ ux: CGFloat, _ uy: CGFloat, _ vx: CGFloat, _ vy: CGFloat) -> CGFloat {
            let a = atan2(ux * vy - uy * vx, ux * vx + uy * vy)
            return a
        }
        let theta1 = angleOf(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry)
        var delta = angleOf((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry)
        if !sweep && delta > 0 { delta -= 2 * .pi } else if sweep && delta < 0 { delta += 2 * .pi }
        let segments = max(1, Int(ceil(abs(delta) / (.pi / 2))))
        let step = delta / CGFloat(segments)
        let t = 4 / 3 * tan(step / 4)
        var a = theta1
        func point(_ a: CGFloat) -> CGPoint {
            let x = rx * cos(a), y = ry * sin(a)
            return CGPoint(x: cosP * x - sinP * y + cx, y: sinP * x + cosP * y + cy)
        }
        func derivative(_ a: CGFloat) -> CGPoint {
            let x = -rx * sin(a), y = ry * cos(a)
            return CGPoint(x: cosP * x - sinP * y, y: sinP * x + cosP * y)
        }
        for _ in 0..<segments {
            let b = a + step
            let (pa, pb) = (point(a), point(b))
            let (da, db) = (derivative(a), derivative(b))
            path.addCurve(to: pb, control1: CGPoint(x: pa.x + t * da.x, y: pa.y + t * da.y),
                          control2: CGPoint(x: pb.x - t * db.x, y: pb.y - t * db.y))
            a = b
        }
    }
}
