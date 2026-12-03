import SwiftUI

/// Music videos on screen (DESIGN parts 11 to 14 and 17): the Video look's picture where the
/// cover sits, the Song | Video switch, the small "Video" sign, full screen, and a source's
/// videos as wide tiles. The picture comes from `VideoShow`; the sound is Needle's own engine's.

/// The picture where the cover sits (PORT-1123 A2 to A4). A video is never cropped: the whole
/// frame shows in its own shape, as large as the free area lets it be. It runs edge to edge (from
/// the screen's top, its foot melting softly into the backdrop) only where the immersive cover
/// would (`lift`: how far the screen's top is above this place) AND the whole frame is as wide
/// as the free area. Otherwise it is a card: the cover card's round corners and soft shadow,
/// centred under the row of the top buttons. The song's cover is never drawn here: before the
/// live frame, the frame it last showed (a paused one stays exactly that), else the video's
/// still, else the dark backdrop. The live frame fades in over them (0.25 s; none with Reduce
/// motion), never through black. When the picture cannot show: its line under it, and the sound
/// plays on.
struct VideoStage: View {
    @Environment(Store.self) private var store
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    let song: Song?
    let seed: String
    /// Edge to edge is allowed here (the immersive cover's place): the screen's top is this far
    /// above. nil: always a card.
    var lift: CGFloat? = nil
    var body: some View { fitted }

    private var fitted: some View {
        let show = VideoShow.shared
        let p = store.playback
        let live = show.live(p)
        let under = show.under(song)
        let reduce = systemReduceMotion || store.app.reduceMotion
        return GeometryReader { g in
            let aspect = show.aspect(p)
            let wideFit = CGSize(width: g.size.width, height: g.size.width / aspect)
            let edge = lift.map { wideFit.height <= g.size.height + $0 } ?? false
            // A card keeps the cover card's margins.
            let card = CGSize(width: max(1, g.size.width - 52), height: max(1, g.size.height - 24))
            let fit = edge ? wideFit : (card.width / card.height > aspect
                ? CGSize(width: card.height * aspect, height: card.height)
                : CGSize(width: card.width, height: card.width / aspect))
            ZStack(alignment: edge ? .top : .center) {
                ZStack {
                    switch under {
                    case .frame(let image): Image(uiImage: image).resizable().aspectRatio(contentMode: .fit)
                    case .still(let link): Artwork(path: link, seed: seed, size: VideoShow.stillSize)
                    case .none: Color.clear
                    }
                    VideoLayer().opacity(live ? 1 : 0)
                }
                .frame(width: fit.width, height: fit.height)
                .clipShape(edge ? AnyShape(.rect) : AnyShape(.soft(Corner.player)))
                // Edge to edge: its foot melts into the backdrop (no hard edge).
                .mask {
                    if edge {
                        LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.86), .init(color: .clear, location: 1)],
                                       startPoint: .top, endPoint: .bottom)
                    } else {
                        Color.black
                    }
                }
                .shadow(color: .black.opacity(edge ? 0 : 0.4), radius: 27, y: 26)
                .shadow(color: .black.opacity(edge ? 0 : 0.26), radius: 6, y: 4)
                .offset(y: edge ? -(lift ?? 0) : 0)
                #if DEBUG
                .overlay(alignment: .bottomLeading) { VideoTestClock() }
                #endif
                if let line = show.line, p?.current?.isVideo == true {
                    PictureLine(line: line)
                }
            }
            .frame(width: g.size.width, height: g.size.height, alignment: edge ? .top : .center)
            .animation(VideoShow.fade(reduce), value: live)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(live ? "The video's picture" : "The video's still")
        .task(id: under.isNone ? "" : "under") {
            #if DEBUG
            if !under.isNone { VideoTimes.shared.stillShown() }
            #endif
        }
    }
}

