import AppKit
import SwiftUI

/// The year story's seven pages (YEAR-STORY.md › The story). Each page is drawn from `t`, the
/// seconds it has shown (held while the story is paused), at the drawing's size times `scale`.
struct StoryPage: View {
    let index: Int
    let model: YearStoryModel
    let t: Double
    let scale: CGFloat
    let size: CGSize
    let still: Bool
    let date: Date

    var body: some View {
        switch index {
        case 0: StoryIntroPage(model: model, t: t, s: scale, still: still)
        case 1: StoryHoursPage(model: model, t: t, s: scale, still: still)
        case 2: StoryMonthsPage(model: model, t: t, s: scale, size: size, still: still)
        case 3: StoryArtistPage(model: model, t: t, s: scale, still: still)
        case 4: StorySongsPage(model: model, t: t, s: scale, still: still)
        case 5: StorySoundPage(model: model, t: t, s: scale, size: size, still: still, date: date)
        default: StorySharePage(model: model, t: t, s: scale, size: size, still: still)
        }
    }
}

/// The page's words start 74 points down and 22 in, as in the drawing.
private struct Inset<Content: View>: View {
    let s: CGFloat
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content() }
            .padding(.top, 74 * s)
            .padding(.horizontal, 22 * s)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

private func heading(_ text: Text, s: CGFloat, size: CGFloat = 30) -> some View {
    text.font(YearLook.display(size * s))
        .tracking(-0.02 * size * s)
        .lineSpacing(0)
        .foregroundStyle(YearLook.paper)
        .fixedSize(horizontal: false, vertical: true)
}

private func plural(_ n: Int, _ word: String) -> String { n == 1 ? "1 \(word)" : "\(n.formatted()) \(word)s" }

// MARK: 1. The year

private struct StoryIntroPage: View {
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let still: Bool

    var body: some View {
        ZStack(alignment: .top) {
            marquee
                .padding(.top, 120 * s)
            let digits = Array(String(model.year))
            HStack(spacing: -6 * s) {
                ForEach(Array(digits.enumerated()), id: \.offset) { i, c in
                    let delay = [0.08, 0.16, 0.22, 0.26][min(i, 3)]
                    Text(String(c))
                        .font(YearLook.display(100 * s))
                        .foregroundStyle(YearLook.paper)
                        .modifier(MaskedRise(progress: still ? 1 : storyRamp(t, delay, 0.8), size: 100 * s))
                        .opacity(still ? storyRamp(t, 0, 0.2, .linear) : 1)
                }
            }
            .padding(.top, 176 * s)
            let words = "Your year in music".split(separator: " ").map(String.init)
            HStack(spacing: 5 * s) {
                ForEach(Array(words.enumerated()), id: \.offset) { i, word in
                    Text(word)
                        .font(.custom("Bricolage Grotesque", size: 21 * s).weight(.bold))
                        .foregroundStyle(YearLook.paper)
                        .modifier(MaskedRise(progress: still ? 1 : storyRamp(t, 0.52 + storyStagger(i, words.count, 270), 0.8), size: 21 * s))
                        .opacity(still ? storyRamp(t, 0, 0.2, .linear) : 1)
                }
            }
            .padding(.top, 296 * s)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(String(model.year)). Your year in music.")
    }

    /// Three rows of the year's covers drifting in turn directions, 30 points a second.
    private var marquee: some View {
        let tile = 54 * s, gap = 8 * s
        let period = 10 * (tile + gap)
        return VStack(alignment: .leading, spacing: gap) {
            ForEach(0..<3, id: \.self) { row in
                let moved = still ? 0 : (t * 30 * s).truncatingRemainder(dividingBy: period)
                HStack(spacing: gap) {
                    ForEach(0..<20, id: \.self) { i in
                        let cover = model.cover(i % 5 + row * 2)
                        Artwork(path: cover.path, seed: cover.seed, size: 160)
                            .frame(width: tile, height: tile)
                            .clipShape(RoundedRectangle(cornerRadius: 9 * s, style: .continuous))
                    }
                }
                .offset(x: row == 1 ? -(period - moved) : -moved)
            }
        }
        .frame(width: 402 * s, alignment: .leading)
        .clipped()
        .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.2),
                                     .init(color: .black, location: 0.8), .init(color: .clear, location: 1)],
                             startPoint: .leading, endPoint: .trailing))
        .rotationEffect(.degrees(-8))
        .opacity(0.35)
        .frame(width: 282 * s)
        .allowsHitTesting(false)
    }
}

// MARK: 2. The hours

private struct StoryHoursPage: View {
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let still: Bool

