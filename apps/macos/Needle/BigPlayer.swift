import AVFoundation
import SwiftUI

/// The big player over the whole window (⌘P), and full screen (⌃⌘F), made like the phone's: one
/// column in the middle (the picture; the title at the left and the heart at the right; the
/// lyric line; the seek bar in the chosen style; the main buttons; one glass pill of tools with
/// the volume), round glass buttons at the top (close, More), the window's own three buttons in
/// a pill of glass, and the lyrics, Up next, and the stems in one glass pane at the right.
struct BigPlayer: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow
    @State private var resting = false
    @State private var moved = Date()
    /// Where the window's own three buttons are (from the window's top left), for their pill.
    @State private var lights: CGRect?
    /// Where the song's name starts (Immersive cover: the picture runs down to it).
    @State private var nameTop: CGFloat = 0
    @AppStorage(SongFormat.key) private var songFormat = true

    /// The parts under the picture are at most this wide, as the brief says.
    static let column: CGFloat = 560
    /// From the title's top up to where the picture (a cover or a video) ends: the "Video" chip
    /// (26, 8 above the title) and 16 clear above it.
    static let chipRoom: CGFloat = 8 + 26 + 16
    /// The top bar's middle, from the window's top, when the window's buttons are not there.
    private static let barMiddle: CGFloat = 30
    /// Test builds (`--pane-level`): the other place asked about for the pane, its top level
    /// with the round buttons' top and More beside it, for a picture to compare.
    private static var paneLevel: Bool {
        #if DEBUG
        CommandLine.arguments.contains("--pane-level")
        #else
        false
        #endif
    }

    /// The look chosen in More: the cover, a turning record, only the lyrics, or the
    /// visualizer. With no timed or plain lyrics, the Lyrics look shows the cover.
    private var look: String {
        let chosen = store.settings.bigLook
        if chosen == "lyrics", store.lyrics.map({ $0.lines.isEmpty && $0.plain.isEmpty }) ?? true { return "cover" }
        return ["cover", "record", "lyrics", "visualizer"].contains(chosen) ? chosen : "cover"
    }

    var body: some View {
        let p = store.playback
        let look = look
        // A music video's picture: the Video look, by itself (the look setting stays as it is).
        let video = VideoShow.shared.stageOn
        // The immersive cover is the Cover look's; the others stand on the cover's colours.
        let immersive = store.settings.immersiveCover && look == "cover" && p?.hasSong == true && !video
        GeometryReader { geo in
            let size = geo.size
            // The column's size: 1 in a roomy window, down to 0.8 in the smallest.
            let scale = min(1, max(0.8, min(size.height / 900, size.width / 1000)))
            let paneWidth = min(420, max(340, (size.width * 0.3).rounded()))
            // The pane beside the column when both fit; else it takes the picture's place.
            let paneEdge: CGFloat = Self.paneLevel ? 16 + 36 + 12 : 22
            let beside = store.bigPane != nil && size.width - paneWidth - paneEdge >= 600
            let area = beside ? size.width - paneWidth - paneEdge : size.width
            let middle = lights.map { $0.midY } ?? Self.barMiddle
            ZStack(alignment: .topLeading) {
                // Each layer exactly the window's size: a layer larger than it (the glow filled to
                // the video's shape, a picture) made the stack, and so the column, taller than the
                // window; the title and the controls then fell under its foot (full screen).
                backdrop(p, immersive: immersive, width: size.width, area: area)
                    .frame(width: size.width, height: size.height)
                    .clipped()
                if video, p?.hasSong == true, !(store.bigPane != nil && !beside) {
                    VideoStage(area: area, height: size.height, top: middle + 30, foot: nameTop)
                }
                if let p, p.hasSong {
                    HStack(spacing: 0) {
                        column(p, look: video ? "video" : look, immersive: immersive, scale: scale, inPlace: store.bigPane != nil && !beside,
                               top: middle + 30)
                            .frame(width: area)
                        if beside {
                            // Under the round buttons with the gap the pill has from the
                            // window's foot (22), so the pane and More never crowd.
                            pane
                                .frame(width: paneWidth)
                                .padding(.top, Self.paneLevel ? middle - 18 : middle + 18 + 22)
                                .padding(.bottom, 22)
                                .padding(.trailing, paneEdge)
                                .transition(store.motion ? .move(edge: .trailing).combined(with: .opacity) : .opacity)
                        }
                    }
                } else {
                    VStack(spacing: 8) {
                        Text("Nothing playing").font(store.display(28)).tracking(store.displayTracking(28)).foregroundStyle(.white)
                        Text("Pick something from your library.").foregroundStyle(.white.opacity(0.7))
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                topBar(p, look: look, middle: middle)
                    .opacity(resting ? 0 : 1)
                if let from = store.bigMore {
                    more(from, middle: middle, size: size, scale: scale)
                }
            }
            .frame(width: size.width, height: size.height, alignment: .topLeading)
            .coordinateSpace(.named("big"))
        }
        // The controls come back fast when the pointer moves, and go slowly when it rests.
        .animation(store.motion ? (resting ? .easeInOut(duration: 0.6) : .easeOut(duration: 0.15)) : nil, value: resting)
        .onContinuousHover { _ in rest(false) }
        .background { WindowLights(rect: $lights) }
        .ignoresSafeArea()
        .environment(\.colorScheme, .dark)
        // Also when full screen starts: from the big player with ⌃⌘F the pointer may not move.
        .task(id: "\(moved.timeIntervalSinceReferenceDate)|\(store.immersive)|\(store.bigMore != nil)") {
            // Full screen: the controls rest a while after the pointer stops, and so does the
            // pointer, until it moves again (not while More is open).
            guard store.immersive, store.bigMore == nil else {
                if resting { resting = false }
                return
            }
            #if DEBUG
            // Test pictures of full screen with its controls.
            if CommandLine.arguments.contains("--no-rest") { return }
            #endif
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled else { return }
            resting = true
            NSCursor.setHiddenUntilMouseMoves(true)
        }
        .onChange(of: store.big || store.immersive) { _, open in if !open { store.bigMore = nil } }
        // The page's search field under the player gives up the focus (also when Needle starts
        // with the player open, where the field takes it a moment after the window shows), so
        // Space and Esc reach the player and nothing is typed into a field no one sees.
        .task {
            for wait in [0, 600, 1500] {
                try? await Task.sleep(for: .milliseconds(wait))
                for window in NSApp.windows where (window.firstResponder as? NSTextView)?.delegate is NSSearchField {
                    window.makeFirstResponder(nil)
                    store.leaveSearch += 1
                }
            }
        }
    }

    private func rest(_ on: Bool) {
        if resting != on { resting = on }
        // Only in full screen do the controls rest; and twice a second is enough to know the
        // pointer moves (each move made the whole player again).
        guard store.immersive, Date().timeIntervalSince(moved) > 0.5 else { return }
        moved = Date()
    }

    // MARK: The parts

    /// Behind all: the cover far out of focus (as before), a little darker at the edges; with
    /// Immersive cover, the cover sharp at the top, edge to edge, melting into it.
    @ViewBuilder
    private func backdrop(_ p: MacPlayback?, immersive: Bool, width: CGFloat, area: CGFloat) -> some View {
        ZStack(alignment: .topLeading) {
            Color.black
            if let p, p.hasSong, VideoShow.shared.stageOn {
                // The Video look: never the song's cover behind the frame (A4); a soft, even
                // light of the song's colour on the dark.
                store.colors.glow.opacity(0.16)
                // Settings › Appearance › Video glow: the video itself, far out of focus.
                VideoGlow()
            } else if let p, p.hasSong {
                CoverBackdrop(path: p.artwork, seed: p.album + p.artist, moving: store.motion && store.isPlaying)
                RadialGradient(stops: [.init(color: .clear, location: 0.35), .init(color: .black.opacity(0.4), location: 1)],
                               center: UnitPoint(x: 0.5, y: 0.38), startRadius: 0, endRadius: max(width, 700) * 0.75)
                if immersive {
                    // In the player's own area: never under the pane, so never cut at it.
                    TopCover(path: p.artwork, seed: p.album + p.artist, songID: store.current?.id,
                             animated: store.settings.animatedCovers && store.motion,
                             height: max(nameTop + 18, 200))
                        .frame(width: area)
                        .transition(.opacity)
                }
            } else {
                store.colors.glow.opacity(0.3)
            }
        }
        // It takes the clicks that land on no part, so none reaches the page under the player.
        .contentShape(Rectangle())
        .onTapGesture {}
        .accessibilityHidden(true)
    }

    /// The player's column: the picture (or the pane, in a narrow window), then the song and
    /// its controls, at most `column` wide, in the middle of its area.
    private func column(_ p: MacPlayback, look: String, immersive: Bool, scale: CGFloat, inPlace: Bool, top: CGFloat) -> some View {
        // Song <-> Video moves no part (P1): the lyric line's room follows the CHOSEN look (not
        // the Video look standing in for it), and a song and its video keep one room for it: when
        // either version had the line, both keep its room (a faint ♪ where one has none).
        let lyricsShown = self.look == "lyrics" || store.bigPane == .lyrics
        let lineRoom = (PlayerLyricLine.shows || VideoShow.shared.keepsLyricRoom) && !lyricsShown
        return VStack(spacing: 0) {
            picture(p, look: look, immersive: immersive, inPlace: inPlace)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(.top, top)
                // Room that is always there for the "Video" chip (P8): the picture's place ends
                // `chipRoom` above the title (16 clear + the chip's 26 + 8), for every item, so
                // nothing moves when the chip comes or goes, and the picture never touches it.
                // Taken from the picture, never from the parts under the title (with the 22 above
                // the title below, `chipRoom` in all at every scale).
                .padding(.bottom, max(0, Self.chipRoom - 22 * scale))
            VStack(spacing: 0) {
                titles(p, scale: scale)
                    // The "Video" chip (P8), for an item that has both: at the left, its left
                    // edge on the title's, 8 above it, in room that is there already (an overlay:
                    // it moves no part).
                    .overlay(alignment: .topLeading) {
                        // The capsule's foot 8 above the title: its click area is 44 high, the
                        // capsule 26 in its middle (9 under the capsule are the click area's).
                        VideoChip()
                            .alignmentGuide(.top) { $0[.bottom] + 8 - (44 - 26) / 2 }
                    }
                // The title's own top: the picture (and a video) end `chipRoom` above it.
                .onGeometryChange(for: CGFloat.self) { $0.frame(in: .named("big")).minY } action: { if abs(nameTop - $0) > 0.5 { nameTop = $0 } }
                .padding(.top, 22 * scale)
                if lineRoom {
                    PlayerLyricLine(scale: scale) { store.toggleBigPane(.lyrics, animated: true) }
                        .padding(.top, 12 * scale)
                        .transition(.opacity)
                }
                VStack(spacing: 0) {
                    SeekBar(light: true, foot: true, format: songFormat ? store.playingFormat : nil,
                            formatDetail: store.playingFormatDetail, level: p.qualityLevel)
                        .padding(.top, 14 * scale)
                    MainButtons(order: PlayerButtons.mainRow(store.settings.playerButtons), scale: scale)
                        .padding(.top, 8 * scale)
                    ToolsPill()
                        .padding(.top, 14 * scale)
                }
                .opacity(resting ? 0 : 1)
            }
            .frame(maxWidth: Self.column)
            .padding(.bottom, 22)
        }
        .padding(.horizontal, 32)
        .animation(store.motion ? .easeOut(duration: 0.25) : nil, value: lineRoom)
    }

    /// The picture's place: the cover as a plain card, the record, the lyrics, the visualizer,
    /// or nothing (Immersive cover: the cover is behind). In a window too narrow for the pane
    /// beside the column, the pane is here.
    @ViewBuilder
    private func picture(_ p: MacPlayback, look: String, immersive: Bool, inPlace: Bool) -> some View {
        if inPlace {
            pane.padding(.bottom, 4).transition(.opacity)
        } else {
            GeometryReader { geo in
                // Never larger than about 1.25 times the cover's own pixels: a small cover stays
                // sharp (the soft backdrop is what fills the window).
                let side = max(120, min(geo.size.width, geo.size.height, 520, Covers.sharpSide(p.artwork) ?? 520))
                Group {
                    switch look {
                    case "record":
                        // The cover as a turning record, its arm resting on it; still while
                        // paused or with Reduce motion.
                        RecordDisc(side: side, spinning: p.playing && store.motion, playing: p.playing,
                                   canScratch: p.canScratch, motion: store.motion,
                                   onArm: { store.setArm($0) }, onScratch: { store.scratch($0) }) {
                            Cover(path: p.artwork, seed: p.album + p.artist, side: side, corner: 0)
                                .overlay { MovingCoverLayer(songID: store.current?.id, on: store.settings.animatedCovers && store.motion) }
                        }
                    case "visualizer":
                        // The visualizer in the cover's place, in the cover's colours.
                        Visualizer(path: p.artwork, seed: p.album + p.artist)
                            .frame(width: min(geo.size.width, side * 1.3))
                    case "video":
                        // The Video look's frame is drawn behind the column (`VideoStage`).
                        Color.clear
                    case "lyrics":
                        // Only the words, large, lit as they are sung.
                        LyricsView(kind: .big, light: true)
                            .frame(maxWidth: BigPlayer.column + 80)
                            .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black, location: 0.1),
                                                         .init(color: .black, location: 0.88), .init(color: .clear, location: 1)],
                                                 startPoint: .top, endPoint: .bottom))
                    default:
                        if immersive {
                            Color.clear
                        } else {
                            // A plain card: no glass round it. The moving cover (Moving covers on)
                            // plays in it too, cropped to it.
                            Cover(path: p.artwork, seed: p.album + p.artist, side: side, corner: 13)
                                .overlay {
                                    MovingCoverLayer(songID: store.current?.id, on: store.settings.animatedCovers && store.motion)
                                        .clipShape(RoundedRectangle(cornerRadius: 13, style: .continuous))
                                }
                                .shadow(color: .black.opacity(0.4), radius: 28, y: 14)
                        }
                    }
                }
                .frame(width: geo.size.width, height: geo.size.height)
                .id(look)
                .transition(store.motion ? .opacity.combined(with: .scale(scale: 0.97)) : .opacity)
            }
        }
    }

    /// The song's name, bold and large, at the left (it ends in "…"), the artist under it (a
    /// click opens the artist's page), and the heart at the right.
    private func titles(_ p: MacPlayback, scale: CGFloat) -> some View {
        HStack(alignment: .center, spacing: 16) {
            VStack(alignment: .leading, spacing: 2) {
                Text(p.title)
                    .font(store.display(28 * scale))
                    .tracking(store.displayTracking(28 * scale))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .foregroundStyle(.white)
                    .help(p.title)
                // Each artist its own link (the core splits a joined name).
                ArtistLinks(names: store.playingArtists) { store.big = false; store.setImmersive(false) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            // The heart's own switch (Settings › Appearance › Player buttons, 2.1.0).
            if !store.settings.playerHeart {
                EmptyView()
            } else if store.likeSource != nil {
                // A signed-in source's song or video (in the library or not): it likes it there.
                LikeHeart(size: 22 * scale, light: true)
            } else if let c = store.current {
                Heart(on: c.favorite, size: 22 * scale, light: true) { store.toggleFavorite([c]) }
            } else if let id = p.current, !p.shownTitle.isEmpty, VideoShow.shared.songHadHeart {
                // A video of a song whose song has its heart: the same heart at the same place
                // (the core puts it on the song, DESIGN part 14).
                Heart(on: p.rating >= 4, size: 22 * scale, light: true) { store.rate([id], p.rating >= 4 ? 0 : 5) }
            }
        }
    }

    /// The top: the window's three buttons in their pill, the round close button, and More (and
    /// in the Visualizer look one more for full screen). In the Lyrics look the cover and the
    /// song go small in the middle.
    private func topBar(_ p: MacPlayback?, look: String, middle: CGFloat) -> some View {
        let pill = lights.map { WindowLights.pill(around: $0) }
        return ZStack(alignment: .topLeading) {
            // The free strip at the top moves the window, as a title bar does.
            WindowStrip()
                .frame(height: middle + 22)
                .frame(maxWidth: .infinity)
            if let pill {
                Capsule()
                    .fill(.clear)
                    .frame(width: pill.width, height: pill.height)
                    .playerGlass(Capsule())
                    .offset(x: pill.minX, y: pill.minY)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            HStack(spacing: 10) {
                RoundGlass(symbol: "chevron.down", label: "Close the player", help: "Close the player · Esc") { store.showBig(false) }
                Spacer(minLength: 12)
                if look == "lyrics", let p, p.hasSong {
                    HStack(spacing: 10) {
                        Cover(path: p.artwork, seed: p.album + p.artist, side: 30, corner: 6)
                        VStack(alignment: .leading, spacing: 0) {
                            Text(p.title).font(.needle(.callout).weight(.semibold)).lineLimit(1)
                            Text(p.artist).font(.needle(.caption)).foregroundStyle(.white.opacity(0.65)).lineLimit(1)
                        }
                    }
                    .foregroundStyle(.white)
                    .frame(maxWidth: 320)
                    .allowsHitTesting(false)
                    Spacer(minLength: 12)
                }
                // The top right, as on Windows: the mini player and full screen (More is in
                // the pill of tools).
                RoundGlass(symbol: "pip", label: "Mini player", help: "Mini player · ⌥⌘M") {
                    openWindow(id: "mini")
                    store.big = false
                    store.setImmersive(false)
                }
                RoundGlass(symbol: store.immersive ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
                           label: store.immersive ? "Leave full screen" : "Full screen",
                           help: store.immersive ? "Leave full screen · Esc" : "Full screen · ⌃⌘F") { store.setImmersive(!store.immersive) }
            }
            // After the window's buttons, with the same gap as between the others.
            .padding(.leading, pill.map { $0.maxX + 10 } ?? 16)
            .padding(.trailing, 16)
            .frame(height: 36)
            .offset(y: middle - 18)
        }
    }

    /// Lyrics, Up next, and the stems: one pane of glass with its tabs (as before), and a
    /// button to close it.
    private var pane: some View {
        VStack(spacing: 10) {
            // One top row: Needle's own tabs at the left edge, close at the right edge, one
            // height (34), the pane's own inset at both sides.
            HStack(spacing: 8) {
                ChoiceRow(choices: [(Store.BigSide.lyrics, "Lyrics", "Lyrics · ⌘L"), (.queue, "Up next", "Up next · ⌘J"), (.stems, "Stems", "Stems")],
                          chosen: store.bigPane ?? .lyrics) { side in store.bigPane = side }
                    .fixedSize()
                    .accessibilityLabel("Pane")
                Spacer(minLength: 0)
                Button { withAnimation(store.motion ? .smooth(duration: 0.25) : nil) { store.bigPane = nil } } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(.white.opacity(0.75))
                        .frame(width: 34, height: 34)
                        .background(.white.opacity(0.1), in: Circle())
                        .contentShape(Circle())
                }
                .buttonStyle(PlayerPress())
                .contentShape(.focusEffect, Circle())
                .help("Close the pane")
                .accessibilityLabel("Close the pane")
            }
            .frame(height: 34)
            Group {
                switch store.bigPane ?? .lyrics {
                case .lyrics: LyricsView(kind: .big, light: true)
                case .queue: QueuePanel()
                case .stems:
                    ScrollView {
                        if let c = store.current {
                            StemsPanel(track: c, big: true).padding(4)
                        } else if store.playback?.hasSong == true {
                            // A source's song has no file here to split: the one true sentence,
                            // as the tools that rest say it.
                            Text(Resting.line(Resting.sourceName))
                                .font(.needle(.callout)).foregroundStyle(.white.opacity(0.7))
                                .frame(maxWidth: .infinity, alignment: .leading).padding(4)
                        }
                    }
                }
            }
            // The content starts under the top's short fade (a fixed 12 points, not a share of
            // the pane: the first line no longer fades under the pane's top edge); what scrolls
            // under the top still fades out there.
            .contentMargins(.top, 12, for: .scrollContent)
            .frame(maxHeight: .infinity)
            .mask {
                VStack(spacing: 0) {
                    LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 12)
                    Color.black
                    LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 44)
                }
            }
        }
        .padding(14)
        .playerGlass(RoundedRectangle(cornerRadius: Radius.large, style: .continuous))
    }

    /// More, from its round button (under it, at the top right) or from the pill (above it).
    /// A click beside it closes it, as Esc does.
    private func more(_ from: Store.BigMoreFrom, middle: CGFloat, size: CGSize, scale: CGFloat) -> some View {
        ZStack(alignment: from == .top ? .topTrailing : .bottom) {
            Color.black.opacity(0.001)
                .contentShape(Rectangle())
                .onTapGesture { withAnimation(store.motion ? .easeOut(duration: 0.15) : nil) { store.bigMore = nil } }
            ScrollView {
                BigMore()
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollIndicators(.never)
            .fixedSize(horizontal: true, vertical: false)
            .frame(maxHeight: size.height - middle - 60)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.top, from == .top ? middle + 26 : 0)
            .padding(.trailing, from == .top ? 16 : 0)
            .padding(.bottom, from == .pill ? 22 + 46 + 10 : 0)
            .transition(store.motion ? .opacity.combined(with: .scale(scale: 0.96, anchor: from == .top ? .topTrailing : .bottom)) : .opacity)
        }
        .frame(width: size.width, height: size.height)
        .zIndex(4)
    }
}

