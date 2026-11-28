import AppKit
import ImageIO
import SwiftUI

// Small parts of Needle's look shared by the big player, the bars, and the list pages (the
// batch the Windows app got on 2026-11-23): the quality badge, the artists one by one, and the
// square of four covers in a list's header.

/// The quality badge's words for a level from the core (`quality_level`): "Hi-Res Lossless",
/// "Lossless", or the format's own name ("AAC") for "".
enum QualityWords {
    static func of(_ level: String, format: String) -> String {
        switch level {
        case "hi-res-lossless": "Hi-Res Lossless"
        case "lossless": "Lossless"
        default: format
        }
    }
}

extension Covers {
    nonisolated(unsafe) private static var pixelSides: [String: CGFloat] = [:]

    /// A source's cover link asked at its largest (rule A5): a link of the form `…=w544-h544…`
    /// is asked at 1200; any other link as it is.
    nonisolated static func largest(_ link: String) -> String {
        link.replacingOccurrences(of: #"=w\d+-h\d+"#, with: "=w1200-h1200", options: .regularExpression)
    }

    /// The largest side, in points on this screen, a cover shows at and stays sharp: about 1.25
    /// times its own pixels (read from the file's header, once). nil when unknown.
    /// A link (a source's cover, not a file here) is not read: nil at once. A file that cannot
    /// be read is remembered as such (0), so the player's redraws never read the disk again.
    @MainActor static func sharpSide(_ path: String?) -> CGFloat? {
        guard let path, !path.isEmpty, !path.hasPrefix("http://"), !path.hasPrefix("https://") else { return nil }
        let pixels: CGFloat
        if let known = pixelSides[path] {
            pixels = known
        } else {
            guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
                  let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
                  let w = props[kCGImagePropertyPixelWidth] as? CGFloat,
                  let h = props[kCGImagePropertyPixelHeight] as? CGFloat else {
                pixelSides[path] = 0
                return nil
            }
            pixels = min(w, h)
            pixelSides[path] = pixels
        }
        guard pixels > 0 else { return nil }
        let scale = NSScreen.main?.backingScaleFactor ?? 2
        return pixels * 1.25 / scale
    }
}

extension Track {
    /// The quality badge's level (the core decides: `track_quality_level`).
    var qualityLevel: String {
        trackQualityLevel(format: format, bitDepth: Int64(bitDepth), sampleRate: Int64(sampleRate))
    }

    /// The format's own short name, for a lossy song's badge: the first word of its quality
    /// ("AAC 256" → "AAC").
    var formatName: String {
        quality.split(separator: " ").first.map(String.init) ?? format.uppercased()
    }
}

/// The quality badge (in place of the plain format text): a small pill with "Hi-Res Lossless",
/// "Lossless", or the format's name, and for a lossless level Needle's own small mark, a tiny
/// record. The exact format shows under the pointer, as the plain text said it.
struct QualityBadge: View {
    private var store: Store { .shared }
    let level: String
    let format: String
    /// The exact format, for the tooltip ("FLAC 24/96 → 48 kHz").
    var detail: String?
    /// Over the big player's dark colours: white.
    var light = false
    var small = false
    /// The playing song's bitrate (the core's `bitrate_kbps`, 2.1.0): " · 1,411 kbps" after the
    /// words where there is room, else left out (never the words cut); nothing when unknown.
    var kbps: UInt32? = nil

    var body: some View {
        let words = QualityWords.of(level, format: format)
        let rate = kbps.flatMap { $0 > 0 ? "\($0.formatted()) kbps" : nil }
        let ink: Color = light ? .white.opacity(0.7) : store.colors.ink2
        HStack(spacing: 4) {
            if !level.isEmpty { RecordMark().frame(width: small ? 8 : 9, height: small ? 8 : 9) }
            if let rate {
                ViewThatFits(in: .horizontal) {
                    Text("\(words) · \(rate)").lineLimit(1).fixedSize()
                    Text(words).lineLimit(1).fixedSize()
                }
            } else {
                Text(words).lineLimit(1)
            }
        }
        .font(.system(size: small ? 10 : 10.5, weight: .semibold))
        .foregroundStyle(ink)
        .padding(.horizontal, small ? 6 : 7)
        .padding(.vertical, small ? 1 : 1.5)
        .overlay(Capsule().strokeBorder(ink.opacity(0.55), lineWidth: 1))
        .fixedSize(horizontal: rate == nil, vertical: true)
        .help(detail ?? words)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Quality, \(words)" + (rate.map { ", \($0)" } ?? ""))
        .accessibilityValue(detail ?? "")
    }
}

/// Needle's own small mark for lossless: a tiny record (a ring with its label hole), never
/// another company's mark.
struct RecordMark: View {
    var body: some View {
        GeometryReader { geo in
            let side = min(geo.size.width, geo.size.height)
            ZStack {
                Circle().strokeBorder(lineWidth: max(1, side * 0.14))
                Circle().frame(width: side * 0.3, height: side * 0.3)
            }
            .frame(width: side, height: side)
        }
        .accessibilityHidden(true)
    }
}

/// A song's artists one by one, each its own link to their page (the core decides how a joined
/// name splits: `artists` on the playing song, `artist_names` for a list's text). One name:
/// as before.
struct ArtistLinks: View {
    private var store: Store { .shared }
    /// The names, in order; one name is a single link.
    let names: [String]
    var font: Font = .needle(.title3)
    var color: Color = .white.opacity(0.68)
    /// Done before opening an artist's page (the big player closes first).
    var before: () -> Void = {}

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(names.enumerated()), id: \.offset) { i, name in
                if i > 0 { Text(", ").foregroundStyle(color) }
                Button(name) {
                    before()
                    store.navigate(.artist(name))
                }
                .buttonStyle(.plain)
                .foregroundStyle(color)
                .help("Go to \(name)")
                .accessibilityLabel("Go to the artist, \(name)")
            }
        }
        .font(font)
        .lineLimit(1)
        .truncationMode(.tail)
    }
}

