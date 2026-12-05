import SwiftUI
import UIKit

/// One page of the story, at the drawing's 282 x 602 times `u`. Every move on it comes from
/// the page's clock, so a hold stops all of it at once.
struct StoryPageView: View {
    let engine: StoryEngine
    let index: Int
    let u: CGFloat
    let images: [String: UIImage]

    private var story: StoryData { engine.story }
    private var page: StoryEngine.Page { engine.pages[index] }

    var body: some View {
        TimelineView(.animation(paused: engine.frozen || index != engine.index)) { context in
            let beat = Beat(t: engine.time(of: index, at: context.date), reduced: engine.reduced)
            content(beat, date: context.date)
                .frame(width: 282 * u, height: 602 * u, alignment: .topLeading)
        }
    }

    @ViewBuilder
    private func content(_ beat: Beat, date: Date) -> some View {
        switch page {
        case .intro: intro(beat)
        case .hours: hours(beat)
        case .months: months(beat)
        case .artist: artist(beat)
        case .songs: songs(beat)
        case .sound: sound(beat, date: date)
        case .share: share(beat, date: date)
        }
    }

    /// The drawing's `.h`: a page's title.
    private func title(_ text: Text, size: CGFloat = 30) -> some View {
        text.font(StoryType.display(size, u)).tracking(-0.02 * size * u)
            .foregroundStyle(StoryData.paper)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// The drawing's `.in`: text from the top left, 74 down and 22 in.
    private func inset<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 0, content: content)
            .padding(.top, 74 * u)
            .padding(.horizontal, 22 * u)
            .frame(width: 282 * u, alignment: .leading)
    }

    // MARK: 1. The year over its covers

    private func intro(_ beat: Beat) -> some View {
        let digits = Array(String(story.year))
        let size: CGFloat = 100
        return ZStack(alignment: .topLeading) {
            marquee(beat)
                .offset(y: 120 * u)
            HStack(spacing: 0) {
                ForEach(digits.indices, id: \.self) { i in
                    MaskedRise(text: Text(String(digits[i])).font(StoryType.display(size, u)).tracking(-0.06 * size * u),
                               size: size * u, beat: beat, delay: [0.08, 0.16, 0.22, 0.26][min(i, 3)])
                }
            }
            .foregroundStyle(StoryData.paper)
            .frame(width: 282 * u)
            .offset(y: 176 * u)
            RisingWords(words: ["Your", "year", "in", "music"], font: StoryType.display(21, u, weight: .bold), size: 21 * u,
                        tracking: 0, beat: beat, start: 0.52, spread: 270)
                .foregroundStyle(StoryData.paper)
                .frame(width: 282 * u)
                .offset(y: 296 * u)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(story.year). Your year in music")
    }

    /// Two rows of the year's covers, going opposite ways at 30 points a second, turned and
    /// faded at the ends.
    private func marquee(_ beat: Beat) -> some View {
        let covers = story.covers.isEmpty ? story.songs.map(\.artwork) : story.covers
        let tile = 54 * u, gap = 8 * u
        let period = CGFloat(max(covers.count, 1)) * (tile + gap)
        let width = 282 * u + 240 * u
        let count = min(60, Int(ceil((width + period) / max(tile + gap, 1))) + 1)
        return VStack(alignment: .leading, spacing: gap) {
            ForEach(0..<3) { row in
                let travel = beat.reduced ? 0 : CGFloat(beat.t) * 30 * u
                let shift = travel.truncatingRemainder(dividingBy: period)
                HStack(spacing: gap) {
                    ForEach(0..<count, id: \.self) { i in
                        StoryPicture(picture: covers.isEmpty ? .init(path: nil, seed: "needle") : covers[(i + row * 2) % covers.count], images: images)
                            .frame(width: tile, height: tile)
                            .clipShape(RoundedRectangle(cornerRadius: 9 * u, style: .continuous))
                    }
                }
                .offset(x: row == 1 ? shift - period : -shift)
            }
        }
        .frame(width: width, alignment: .leading)
        .clipped()
        .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.2),
                                     .init(color: .black, location: 0.8), .init(color: .clear, location: 1)],
                             startPoint: .leading, endPoint: .trailing))
        .rotationEffect(.degrees(-8))
        .opacity(0.35)
        .offset(x: -120 * u)
        .accessibilityHidden(true)
    }

    // MARK: 2. Hours

    private func hours(_ beat: Beat) -> some View {
        let days = Int(story.seconds / 86400)
        return inset {
            title(Text("You listened for")).rise(beat, 0, u: u)
            Odometer(value: story.hours, width: 238 * u, u: u, beat: beat)
                .padding(.top, 22 * u)
            Text(story.hours == 1 ? "hour of music" : "hours of music")
                .font(StoryType.display(22, u, weight: .bold)).foregroundStyle(StoryData.paper)
                .padding(.top, 10 * u)
                .rise(beat, 0.5, u: u)
            Text(days == 0 ? "Less than one day of music." : "That is \(days) \(days == 1 ? "day" : "days") of music.")
                .font(StoryType.text(14, u)).foregroundStyle(StoryData.paper.opacity(0.78))
                .padding(.top, 12 * u)
                .rise(beat, 0.64, u: u)
            HStack(spacing: 8 * u) {
                chip(story.plays == 1 ? "1 play" : "\(story.plays.formatted()) plays").rise(beat, 0.68, u: u)
                if story.newSongs > 0 {
                    chip(story.newSongs == 1 ? "1 new song" : "\(story.newSongs.formatted()) new songs").rise(beat, 0.7, u: u)
                }
            }
            .padding(.top, 18 * u)
            DayGrid(days: story.days, u: u, beat: beat)
                .frame(width: CGFloat((story.days.count + 6) / 7) * 4.5 * u, height: (7 * 4.5 - 1) * u)
                .padding(.top, 22 * u)
            Text("Music on \(story.daysWithMusic) of \(story.daysCounted) days")
                .font(StoryType.text(11, u)).foregroundStyle(StoryData.paper.opacity(0.6))
                .padding(.top, 6 * u)
                .rise(beat, 0.7, u: u)
        }
    }

    private func chip(_ text: String) -> some View {
        Text(text)
            .font(StoryType.text(12, u, weight: .semibold)).foregroundStyle(StoryData.paper)
            .padding(.vertical, 8 * u).padding(.horizontal, 12 * u)
            .background(StoryData.paper.opacity(0.13), in: Capsule())
            .overlay(Capsule().strokeBorder(StoryData.paper.opacity(0.16)))
    }

    // MARK: 3. Months

    private static let monthNames = ["January", "February", "March", "April", "May", "June", "July", "August",
                                     "September", "October", "November", "December"]

    private func months(_ beat: Beat) -> some View {
        // One bar a month the story counts (January to November).
        let count = max(1, story.months.count)
        let top = min(max(story.topMonth, 0), count - 1)
        let most = max(story.months.max() ?? 1, 1)
        let column = (238 - CGFloat(count - 1) * 6) / CGFloat(count)
        let barRoom = (230 - 18) * u
        let tagText = StoryData.hours(max(1, Int(((story.months.indices.contains(top) ? story.months[top] : 0) / 3600).rounded())))
        let columnX = (22 + CGFloat(top) * (column + 6) + column / 2) * u
        let tagX = min(max(columnX, 62 * u), 220 * u)
        let drop = beat.p(1.2, 0.5, .drop)
        return ZStack(alignment: .topLeading) {
            inset {
                title(Text("You listened most\nin \(Text(Self.monthNames[top]).foregroundStyle(StoryData.amber))."))
                    .rise(beat, 0, u: u)
            }
            HStack(alignment: .bottom, spacing: 6 * u) {
                ForEach(0..<count, id: \.self) { i in
                    let share = story.months.indices.contains(i) ? story.months[i] / most : 0
                    let height = max(share, 0.02) * barRoom
                    let p = beat.p(i == top ? 0.62 : Double(RisingWords.stagger(i, count, 500)) + 0.1, 0.7)
                    VStack(spacing: 6 * u) {
                        UnevenRoundedRectangle(topLeadingRadius: 6 * u, bottomLeadingRadius: 2 * u, bottomTrailingRadius: 2 * u, topTrailingRadius: 6 * u)
                            .fill(i == top ? StoryData.amber : StoryData.paper.opacity(0.3))
                            .frame(width: column * u, height: height)
                            .mask(alignment: .bottom) {
                                Rectangle().frame(height: beat.reduced ? height : height * min(1, max(0, p)))
                            }
                            .opacity(beat.reduced ? p : 1)
                        Text(String(Self.monthNames[i % 12].prefix(1)))
                            .font(StoryType.text(10, u, weight: .semibold)).foregroundStyle(StoryData.paper.opacity(0.6))
                            .frame(height: 12 * u)
                    }
                }
            }
            .frame(width: 238 * u, height: 230 * u, alignment: .bottom)
            .offset(x: 22 * u, y: (602 - 64 - 230) * u)
            .accessibilityHidden(true)
            Tag(text: tagText, arrow: columnX - tagX, u: u)
                .opacity(min(1, max(0, drop)))
                .offset(y: beat.reduced ? 0 : -(1 - drop) * 12 * u)
                .position(x: tagX, y: (602 - 64 - 18 - 212 - 8 - 14) * u)
                .accessibilityHidden(true)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("You listened most in \(Self.monthNames[top]): \(tagText)")
    }

    // MARK: 4. The top artist

    private func artist(_ beat: Beat) -> some View {
        let artist = story.artist ?? StoryData.Artist(name: "", seconds: 0, plays: 0, image: .init(path: nil, seed: ""))
        let size: CGFloat = artist.name.count > 28 ? 22 : artist.name.count > 14 ? 28 : 38
        let photo = beat.p(0.1, 0.9, .pop)
        let ring = beat.p(0.5, 0.6, .ease)
        let hours = max(1, Int((artist.seconds / 3600).rounded()))
        return ZStack(alignment: .topLeading) {
            inset { title(Text("Your top artist"), size: 22).rise(beat, 0, u: u) }
            ZStack {
                RingText(text: "TOP ARTIST \(story.year) • TOP ARTIST \(story.year) • TOP ARTIST \(story.year) •",
                         font: StoryType.text(12.5, u, weight: .bold), kerning: 0.24 * 12.5 * u, radius: 96 * u)
                    .rotationEffect(.degrees(beat.reduced ? 0 : beat.t / 14 * 360))
                    .opacity(min(1, ring))
                StoryPicture(picture: artist.image, images: images)
                    .frame(width: 152 * u, height: 152 * u)
                    .clipShape(Circle())
                    .shadow(color: .black.opacity(0.6), radius: 20 * u, y: 20 * u)
                    .scaleEffect(beat.reduced ? 1 : 0.6 + 0.4 * photo)
                    .opacity(min(1, max(0, photo)))
            }
            .frame(width: 220 * u, height: 220 * u)
            .offset(x: 31 * u, y: 96 * u)
            VStack(spacing: 12 * u) {
                RisingWords(words: artist.name.split(separator: " ").map(String.init), font: StoryType.display(size, u),
                            size: size * u, tracking: -0.02 * size * u, beat: beat, start: 0.45, spread: 250)
                    .foregroundStyle(StoryData.paper)
                Text("\(StoryData.hours(hours)), \(artist.plays == 1 ? "1 play" : "\(artist.plays.formatted()) plays")")
                    .font(StoryType.text(13, u, weight: .semibold)).foregroundStyle(StoryData.paper.opacity(0.8))
                    .rise(beat, 0.7, u: u)
            }
            .frame(width: 242 * u)
            .offset(x: 20 * u, y: 330 * u)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Your top artist: \(artist.name). \(StoryData.hours(hours)), \(artist.plays) plays")
    }

    // MARK: 5. Top songs

    private func songs(_ beat: Beat) -> some View {
        let rows = Array(story.songs.prefix(5).enumerated())
        return inset {
            title(Text("Your top songs")).rise(beat, 0, u: u)
            VStack(alignment: .leading, spacing: 12 * u) {
                ForEach(rows, id: \.offset) { i, song in
                    let p = beat.p([0.16, 0.3, 0.38, 0.43, 0.46][i], 0.7, .fly)
                    songRow(i, song, beat)
                        .rotationEffect(.degrees(beat.reduced ? 0 : (1 - p) * (i == 0 ? 6 : 4)))
                        .offset(x: beat.reduced ? 0 : (1 - p) * (i == 0 ? 180 : 120) * u)
                        .opacity(min(1, max(0, p)))
                        .padding(.bottom, i == 0 ? 2 * u : 0)
                }
            }
            .padding(.top, 18 * u)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Your top songs: " + rows.map { "\($0.offset + 1), \($0.element.title) by \($0.element.artist)" }.joined(separator: ". "))
    }

    @ViewBuilder
    private func songRow(_ i: Int, _ song: StoryData.Song, _ beat: Beat) -> some View {
        if i == 0 {
            HStack(spacing: 12 * u) {
                Text("1").font(StoryType.display(32, u)).foregroundStyle(StoryData.paper).frame(width: 24 * u, alignment: .leading)
                ZStack(alignment: .topLeading) {
                    Vinyl(u: u)
                        .frame(width: 56 * u, height: 56 * u)
                        .rotationEffect(.degrees(beat.reduced ? 0 : max(0, beat.t - 0.9) / 1.8 * 360))
                        .offset(x: 3 * u + (beat.reduced ? 0 : 24 * u * Curve.out((beat.t - 0.9) / 0.6)), y: 3 * u)
                    StoryPicture(picture: song.artwork, images: images)
                        .frame(width: 62 * u, height: 62 * u)
                        .clipShape(RoundedRectangle(cornerRadius: 9 * u, style: .continuous))
                        .shadow(color: .black.opacity(0.5), radius: 8 * u, y: 8 * u)
                }
                .frame(width: 62 * u, height: 62 * u, alignment: .topLeading)
                songText(song, size: 16).padding(.leading, 22 * u)
                Equaliser(u: u, t: beat.reduced ? 0 : beat.t)
            }
            .padding(10 * u)
            .background(StoryData.paper.opacity(0.1), in: RoundedRectangle(cornerRadius: 16 * u, style: .continuous))
            .padding(.horizontal, -10 * u)
        } else {
            HStack(spacing: 12 * u) {
                Text("\(i + 1)").font(StoryType.display(24, u)).foregroundStyle(StoryData.paper.opacity(0.55)).frame(width: 24 * u, alignment: .leading)
                StoryPicture(picture: song.artwork, images: images)
                    .frame(width: 44 * u, height: 44 * u)
                    .clipShape(RoundedRectangle(cornerRadius: 9 * u, style: .continuous))
                    .shadow(color: .black.opacity(0.5), radius: 8 * u, y: 8 * u)
                songText(song, size: 14)
                Text(song.plays.formatted()).font(StoryType.text(12, u, weight: .semibold)).foregroundStyle(StoryData.paper.opacity(0.7))
            }
        }
    }

    private func songText(_ song: StoryData.Song, size: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 1 * u) {
            Text(song.title).font(StoryType.text(size, u, weight: .semibold)).foregroundStyle(StoryData.paper)
            Text(song.artist).font(StoryType.text(12, u)).foregroundStyle(StoryData.paper.opacity(0.65))
        }
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    // MARK: 6. Sound

    private func sound(_ beat: Beat, date: Date) -> some View {
        engine.bubbles.advance(to: date, frozen: engine.frozen)
        let bubbles = engine.bubbles.bubbles
        return ZStack(alignment: .topLeading) {
            Canvas { context, _ in
                context.scaleBy(x: u, y: u)
                for b in bubbles { draw(b, in: &context) }
            }
            .frame(width: 282 * u, height: 602 * u)
            .accessibilityHidden(true)
            inset { title(soundLine).rise(beat, 0, u: u) }
                .allowsHitTesting(false)
                // The bubbles stay under the title, however many lines it takes.
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { engine.bubbles.top = max(150, $0 / u + 14) }
            Text(story.soundFoot)
                .font(StoryType.text(13, u)).foregroundStyle(StoryData.paper.opacity(0.8))
                .frame(width: 238 * u, alignment: .leading)
                .rise(beat, 0.6, u: u)
                .offset(x: 22 * u, y: (602 - 40 - 18) * u)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(story.soundLine) " + story.genres.map { "\($0.name), \(Int(($0.share * 100).rounded())) percent" }.joined(separator: ". ") + ". \(story.soundFoot)")
    }

    /// The sound line with its one word in amber.
    private var soundLine: Text {
        let line = story.soundLine
        guard !story.soundAccent.isEmpty, let range = line.range(of: story.soundAccent) else { return Text(line) }
        return Text("\(String(line[..<range.lowerBound]))\(Text(String(line[range])).foregroundStyle(StoryData.amber))\(String(line[range.upperBound...]))")
    }

    private func draw(_ b: BubbleSim.Bubble, in context: inout GraphicsContext) {
        let r = b.r * b.s
        let circle = Path(ellipseIn: CGRect(x: b.x - r, y: b.y - r, width: 2 * r, height: 2 * r))
        context.fill(circle, with: .radialGradient(Gradient(colors: [b.color, b.color.opacity(0.2)]),
                                                   center: CGPoint(x: b.x - r * 0.35, y: b.y - r * 0.4), startRadius: r * 0.1, endRadius: r * 1.3))
        context.stroke(circle, with: .color(.white.opacity(0.35)), lineWidth: 1 / u)
        let ink = Color(red: 0x14 / 255, green: 0x10 / 255, blue: 0x0e / 255)
        let size = max(10, min(16, r / 3.2))
        let name = context.resolve(Text(b.name).font(.custom("Inter", fixedSize: size).weight(.bold)).foregroundStyle(ink))
        if r > 34 {
            context.draw(name, at: CGPoint(x: b.x, y: b.y - 2), anchor: .bottom)
            let share = context.resolve(Text("\(Int((b.share * 100).rounded()))%").font(.custom("Inter", fixedSize: 11).weight(.semibold)).foregroundStyle(ink))
            context.draw(share, at: CGPoint(x: b.x, y: b.y + 14), anchor: .bottom)
        } else {
            context.draw(name, at: CGPoint(x: b.x, y: b.y + 4), anchor: .bottom)
        }
    }

    // MARK: 7. The share card

    private func share(_ beat: Beat, date: Date) -> some View {
        let land = beat.p(0.1, 0.9, .land)
        let shown = beat.p(0.1, 0.25, .ease)
        let landed = beat.reduced ? beat.t >= 0.2 : beat.t >= 1
        let sweep = beat.reduced ? 1 : Curve.out(beat.linear(1, 0.9))
        let tilt = engine.tilt
        engine.confetti.advance(to: date, frozen: engine.frozen)
        let pieces = engine.confetti.running ? engine.confetti.pieces : []
        let fadeOut = max(0, 1 - engine.confetti.elapsed / 2.6)
        let card = CGSize(width: 214 * u, height: 414 * u)
        return ZStack(alignment: .topLeading) {
            Canvas { context, _ in
                context.scaleBy(x: u, y: u)
                context.opacity = fadeOut
                for piece in pieces {
                    var c = context
                    c.translateBy(x: piece.x, y: piece.y)
                    c.rotate(by: .radians(piece.r))
                    let h = piece.h * abs(cos(piece.r * 2))
                    c.fill(Path(CGRect(x: -piece.w / 2, y: -piece.h / 2, width: piece.w, height: h)), with: .color(piece.color))
                }
            }
            .frame(width: 282 * u, height: 602 * u)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            SharePicture(story: story, images: images)
                .frame(width: card.width, height: card.height)
                .overlay {
                    // The light that follows the tilt, and the one sweep when the card lands.
                    RadialGradient(colors: [.white.opacity(0.3), .clear], center: .center, startRadius: 0, endRadius: card.width)
                        .frame(width: card.width * 2, height: card.height * 2)
                        .offset(x: tilt.x * card.width * 0.5, y: -tilt.y * card.height * 0.5)
                        .blendMode(.softLight)
                        .allowsHitTesting(false)
                    if sweep > 0 && sweep < 1 {
                        LinearGradient(stops: [.init(color: .clear, location: 0.35), .init(color: .white.opacity(0.3), location: 0.5),
                                               .init(color: .clear, location: 0.65)],
                                       startPoint: UnitPoint(x: 0, y: 0.3), endPoint: UnitPoint(x: 1, y: 0.7))
                            .frame(width: card.width * 2.5, height: card.height)
                            .offset(x: card.width * (1.25 - 2.1 * sweep))
                            .allowsHitTesting(false)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 20 * u, style: .continuous))
                .shadow(color: .black.opacity(0.8), radius: 25 * u, y: 30 * u)
                .rotation3DEffect(.degrees(Double(tilt.x) * 8), axis: (0, 1, 0), perspective: 0.6)
                .rotation3DEffect(.degrees(Double(-tilt.y) * 6), axis: (1, 0, 0), perspective: 0.6)
                .rotation3DEffect(.degrees(beat.reduced ? 0 : -24 * (1 - land)), axis: (0, 1, 0), perspective: 0.6)
                .rotation3DEffect(.degrees(beat.reduced ? 0 : 10 * (1 - land)), axis: (1, 0, 0), perspective: 0.6)
                .scaleEffect(beat.reduced ? 1 : 0.88 + 0.12 * land)
                .opacity(min(1, max(0, shown)))
                .offset(x: 34 * u, y: 76 * u)
                .onChange(of: landed) { _, now in if now { engine.landed() } }
        }
    }
}

// MARK: - Pieces of the pages

/// The hours rolling like a counter: the right digit spins most.
struct Odometer: View {
    let value: Int
    let width: CGFloat
    let u: CGFloat
    let beat: Beat

    var body: some View {
        let digits = String(value).compactMap(\.wholeNumberValue)
        let size = min(120 * u, width / (CGFloat(digits.count) * 0.6))
        HStack(spacing: -0.05 * size) {
            ForEach(digits.indices, id: \.self) { i in
                let p = beat.reduced ? 1 : Curve.odometer((beat.t - Double(i) * 0.06) / 1.8)
                VStack(spacing: 0) {
                    ForEach(0..<(10 * (i + 1)), id: \.self) { n in
                        Text("\(n % 10)").frame(height: size)
                    }
                }
                .offset(y: -CGFloat(digits[i] + 10 * i) * size * p)
                .frame(height: size, alignment: .top)
                .clipped()
            }
        }
        .font(StoryType.display(size / u, u)).monospacedDigit()
        .foregroundStyle(StoryData.paper)
        .accessibilityElement()
        .accessibilityLabel("\(value)")
    }
}

/// Every day of the year, a week to a column, amber by how much music played; it fills week by
/// week.
struct DayGrid: View {
    let days: [Double]
    let u: CGFloat
    let beat: Beat

    var body: some View {
        Canvas { context, _ in
            let cell = 3.5 * u, step = 4.5 * u
            for d in days.indices {
                let week = d / 7, rect = CGRect(x: CGFloat(week) * step, y: CGFloat(d % 7) * step, width: cell, height: cell)
                let path = Path(roundedRect: rect, cornerRadius: u)
                let v = days[d]
                if v > 0 {
                    let a = beat.reduced ? 1 : Curve.ease((beat.t - 0.7 - Double(week) * 0.008) / 0.3)
                    context.fill(path, with: .color(StoryData.amber.opacity(v * a)))
                } else {
                    context.fill(path, with: .color(StoryData.paper.opacity(0.1)))
                }
            }
        }
        .accessibilityHidden(true)
    }
}

/// The number 1 song's record, out of its sleeve.
struct Vinyl: View {
    let u: CGFloat

    var body: some View {
        let dark = Color(red: 0x11 / 255, green: 0x11 / 255, blue: 0x11 / 255)
        let line = Color(red: 0x1b / 255, green: 0x1b / 255, blue: 0x1b / 255)
        let line2 = Color(red: 0x1d / 255, green: 0x1d / 255, blue: 0x1d / 255)
        let edge = Color(red: 0x0e / 255, green: 0x0e / 255, blue: 0x0e / 255)
        Circle()
            .fill(RadialGradient(stops: [
                .init(color: StoryData.amber, location: 0), .init(color: StoryData.amber, location: 0.11),
                .init(color: dark, location: 0.12), .init(color: dark, location: 0.30),
                .init(color: line, location: 0.31), .init(color: line, location: 0.33),
                .init(color: dark, location: 0.34), .init(color: dark, location: 0.46),
                .init(color: line2, location: 0.47), .init(color: line2, location: 0.49),
                .init(color: edge, location: 0.5), .init(color: edge, location: 1),
            ], center: .center, startRadius: 0, endRadius: 28 * 1.414 * u))
            // A faint shine, so the turn shows.
            .overlay(Circle().fill(AngularGradient(colors: [.white.opacity(0), .white.opacity(0.1), .white.opacity(0), .white.opacity(0.1), .white.opacity(0)], center: .center)))
            .accessibilityHidden(true)
    }
}

/// Three small amber bars beside the number 1 song.
struct Equaliser: View {
    let u: CGFloat
    let t: Double

    var body: some View {
        HStack(alignment: .bottom, spacing: 2 * u) {
            ForEach(0..<3) { i in
                let phase = ((t + Double(i) * 0.3) / 0.9).truncatingRemainder(dividingBy: 1)
                let k = phase < 0.5 ? Curve.inOut(phase * 2) : 1 - Curve.inOut((phase - 0.5) * 2)
                RoundedRectangle(cornerRadius: u)
                    .fill(StoryData.amber)
                    .frame(width: 3 * u, height: 16 * u)
                    .scaleEffect(y: t == 0 ? 0.6 : 0.25 + 0.75 * k, anchor: .bottom)
            }
        }
        .frame(height: 16 * u)
        .accessibilityHidden(true)
    }
}

/// The top month's hours, in a small label pointing down at its bar.
struct Tag: View {
    let text: String
    /// How far the point is from the label's middle.
    let arrow: CGFloat
    let u: CGFloat

    var body: some View {
        Text(text)
            .font(StoryType.text(12, u, weight: .bold)).foregroundStyle(StoryData.ink)
            .padding(.vertical, 6 * u).padding(.horizontal, 10 * u)
            .background(StoryData.paper, in: RoundedRectangle(cornerRadius: 10 * u, style: .continuous))
            .overlay(alignment: .bottom) {
                Path { p in
                    p.move(to: .zero)
                    p.addLine(to: CGPoint(x: 10 * u, y: 0))
                    p.addLine(to: CGPoint(x: 5 * u, y: 5 * u))
                    p.closeSubpath()
                }
                .fill(StoryData.paper)
                .frame(width: 10 * u, height: 5 * u)
                .offset(x: arrow, y: 5 * u)
            }
            .fixedSize()
    }
}