/// The free strip at the top of the big player: it moves the window, as the title bar it
/// covers did; a double-click does what the Mac's setting says (zoom, minimise, or nothing).
private struct WindowStrip: View {
    var body: some View {
        Color.black.opacity(0.001)
            .contentShape(Rectangle())
            .gesture(WindowDragGesture())
            .simultaneousGesture(TapGesture(count: 2).onEnded {
                guard let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }),
                      !window.styleMask.contains(.fullScreen) else { return }
                switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
                case "Minimize": window.miniaturize(nil)
                case "None": break
                default: window.zoom(nil)
                }
            })
            .allowsWindowActivationEvents(true)
            .accessibilityHidden(true)
    }
}

/// The window's own three buttons (close, minimise, zoom), in their pill of glass. They stay
/// the system's own buttons (the hover signs, the zoom button's menu, full screen, keys); only
/// their place changes while the big player shows: where the window with its toolbar has them
/// (19 in, their middle 26 down; 25 here, the most the bare title bar holds), not where a bare
/// title bar puts them (9 in, 16 down), so they hardly move when the player opens and their
/// pill clears the window's round corner, with the top bar's middle on their middle. AppKit lays them out again now and then (a resize, a click on
/// another window); each time they go back to that place. When the player closes, AppKit puts
/// them back where it wants them. None in full screen, where the system hides them.
struct WindowLights: NSViewRepresentable {
    @Binding var rect: CGRect?