extension Store {
    /// What plays, as a track: the library's row, else (a source's song or video that is not in
    /// the library) one made from what the core says of it, for what only SHOWS (its format and
    /// quality, its lyrics, More). What changes the library (the heart, the stars, tags, stems)
    /// stays with `current`.
    var playingTrack: Track? {
        if let current { return current }
        guard let p = playback, p.hasSong, let id = p.current else { return nil }
        return Track(id: id, path: "", title: p.shownTitle.isEmpty ? p.title : p.shownTitle, artist: p.artist, album: p.album,
                     albumArtist: p.albumArtist, genre: "", year: 0, trackNumber: 0, disc: 0, duration: p.duration,
                     sampleRate: Int(p.sampleRate), bitDepth: Int(p.bitDepth), channels: Int(p.channels), format: p.format,
                     bitrate: Int(p.bitrate), bpm: nil, rating: Int(p.rating), addedAt: 0, fileSize: 0, artwork: p.artwork,
                     replayGain: nil, albumReplayGain: nil, musicbrainzId: nil, playCount: 0, lastPlayed: nil, missing: false, cue: nil)
    }

    /// The format badge's words for what plays (nil: none known, so no badge, as on Windows).
    var playingFormat: String? {
        guard let t = playingTrack, !t.format.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
        let name = t.formatName
        return name.isEmpty ? nil : name
    }

    /// The badge's tooltip: what plays and how.
    var playingFormatDetail: String? {
        guard let p = playback, let t = playingTrack else { return nil }
        return SignalPath.describe(p, t).1
    }

    /// The playing song's artists one by one: the core's list when the song names more than
    /// one, else its artist text as one name.
    var playingArtists: [String] {
        guard let p = playback else { return [] }
        let names = p.artists.map(\.name).filter { !$0.isEmpty }
        if names.count > 1 { return names }
        return [current?.artist ?? p.artist]
    }
}

/// A small square of four covers (a list's header on Songs, Favorites, Recently added): the
/// first four albums' covers of the list, or fewer, filled with the first.
struct CoverSquare: View {
    let tracks: [Track]
    var side: CGFloat = 64