/// The video behind the whole player (PORT-1123 P7, as Spotify does): an iPhone held upright (and
/// an iPad's narrow views in the phone's layout), Video lit, "Immersive cover" on. Filled (the
/// start state): the picture covers the whole player edge to edge, under the status bar and down
/// to the foot, scaled to fill and centred; a light dark fade under the top row and a strong one
/// from the "Video" chip down to the foot, so the parts read over a bright video. A tap on the
/// picture gives the normal view (P6's whole state): the whole video across the width, centred in
/// the immersive cover's room, melting at the room's foot into the backdrop or the glow. A second
/// tap fills again; the choice holds while the app runs. Between the two: the picture's transform
/// only (scale and place, 250 ms, ease-out), the same layer and player; with Reduce motion a short
/// fade.
struct WholePlayerVideo: View {
    @Environment(Store.self) private var store
    let song: Song?
    let seed: String
    /// The whole player, from the screen's top to its foot.
    let size: CGSize
    /// The immersive cover's room from the screen's top (the normal view's room); the title's
    /// top is at its foot.
    let room: CGFloat
    let reduce: Bool

    var body: some View {
        let show = VideoShow.shared
        let p = store.playback
        let live = show.live(p)
        let under = show.under(song)
        let fill = !show.wholeVideo
        let aspect = max(0.2, show.aspect(p))
        let height = max(1, size.height)
        // The picture's own frame, in its own shape, filling the whole player.
        let filled = size.width / height > aspect
            ? CGSize(width: size.width, height: size.width / aspect)
            : CGSize(width: height * aspect, height: height)
        // The normal view: the whole video across the width, centred in the room.
        let scale = fill ? 1 : size.width / max(1, filled.width)
        let centre = fill ? height / 2 : room / 2
        // From the chip's top (40 over the title) down, the foot fade is strong.
        let chip = min(0.92, max(0.2, (room - 40) / height))
        ZStack(alignment: .topLeading) {
            ZStack {
                switch under {
                case .frame(let image): Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                case .still(let link): Artwork(path: link, seed: seed, size: VideoShow.stillSize)
                case .none: Color.clear
                }
                VideoLayer(fill: true, reduceMotion: reduce).opacity(live ? 1 : 0)
            }
            .frame(width: filled.width, height: filled.height)
            .clipped()
            .scaleEffect(scale)
            .position(x: size.width / 2, y: centre)
        }
        .frame(width: size.width, height: height)
        .clipped()
        // Filled: the picture is the backdrop (no melt). Normal: the room's own melt at its foot.
        .mask {
            ZStack(alignment: .top) {
                Color.black.opacity(fill ? 1 : 0)
                LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.5), .init(color: .clear, location: 1)],
                               startPoint: .top, endPoint: .bottom)
                    .frame(height: max(1, room))
                    .opacity(fill ? 0 : 1)
            }
            .frame(width: size.width, height: height, alignment: .top)
        }
        // The parts read over the picture: light under the top row, strong from the chip down.
        .overlay(alignment: .top) {
            ZStack(alignment: .top) {
                LinearGradient(colors: [.black.opacity(0.5), .clear], startPoint: .top, endPoint: .bottom)
                    .frame(height: min(height * 0.25, 150))
                LinearGradient(stops: [.init(color: .clear, location: max(0.05, min(0.45, chip - 0.18))),
                                       .init(color: .black.opacity(0.62), location: chip),
                                       .init(color: .black.opacity(0.88), location: 1)],
                               startPoint: .top, endPoint: .bottom)
            }
            .frame(width: size.width, height: height, alignment: .top)
            .opacity(fill ? 1 : 0)
            .allowsHitTesting(false)
        }
        .overlay { Color.black.opacity(show.veil ? 1 : 0).allowsHitTesting(false) }
        .animation(reduce ? nil : .easeOut(duration: 0.25), value: fill)
        .animation(VideoShow.fade(reduce), value: live)
        .contentShape(.rect)
        .onTapGesture { show.toggleWhole(reduce: reduce) }
        .accessibilityElement()
        .accessibilityLabel(live ? "The video's picture" : "The video's still")
        .accessibilityHint(fill ? "Shows the whole video" : "Fills the player with the video")
        .accessibilityAddTraits(.isButton)
    }
}

/// A short line over the picture: why it cannot show, or that it waits for the network.
struct PictureLine: View {
    let line: String

    var body: some View {
        Text(line)
            .font(.needle(.footnote))
            .foregroundStyle(.white.opacity(0.88))
            .multilineTextAlignment(.center)
            .padding(.horizontal, 10).padding(.vertical, 6)
            .background(.black.opacity(0.35), in: .rect(cornerRadius: 8))
            .frame(maxHeight: .infinity, alignment: .bottom)
            .padding(.bottom, 8)
            .transition(.opacity)
    }
}

extension VideoShow.Under {
    var isNone: Bool { if case .none = self { true } else { false } }
}

