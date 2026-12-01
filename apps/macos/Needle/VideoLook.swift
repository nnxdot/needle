import AppKit
import SwiftUI

/// The big player's Video look (DESIGN parts 11 to 17, the final rules A1 to A5 and A12 of the
/// round of 2026-11-23). It is chosen by itself while a video plays; the look setting is never
/// changed. The song's cover is never drawn behind, under or beside the frame (A4): the title
/// and the seek bar sit on the dark backdrop.
///
/// The whole frame always shows, in its own shape, as large as the free area lets it be (A2):
/// - edge to edge (the window's width) ONLY when the whole frame, fitted to the free area, is as
///   wide as it: its foot then melts softly into the parts under it, and its top too when it
///   does not reach the window's top;
/// - else a card: the cover card's round corners and soft shadow, under the row of the top
///   buttons, centred, its foot on the parts under it (no empty band between them).
/// A paused video keeps its exact frame (A3); the still is only for the moment before the first
/// live frame.
struct VideoStage: View {
    private var store: Store { .shared }
    /// The still is read at this size (and read ahead at it, `VideoShow.followPlayback`).
    static let stillSize = 1280
    /// The column's area (the window's width beside the pane), from the window's top left.
    let area: CGFloat
    /// The player's height: the stage is exactly this high, whatever the picture's size (a
    /// layer larger than the window made the whole player taller than it).
    let height: CGFloat
    /// The top of the free area (under the row of the top buttons).
    let top: CGFloat
    /// The song's title's top: the picture ends `BigPlayer.chipRoom` above it.
    let foot: CGFloat

    var body: some View {
        let show = VideoShow.shared
        let aspect = max(0.3, show.aspect)
        // Where every picture ends, a card or edge to edge (its soft foot too): 16 clear above
        // the "Video" chip, as the cover's card (P8: the chip is never touched or covered).
        let bottom = foot - BigPlayer.chipRoom
        let free = CGSize(width: max(0, area - 64), height: max(0, bottom - top))
        let fitted = min(free.width, free.height * aspect)
        let edge = fitted >= free.width - 0.5
        let size = edge ? CGSize(width: area, height: area / aspect) : CGSize(width: fitted, height: fitted / aspect)
        let y = max(edge ? 0 : top, bottom - size.height)
        let reaches = y <= 0.5
        // An edge-to-edge picture taller than its room: its soft foot is gone by `bottom`.
        let end = min(1, max(0.5, (bottom - y) / max(1, size.height)))
        ZStack {
            picture
                .frame(width: size.width, height: size.height)
                .clipShape(RoundedRectangle(cornerRadius: edge ? 0 : 13, style: .continuous))
                .mask {
                    if edge {
                        // A short soft melt at its foot (and at its top when it starts lower).
                        LinearGradient(stops: [
                            .init(color: reaches ? .black : .clear, location: 0),
                            .init(color: .black, location: reaches ? 0 : 0.08),
                            .init(color: .black, location: end - 0.14),
                            .init(color: .clear, location: end),
                        ], startPoint: .top, endPoint: .bottom)
                    } else {
                        Rectangle()
                    }
                }
                // The cover card's soft shadow, for a card only (an edge-to-edge frame has none).
                .shadow(color: .black.opacity(edge ? 0 : 0.4), radius: 28, y: 14)
        }
        .frame(width: size.width, height: size.height)
        .offset(x: (area - size.width) / 2, y: y)
        .frame(width: area, height: height, alignment: .topLeading)
        .clipped()
        .allowsHitTesting(false)
        .animation(store.motion ? .easeInOut(duration: 0.25) : nil, value: edge)
        // Video quality (Auto): the core learns how large the picture is drawn, in pixels.
        .task(id: "\(Int(size.width))x\(Int(size.height))|\(store.immersive)") {
            VideoShow.shared.view(points: min(size.width, size.height), scale: NSScreen.main?.backingScaleFactor ?? 2, full: store.immersive)
        }
        .transition(.opacity)
    }