    var body: some View {
        let hours = model.hours
        let days = Int(model.seconds / 86400)
        Inset(s: s) {
            heading(Text("You listened for"), s: s).storyRise(t, scale: s, still: still)
            odometer(hours).padding(.top, 22 * s)
            Text(hours == 1 ? "hour of music" : "hours of music")
                .font(.custom("Bricolage Grotesque", size: 22 * s).weight(.bold))
                .foregroundStyle(YearLook.paper)
                .padding(.top, 10 * s)
                .storyRise(t, 0.5, scale: s, still: still)
            Text(days == 0 ? "Less than one day of music." : days == 1 ? "That is 1 day of music." : "That is \(days) days of music.")
                .font(YearLook.text(14 * s))
                .foregroundStyle(YearLook.paper.opacity(0.78))
                .padding(.top, 12 * s)
                .storyRise(t, 0.64, scale: s, still: still)
            HStack(spacing: 8 * s) {
                chip(plural(model.plays, "play")).storyRise(t, 0.68, scale: s, still: still)
                if model.newSongs > 0 {
                    chip(model.newSongs == 1 ? "1 new song" : "\(model.newSongs.formatted()) new songs").storyRise(t, 0.7, scale: s, still: still)
                }
            }
            .padding(.top, 18 * s)
            dayGrid.padding(.top, 22 * s)
            Text("Music on \(model.daysWithMusic) of \(model.days.count) days")
                .font(YearLook.text(11 * s))
                .foregroundStyle(YearLook.paper.opacity(0.6))
                .padding(.top, 6 * s)
                .storyRise(t, 0.7, scale: s, still: still)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("You listened for \(YearStoryModel.hoursWord(hours)). \(plural(model.plays, "play")). Music on \(model.daysWithMusic) days.")
    }

    private func chip(_ text: String) -> some View {
        Text(text)
            .font(YearLook.text(12 * s, .semibold))
            .foregroundStyle(YearLook.paper)
            .padding(.horizontal, 12 * s)
            .padding(.vertical, 8 * s)
            .background(YearLook.paper.opacity(0.13), in: Capsule())
            .overlay(Capsule().strokeBorder(YearLook.paper.opacity(0.16), lineWidth: 1))
    }

    /// The hours roll like a counter: the right digit spins most.
    private func odometer(_ hours: Int) -> some View {
        let digits = String(hours).compactMap(\.wholeNumberValue)
        // Four digits and more get smaller, so they fit the page.
        let size = min(120, 238 / (CGFloat(digits.count) * 0.62)) * s
        return HStack(spacing: -0.05 * size) {
            ForEach(Array(digits.enumerated()), id: \.offset) { i, d in
                let rows = d + 10 * i
                let p = still ? 1 : storyRamp(t, Double(i) * 0.06, 1.8,
                                              .bezier(startControlPoint: UnitPoint(x: 0.16, y: 1), endControlPoint: UnitPoint(x: 0.3, y: 1)))
                VStack(spacing: 0) {
                    ForEach(0...rows, id: \.self) { n in
                        Text(String(n % 10))
                            .font(YearLook.display(size))
                            .monospacedDigit()
                            .foregroundStyle(YearLook.paper)
                            .frame(height: size)
                    }
                }
                .offset(y: -p * Double(rows) * size)
                .frame(height: size, alignment: .top)
                .clipped()
            }
        }
    }

    /// Every day the story counts (1 January to 30 November) as a small square, amber by how
    /// much music played; lit week by week.
    private var dayGrid: some View {
        let cell = 3.5 * s, gap = 1 * s
        let columns = max(1, (model.days.count + 6) / 7)
        return Canvas { context, _ in
            for d in 0..<(columns * 7) {
                let column = d / 7, row = d % 7
                let rect = CGRect(x: CGFloat(column) * (cell + gap), y: CGFloat(row) * (cell + gap), width: cell, height: cell)
                let v = d < model.days.count ? model.days[d] : 0
                let shape = Path(roundedRect: rect, cornerRadius: 1 * s)
                if v > 0 {
                    let shown = still ? 1 : storyRamp(t, 0.7 + Double(column) * 0.008, 0.3, .easeInOut)
                    context.fill(shape, with: .color(YearLook.amber.opacity(v * shown)))
                } else {
                    context.fill(shape, with: .color(YearLook.paper.opacity(0.1)))
                }
            }
        }
        .frame(width: CGFloat(columns) * (cell + gap) - gap, height: 7 * (cell + gap) - gap)
    }
}

// MARK: 3. The months

private struct StoryMonthsPage: View {
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let size: CGSize
    let still: Bool

    private static let names = ["January", "February", "March", "April", "May", "June", "July", "August", "September",
                                "October", "November", "December"]