/// The "Video" chip (PORT-1123 P8, the owner's way 1): one small capsule over the title, its
/// left edge on the title's, only for an item that has both versions. Off (the song plays): the
/// app's small glass, white at 85 %; on (the video shows): filled with the accent, in its dark
/// colour. One press changes between the song and the video (DESIGN part 12: getting ready, the
/// blend, a second press turns it round, a failed switch goes back with the core's line); while
/// the other version gets ready a small dot breathes on it. A long press copies "Video facts"
/// (test builds only).
struct VideoChip: View {
    @Environment(Store.self) private var store
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion

    static func shows(_ p: Playback?) -> Bool {
        VideoShow.shared.offered && (p?.otherVersion != nil || (p?.switchState ?? "none") != "none")
    }

    var body: some View {
        let show = VideoShow.shared
        let p = store.playback
        let on = show.lit(p)
        let busy = show.busy(p)
        let reduce = systemReduceMotion || store.app.reduceMotion
        Button { show.press(toVideo: !on) } label: {
            HStack(spacing: 4) {
                Image(systemName: "play.rectangle").font(.system(size: 11, weight: .semibold))
                Text("Video").font(.needle(.footnote).weight(.medium)).lineLimit(1).fixedSize()
                if busy { Breathing(color: on ? store.colors.onAccent : .white, size: 5) }
            }
            .foregroundStyle(on ? store.colors.onAccent : .white.opacity(0.85))
            .padding(.leading, 9).padding(.trailing, 10)
            .frame(height: 28)
            .background {
                ZStack {
                    Capsule().fill(.clear).glassEffect(.regular.tint((store.coverColor ?? .clear).opacity(0.22)), in: .capsule)
                    // The fill blends in (150 ms, ease-out); with Reduce motion too (a blend only).
                    Capsule().fill(store.colors.accent).opacity(on ? 1 : 0)
                }
            }
            // The press area is at least 44 points high, larger than what is drawn.
            .contentShape(Rectangle().inset(by: -8))
            .animation(.easeOut(duration: 0.15), value: on)
        }
        .buttonStyle(ChipPress(still: reduce))
        .highPriorityGesture(LongPressGesture(minimumDuration: 0.6).onEnded { _ in show.copyFacts() },
                             including: show.factsAllowed ? .all : .subviews)
        .accessibilityLabel("Video")
        .accessibilityValue(busy ? (on ? "On, getting ready" : "Off, getting ready") : (on ? "On" : "Off"))
        .accessibilityAddTraits(.isToggle)
    }
}

/// The chip's press: 0.97 (none with Reduce motion).
private struct ChipPress: ButtonStyle {
    let still: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed && !still ? 0.97 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// A row of choices on the player: the chosen one a filled pill in the accent that slides to the
/// next at a press (0.2 s; none with Reduce motion). More's Look row (on the sheet's glass: a
/// quiet fill, never glass on glass) is this part.
struct ChoiceRow: View {
    struct Choice: Identifiable {
        let id: String
        let name: String
        var symbol: String? = nil
    }

    @Environment(Store.self) private var store
    let choices: [Choice]
    let chosen: String
    var height: CGFloat = 36
    let label: String
    /// On the player's own backdrop: Needle's glass in the cover's colour (else a quiet fill, on
    /// a sheet that is glass already).
    var glass = false
    /// A small quiet mark on a choice (Song | Video while the other version gets ready).
    var mark: (String) -> Bool = { _ in false }
    /// A long press on a choice (Song | Video's facts, in test builds only).
    var longPress: ((String) -> Void)? = nil
    let choose: (String) -> Void
    @Namespace private var lit