    /// The live frame over what stands before it (its exact last frame, else its still, else the
    /// dark backdrop). Never the song's cover.
    private var picture: some View {
        let show = VideoShow.shared
        return ZStack {
            Color.black.opacity(0.35)
            switch show.under {
            case .frame(let image):
                Image(nsImage: image).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
            case .still(let link):
                // The stage has the video's shape already: the still fills it (an `.aspectRatio`
                // with no ratio made it a square in the middle, the still cut to it).
                Artwork(path: link, seed: link, size: VideoStage.stillSize)
            case .none:
                EmptyView()
            }
            VideoLayer()
                .opacity(show.live ? 1 : 0)
                .animation(store.motion ? .easeInOut(duration: 0.25) : nil, value: show.live)
        }
    }
}

/// The "Video" chip (P8, the owner's way 1): one small capsule, the video sign and the word
/// "Video", at the left just above the title. Off (the song plays): the player's small glass,
/// white at 85 %. On (the video shows): filled with the accent (the old switch's lit part), its
/// sign and word in the accent's ink. One click changes between the song and the video with the
/// same call and rules as before (getting ready, the blend, a second click turns it round);
/// while the other version gets ready a small breathing dot at the chip's size. Shown only for an
/// item that has both; when the pair comes late it comes in with a short fade and a scale from
/// 0.95 (150 ms). A press scales it to 0.97. No sliding pill. With Reduce motion: the blend only.
struct VideoChip: View {
    private var store: Store { .shared }
    @State private var breathe = false

    var body: some View {
        let show = VideoShow.shared
        let motion = store.motion
        ZStack(alignment: .leading) {
            if show.hasPair {
                chip(on: show.lit, busy: show.busy)
                    .transition(motion ? .opacity.combined(with: .scale(scale: 0.95, anchor: .leading)) : .opacity)
            }
        }
        .animation(.easeOut(duration: 0.15), value: show.hasPair)
    }

    private func chip(on: Bool, busy: Bool) -> some View {
        let show = VideoShow.shared
        return Button { show.press(toVideo: !show.lit) } label: {
            HStack(spacing: 5) {
                Image(systemName: "play.rectangle").font(.system(size: 11, weight: .semibold))
                Text("Video").font(.needle(.callout).weight(.medium))
                if busy {
                    Circle().fill(on ? store.colors.accentInk : .white).frame(width: 5, height: 5)
                        .opacity(store.motion ? (breathe ? 0.9 : 0.3) : 0.6)
                        .onAppear {
                            guard store.motion else { return }
                            withAnimation(.easeInOut(duration: 0.7).repeatForever()) { breathe = true }
                        }
                        .onDisappear { breathe = false }
                }
            }
            .foregroundStyle(on ? store.colors.accentInk : .white.opacity(0.85))
            .padding(.horizontal, 11)
            .frame(height: 26)
            .background {
                // The fill blends in 150 ms (on the glass when off).
                Capsule().fill(store.colors.accent).opacity(on ? 1 : 0)
            }
            .playerGlass(Capsule(), interactive: true)
            .animation(.easeOut(duration: 0.15), value: on)
            // The area that takes a click: at least 44 high, larger than what is drawn.
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(ChipPress())
        .help(on ? "Show the song" : "Show the video")
        .accessibilityLabel("Video")
        .accessibilityValue(on ? "On" : "Off")
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// "Add to a Playlist" for a music video (a source's video tile, the playing video): the
/// playlists that take songs; the video's ids come at the click (`catalogue_keep_videos`, or the
/// playing video's own id).
struct VideoPlaylistMenu: View {
    private var store: Store { .shared }
    let ids: () async -> [String]?

    var body: some View {
        Menu("Add to a Playlist") {
            let lists = store.playlists.filter { !$0.smart && !$0.readOnly && $0.canAddSongs }
            if lists.isEmpty { Text("No playlist takes songs yet") }
            ForEach(lists, id: \.id) { list in
                Button(list.name) {
                    Task {
                        if let ids = await ids(), !ids.isEmpty { store.addToPlaylist(list, ids) }
                    }
                }
            }
        }
    }
}

/// A press on the chip: a little smaller while held (0.97; none with Reduce motion).
private struct ChipPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        let motion = Store.shared.motion
        configuration.label
            .scaleEffect(configuration.isPressed && motion ? 0.97 : 1)
            .animation(motion ? .easeOut(duration: 0.12) : nil, value: configuration.isPressed)
    }
}

/// The small "Video" sign beside a video's name (a queue row; the small covers stay the song's).
struct VideoSign: View {
    private var store: Store { .shared }