    /// The first button's left side and the row's middle, from the window's top left.
    static let place = CGPoint(x: 19, y: 25)

    func makeNSView(context: Context) -> Watcher {
        let view = Watcher()
        view.changed = { rect = $0 }
        return view
    }

    func updateNSView(_ view: Watcher, context: Context) {
        view.changed = { new in if rect != new { rect = new } }
        DispatchQueue.main.async { view.measure() }
    }

    static func dismantleNSView(_ view: Watcher, coordinator: ()) {
        view.letGo()
    }

    /// The pill round the three buttons: 36 high (as the round buttons), 12 at each side.
    static func pill(around lights: CGRect) -> CGRect {
        let height: CGFloat = 36
        return CGRect(x: lights.minX - 12, y: lights.midY - height / 2, width: lights.width + 24, height: height)
    }

    final class Watcher: NSView {
        var changed: (CGRect?) -> Void = { _ in }
        private var watching: [NSObjectProtocol] = []
        /// The buttons' own moves (AppKit laying them out), to put them back.
        private var moves: [NSObjectProtocol] = []
        private var placing = false
        /// AppKit's step from one button to the next, read before the first move.
        private var step: CGFloat?
        private weak var held: NSWindow?

        /// It only watches: clicks go to what is under it.
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            watching.forEach(NotificationCenter.default.removeObserver)
            watching = []
            guard let window else { letGo(); return }
            let names: [Notification.Name] = [NSWindow.didResizeNotification, NSWindow.didEnterFullScreenNotification,
                                              NSWindow.didExitFullScreenNotification, NSWindow.didChangeScreenNotification,
                                              NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification]
            for name in names {
                watching.append(NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.measure() }
                    // And once more after AppKit has laid the title bar out again.
                    DispatchQueue.main.async { self?.measure() }
                })
            }
            DispatchQueue.main.async { self.measure() }
        }

        deinit {
            watching.forEach(NotificationCenter.default.removeObserver)
            moves.forEach(NotificationCenter.default.removeObserver)
        }

        private func buttons(_ window: NSWindow) -> [NSButton]? {
            let all = [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton].compactMap { window.standardWindowButton($0) }
            return all.count == 3 ? all : nil
        }

        func measure() {
            guard let window, !window.styleMask.contains(.fullScreen), let all = buttons(window),
                  !all[0].isHiddenOrHasHiddenAncestor else { changed(nil); return }
            place(all, in: window)
            let a = all[0].convert(all[0].bounds, to: nil), b = all[2].convert(all[2].bounds, to: nil)
            let union = a.union(b)
            changed(CGRect(x: union.minX, y: window.frame.height - union.maxY, width: union.width, height: union.height))
        }

        /// Each button to its place, and watched, so a layout by AppKit is undone at once.
        private func place(_ all: [NSButton], in window: NSWindow) {
            guard !placing, let titlebar = all[0].superview else { return }
            if step == nil { step = all[1].frame.minX - all[0].frame.minX }
            if held !== window {
                held = window
                moves.forEach(NotificationCenter.default.removeObserver)
                moves = all.map { button in
                    button.postsFrameChangedNotifications = true
                    return NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: button, queue: nil) { [weak self] _ in
                        MainActor.assumeIsolated {
                            guard let self, let window = self.window, let all = self.buttons(window) else { return }
                            self.place(all, in: window)
                        }
                    }
                }
            }
            placing = true
            defer { placing = false }
            let step = step ?? 23
            for (i, button) in all.enumerated() {
                let size = button.frame.size
                // In the window (from its foot), then in the title bar's own terms.
                let want = NSRect(x: Self.placeX + CGFloat(i) * step, y: window.frame.height - Self.placeY - size.height / 2,
                                  width: size.width, height: size.height)
                let origin = titlebar.convert(want, from: nil).origin
                if abs(button.frame.minX - origin.x) > 0.5 || abs(button.frame.minY - origin.y) > 0.5 {
                    button.setFrameOrigin(origin)
                }
            }
        }

        private static var placeX: CGFloat { WindowLights.place.x }
        private static var placeY: CGFloat { WindowLights.place.y }

        /// The player has closed: AppKit lays the buttons out where it wants them again.
        func letGo() {
            moves.forEach(NotificationCenter.default.removeObserver)
            moves = []
            if let window = held, let all = buttons(window) {
                all[0].superview?.needsLayout = true
                all[0].superview?.layoutSubtreeIfNeeded()
            }
            held = nil
        }
    }
}

