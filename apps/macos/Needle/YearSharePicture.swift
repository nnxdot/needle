import AppKit
import SwiftUI

/// The picture people share (YEAR-STORY.md › The share picture): a cover wall at the top, the
/// year, the hours in amber, top artist, top song, sound (with a small genre radar from 3
/// genres), and Needle's mark. Drawn at any size from its width (the drawing's is 230 wide).
/// `images`: the covers read before, for a picture made off screen; nil reads them as it shows.
struct YearSharePicture: View {
    let model: YearStoryModel
    let images: [String: NSImage]?

    var body: some View {
        GeometryReader { geo in
            let k = geo.size.width / 230
            let h = geo.size.height
            ZStack(alignment: .topLeading) {
                YearLook.ink
                Aurora(colors: model.palette(0), time: nil).opacity(0.6)
                wall(k: k)
                    .frame(width: geo.size.width, height: h * 0.46)
                    .mask(LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.55),
                                                 .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
                details(k: k)
                    .padding(.horizontal, 16 * k)
                    .padding(.trailing, 56 * k)
                    .padding(.top, h * 0.38)
                if model.genres.count >= 3 {
                    radar
                        .frame(width: 52 * k, height: 52 * k)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                        .padding(.trailing, 14 * k)
                        .padding(.bottom, 52 * k)
                }
                HStack(spacing: 6 * k) {
                    NeedleMark().frame(width: 18 * k, height: 18 * k)
                    Text("Needle").font(YearLook.text(11 * k, .bold)).foregroundStyle(YearLook.paper)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                .padding(.leading, 16 * k)
                .padding(.bottom, 14 * k)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText)
    }

    /// One big cover and four small ones.
    private func wall(k: CGFloat) -> some View {
        GeometryReader { geo in
            let gap = 3 * k
            let small = CGSize(width: (geo.size.width / 2 - gap * 1.5) / 2, height: (geo.size.height - gap) / 2)
            HStack(spacing: gap) {
                cover(0).frame(width: geo.size.width / 2 - gap / 2, height: geo.size.height)
                VStack(spacing: gap) {
                    ForEach(0..<2, id: \.self) { row in
                        HStack(spacing: gap) {
                            ForEach(0..<2, id: \.self) { col in cover(1 + row * 2 + col).frame(width: small.width, height: small.height) }
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func cover(_ i: Int) -> some View {
        let c = model.cover(i)
        if let images {
            if let path = c.path, let image = images[path] {
                Image(nsImage: image).resizable().interpolation(.high).scaledToFill().clipped()
            } else {
                Placeholder(seed: c.seed).clipped()
            }
        } else {
            Artwork(path: c.path, seed: c.seed, size: 600)
        }
    }

    private func details(k: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(String(model.year))
                .font(YearLook.display(58 * k))
                .tracking(-0.05 * 58 * k)
                .foregroundStyle(YearLook.paper)
                .frame(height: 58 * 0.9 * k)
            HStack(alignment: .firstTextBaseline, spacing: 4 * k) {
                Text(model.hours.formatted()).font(YearLook.display(22 * k)).foregroundStyle(YearLook.amber)
                Text(model.hours == 1 ? "hour of music" : "hours of music")
                    .font(YearLook.text(12 * k, .semibold)).foregroundStyle(YearLook.paper.opacity(0.75))
            }
            .padding(.top, 10 * k)
            VStack(alignment: .leading, spacing: 9 * k) {
                fact("Top artist", model.topArtist?.name, k: k)
                fact("Top song", model.topSongs.first?.title, k: k)
                fact("Sound", model.genres.first?.name, k: k)
            }
            .padding(.top, 14 * k)
        }
    }

    @ViewBuilder
    private func fact(_ title: String, _ value: String?, k: CGFloat) -> some View {
        if let value, !value.isEmpty {
            VStack(alignment: .leading, spacing: 2 * k) {
                Text(title).font(YearLook.text(9 * k, .semibold)).foregroundStyle(YearLook.paper.opacity(0.6))
                Text(value)
                    .font(.custom("Bricolage Grotesque", size: 14 * k).weight(.bold))
                    .foregroundStyle(YearLook.paper)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
        }
    }

    /// The genres as a small radar: the share of each, from the middle.
    private var radar: some View {
        Canvas { context, size in
            let genres = Array(model.genres.prefix(6))
            let most = max(genres.map(\.share).max() ?? 1, 0.0001)
            let k = size.width / 52
            func point(_ i: Int, _ r: Double) -> CGPoint {
                let a = -Double.pi / 2 + Double(i) * 2 * .pi / Double(genres.count)
                return CGPoint(x: (26 + r * cos(a)) * k, y: (26 + r * sin(a)) * k)
            }
            var ring = Path(), shape = Path()
            for i in genres.indices {
                let outer = point(i, 24), inner = point(i, 6 + 20 * sqrt(genres[i].share / most))
                if i == 0 { ring.move(to: outer); shape.move(to: inner) } else { ring.addLine(to: outer); shape.addLine(to: inner) }
            }
            ring.closeSubpath()
            shape.closeSubpath()
            context.stroke(ring, with: .color(YearLook.paper.opacity(0.25)), lineWidth: k)
            context.fill(shape, with: .color(YearLook.amber.opacity(0.4)))
            context.stroke(shape, with: .color(YearLook.amber), lineWidth: 1.2 * k)
        }
    }

    private var accessibilityText: String {
        var parts = ["Your \(String(model.year)) in music", YearStoryModel.hoursWord(model.hours) + " of music"]
        if let artist = model.topArtist { parts.append("Top artist: \(artist.name)") }
        if let song = model.topSongs.first { parts.append("Top song: \(song.title)") }
        if let genre = model.genres.first { parts.append("Sound: \(genre.name)") }
        return parts.joined(separator: ". ")
    }

    /// The covers the picture shows, read now, for a picture made off screen.
    static func images(for model: YearStoryModel) async -> [String: NSImage] {
        var found: [String: NSImage] = [:]
        for i in 0..<5 {
            if let path = model.cover(i).path, found[path] == nil, let image = await Covers.load(path, size: 600) { found[path] = image }
        }
        return found
    }
}