    var body: some View {
        Text("Video")
            .font(.needle(.caption2).weight(.semibold))
            .padding(.horizontal, 5).padding(.vertical, 1)
            .background(store.colors.raised, in: Capsule())
            .foregroundStyle(store.colors.ink2)
            .fixedSize()
            .accessibilityLabel("Music video")
    }
}

/// A music video as a wide tile made of the app's own tile parts: its picture (16:9) with its
/// length at the corner, its name, its source's mark, its kind and artist. A click plays it (its
/// sound in Needle's engine, its picture in the big player).
struct VideoTile: View {
    private var store: Store { .shared }
    static let width: CGFloat = 240
    let videos: [CatalogueVideo]
    let index: Int
    @State private var hover = false

    var body: some View {
        let video = videos[index]
        Button { VideoShow.shared.play(videos, from: index) } label: {
            VStack(alignment: .leading, spacing: 5) {
                Artwork(path: video.cover.isEmpty ? nil : video.cover, seed: video.title + video.artist, size: 600)
                    .frame(width: Self.width, height: Self.width * 9 / 16)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                    .overlay(alignment: .bottomTrailing) {
                        if video.duration > 0 {
                            Text(clock(video.duration)).font(.needle(.caption2).weight(.semibold)).monospacedDigit()
                                .padding(.horizontal, 5).padding(.vertical, 2)
                                .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 4, style: .continuous))
                                .foregroundStyle(.white)
                                .padding(6)
                        }
                    }
                    .shadow(color: .black.opacity(hover ? 0.3 : 0.15), radius: hover ? 12 : 6, y: hover ? 6 : 4)
                    .offset(y: hover && store.motion ? -2 : 0)
                Text(video.title).font(.needle(.callout).weight(.medium)).lineLimit(1)
                HStack(spacing: 4) {
                    if store.settings.serverMark { SourceMark(source: video.source, size: 9) }
                    Text([Self.kind(video.kind), video.artist].filter { !$0.isEmpty }.joined(separator: " · ")).lineLimit(1)
                }
                .font(.needle(.caption)).foregroundStyle(store.colors.ink2)
            }
            .frame(width: Self.width, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { h in withAnimation(store.motion ? .snappy(duration: 0.15) : nil) { hover = h } }
        .contextMenu {
            Button("Play") { VideoShow.shared.play(videos, from: index) }
            // The core keeps the video for playlists (in order, as a video; never a library song).
            VideoPlaylistMenu(ids: { await store.ask { try $0.catalogueKeepVideos(videos: [video]) } })
            if let (words, link) = Streaming.openIn(video.source.name, video.webUrl) {
                Button(words) { NSWorkspace.shared.open(link) }
            }
        }
        .accessibilityLabel("\(video.title), \(Self.kind(video.kind))")
    }

    /// The source's word for a video, in plain words.
    static func kind(_ kind: String) -> String {
        switch kind.lowercased() {
        case "omv", "official", "music_video": "Official video"
        case "live": "Live"
        case "performance", "uvc": "Performance"
        case "": "Video"
        default: "Video"
        }
    }
}