/// The immersive cover (as the phone's): sharp at the top, edge to edge, going out of focus
/// into the backdrop with no hard edge by the song's name; a moving cover plays in it.
struct TopCover: View {
    let path: String?
    let seed: String
    let songID: String?
    let animated: Bool
    /// How far down it goes: to the song's name.
    let height: CGFloat

    var body: some View {
        GeometryReader { geo in
            // The cover is always whole (never cut to a band) and never larger than about 1.25
            // times its own pixels: edge to edge only when the whole square is as wide as the
            // area; else its sides melt into the backdrop.
            let side = min(geo.size.width, height, Covers.sharpSide(path) ?? .infinity)
            let fade = side < geo.size.width - 1 ? 0.3 : 0
            Artwork(path: path, seed: seed, size: 1800)
                .overlay { MovingCoverLayer(songID: songID, on: animated) }
                .frame(width: side, height: side)
                .clipped()
                // The round buttons read over a bright cover.
                .overlay(alignment: .top) {
                    LinearGradient(colors: [.black.opacity(0.32), .clear], startPoint: .top, endPoint: .bottom)
                        .frame(height: min(130, side * 0.25))
                }
                .mask {
                    LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black, location: 0.5),
                                           .init(color: .black.opacity(0.55), location: 0.78), .init(color: .clear, location: 1)],
                                   startPoint: .top, endPoint: .bottom)
                        .mask {
                            // Eased, so no line shows where the fade starts.
                            LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black.opacity(0.25), location: fade * 0.35),
                                                   .init(color: .black.opacity(0.75), location: fade * 0.7), .init(color: .black, location: fade),
                                                   .init(color: .black, location: 1 - fade), .init(color: .black.opacity(0.75), location: 1 - fade * 0.7),
                                                   .init(color: .black.opacity(0.25), location: 1 - fade * 0.35), .init(color: .clear, location: 1)],
                                           startPoint: .leading, endPoint: .trailing)
                        }
                }
                .frame(width: geo.size.width, height: height, alignment: .top)
        }
        .frame(height: height)
        .accessibilityHidden(true)
    }
}

