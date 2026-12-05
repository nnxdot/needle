import AppKit
import SwiftUI

/// "Your 2026 in music" at the top of History (and of Home in December). In December
/// (`year_card_big`) a wide card with the year outlined at the right and three covers fanned in
/// the middle: a thin amber light runs round its edge once when it first shows in a session,
/// and again when the pointer comes in; after that only its aurora drifts. From January to
/// November a small replay card for last year's story, with nothing moving. A click opens the
/// year story, which grows out of the card.
struct YearStoryCard: View {
    private var store: Store { .shared }
    let year: Int
    @State private var model: YearStoryModel?
    @State private var years: [Int] = []
    @State private var frame = CGRect.zero
    @State private var hover = false
    @State private var spot: CGPoint?
    /// When the light round the edge started, while it runs.
    @State private var lightStart: Date?
    @State private var onScreen = false
    @State private var big = true
    @Environment(\.controlActiveState) private var active

    /// The years whose card has shown its light this session.
    @MainActor private static var lit: Set<Int> = []
    static let height: CGFloat = 172

    var body: some View {
        Group {
            if let model {
                card(model)
            }
        }
        .task(id: year) {
            big = Self.isBig(store)
            model = await YearStoryModel.load(year: year, store: store)
            years = (await store.load { try $0.listeningYears() } ?? []).map(Int.init)
            if model != nil, big, !Self.lit.contains(year) {
                Self.lit.insert(year)
                light()
            }
        }
    }

    /// The big card in December, the small replay card the rest of the year.
    static func isBig(_ store: Store) -> Bool {
        #if DEBUG
        // Test builds: `--year-small` shows the small card in December too.
        if CommandLine.arguments.contains("--year-small") { return false }
        #endif
        return store.core.yearCardBig()
    }

    @ViewBuilder
    private func face(_ model: YearStoryModel) -> some View {
        if big {
            let moving = onScreen && active != .inactive && store.mainVisible && (store.motion || lightStart != nil)
            TimelineView(.animation(minimumInterval: lightStart == nil ? 1.0 / 30 : nil, paused: !moving)) { context in
                let light = lightStart.map { context.date.timeIntervalSince($0) }
                YearCardFace(model: model, hover: hover, spot: spot,
                             beam: light.map { min(1, $0 / 1.6) }, sheen: light.map { min(1, $0 / 1.4) },
                             auroraTime: store.motion ? context.date.timeIntervalSinceReferenceDate : nil,
                             play: { open() })
            }
        } else {
            YearSmallCardFace(model: model, replay: { open() })
        }
    }

    private func card(_ model: YearStoryModel) -> some View {
        let show = YearStoryShow.shared
        return face(model)
        .frame(height: big ? Self.height : YearSmallCardFace.height)
        .contentShape(RoundedRectangle(cornerRadius: big ? 20 : YearSmallCardFace.corner, style: .continuous))
        .onTapGesture { open() }
        .onContinuousHover { phase in
            guard big else { return }
            switch phase {
            case .active(let point):
                if !hover {
                    hover = true
                    if lightStart == nil { light() }
                }
                spot = point
            case .ended:
                hover = false
                spot = nil
            }
        }
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
            frame = $0
            YearStoryShow.shared.cards[year] = $0
        }
        // The story grew out of this card: the card is the story until it shrinks back.
        .opacity(show.mounted && show.originYear == year ? 0 : 1)
        .onAppear { onScreen = true }
        .onDisappear {
            onScreen = false
            YearStoryShow.shared.cards[year] = nil
        }
        .contextMenu { menu(model) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Your \(String(year)) in music. \(YearStoryModel.hoursWord(model.hours))." + (model.topArtist.map { " Most played: \($0.name)." } ?? ""))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { open() }
        .accessibilityAction(named: "Play top 50") { YearStoryActions.playTop50(model, store: store) }
        .accessibilityAction(named: "Make a playlist") { YearStoryActions.makePlaylist(year: year, store: store) }
        .accessibilityAction(named: "Save picture") { YearStoryActions.savePicture(model, store: store) }
    }

    @ViewBuilder
    private func menu(_ model: YearStoryModel) -> some View {
        Button("Play top 50") { YearStoryActions.playTop50(model, store: store) }
        Button("Make a playlist") { YearStoryActions.makePlaylist(year: year, store: store) }
        Button("Save picture") { YearStoryActions.savePicture(model, store: store) }
        let older = years.filter { $0 != year }.sorted(by: >)
        if !older.isEmpty {
            Menu("Other years") {
                ForEach(older, id: \.self) { other in
                    Button(String(other)) { YearStoryShow.shared.open(year: other) }
                }
            }
        }
    }