    var body: some View {
        // One bar per month the story counts (January to November).
        let count = min(max(model.months.count, 1), 12)
        let top = min(max(model.topMonth, 0), count - 1)
        let most = max(model.months.max() ?? 0, 1)
        let designHeight = size.height / s
        ZStack(alignment: .topLeading) {
            Inset(s: s) {
                heading(Text("You listened most\nin ") + Text(Self.names[top]).foregroundStyle(YearLook.amber) + Text("."), s: s)
                    .storyRise(t, scale: s, still: still)
            }
            // The real values (no overshoot): each bar shows from the foot up.
            HStack(alignment: .bottom, spacing: 6 * s) {
                ForEach(0..<count, id: \.self) { i in
                    let value = i < model.months.count ? model.months[i] : 0
                    let share = max(value / most, 0.02)
                    let delay = i == top ? 0.62 : storyStagger(i, count, 500) + 0.1
                    let shown = still ? storyRamp(t, 0, 0.2, .linear) : storyRamp(t, delay, 0.7)
                    VStack(spacing: 6 * s) {
                        let bar = UnevenRoundedRectangle(topLeadingRadius: 6 * s, bottomLeadingRadius: 2 * s,
                                                         bottomTrailingRadius: 2 * s, topTrailingRadius: 6 * s, style: .continuous)
                        let height = 212 * s * share
                        bar.fill(i == top ? YearLook.amber : YearLook.paper.opacity(0.3))
                            .frame(height: height)
                            .mask(alignment: .bottom) {
                                bar.frame(height: still ? height : height * shown)
                            }
                            .opacity(still ? shown : 1)
                        Text(String("JFMAMJJASOND".dropFirst(i).prefix(1)))
                            .font(YearLook.text(10 * s, .semibold))
                            .foregroundStyle(YearLook.paper.opacity(0.6))
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            .frame(height: 230 * s, alignment: .bottom)
            .padding(.horizontal, 22 * s)
            .offset(y: (designHeight - 64 - 230) * s)
            tag(top: top, designHeight: designHeight)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("You listened most in \(Self.names[top]): \(YearStoryModel.hoursWord(model.monthHours)).")
    }

    /// "54 hours" over the top month, which drops in once the bars stand.
    private func tag(top: Int, designHeight: CGFloat) -> some View {
        let x = 22 + (CGFloat(top) + 0.5) / CGFloat(max(model.months.count, 1)) * 238
        let p = still ? storyRamp(t, 0, 0.2, .linear) : storyRamp(t, 1.2, 0.5, .bezier(startControlPoint: UnitPoint(x: 0.2, y: 1.5), endControlPoint: UnitPoint(x: 0.3, y: 1)))
        let label = Text(YearStoryModel.hoursWord(model.monthHours))
            .font(YearLook.text(12 * s, .bold))
            .foregroundStyle(YearLook.ink)
            .fixedSize()
            .padding(.horizontal, 10 * s)
            .padding(.vertical, 6 * s)
            .background(YearLook.paper, in: RoundedRectangle(cornerRadius: 10 * s, style: .continuous))
        // The label stays inside the page; its point stays over the month.
        let centre = min(max(x, 40), 242)
        return ZStack(alignment: .bottom) {
            label.position(x: centre * s, y: (designHeight - 306 - 14) * s)
            Triangle()
                .fill(YearLook.paper)
                .frame(width: 10 * s, height: 5 * s)
                .position(x: x * s, y: (designHeight - 306 + 2.5) * s - 0.5)
        }
        .opacity(min(1, p))
        .offset(y: still ? 0 : (1 - p) * -12 * s)
        .allowsHitTesting(false)
    }

    private struct Triangle: Shape {
        func path(in rect: CGRect) -> Path {
            var path = Path()
            path.move(to: CGPoint(x: rect.minX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.midX, y: rect.maxY))
            path.closeSubpath()
            return path
        }
    }
}

// MARK: 4. The top artist

private struct StoryArtistPage: View {
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let still: Bool

    var body: some View {
        let artist = model.topArtist
        let name = artist?.name ?? "Nobody yet"
        let size: CGFloat = name.count > 28 ? 22 : name.count > 14 ? 28 : 38
        ZStack(alignment: .top) {
            Inset(s: s) {
                heading(Text("Your top artist"), s: s, size: 22).storyRise(t, scale: s, still: still)
            }
            portrait(artist)
                .frame(width: 220 * s, height: 220 * s)
                .padding(.top, 96 * s)
            VStack(spacing: 12 * s) {
                let words = name.split(separator: " ").map(String.init)
                CentredWords(spacing: size * 0.26 * s, lineSpacing: size * 0.08 * s, lines: 3) {
                    ForEach(Array(words.enumerated()), id: \.offset) { i, word in
                        Text(word)
                            .font(YearLook.display(size * s))
                            .tracking(-0.02 * size * s)
                            .foregroundStyle(YearLook.paper)
                            .lineLimit(1)
                            .minimumScaleFactor(0.5)
                            .modifier(MaskedRise(progress: still ? 1 : storyRamp(t, 0.45 + storyStagger(i, words.count, 250), 0.8), size: size * s))
                            .opacity(still ? storyRamp(t, 0, 0.2, .linear) : 1)
                    }
                }
                if let artist {
                    Text("\(YearStoryModel.hoursWord(YearStoryModel.wholeHours(artist.seconds))), \(plural(artist.plays, "play"))")
                        .font(YearLook.text(13 * s, .semibold))
                        .foregroundStyle(YearLook.paper.opacity(0.8))
                        .storyRise(t, 0.7, scale: s, still: still)
                }
            }
            .padding(.horizontal, 20 * s)
            .padding(.top, 330 * s)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Your top artist: \(name).")
    }

    /// The photo, which springs in, inside a ring of turning words.
    private func portrait(_ artist: YearStoryModel.Artist?) -> some View {
        let pop = still ? storyRamp(t, 0, 0.2, .linear)
            : storyRamp(t, 0.1, 0.9, .bezier(startControlPoint: UnitPoint(x: 0.34, y: 1.3), endControlPoint: UnitPoint(x: 0.64, y: 1)))
        let ring = still ? storyRamp(t, 0, 0.2, .linear) : storyRamp(t, 0.5, 0.6, .easeInOut)
        let turn = still ? 0 : (t / 14).truncatingRemainder(dividingBy: 1) * 360
        return ZStack {
            Canvas { context, size in
                let text = Array(String(repeating: "TOP ARTIST \(String(model.year)) • ", count: 3))
                let r = 96 * s
                let centre = CGPoint(x: size.width / 2, y: size.height / 2)
                for (i, c) in text.enumerated() {
                    let angle = Double.pi + Double(i) * 2 * .pi / Double(text.count)
                    var glyph = context
                    glyph.translateBy(x: centre.x + r * cos(angle), y: centre.y + r * sin(angle))
                    glyph.rotate(by: .radians(angle + .pi / 2))
                    glyph.draw(Text(String(c)).font(YearLook.text(12.5 * s, .bold)).foregroundColor(YearLook.paper), at: .zero)
                }
            }
            .rotationEffect(.degrees(turn))
            .opacity(ring)
            Artwork(path: artist?.image, seed: artist?.name ?? "artist", size: 400, focus: .top)
                .frame(width: 152 * s, height: 152 * s)
                .clipShape(Circle())
                .shadow(color: .black.opacity(0.6), radius: 20 * s, y: 20 * s)
                .scaleEffect(still ? 1 : 0.6 + 0.4 * pop)
                .opacity(min(1, max(0, still ? pop : pop * 1.6)))
        }
    }
}

/// Words in centred lines, at most `lines` of them (the rest left out, the last word cut).
private struct CentredWords: Layout {
    var spacing: CGFloat
    var lineSpacing: CGFloat
    var lines: Int

    private func rows(_ width: CGFloat, _ subviews: Subviews) -> [[(index: Int, size: CGSize)]] {
        var rows: [[(index: Int, size: CGSize)]] = [[]]
        var x: CGFloat = 0
        for (i, view) in subviews.enumerated() {
            var size = view.sizeThatFits(.unspecified)
            size.width = min(size.width, width)
            if x > 0, x + spacing + size.width > width {
                rows.append([])
                x = 0
            }
            rows[rows.count - 1].append((i, size))
            x += (x > 0 ? spacing : 0) + size.width
        }
        return Array(rows.prefix(lines))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? 242
        let found = rows(width, subviews)
        let height = found.reduce(0) { $0 + ($1.map(\.size.height).max() ?? 0) } + lineSpacing * CGFloat(max(found.count - 1, 0))
        return CGSize(width: width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let found = rows(bounds.width, subviews)
        var placed = Set<Int>()
        var y = bounds.minY
        for row in found {
            let width = row.reduce(0) { $0 + $1.size.width } + spacing * CGFloat(max(row.count - 1, 0))
            let height = row.map(\.size.height).max() ?? 0
            var x = bounds.minX + (bounds.width - width) / 2
            for item in row {
                subviews[item.index].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(item.size))
                placed.insert(item.index)
                x += item.size.width + spacing
            }
            y += height + lineSpacing
        }
        // Words past the last line are not drawn.
        for i in subviews.indices where !placed.contains(i) {
            subviews[i].place(at: CGPoint(x: -10_000, y: -10_000), proposal: .zero)
        }
    }
}

// MARK: 5. The top songs

private struct StorySongsPage: View {
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let still: Bool

    var body: some View {
        Inset(s: s) {
            heading(Text("Your top songs"), s: s).storyRise(t, scale: s, still: still)
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(model.topSongs.prefix(5).enumerated()), id: \.offset) { i, song in
                    let delay = [0.16, 0.3, 0.38, 0.43, 0.46][i]
                    let p = still ? storyRamp(t, 0, 0.2, .linear)
                        : storyRamp(t, delay, 0.7, .bezier(startControlPoint: UnitPoint(x: 0.16, y: 1.2), endControlPoint: UnitPoint(x: 0.3, y: 1)))
                    row(i, song)
                        .rotationEffect(.degrees(still ? 0 : (1 - p) * (i == 0 ? 6 : 4)))
                        .offset(x: still ? 0 : (1 - p) * (i == 0 ? 180 : 120) * s)
                        .opacity(min(1, max(0, p)))
                }
            }
            .padding(.top, 18 * s)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Your top songs: " + model.topSongs.prefix(5).map { "\($0.title) by \($0.artist)" }.joined(separator: ", "))
    }

    @ViewBuilder
    private func row(_ i: Int, _ song: YearStoryModel.Song) -> some View {
        let first = i == 0
        HStack(spacing: 12 * s) {
            Text("\(i + 1)")
                .font(YearLook.display((first ? 32 : 24) * s))
                .foregroundStyle(first ? YearLook.paper : YearLook.paper.opacity(0.55))
                .frame(width: 24 * s, alignment: .leading)
            if first {
                ZStack(alignment: .leading) {
                    vinyl.frame(width: 56 * s, height: 56 * s).offset(x: 3 * s + 24 * s * slide)
                    cover(song, side: 62)
                }
                .frame(width: 62 * s, height: 62 * s, alignment: .leading)
            } else {
                cover(song, side: 44)
            }
            VStack(alignment: .leading, spacing: 1 * s) {
                Text(song.title).font(YearLook.text((first ? 16 : 14) * s, .semibold)).foregroundStyle(YearLook.paper)
                Text(song.artist).font(YearLook.text(12 * s)).foregroundStyle(YearLook.paper.opacity(0.65))
            }
            .lineLimit(1)
            .truncationMode(.tail)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.leading, first ? 22 * s : 0)
            if first {
                equaliser
            } else {
                Text(song.plays.formatted()).font(YearLook.text(12 * s, .semibold)).foregroundStyle(YearLook.paper.opacity(0.7))
            }
        }
        .padding(first ? 10 * s : 0)
        .background(first ? YearLook.paper.opacity(0.1) : .clear, in: RoundedRectangle(cornerRadius: 16 * s, style: .continuous))
        .padding(.horizontal, first ? -10 * s : 0)
        .padding(.bottom, (first ? 14 : 12) * s)
    }

    private func cover(_ song: YearStoryModel.Song, side: CGFloat) -> some View {
        Artwork(path: song.artwork, seed: song.title + song.artist, size: 200)
            .frame(width: side * s, height: side * s)
            .clipShape(RoundedRectangle(cornerRadius: 9 * s, style: .continuous))
            .shadow(color: .black.opacity(0.5), radius: 8 * s, y: 8 * s)
    }

    /// How far the record has slid out of the number 1's cover.
    private var slide: Double { still ? 1 : storyRamp(t, 0.9, 0.6) }

    /// The record: it slides 24 points out and turns once every 1.8 s.
    private var vinyl: some View {
        let turn = still ? 0 : max(0, t - 0.9) / 1.8 * 360
        return ZStack {
            Circle().fill(RadialGradient(stops: [
                .init(color: YearLook.amber, location: 0), .init(color: YearLook.amber, location: 0.11),
                .init(color: YearLook.hex(0x111111), location: 0.12), .init(color: YearLook.hex(0x111111), location: 0.30),
                .init(color: YearLook.hex(0x1b1b1b), location: 0.31), .init(color: YearLook.hex(0x1b1b1b), location: 0.33),
                .init(color: YearLook.hex(0x111111), location: 0.34), .init(color: YearLook.hex(0x111111), location: 0.46),
                .init(color: YearLook.hex(0x1d1d1d), location: 0.47), .init(color: YearLook.hex(0x1d1d1d), location: 0.49),
                .init(color: YearLook.hex(0x0e0e0e), location: 0.5), .init(color: YearLook.hex(0x0e0e0e), location: 1),
            ], center: .center, startRadius: 0, endRadius: 56 * s))
            // A faint light on the grooves, so the turning shows.
            Circle().fill(AngularGradient(colors: [.white.opacity(0), .white.opacity(0.1), .white.opacity(0), .white.opacity(0), .white.opacity(0.1), .white.opacity(0)], center: .center))
                .padding(6 * s)
                .rotationEffect(.degrees(turn))
        }
    }

    private var equaliser: some View {
        HStack(alignment: .bottom, spacing: 2 * s) {
            ForEach(0..<3, id: \.self) { i in
                let phase = ((t + Double(i) * 0.3) / 0.9).truncatingRemainder(dividingBy: 1)
                let k = still ? 1 : 0.25 + 0.75 * UnitCurve.easeInOut.value(at: phase < 0.5 ? phase * 2 : 2 - phase * 2)
                RoundedRectangle(cornerRadius: 1 * s)
                    .fill(YearLook.amber)
                    .frame(width: 3 * s, height: 16 * s * k)
            }
        }
        .frame(height: 16 * s, alignment: .bottom)
    }
}

// MARK: 6. The sound

private struct StorySoundPage: View {
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let size: CGSize
    let still: Bool
    let date: Date

    var body: some View {
        ZStack(alignment: .topLeading) {
            Canvas { context, _ in
                guard let sim = YearStoryShow.shared.bubbles else { return }
                sim.step(date, running: !YearStoryShow.shared.holding)
                context.scaleBy(x: s, y: s)
                sim.draw(&context)
            }
            Inset(s: s) {
                heading(line, s: s).storyRise(t, scale: s, still: still)
            }
            .allowsHitTesting(false)
            Text(model.soundFoot)
                .font(YearLook.text(13 * s))
                .foregroundStyle(YearLook.paper.opacity(0.8))
                .padding(.horizontal, 22 * s)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                .padding(.bottom, 40 * s)
                .storyRise(t, 0.6, scale: s, still: still)
                .allowsHitTesting(false)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(model.soundLine) \(model.genres.map { "\($0.name) \(Int(($0.share * 100).rounded())) %" }.joined(separator: ", ")). \(model.soundFoot)")
    }

    /// The sound line, its one word in amber.
    private var line: Text {
        let text = model.soundLine
        guard !model.soundAccent.isEmpty, let range = text.range(of: model.soundAccent, options: .caseInsensitive) else { return Text(text) }
        return Text(text[..<range.lowerBound]) + Text(text[range]).foregroundStyle(YearLook.amber) + Text(text[range.upperBound...])
    }
}

/// The genre bubbles: one per genre, sized by its share, pulled to the middle and pushed apart.
/// Time-based (the same speed at 60 and 120 Hz), in the drawing's points.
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
        var scale: CGFloat = 1
    }

    private(set) var items: [Bubble]
    private var dragged: Int?
    private var grabOffset = CGPoint.zero
    private var last: Date?
    private let width: CGFloat = 282
    private let height: CGFloat = 282 * 19.5 / 9

    private static let tints: [UInt32] = [0xe2b46c, 0xf3f1ee, 0x9fc6e8, 0xe49ab3, 0xb9d8b0, 0xf0c89a]

    init(model: YearStoryModel, still: Bool) {
        let most = max(model.genres.map(\.share).max() ?? 1, 0.0001)
        let (w, h) = (width, height)
        items = model.genres.prefix(6).enumerated().map { i, g in
            Bubble(name: g.name, share: g.share, r: 22 + (w * 0.26 - 22) * sqrt(g.share / most),
                   // Settled ones start apart: two bubbles on one point never push each other away.
                   x: w / 2 + (i % 2 == 1 ? 40 : -40), y: still ? h * 0.58 + (CGFloat(i) - 2.5) * 24 : h + 60 + CGFloat(i) * 50,
                   vy: still ? 0 : -6, color: YearLook.hex(Self.tints[i % 6]))
        }
        // With Reduce motion they start settled.
        if still { for _ in 0..<300 { simulate(1) } }
    }

    func step(_ now: Date, running: Bool) {
        let frames = min(3, (last.map { now.timeIntervalSince($0) } ?? 0) * 60)
        last = now
        if running || dragged != nil, frames > 0 { simulate(frames) }
    }

    private func simulate(_ k: CGFloat) {
        let top: CGFloat = 150, bottom = height - 70
        for i in items.indices {
            items[i].scale += ((i == dragged ? 1.08 : 1) - items[i].scale) * min(1, 0.25 * k)
            if i == dragged { continue }
            var b = items[i]
            b.vx += (width / 2 - b.x) * 0.0016 * k
            b.vy += (height * 0.58 - b.y) * 0.0016 * k
            let f = pow(0.965, k)
            b.vx *= f
            b.vy *= f
            b.x += b.vx * k
            b.y += b.vy * k
            if b.x < b.r { b.x = b.r; b.vx *= -0.6 }
            if b.x > width - b.r { b.x = width - b.r; b.vx *= -0.6 }
            if b.y < top + b.r { b.y = top + b.r; b.vy *= -0.6 }
            if b.y > bottom - b.r, b.vy > 0, b.y < height + 20 { b.y = bottom - b.r; b.vy *= -0.6 }
            items[i] = b
        }
        for i in items.indices {
            for j in items.indices where j > i {
                let dx = items[j].x - items[i].x, dy = items[j].y - items[i].y
                let length = hypot(dx, dy)
                let d = max(length, 1)
                let overlap = items[i].r + items[j].r + 3 - d
                guard overlap > 0 else { continue }
                // On the same point: apart along a fixed direction of their own.
                let (nx, ny) = length < 0.01 ? (cos(CGFloat(i + j)), sin(CGFloat(i + j))) : (dx / d, dy / d)
                let ka: CGFloat = i == dragged ? 0 : j == dragged ? 1 : 0.5
                let kb = 1 - ka
                items[i].x -= nx * overlap * ka
                items[i].y -= ny * overlap * ka
                items[j].x += nx * overlap * kb
                items[j].y += ny * overlap * kb
            }
        }
    }

    /// Takes the bubble under `point` (its radius and 8 points more), if any.
    func grab(_ point: CGPoint, at now: Date) -> Bool {
        guard let i = items.indices.first(where: { hypot(items[$0].x - point.x, items[$0].y - point.y) < items[$0].r + 8 }) else { return false }
        dragged = i
        grabOffset = CGPoint(x: items[i].x - point.x, y: items[i].y - point.y)
        items[i].vx = 0
        items[i].vy = 0
        return true
    }

    func drag(to point: CGPoint, at now: Date) {
        guard let i = dragged else { return }
        items[i].x = point.x + grabOffset.x
        items[i].y = point.y + grabOffset.y
    }

    /// Lets go with `speed` (points per ms), at most 2.4.
    func release(_ speed: CGVector, at now: Date) {
        guard let i = dragged else { return }
        let length = hypot(speed.dx, speed.dy)
        let k = length > 2.4 ? 2.4 / length : 1
        items[i].vx = speed.dx * k * 16.67
        items[i].vy = speed.dy * k * 16.67
        dragged = nil
    }

    func draw(_ context: inout GraphicsContext) {
        for b in items {
            let r = b.r * b.scale
            let disc = Path(ellipseIn: CGRect(x: b.x - r, y: b.y - r, width: 2 * r, height: 2 * r))
            context.fill(disc, with: .radialGradient(Gradient(colors: [b.color, b.color.opacity(0.2)]),
                                                     center: CGPoint(x: b.x - r * 0.35, y: b.y - r * 0.4), startRadius: r * 0.1, endRadius: r * 1.1))
            context.stroke(disc, with: .color(.white.opacity(0.35)), lineWidth: 1)
            let label = min(16, max(10, r / 3.2))
            let ink = YearLook.hex(0x14100e)
            context.draw(Text(b.name).font(YearLook.text(label, .bold)).foregroundColor(ink),
                         at: CGPoint(x: b.x, y: b.y + (r > 34 ? -2 : 4) - label * 0.35))
            if r > 34 {
                context.draw(Text("\(Int((b.share * 100).rounded()))%").font(YearLook.text(11, .semibold)).foregroundColor(ink),
                             at: CGPoint(x: b.x, y: b.y + 10))
            }
        }
    }
}

// MARK: 7. The picture to share

private struct StorySharePage: View {
    private var store: Store { .shared }
    let model: YearStoryModel
    let t: Double
    let s: CGFloat
    let size: CGSize
    let still: Bool
    @State private var tilt = CGPoint(x: 0.5, y: 0.5)
    @State private var shareFrame = CGRect.zero

    /// When the card has landed (its spring ends).
    private static let landed = 1.0

    var body: some View {
        let designHeight = size.height / s
        let land = still ? storyRamp(t, 0, 0.2, .linear)
            : storyRamp(t, 0.1, 0.9, .bezier(startControlPoint: UnitPoint(x: 0.34, y: 1.35), endControlPoint: UnitPoint(x: 0.64, y: 1)))
        let fade = still ? land : storyRamp(t, 0.1, 0.25, .linear)
        let stage = CGSize(width: (282 - 68) * s, height: min(414, designHeight - 76 - 92) * s)
        ZStack(alignment: .topLeading) {
            if !still { confetti.allowsHitTesting(false) }
            card(stage: stage, land: land)
                .opacity(fade)
                .frame(width: stage.width, height: stage.height)
                .onContinuousHover { phase in
                    guard !still, t > Self.landed else { return }
                    switch phase {
                    case .active(let p):
                        withAnimation(.interactiveSpring(response: 0.15, dampingFraction: 1)) {
                            tilt = CGPoint(x: p.x / stage.width, y: p.y / stage.height)
                        }
                    case .ended:
                        withAnimation(.timingCurve(0.34, 1.3, 0.64, 1, duration: 0.5)) { tilt = CGPoint(x: 0.5, y: 0.5) }
                    }
                }
                .offset(x: 34 * s, y: 76 * s)
            HStack(spacing: 10 * s) {
                Button { YearStoryActions.share(model, store: store, from: shareFrame) } label: {
                    Text("Share").frame(maxWidth: .infinity, maxHeight: .infinity)
                        .foregroundStyle(YearLook.ink)
                        .background(YearLook.paper, in: Capsule())
                        .contentShape(Capsule())
                }
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { shareFrame = $0 }
                Button { YearStoryActions.savePicture(model, store: store) } label: {
                    Text("Save picture").frame(maxWidth: .infinity, maxHeight: .infinity)
                        .foregroundStyle(YearLook.paper)
                        .background(YearLook.paper.opacity(0.14), in: Capsule())
                        .overlay(Capsule().strokeBorder(YearLook.paper.opacity(0.2), lineWidth: 1))
                        .contentShape(Capsule())
                }
            }
            .buttonStyle(StoryPress())
            .font(YearLook.text(13 * s, .bold))
            .frame(height: 48 * s)
            .padding(.horizontal, 34 * s)
            .frame(maxHeight: .infinity, alignment: .bottom)
            .padding(.bottom, 26 * s)
            .opacity(fade)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    /// The share picture as a card: it lands with a spring from a turned place, one light
    /// crosses it, and it leans toward the pointer.
    private func card(stage: CGSize, land: Double) -> some View {
        let tiltY = still ? 0 : (tilt.x - 0.5) * 16
        let tiltX = still ? 0 : (0.5 - tilt.y) * 12
        let sweep = still ? 1 : storyRamp(t, Self.landed, 0.9)
        return YearSharePicture(model: model, images: nil)
            .overlay {
                // The glare follows the pointer.
                RadialGradient(colors: [.white.opacity(0.3), .clear], center: .center, startRadius: 0, endRadius: stage.width)
                    .frame(width: stage.width * 2, height: stage.height * 2)
                    .offset(x: (tilt.x - 0.5) * stage.width, y: (tilt.y - 0.5) * stage.height)
                    .blendMode(.softLight)
                    .opacity(still ? 0 : 1)
                    .allowsHitTesting(false)
            }
            .overlay {
                if sweep > 0, sweep < 1 {
                    LinearGradient(stops: [.init(color: .clear, location: 0.35), .init(color: .white.opacity(0.3), location: 0.5),
                                           .init(color: .clear, location: 0.65)],
                                   startPoint: UnitPoint(x: 0, y: 0.3), endPoint: UnitPoint(x: 1, y: 0.7))
                        .frame(width: stage.width * 2.5)
                        .offset(x: (0.9 - 2.1 * sweep) * stage.width)
                        .allowsHitTesting(false)
                }
            }
            .frame(width: stage.width, height: stage.height)
            .clipShape(RoundedRectangle(cornerRadius: 20 * s, style: .continuous))
            .shadow(color: .black.opacity(0.8), radius: 25 * s, y: 30 * s)
            .rotation3DEffect(.degrees(tiltY), axis: (x: 0, y: 1, z: 0))
            .rotation3DEffect(.degrees(tiltX), axis: (x: 1, y: 0, z: 0))
            .rotation3DEffect(.degrees(still ? 0 : -24 * (1 - land)), axis: (x: 0, y: 1, z: 0))
            .rotation3DEffect(.degrees(still ? 0 : 10 * (1 - land)), axis: (x: 1, y: 0, z: 0))
            .scaleEffect(still ? 1 : 0.88 + 0.12 * land)
    }

    /// Confetti from behind the card's top edge, on the frame it lands; gone after 2.6 s.
    private var confetti: some View {
        Canvas { context, size in
            let since = t - Self.landed
            guard since > 0, since < 2.6 else { return }
            let n = since * 60
            let alpha = max(0, 1 - since / 2.6)
            let colors = [YearLook.amber, YearLook.paper, YearLook.hex(0x2a8c88), YearLook.hex(0xc4512f)]
            var seed: UInt64 = 0x5EED_2026
            func random() -> Double {
                seed = seed &* 6364136223846793005 &+ 1442695040888963407
                return Double(seed >> 11) / Double(1 << 53)
            }
            let w = size.width / s
            for i in 0..<80 {
                let angle = -Double.pi / 2 + (random() - 0.5) * 1.6
                let speed = 6 + random() * 7
                let x0 = 40 + random() * (w - 80)
                let (vx, vy) = (cos(angle) * speed, sin(angle) * speed)
                let r0 = random() * 6, vr = (random() - 0.5) * 0.4
                let (pw, ph) = (4 + random() * 4, 6 + random() * 6)
                let x = x0 + vx * (1 - pow(0.985, n)) / (1 - 0.985)
                let y = 96 + vy * n + 0.22 * n * (n + 1) / 2
                let r = r0 + vr * n
                var piece = context
                piece.opacity = alpha
                piece.translateBy(x: x * s, y: y * s)
                piece.rotate(by: .radians(r))
                piece.fill(Path(CGRect(x: -pw / 2 * s, y: -ph / 2 * s, width: pw * s, height: ph * abs(cos(r * 2)) * s)),
                           with: .color(colors[i % 4]))
            }
        }
    }
}