#if DEBUG
extension BigPlayer {
    /// Test builds: the big player's states for pictures, from the start, with no pointer:
    /// `--play-style <accent|glass|wide|ring|square|trio>`, `--song-format 0|1`,
    /// `--big-look <look>`, `--seek-style <style>`, `--immersive-cover 0|1`, `--big-pane
    /// lyrics|queue|stems|none`, `--big-more top|pill` (6 s in), `--big-full` (full screen, 5 s
    /// in), `--lights-log <file>` (the window's buttons and what a click at them reaches, 8 s in).
    /// A flag given twice: the last one counts.
    @MainActor static func testFlags(_ arguments: [String]) {
        let store = Store.shared
        let value = { (flag: String) in arguments.lastIndex(of: flag).flatMap { arguments.indices.contains($0 + 1) ? arguments[$0 + 1] : nil } }
        if let style = value("--play-style") { UserDefaults.standard.set(style, forKey: PlayStyle.key) }
        if let on = value("--song-format") { UserDefaults.standard.set(on == "1", forKey: SongFormat.key) }
        if let look = value("--big-look") { store.set(["big_look": look]) }
        if let style = value("--seek-style") { store.set(["seek_style": style]) }
        if let on = value("--immersive-cover") { store.set(["immersive_cover": on == "1"]) }
        // `--reduce-motion 0|1`, `--theme dark|light|midnight`, `--material glass|solid`: the
        // app's own settings (Settings › Appearance), in the test copy's library only.
        if let on = value("--reduce-motion") { store.set(["reduce_motion": on == "1"]) }
        if let theme = value("--theme") { store.chooseTheme(theme, extras: nil) }
        if let material = value("--material") { store.set(["ambient": false, "window_material": material]) }
        if let pane = value("--big-pane") { store.bigPane = ["lyrics": .lyrics, "queue": .queue, "stems": .stems][pane] }
        // `--big-size WxH`: the window's size, 3 s in (after it has taken its saved frame).
        if let size = value("--big-size") {
            let parts = size.split(separator: "x").compactMap { Double($0) }
            Task {
                try? await Task.sleep(for: .seconds(3))
                if parts.count == 2, let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) {
                    window.setContentSize(NSSize(width: parts[0], height: parts[1]))
                    // `--big-at X,Y`: its top left there, in the screen's terms from the top left
                    // (a part of the screen no other app's window covers).
                    if let at = value("--big-at").map({ $0.split(separator: ",").compactMap { Double($0) } }), at.count == 2,
                       let top = NSScreen.screens.first?.frame.maxY {
                        window.setFrameOrigin(NSPoint(x: at[0], y: top - at[1] - window.frame.height))
                    }
                }
            }
        }
        if let from = value("--big-more") {
            Task { try? await Task.sleep(for: .seconds(6)); store.bigMore = from == "pill" ? .pill : .top }
        }
        // `--mini-controls`: the mini player's controls shown with no pointer over it;
        // `--top-player-at <seconds>`: the player moves into the title bar that long after the
        // start (the main window's top, for one look in one start).
        if arguments.contains("--mini-controls") { MiniPlayer.showControls = true }
        // `--look-tour <words>`: for one look in one start: Albums (as a crate, when that is
        // chosen) at 12 s, Search for the words at 22 s, a new smart playlist's dialog at 32 s.
        if let words = value("--look-tour") {
            Task {
                try? await Task.sleep(for: .seconds(12))
                store.navigate(.albums)
                try? await Task.sleep(for: .seconds(10))
                store.navigate(.search)
                store.search = words
                try? await Task.sleep(for: .seconds(10))
                var playlist = PlaylistModel.new()
                playlist.query = "artist contains \"\""
                store.editor = playlist
            }
        }
        if let at = value("--top-player-at").flatMap(Double.init) {
            Task { try? await Task.sleep(for: .seconds(at)); store.setLayout(["player_on_top": true]) }
        }
        // `--seek-pause <seconds>`: once a song plays, there, paused (the same lyric line lit in
        // each picture).
        if let at = value("--seek-pause").flatMap(Double.init) {
            Task {
                while store.playback?.playing != true { try? await Task.sleep(for: .milliseconds(200)) }
                try? await Task.sleep(for: .milliseconds(500))
                store.seek(at)
                try? await Task.sleep(for: .milliseconds(300))
                if store.playback?.playing == true { store.toggle() }
            }
        }
        // `--leave-full`: out of full screen, 4 s in (a test copy stopped in full screen comes
        // back in it).
        if arguments.contains("--leave-full") {
            Task {
                try? await Task.sleep(for: .seconds(4))
                if let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }),
                   window.styleMask.contains(.fullScreen) { window.toggleFullScreen(nil) }
            }
        }
        if arguments.contains("--big-full") {
            Task { try? await Task.sleep(for: .seconds(5)); store.big = true; store.setImmersive(true) }
        }
        // `--ax-log <file> [seconds]`: every element of the main window as VoiceOver gets it
        // (role, name, tooltip, frame from the window's top left), that many seconds in (10),
        // and again whenever the file `<file>.again` appears.
        if let file = value("--ax-log") {
            Task {
                try? await Task.sleep(for: .seconds(10))
                while true {
                    guard let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) else { return }
                    var lines: [String] = []
                    func walk(_ e: Any, _ depth: Int) {
                        guard depth < 60, lines.count < 2000, let el = e as? NSAccessibilityProtocol else { return }
                        let role = el.accessibilityRole()?.rawValue ?? ""
                        let label = el.accessibilityLabel() ?? "", help = el.accessibilityHelp() ?? ""
                        let title = el.accessibilityTitle() ?? ""
                        let value = (el.accessibilityValue() as? String) ?? (el.accessibilityValue() as? NSNumber)?.stringValue ?? ""
                        let f = el.accessibilityFrame()
                        let x = Int(f.minX - window.frame.minX), y = Int(window.frame.maxY - f.maxY)
                        if !label.isEmpty || !title.isEmpty || ["AXButton", "AXSlider", "AXRadioButton", "AXMenuButton", "AXPopUpButton", "AXCheckBox"].contains(role) {
                            lines.append("\(role) | \(label) | \(title) | help: \(help) | value: \(value.prefix(30)) | \(x) \(y) \(Int(f.width)) \(Int(f.height))")
                        }
                        for child in el.accessibilityChildren() ?? [] { walk(child, depth + 1) }
                    }
                    walk(window, 0)
                    try? lines.joined(separator: "\n").write(toFile: file, atomically: true, encoding: .utf8)
                    let again = file + ".again"
                    while !FileManager.default.fileExists(atPath: again) { try? await Task.sleep(for: .milliseconds(300)) }
                    try? FileManager.default.removeItem(atPath: again)
                }
            }
        }
        if let file = value("--lights-log") {
            Task {
                try? await Task.sleep(for: .seconds(arguments.contains("--big-full") ? 11 : 8))
                guard let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) else { return }
                var lines = ["window \(window.frame.size) full=\(window.styleMask.contains(.fullScreen)) toolbar=\(window.toolbar?.isVisible ?? false) layout=\(window.contentLayoutRect)",
                             "frame \(window.frame) screen \(window.screen?.frame ?? .zero) safe \(window.contentView?.safeAreaInsets.top ?? -1)"]
                let frame = window.contentView?.superview
                for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                    if let b = window.standardWindowButton(kind) {
                        let r = b.convert(b.bounds, to: nil)
                        let hit = frame?.hitTest(frame?.convert(NSPoint(x: r.midX, y: r.midY), from: nil) ?? .zero)
                        lines.append("\(kind.rawValue) \(r) hidden=\(b.isHiddenOrHasHiddenAncestor) hit=\(hit.map { String(describing: type(of: $0)) } ?? "nil")")
                    }
                }
                // What a click reaches across the top strip, from the window's top.
                for y in [6.0, 16, 30, 44, 60] {
                    for x in [40.0, 120, window.frame.width / 2, window.frame.width - 34] {
                        let point = NSPoint(x: x, y: window.frame.height - y)
                        let hit = frame?.hitTest(frame?.convert(point, from: nil) ?? .zero)
                        lines.append("at \(Int(x)),\(Int(y)) hit=\(hit.map { String(describing: type(of: $0)) } ?? "nil")")
                    }
                }
                try? lines.joined(separator: "\n").write(toFile: file, atomically: true, encoding: .utf8)
            }
        }
    }
}
#endif