    var body: some View {
        HStack(spacing: 0) {
            ForEach(choices) { choice in
                let on = chosen == choice.id
                Button { withMotion(.smooth(duration: 0.2)) { choose(choice.id) } } label: {
                    HStack(spacing: 5) {
                        if let symbol = choice.symbol {
                            Image(systemName: symbol).font(.system(size: 12, weight: .semibold))
                        }
                        Text(choice.name)
                            .font(.needle(choice.symbol == nil ? .subheadline : .footnote).weight(.medium))
                            .lineLimit(1).minimumScaleFactor(0.8)
                        if mark(choice.id) { Breathing(color: on ? store.colors.onAccent : .white) }
                    }
                    .foregroundStyle(on ? store.colors.onAccent : .white.opacity(0.72))
                    .frame(maxWidth: .infinity)
                    .frame(height: height)
                    .background { if on { Capsule().fill(store.colors.accent).matchedGeometryEffect(id: "lit", in: lit) } }
                    .contentShape(.capsule)
                }
                .buttonStyle(.plain)
                .highPriorityGesture(LongPressGesture(minimumDuration: 0.6).onEnded { _ in longPress?(choice.id) },
                                     including: longPress == nil ? .subviews : .all)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(glass ? 3 : 4)
        .background {
            if glass {
                Capsule().fill(.clear).glassEffect(.regular.tint((store.coverColor ?? .clear).opacity(0.22)), in: .capsule)
            } else {
                Capsule().fill(.black.opacity(0.2))
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(label)
    }
}

/// The quiet mark while the other version gets ready: a small dot that breathes.
private struct Breathing: View {
    @Environment(Store.self) private var store
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    let color: Color
    var size: CGFloat = 6
    @State private var faint = false

    var body: some View {
        let still = systemReduceMotion || store.app.reduceMotion
        Circle().fill(color).frame(width: size, height: size)
            .opacity(still ? 0.7 : faint ? 0.35 : 1)
            .onAppear {
                guard !still else { return }
                withAnimation(.easeInOut(duration: 0.9).repeatForever(autoreverses: true)) { faint = true }
            }
            .accessibilityHidden(true)
    }
}

/// The small "Video" sign beside a video's name (the mini player, the floating player, the queue).
struct VideoSign: View {
    var tint: Color = .secondary

    var body: some View {
        Text("Video")
            .font(.system(size: 10, weight: .medium))
            .foregroundStyle(tint)
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, 4).padding(.vertical, 1)
            .overlay(RoundedRectangle(cornerRadius: 4, style: .continuous).stroke(tint.opacity(0.45), lineWidth: 1))
            .accessibilityLabel("Music video")
    }
}

extension Song {
    /// A music video, shown with the sign where videos are offered.
    @MainActor var signsVideo: Bool { isVideo && VideoShow.shared.offered }
}

/// Full screen: the playing video's picture on black, as large as the screen lets it, the
/// status bar hidden. A tap shows the close button and the song's name for 3 s.
struct FullVideoView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @State private var chrome = true

    var body: some View {
        let song = store.playback?.current
        let seed = (song?.album ?? "") + (song?.artist ?? "")
        ZStack {
            Color.black.ignoresSafeArea()
            if VideoShow.shared.showsVideo(store.playback) {
                VideoStage(song: song, seed: seed, lift: 0).ignoresSafeArea()
            } else {
                Artwork(path: song?.cover, seed: seed, size: 1000)
                    .frame(width: 240, height: 240).clipShape(.soft(Corner.player))
            }
            if chrome {
                VStack(alignment: .leading, spacing: 2) {
                    Text(song?.shown ?? "").font(.needle(.title3).bold()).lineLimit(1)
                    Text(song?.artist ?? "").font(.needle(.body)).foregroundStyle(.white.opacity(0.7)).lineLimit(1)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                .padding(24)
                .transition(.opacity)
                RoundGlass(symbol: "xmark", label: "Close full screen") { close() }
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                    .padding(16)
                    .transition(.opacity)
            }
        }
        .foregroundStyle(.white)
        .contentShape(.rect)
        .onTapGesture { withFade(.easeOut(duration: 0.2)) { chrome.toggle() } }
        .task(id: chrome) {
            guard chrome else { return }
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled { withFade(.easeOut(duration: 0.3)) { chrome = false } }
        }
        .onChange(of: store.playback?.current == nil) { _, gone in if gone { close() } }
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .preferredColorScheme(.dark)
        .accessibilityAction(.escape) { close() }
    }

    private func close() {
        if VideoShow.shared.fullBySide { VideoShow.shared.sideClosed = store.playback?.current?.id }
        VideoShow.shared.fullBySide = false
        VideoShow.shared.fullScreen = false
        dismiss()
    }
}

/// The source's word for a video, in the app's words.
func videoKind(_ kind: String) -> String {
    switch kind.trimmingCharacters(in: .whitespaces).lowercased() {
    case "omv", "music_video", "official", "official video": "Official video"
    case "live": "Live"
    case "performance": "Performance"
    case "", "uvc", "ugc", "video": "Video"
    default: kind.trimmingCharacters(in: .whitespaces).capitalized
    }
}

/// A source's music video as a wide tile, of the app's own tile parts: its picture (16:9) with
/// its length at the corner, its name, and its kind and artist with the source's mark under it.
/// A press plays it and the videos after it.
struct VideoTile: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    @Environment(\.wide) private var wide
    let videos: [CatalogueVideo]
    let index: Int

    static func width(_ wide: Bool) -> CGFloat { wide ? 280 : 236 }

    var body: some View {
        let video = videos[index]
        Button { VideoShow.shared.play(videos, from: index) } label: {
            VStack(alignment: .leading, spacing: 3) {
                Artwork(path: video.cover.isEmpty ? nil : video.cover, seed: video.title + video.artist, size: 640)
                    .aspectRatio(16 / 9, contentMode: .fit)
                    .overlay(alignment: .bottomTrailing) {
                        if video.duration > 0 {
                            Text(clock(video.duration))
                                .font(.needle(.caption2).weight(.semibold)).monospacedDigit()
                                .foregroundStyle(.white)
                                .padding(.horizontal, 5).padding(.vertical, 1)
                                .background(.black.opacity(0.6), in: .rect(cornerRadius: 4))
                                .padding(6)
                        }
                    }
                    .clipShape(.soft(Corner.cover))
                    .shadow(color: .black.opacity(0.35), radius: 10, y: 6)
                    .padding(.bottom, 5)
                Text(video.title).font(.needle(.subheadline).weight(.medium)).lineLimit(1)
                HStack(spacing: 4) {
                    SourceMark(source: video.source, size: 10)
                    Text([videoKind(video.kind), video.artist].filter { !$0.isEmpty }.joined(separator: " · ")).lineLimit(1)
                }
                .font(.needle(.footnote)).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(width: Self.width(wide))
            .contentShape(.rect)
        }
        .buttonStyle(Pressable())
        .hoverEffect(.lift)
        .contextMenu {
            Button("Play", systemImage: "play.fill") { VideoShow.shared.play(videos, from: index) }
            Button("Add to a Playlist", systemImage: "text.badge.plus") { addToPlaylist(video) }
            OpenInButton(source: video.source.name, url: video.webUrl)
        }
        .accessibilityLabel("\(video.title), \(videoKind(video.kind)), \(video.artist)")
        .accessibilityHint("Plays the video")
    }

    /// The video kept for playlists (`catalogue_keep_videos`), then the playlist chooser.
    private func addToPlaylist(_ video: CatalogueVideo) {
        Task {
            guard let id = await store.ask({ try $0.catalogueKeepVideos(videos: [video]) })?.first else { return }
            let song = Song(id: id, title: video.title, artist: video.artist, album: "", duration: video.duration, trackNumber: 0,
                            format: "", artwork: video.cover.isEmpty ? nil : video.cover, rating: 0, quality: "", source: video.source,
                            abilities: nil, isVideo: true, webUrl: video.webUrl, shownTitle: "", sourceItemId: video.id,
                            sourceArtistId: "", sourceAlbumId: "")
            window.sheet = .addToPlaylist([song])
        }
    }
}

/// A shelf of a source's videos (an artist's, an album's, a playlist's), on the app's shelf.
struct VideoShelf: View {
    @Environment(Store.self) private var store
    let videos: [CatalogueVideo]

    var body: some View {
        if !videos.isEmpty, VideoShow.shared.offered {
            SectionTitle(title: "Videos")
            Shelf {
                ForEach(Array(videos.prefix(24).enumerated()), id: \.element.key) { i, _ in VideoTile(videos: videos, index: i) }
            }
            .onAppear { VideoShow.shared.remember(videos) }
        }
    }
}

#if DEBUG
/// Test runs (-video-test): the clock's heard place to 0.01 s at the picture's corner, so a
/// picture proves the picture's time against the clock.
struct VideoTestClock: View {
    static let on = CommandLine.arguments.contains("-video-test")

    var body: some View {
        if Self.on {
            TimelineView(.animation(minimumInterval: 1 / 30)) { _ in
                Text(String(format: "clock %.2f", VideoClock.shared.heard()))
                    .font(.system(size: 13, weight: .bold).monospacedDigit())
                    .foregroundStyle(.yellow)
                    .padding(4)
                    .background(.black.opacity(0.7))
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}
#endif