    private func open() {
        YearStoryShow.shared.open(year: year, from: frame)
    }

    /// The light round the edge and across the year, once (none with Reduce motion).
    private func light() {
        guard store.motion else { return }
        let start = Date()
        lightStart = start
        Task {
            try? await Task.sleep(for: .seconds(1.65))
            if lightStart == start { lightStart = nil }
        }
    }
}

/// The card's look, without what it does: on History, and in the story as it grows out of it.
struct YearCardFace: View {
    let model: YearStoryModel
    let hover: Bool
    /// The pointer, for the soft light that follows it.
    let spot: CGPoint?
    /// How far the light round the edge has run (0 to 1), while it runs.
    let beam: Double?
    /// How far the light across the year has run, while it runs.
    let sheen: Double?
    let auroraTime: Double?
    var play: (() -> Void)?

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width
            let narrow = w < 640
            ZStack(alignment: .topLeading) {
                YearLook.ink
                Aurora(colors: model.palette(0), time: auroraTime).opacity(0.55)
                Grain(amount: 0.17)
                RadialGradient(colors: [Color(red: 1, green: 240 / 255, blue: 215 / 255).opacity(0.15), .clear],
                               center: .center, startRadius: 0, endRadius: 260)
                    .frame(width: 520, height: 520)
                    .position(spot ?? CGPoint(x: w / 2, y: YearStoryCard.height / 2))
                    .opacity(spot == nil ? 0 : 1)
                    .animation(.easeOut(duration: 0.3), value: spot == nil)
                bigYear(width: w, narrow: narrow)
                if !narrow {
                    fan.frame(width: 96, height: 96).offset(x: w - 220 - 96, y: 34)
                }
                words(maxWidth: narrow ? w - 52 : max(w - 26 - 400, 200))
                    .padding(.leading, 26)
                    .padding(.top, 26)
                playButton
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                    .padding(.leading, 26)
                    .padding(.bottom, 22)
                if let beam {
                    RoundedRectangle(cornerRadius: 20, style: .continuous)
                        .strokeBorder(AngularGradient(stops: [
                            .init(color: .clear, location: 0), .init(color: .clear, location: 0.76),
                            .init(color: YearLook.amber, location: 0.88), .init(color: YearLook.hex(0xfff6e4), location: 0.93),
                            .init(color: .clear, location: 1),
                        ], center: .center, angle: .degrees(beam * 360 - 90)), lineWidth: 1.5)
                        .opacity(beam < 0.85 ? 1 : (1 - beam) / 0.15)
                        .allowsHitTesting(false)
                }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 20, style: .continuous).strokeBorder(YearLook.amber.opacity(0.22), lineWidth: 1))
    }

    /// The year, outlined, cut by the card's right and bottom edges; a light crosses it once.
    private func bigYear(width w: CGFloat, narrow: Bool) -> some View {
        let size: CGFloat = narrow ? 120 : 196
        let shape = TextShape(text: String(model.year), size: size)
        let box = CGSize(width: w + 14, height: YearStoryCard.height + (narrow ? 2 : 10))
        return ZStack(alignment: .topLeading) {
            shape.stroke(YearLook.paper.opacity(0.22), lineWidth: 1.5)
            if let sheen {
                // Eased in and out, from beyond the right to beyond the left of the digits.
                let p = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.77, y: 0), endControlPoint: UnitPoint(x: 0.175, y: 1)).value(at: sheen)
                let reach = size * 2.6
                ZStack(alignment: .topLeading) {
                    LinearGradient(colors: [.clear, YearLook.hex(0xffecc8).opacity(0.85), .clear], startPoint: .leading, endPoint: .trailing)
                        .frame(width: size * 0.9, height: box.height * 1.4)
                        .rotationEffect(.degrees(10))
                        .offset(x: box.width - p * (reach + size * 0.9), y: -box.height * 0.2)
                }
                .frame(width: box.width, height: box.height, alignment: .topLeading)
                .mask(shape.fill(.white))
            }
        }
        .frame(width: box.width, height: box.height, alignment: .topLeading)
        .allowsHitTesting(false)
    }

    /// Three covers, fanned; they spread on hover.
    private var fan: some View {
        // Back to front: the third cover, the second, the first.
        let rest: [(Double, CGSize, CGFloat)] = [(-13, CGSize(width: -26, height: 8), 1), (-3, CGSize(width: -8, height: 0), 1), (9, CGSize(width: 16, height: 6), 1)]
        let open: [(Double, CGSize, CGFloat)] = [(-22, CGSize(width: -64, height: 12), 1), (-4, CGSize(width: -14, height: -10), 1.06), (17, CGSize(width: 44, height: 10), 1)]
        let spread = hover && Store.shared.motion
        return ZStack {
            ForEach(0..<3, id: \.self) { i in
                let (angle, move, scale) = spread ? open[i] : rest[i]
                let cover = model.cover(2 - i)
                Artwork(path: cover.path, seed: cover.seed, size: 200)
                    .frame(width: 96, height: 96)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .shadow(color: .black.opacity(0.6), radius: 13, y: 14)
                    .scaleEffect(scale)
                    .offset(move)
                    .rotationEffect(.degrees(angle))
            }
        }
        .animation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.3), value: spread)
        .allowsHitTesting(false)
    }

    private func words(maxWidth: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Your \(String(model.year)) in music")
                .font(YearLook.display(34))
                .tracking(-0.68)
                .foregroundStyle(YearLook.paper)
                .lineLimit(1)
                .minimumScaleFactor(0.6)
                .frame(height: 34, alignment: .leading)
            line
                .font(YearLook.text(14))
                .foregroundStyle(YearLook.paper.opacity(0.72))
                .lineLimit(1)
                .truncationMode(.tail)
                .padding(.top, 10)
        }
        .frame(maxWidth: maxWidth, alignment: .leading)
    }

    /// "412 hours. Most played: Mara Quinn", the facts in bold.
    private var line: Text {
        let hours = Text(YearStoryModel.hoursWord(model.hours)).fontWeight(.semibold).foregroundStyle(YearLook.paper)
        guard let artist = model.topArtist else { return hours + Text(".") }
        return hours + Text(". Most played: ") + Text(artist.name).fontWeight(.semibold).foregroundStyle(YearLook.paper)
    }

    @ViewBuilder
    private var playButton: some View {
        let label = HStack(spacing: 9) {
            PlayTriangle().fill(YearLook.ink).frame(width: 9, height: 12)
            Text("Play your year").font(YearLook.text(13, .bold)).foregroundStyle(YearLook.ink)
        }
        .padding(.leading, 14)
        .padding(.trailing, 18)
        .padding(.vertical, 10)
        .background(YearLook.paper, in: Capsule())
        .contentShape(Capsule())
        if let play {
            Button(action: play) { label }.buttonStyle(StoryPress()).accessibilityLabel("Play your year")
        } else {
            label
        }
    }

    private struct PlayTriangle: Shape {
        func path(in rect: CGRect) -> Path {
            var path = Path()
            path.move(to: CGPoint(x: rect.minX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
            path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
            path.closeSubpath()
            return path
        }
    }
}

/// The small replay card (January to November): one row with four covers, the year's title and
/// hours, and a round replay button. Nothing on it moves.
struct YearSmallCardFace: View {
    static let height: CGFloat = 64
    static let corner: CGFloat = 16
    let model: YearStoryModel
    var replay: (() -> Void)?

    var body: some View {
        HStack(spacing: 12) {
            VStack(spacing: 2) {
                ForEach(0..<2, id: \.self) { row in
                    HStack(spacing: 2) {
                        ForEach(0..<2, id: \.self) { col in
                            let cover = model.cover(row * 2 + col)
                            Artwork(path: cover.path, seed: cover.seed, size: 96).frame(width: 21, height: 21)
                        }
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {
                Text("Your \(String(model.year)) in music")
                    .font(YearLook.display(17))
                    .tracking(-0.17)
                    .foregroundStyle(YearLook.paper)
                Text(YearStoryModel.hoursWord(model.hours))
                    .font(YearLook.text(12))
                    .foregroundStyle(YearLook.paper.opacity(0.7))
            }
            .lineLimit(1)
            Spacer(minLength: 8)
            let button = Image(systemName: "arrow.counterclockwise")
                .font(.system(size: 14, weight: .bold))
                .foregroundStyle(YearLook.ink)
                .frame(width: 36, height: 36)
                .background(YearLook.paper, in: Circle())
                .contentShape(Circle())
            if let replay {
                Button(action: replay) { button }.buttonStyle(StoryPress()).accessibilityLabel("Replay your year")
            } else {
                button
            }
        }
        .padding(.leading, 10)
        .padding(.trailing, 14)
        .frame(height: Self.height)
        .frame(maxWidth: .infinity)
        .background {
            ZStack {
                YearLook.ink
                Aurora(colors: model.palette(0), time: nil).opacity(0.5)
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: Self.corner, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: Self.corner, style: .continuous).strokeBorder(YearLook.amber.opacity(0.22), lineWidth: 1))
    }
}