/// A short video over and over, silent, filling its frame: a moving cover.
struct LoopingVideo: NSViewRepresentable {
    let url: URL

    func makeNSView(context: Context) -> PlayerView {
        let view = PlayerView()
        view.play(url)
        return view
    }

    func updateNSView(_ view: PlayerView, context: Context) {
        if view.url != url { view.play(url) }
    }

    static func dismantleNSView(_ view: PlayerView, coordinator: ()) {
        view.stop()
    }

    final class PlayerView: NSView {
        private let player = AVQueuePlayer()
        private var looper: AVPlayerLooper?
        private(set) var url: URL?
        private var watching: NSObjectProtocol?

        override init(frame: NSRect) {
            super.init(frame: frame)
            // A layer of AppKit's own making, which it sizes with the view.
            wantsLayer = true
        }

        required init?(coder: NSCoder) { nil }

        override func makeBackingLayer() -> CALayer {
            let layer = AVPlayerLayer(player: player)
            layer.videoGravity = .resizeAspectFill
            return layer
        }

        /// Still while the window is hidden behind others, on again when it shows.
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let watching { NotificationCenter.default.removeObserver(watching) }
            watching = nil
            guard let window else { return }
            watching = NotificationCenter.default.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: window, queue: .main) { [weak self] _ in
                guard let self, self.looper != nil else { return }
                if window.occlusionState.contains(.visible) { self.player.play() } else { self.player.pause() }
            }
        }

        deinit { if let watching { NotificationCenter.default.removeObserver(watching) } }

        func play(_ url: URL) {
            stop()
            self.url = url
            player.isMuted = true
            player.preventsDisplaySleepDuringVideoPlayback = false
            looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(url: url))
            player.play()
        }

        /// The last video goes wholly, so it never shows over the next cover.
        func stop() {
            looper?.disableLooping()
            looper = nil
            player.pause()
            player.removeAllItems()
            url = nil
        }
    }
}

