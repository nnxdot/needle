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
    /// The column's area (the window's width beside the pane), from the window's top left.
    let area: CGFloat
    /// The top of the free area (under the row of the top buttons).
    let top: CGFloat
    /// Where the parts under the picture start (the song's name).
    let foot: CGFloat

    var body: some View {
        let show = VideoShow.shared
        let aspect = max(0.3, show.aspect)
        let free = CGSize(width: max(0, area - 64), height: max(0, foot - 22 - top))
        let fitted = min(free.width, free.height * aspect)
        let edge = fitted >= free.width - 0.5
        let size = edge ? CGSize(width: area, height: area / aspect) : CGSize(width: fitted, height: fitted / aspect)
        let bottom = foot - (edge ? 6 : 22)
        let y = max(edge ? 0 : top, bottom - size.height)
        let reaches = y <= 0.5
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
                            .init(color: .black, location: 0.86),
                            .init(color: .clear, location: 1),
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
        .frame(width: area, alignment: .topLeading)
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
                Artwork(path: link, seed: link, size: 1280).aspectRatio(contentMode: .fit)
            case .none:
                EmptyView()
            }
            VideoLayer()
                .opacity(show.live ? 1 : 0)
                .animation(store.motion ? .easeInOut(duration: 0.25) : nil, value: show.live)
        }
    }
}

/// The Song | Video switch (A1): one small capsule of Needle's glass, two parts each with a small
/// sign and its word; the chosen part a filled pill in the accent that slides to the other side
/// (0.2 s; none with Reduce motion); a quiet breathing dot on the side pressed while the other
/// version gets ready. Only for an item that has both. The place after a switch is the core's.
struct VideoSwitch: View {
    private var store: Store { .shared }
    @Namespace private var lit
    @State private var breathe = false

    var body: some View {
        let show = VideoShow.shared
        if show.hasPair {
            HStack(spacing: 2) {
                part("music.note", "Song", video: false)
                part("play.rectangle", "Video", video: true)
            }
            .padding(3)
            .playerGlass(Capsule(), interactive: true)
            .animation(store.motion ? .easeOut(duration: 0.2) : nil, value: show.lit)
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Song or video")
            .transition(.opacity)
        }
    }

    private func part(_ symbol: String, _ word: String, video: Bool) -> some View {
        let show = VideoShow.shared
        let on = show.lit == video
        let busy = on && show.busy
        return Button { show.press(toVideo: video) } label: {
            HStack(spacing: 5) {
                Image(systemName: symbol).font(.system(size: 11, weight: .semibold))
                Text(word).font(.needle(.callout).weight(.medium))
                if busy {
                    Circle().fill(store.colors.accentInk).frame(width: 5, height: 5)
                        .opacity(store.motion ? (breathe ? 0.9 : 0.3) : 0.6)
                        .onAppear {
                            guard store.motion else { return }
                            withAnimation(.easeInOut(duration: 0.7).repeatForever()) { breathe = true }
                        }
                        .onDisappear { breathe = false }
                }
            }
            .foregroundStyle(on ? store.colors.accentInk : .white.opacity(0.8))
            .padding(.horizontal, 12)
            .frame(height: 28)
            .background {
                if on { Capsule().fill(store.colors.accent).matchedGeometryEffect(id: "lit", in: lit) }
            }
            .contentShape(Capsule())
        }
        .buttonStyle(PlayerPress())
        .help(video ? "The music video" : "The song")
        .accessibilityLabel(word)
        .accessibilityAddTraits(on ? .isSelected : [])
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