    var body: some View {
        let covers = Self.picks(tracks)
        let half = side / 2
        Group {
            if covers.count >= 4 {
                VStack(spacing: 0) {
                    HStack(spacing: 0) { tile(covers[0], half); tile(covers[1], half) }
                    HStack(spacing: 0) { tile(covers[2], half); tile(covers[3], half) }
                }
            } else if let first = covers.first {
                tile(first, side)
            } else {
                Placeholder(seed: "songs").frame(width: side, height: side)
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .shadow(color: .black.opacity(0.22), radius: 8, y: 4)
        .accessibilityHidden(true)
    }

    private func tile(_ track: Track, _ side: CGFloat) -> some View {
        Artwork(path: track.artwork, seed: track.album + track.displayAlbumArtist, size: Int(side * 2))
            .frame(width: side, height: side)
    }

    /// One song per album, the first four albums.
    static func picks(_ tracks: [Track]) -> [Track] {
        var seen = Set<String>()
        var out: [Track] = []
        for t in tracks where out.count < 4 {
            let key = t.album + "|" + t.displayAlbumArtist
            if seen.insert(key).inserted { out.append(t) }
        }
        return out
    }
}

/// Play in a bar (the main window's, the top one, the mini player's): its shape in the
/// listener's Play style and the accent, as in the big player, at the bar's size. Trio has no
/// pill of its own here (no glass on the bar's glass): it is the accent's circle.
struct BarPlay: View {
    private var store: Store { .shared }
    let size: CGFloat
    /// Over a cover (the mini player): the glass style's fill is a faint white, not glass.
    var overCover = false
    @AppStorage(PlayStyle.key) private var saved = PlayStyle.accent.rawValue
    @State private var clicked = Date.distantPast

    var body: some View {
        let style = PlayStyle.of(saved)
        let colors = store.colors
        let playing = store.playback?.playing == true
        let wide = style == .wide
        Button { clicked = .now; store.toggle() } label: {
            Image(systemName: playing ? "pause.fill" : "play.fill")
                .font(.system(size: size * 0.4, weight: .semibold))
                .contentTransition(playMorph(clicked: clicked))
                .foregroundStyle(style == .glass ? colors.ink : style == .ring ? colors.accent : colors.accentInk)
                .frame(width: wide ? size * 1.5 : size, height: size)
                .background { shape(style) }
                .contentShape(Rectangle())
        }
        .buttonStyle(PlayerPress())
        .contentShape(.focusEffect, Capsule())
        .help(playing ? "Pause · Space" : "Play · Space")
        .accessibilityLabel(playing ? "Pause" : "Play")
    }

    @ViewBuilder
    private func shape(_ style: PlayStyle) -> some View {
        let accent = store.colors.accent
        switch style {
        case .glass: Circle().fill(store.colors.ink.opacity(overCover ? 0.16 : 0.1))
        case .wide: Capsule().fill(accent)
        case .ring: Circle().strokeBorder(accent, lineWidth: 2)
        case .square: RoundedRectangle(cornerRadius: size * 0.34, style: .continuous).fill(accent)
        default: Circle().fill(accent)
        }
    }
}

/// A thin divider between a bar's groups (the buttons, the song, the tools).
struct BarDivider: View {
    var height: CGFloat = 24
    var body: some View {
        Rectangle().fill(Store.shared.colors.ink.opacity(0.14)).frame(width: 1, height: height).accessibilityHidden(true)
    }
}

/// Needle's own pill button on a page: the main action an accent pill (its words in the accent's
/// ink), any other a flat pill (the text colour at 10%, no edge, no glass).
struct NeedlePill: View {
    private var store: Store { .shared }
    let title: String
    var systemImage: String? = nil
    var prominent = false
    /// Its key (Return for the main action, Esc for Cancel).
    var shortcut: KeyboardShortcut? = nil
    let action: () -> Void
    @State private var hover = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        let colors = store.colors
        Button(action: action) {
            HStack(spacing: 6) {
                if let systemImage { Image(systemName: systemImage).font(.system(size: 12, weight: .semibold)) }
                Text(title).font(.needle(.callout).weight(.semibold)).lineLimit(1)
            }
            .foregroundStyle(prominent ? colors.accentInk : colors.ink)
            .padding(.horizontal, 16)
            .frame(height: 32)
            .background {
                Capsule().fill(prominent ? colors.accent : colors.ink.opacity(hover ? 0.16 : 0.1))
                    .brightness(prominent && hover ? 0.05 : 0)
            }
            .contentShape(Capsule())
            .opacity(enabled ? 1 : 0.45)
        }
        .buttonStyle(PlayerPress())
        .keyboardShortcut(shortcut)
        .contentShape(.focusEffect, Capsule())
        .onHover { hover = $0 }
        .fixedSize()
    }
}

/// A round button of Needle's glass on a page (an arrow, a small tool).
struct RoundPageButton: View {
    private var store: Store { .shared }
    let symbol: String
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(store.colors.ink)
                .frame(width: 34, height: 34)
                .contentShape(Circle())
        }
        .buttonStyle(PlayerPress())
        .pane(Circle(), interactive: true)
        .contentShape(.focusEffect, Circle())
        .help(label)
        .accessibilityLabel(label)
    }
}

extension View {
    /// Needle's own text field: plain, on a faint flat fill with a thin quiet edge, rounded.
    @MainActor
    func needleField() -> some View {
        let colors = Store.shared.colors
        return textFieldStyle(.plain)
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(colors.ink.opacity(0.06), in: RoundedRectangle(cornerRadius: Radius.small, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: Radius.small, style: .continuous).strokeBorder(colors.ink.opacity(0.12), lineWidth: 1))
    }
}

/// Needle's own menu: a flat pill showing the choice (and a small arrow); a click opens the
/// choices. For a choice among a few (all / any, an order, a limit, a rule's field).
struct NeedleMenu<Value: Hashable>: View {
    private var store: Store { .shared }
    let choices: [(Value, String)]
    @Binding var selection: Value
    var width: CGFloat? = nil

    var body: some View {
        let colors = store.colors
        let current = choices.first { $0.0 == selection }?.1 ?? ""
        Menu {
            ForEach(Array(choices.enumerated()), id: \.offset) { _, choice in
                Button { selection = choice.0 } label: {
                    if choice.0 == selection { Label(choice.1, systemImage: "checkmark") } else { Text(choice.1) }
                }
            }
        } label: {
            HStack(spacing: 6) {
                Text(current).lineLimit(1)
                Spacer(minLength: 0)
                Image(systemName: "chevron.up.chevron.down").font(.system(size: 9, weight: .semibold)).foregroundStyle(colors.ink2)
            }
            .font(.needle(.callout))
            .foregroundStyle(colors.ink)
            .padding(.horizontal, 12)
            .frame(width: width, height: 28)
            .background(colors.ink.opacity(0.1), in: Capsule())
            .contentShape(Capsule())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize(horizontal: width == nil, vertical: true)
    }
}