/// A small window that stays out of the way, after Apple Music's: the cover fills it, and the
/// song and its controls show over the cover while the pointer is on it. Pin it to keep it
/// above other windows; the lyrics, what plays next, or what played last fold out beneath.
struct MiniPlayer: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @AppStorage("mini-on-top") private var onTop = true
    @AppStorage("mini-view") private var view = "cover"
    @AppStorage("mini-large-art") private var largeArt = true
    @AppStorage(SongFormat.key) private var songFormat = true
    @State private var hovering = false
    private let side: CGFloat = 300
    #if DEBUG
    /// Test pictures: the controls show as under the pointer (see `TestRenders`).
    static var showControls = false
    #else
    static let showControls = false
    #endif

    var body: some View {
        let p = store.playback
        VStack(spacing: 0) {
            if view == "cover" && largeArt {
                cover(p)
            } else {
                compact(p)
            }
        }
        .frame(width: view == "cover" && largeArt ? side : 344)
        .background {
            ZStack {
                Color.black
                if let p, p.hasSong {
                    CoverBackdrop(path: p.artwork, seed: p.album + p.artist, moving: false).opacity(0.9)
                }
                Color.black.opacity(0.3)
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: Radius.medium, style: .continuous))
        .onHover { inside in
            withAnimation(store.motion ? .easeOut(duration: 0.18) : nil) { hovering = inside }
        }
        .background(MiniWindow(floating: onTop))
        .containerBackground(.clear, for: .window)
        .preferredColorScheme(.dark)
        .tint(store.playerAccent)
    }

    private func cover(_ p: MacPlayback?) -> some View {
        ZStack {
            if let p, p.hasSong {
                Artwork(path: p.artwork, seed: p.album + p.artist, size: 600)
                    .frame(width: side, height: side)
            } else {
                Image(systemName: "music.note").font(.system(size: 54)).foregroundStyle(.white.opacity(0.3))
            }
            if hovering || p?.hasSong != true || Self.showControls {
                controls(p).transition(.opacity)
            }
        }
        .frame(width: side, height: side)
        .clipped()
        .contentShape(Rectangle())
        .gesture(WindowDragGesture())
        .allowsWindowActivationEvents(true)
    }

    /// Over the cover: close, pin, and the menu at the top; the song, the seek bar, and the
    /// controls at the foot.
    private func controls(_ p: MacPlayback?) -> some View {
        VStack(spacing: 0) {
            windowButtons
            Spacer(minLength: 0)
            VStack(spacing: 6) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(p?.hasSong == true ? p!.title : "Nothing playing").font(.needle(.headline).bold()).lineLimit(1)
                    if let p, p.hasSong {
                        ArtistLinks(names: store.playingArtists, font: .needle(.callout), color: .white.opacity(0.75))
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                transport(p)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            // On glass over the cover, as the other floating players.
            .miniGlass(RoundedRectangle(cornerRadius: Radius.medium, style: .continuous))
            .padding(10)
        }
        .foregroundStyle(.white)
        .buttonStyle(.plain)
    }

    private var windowButtons: some View {
        // Round glass buttons, as the big player's (each its own, no bar round them).
        HStack(spacing: 8) {
            Button { dismissWindow(id: "mini") } label: { miniRound("xmark") }
                .help("Close the mini player")
                .accessibilityLabel("Close the mini player")
            Button { largeArt = view != "cover" || !largeArt; view = "cover" } label: {
                miniRound(largeArt && view == "cover" ? "arrow.down.right.and.arrow.up.left" : "square.dashed.inset.filled")
            }
            .help(largeArt && view == "cover" ? "Compact player" : "Show large cover")
            .accessibilityLabel(largeArt && view == "cover" ? "Compact player" : "Show large cover")
            Spacer()
            Button { onTop.toggle() } label: { miniRound(onTop ? "pin.fill" : "pin", turned: true) }
                .help(onTop ? "Unpin: other windows can cover the mini player" : "Pin: keep the mini player above other windows")
                .accessibilityLabel(onTop ? "Unpin the mini player" : "Pin the mini player")
            menu
                .frame(width: 28, height: 28)
                .playerGlass(Circle(), interactive: true)
        }
        .font(.system(size: 12, weight: .semibold))
        .padding(.horizontal, 10)
        .padding(.top, 10)
    }

    private func transport(_ p: MacPlayback?) -> some View {
        VStack(spacing: 6) {
            // The seek bar in the listener's style, with both times and the badge.
            SeekBar(light: true, foot: true, format: songFormat ? store.playingFormat : nil,
                    formatDetail: store.playingFormatDetail, level: p?.qualityLevel ?? "")
            HStack {
                fold("lyrics", icon: "quote.bubble", help: "Lyrics")
                Spacer()
                Button { store.previous() } label: { Image(systemName: "backward.fill").frame(width: 30, height: 30).contentShape(Rectangle()) }
                    .help("Previous · ⌘←")
                    .accessibilityLabel("Previous")
                // Play in the listener's style.
                BarPlay(size: 38, overCover: true)
                Button { store.next() } label: { Image(systemName: "forward.fill").frame(width: 30, height: 30).contentShape(Rectangle()) }
                    .help("Next · ⌘→")
                    .accessibilityLabel("Next")
                Spacer()
                fold("queue", icon: "list.bullet", help: "Playing next")
            }
            .font(.system(size: 14))
        }
    }

    private func compact(_ p: MacPlayback?) -> some View {
        VStack(spacing: 10) {
            windowButtons
            HStack(spacing: 12) {
                Button {
                    largeArt = true
                    view = "cover"
                } label: {
                    Cover(path: p?.artwork, seed: (p?.album ?? "") + (p?.artist ?? ""), side: 52, corner: 9)
                }
                .accessibilityLabel("Show large cover")
                VStack(alignment: .leading, spacing: 3) {
                    Text(p?.hasSong == true ? p?.title ?? "" : "Nothing playing")
                        .font(.needle(.headline).bold()).lineLimit(1)
                    if p?.hasSong == true {
                        ArtistLinks(names: store.playingArtists, font: .needle(.callout), color: .white.opacity(0.75))
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let song = store.current {
                    Button { store.toggleFavorite([song]) } label: {
                        Image(systemName: song.favorite ? "heart.fill" : "heart")
                            .font(.system(size: 16, weight: .medium)).frame(width: 30, height: 30)
                    }
                    .accessibilityLabel(song.favorite ? "Remove from favorites" : "Add to favorites")
                }
            }
            .padding(.horizontal, 14)
            if view != "cover" { below }
            transport(p).padding(.horizontal, 16).padding(.bottom, 10)
        }
        .buttonStyle(.plain)
        .foregroundStyle(.white)
    }

    /// A small round glass button's face (28), as the big player's round buttons.
    private func miniRound(_ symbol: String, turned: Bool = false) -> some View {
        Image(systemName: symbol)
            .rotationEffect(.degrees(turned ? 45 : 0))
            .frame(width: 28, height: 28)
            .playerGlass(Circle(), interactive: true)
            .contentShape(Circle())
    }

    /// A button that folds a view out beneath the cover, or folds it away.
    private func fold(_ name: String, icon: String, help: String) -> some View {
        let active = view == name || (name == "queue" && view == "history")
        return Button { view = active ? "cover" : name } label: {
            Image(systemName: icon)
                .foregroundStyle(active ? .black : .white.opacity(0.85))
                .frame(width: 26, height: 26)
                .background(active ? Color.white : .clear, in: Circle())
                .contentShape(Rectangle())
        }
        .help(active ? "Hide the \(help.lowercased())" : "Show the \(help.lowercased())")
        .accessibilityLabel(active ? "Hide the \(help.lowercased())" : "Show the \(help.lowercased())")
    }

    private var menu: some View {
        Menu {
            Picker("Show", selection: $view) {
                Text("Player only").tag("cover")
                Text("Lyrics").tag("lyrics")
                Text("Playing Next").tag("queue")
                Text("History").tag("history")
            }
            Toggle("Large cover when folded", isOn: $largeArt)
            Toggle("Keep on Top", isOn: $onTop)
            Divider()
            Button("Open Needle") {
                openWindow(id: "main")
                dismissWindow(id: "mini")
            }
        } label: {
            Image(systemName: "ellipsis")
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
    }

    private func queueTab(_ name: String, _ label: String) -> some View {
        let selected = view == name
        return Button { view = name } label: {
            Text(label).font(.needle(.callout).weight(selected ? .semibold : .regular))
                .foregroundStyle(.white.opacity(selected ? 1 : 0.7))
                .padding(.vertical, 6)
                .overlay(alignment: .bottom) {
                    if selected { Capsule().fill(.white).frame(width: 16, height: 3) }
                }
        }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var below: some View {
        VStack(spacing: 6) {
            if view != "lyrics" {
                HStack(spacing: 18) {
                    queueTab("queue", "Playing next")
                    queueTab("history", "History")
                    Spacer()
                }
                .padding(.horizontal, 16)
            }
            Group {
                switch view {
                case "lyrics": LyricsView(kind: .mini, light: true).padding(.horizontal, 14)
                case "history": MiniHistory()
                default: QueuePanel()
                }
            }
            .frame(maxHeight: .infinity)
        }
        .frame(height: 340)
    }
}

/// The mini player's window (it has no title bar): moved by dragging anywhere, with a
/// shadow, kept above other windows while pinned, and shown over full-screen apps.
struct MiniWindow: NSViewRepresentable {
    let floating: Bool

    func makeNSView(context: Context) -> NSView { NSView() }

    func updateNSView(_ view: NSView, context: Context) {
        DispatchQueue.main.async {
            guard let window = view.window else { return }
            window.level = floating ? .floating : .normal
            window.isMovableByWindowBackground = true
            window.hasShadow = true
            window.collectionBehavior.insert(.fullScreenAuxiliary)
        }
    }
}

/// The songs played last, in the mini player; double-click one to play it again.
struct MiniHistory: View {
    private var store: Store { .shared }
    @State private var items: [HistoryItem] = []

    var body: some View {
        List(Array(items.enumerated()), id: \.offset) { _, item in
            HStack(spacing: 10) {
                Cover(path: item.song?.artwork, seed: item.album + item.artist, side: 30, corner: 4)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.title).lineLimit(1)
                    Text(item.artist).font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                Text(Date(timeIntervalSince1970: TimeInterval(item.startedAt)), format: .relative(presentation: .named))
                    .font(.needle(.caption2)).foregroundStyle(.secondary)
            }
            .contentShape(Rectangle())
            .hoverHighlight(outset: 4)
            .onTapGesture(count: 2) { if let song = item.song { store.play([song.asTrack], reason: "Played again from your history") } }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .task(id: store.playback?.current) {
            items = await store.load { try $0.history(offset: 0, limit: 40) } ?? []
        }
    }
}

extension View {
    /// The mini player's glass over its cover: Liquid Glass on macOS 26, a thin material
    /// before; a dim layer with the Plain background (the mini player is always dark).
    @MainActor @ViewBuilder
    func miniGlass<S: Shape>(_ shape: S) -> some View {
        if Store.shared.liquidGlass {
            if #available(macOS 26, *) {
                glassEffect(.regular.interactive(), in: shape)
            } else {
                background(.ultraThinMaterial, in: shape)
            }
        } else {
            background(.black.opacity(0.5), in: shape)
        }
    }
}
