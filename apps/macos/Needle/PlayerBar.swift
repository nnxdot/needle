import QuartzCore
import SwiftUI

/// The player, after Apple Music's: one capsule of glass floating over the page, with the
/// controls, a small screen with the song and a thin line for where it is, and the panels and
/// volume, at the foot of the page. (`TopPlayer` is the same in the title bar.)
struct PlayerBar: View {
    private var store: Store { .shared }
    /// The glass group it sits in, with the lyric strip under it (see `GlassGroup`).
    var space: Namespace.ID? = nil

    var body: some View {
        GeometryReader { geo in
            let narrow = geo.size.width < 600, wide = geo.size.width > 720
            // The buttons chosen in Settings › Appearance › Layout; a narrow bar keeps the main
            // ones, and the rest wait in the ••• menu (the volume too, as on Windows).
            let dropped = ["shuffle", "repeat", "favorite", "speakers", "volume"].filter { narrow || (!wide && $0 == "speakers") }
            let shown = PlayerButtons.chosen(store.settings.playerButtons).filter { !dropped.contains($0) }
            let (before, after) = PlayerButtons.split(shown)
            HStack(spacing: narrow ? 10 : 18) {
                HStack(spacing: narrow ? 10 : 14) {
                    ForEach(before, id: \.self) { PlayerButton(name: $0) }
                }
                .font(.system(size: 16))
                .foregroundStyle(store.colors.ink)
                .fixedSize()
                // Thin dividers make three groups: the buttons, the song, the tools.
                BarDivider()
                NowScreen()
                    .frame(maxWidth: .infinity)
                BarDivider()
                HStack(spacing: narrow ? 10 : 14) {
                    ForEach(after, id: \.self) { PlayerButton(name: $0, volumeWidth: wide ? 64 : 0) }
                    if shown.count < PlayerButtons.all.count { MoreButton(shown: shown) }
                }
                .font(.system(size: 14))
                .fixedSize()
            }
            .padding(.leading, narrow ? 12 : 16)
            .padding(.trailing, narrow ? 14 : 20)
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .frame(height: 62)
        .frame(maxWidth: 860)
        // Darker glass with a little of the cover's colour, so covers behind it do not shine
        // through.
        .pane(Capsule(), tint: Self.darker, interactive: true, tinted: true, id: "player", in: space)
    }

    /// The bars' glass a little darker (the bars' polish, 2026-11-23).
    @MainActor static var darker: Color {
        Store.shared.colors.dark ? .black.opacity(0.28) : .black.opacity(0.08)
    }
}

/// The player in the title bar, after Apple Music's: the controls, then a small screen sunk
/// into the glass with the song in its middle and where it is along its foot, then the panels
/// and the volume.
struct TopPlayer: View {
    private var store: Store { .shared }
    /// The tools (the buttons after the song) here too; off where they sit in a glass pill of
    /// their own beside it (`TopTools`).
    var tools = true

    var body: some View {
        HStack(spacing: 16) {
            // The buttons chosen in Settings › Appearance › Layout (no speakers: the bar is
            // narrow); the rest wait in the ••• menu.
            let shown = PlayerButtons.chosen(store.settings.playerButtons).filter { $0 != "speakers" }
            let (before, after) = PlayerButtons.split(shown)
            HStack(spacing: 11) {
                ForEach(before, id: \.self) { PlayerButton(name: $0, play: 24) }
            }
            .font(.system(size: 13))
            .foregroundStyle(store.colors.ink)
            .fixedSize()
            TopScreen()
                .frame(width: TopPlayer.screen)
            if tools {
                HStack(spacing: 14) {
                    ForEach(after, id: \.self) { PlayerButton(name: $0, play: 24, volumeWidth: 60) }
                    if shown.count < PlayerButtons.all.count { MoreButton(shown: shown) }
                }
                .font(.system(size: 13))
                .fixedSize()
            }
        }
        .padding(.leading, 12)
        .padding(.trailing, 14)
    }

    /// The screen's width, fixed.
    static let screen: CGFloat = 320
    /// About the whole player's width, for the window's least width.
    static let width: CGFloat = 760
}

/// The title bar with the player in it (macOS 26): the sidebar's button, Back, Forward, and the
/// palette's button in one capsule of glass, the player in the next, and the line being sung
/// in a third, all in one group of glass, so they flow together and the line grows out of the
/// player's glass when it comes.
@available(macOS 26, *)
struct TitleBarGlass: View {
    private var store: Store { .shared }
    @Namespace private var glass
    /// The capsules' height: the player's screen and its edge.
    private static let height: CGFloat = 42

    var body: some View {
        let lyrics = LyricStrip.shows
        GlassGroup(spacing: 8) {
            HStack(spacing: 6) {
                // The fold button a round glass button of its own; Back, Forward and the
                // palette one small capsule (the top's polish, 2026-11-23).
                SidebarButton()
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(store.colors.ink)
                    .frame(width: Self.height, height: Self.height)
                    .pane(Circle(), interactive: true, id: "fold", in: glass)
                buttons
                    .frame(height: Self.height)
                    .pane(Capsule(), interactive: true, id: "buttons", in: glass)
                TopPlayer(tools: false)
                    .frame(height: Self.height)
                    .pane(Capsule(), tint: PlayerBar.darker, interactive: true, tinted: true, id: "player", in: glass)
                // The tools in one glass pill of their own, with the volume at its end (never
                // glass on the player's glass).
                TopTools()
                    .frame(height: Self.height)
                    .pane(Capsule(), tint: PlayerBar.darker, interactive: true, tinted: true, id: "tools", in: glass)
                if lyrics {
                    LyricStrip(inBar: true, space: glass)
                        .frame(minWidth: 140, idealWidth: 300, maxWidth: 300)
                }
            }
        }
        .animation(store.motion ? .smooth(duration: 0.35) : nil, value: lyrics)
    }

    private var buttons: some View {
        HStack(spacing: 14) {
            Button { store.goBack() } label: { Image(systemName: "chevron.left") }
                .help("Back · ⌘[")
                .accessibilityLabel("Back")
                .disabled(store.back.isEmpty)
            Button { store.goForward() } label: { Image(systemName: "chevron.right") }
                .help("Forward · ⌘]")
                .accessibilityLabel("Forward")
                .disabled(store.forward.isEmpty)
            Button { store.palette = true } label: { Image(systemName: "command") }
                .help("Command palette: go anywhere, do anything · ⌘K")
                .accessibilityLabel("Command palette: go anywhere, do anything")
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .font(.system(size: 14, weight: .medium))
        .foregroundStyle(store.colors.ink)
        .padding(.horizontal, 14)
    }
}

/// The title bar player's song, with no box round it (the top bar's polish, 2026-11-23): the
/// cover (it opens the big player), the title (it opens the album) and the artists (each its
/// own link) on one line, and under them the seek line with both times and the badge.
struct TopScreen: View {
    private var store: Store { .shared }
    @State private var held: Double?

    var body: some View {
        let colors = store.colors
        let p = store.playback
        let has = p?.hasSong == true
        HStack(spacing: 8) {
            if let p, has {
                Button { store.openBig() } label: {
                    Cover(path: p.artwork, seed: p.album + p.artist, side: 30, corner: 5)
                }
                .buttonStyle(.plain)
                .help("Open the big player · ⌘P")
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        Button { if let c = store.current { store.navigate(c.albumRoute) } } label: {
                            Text(p.title).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(colors.ink).lineLimit(1)
                        }
                        .buttonStyle(.plain)
                        .layoutPriority(1)
                        ArtistLinks(names: store.playingArtists, font: .system(size: 10.5), color: colors.ink2)
                    }
                    SeekLine(held: $held, small: true)
                }
            } else {
                RoundedRectangle(cornerRadius: 6, style: .continuous).fill(colors.raised).frame(width: 30, height: 30)
                    .overlay { Image(systemName: "music.note").font(.system(size: 12)).foregroundStyle(colors.ink3) }
                Text("Needle").font(.system(size: 11.5, weight: .semibold)).foregroundStyle(colors.ink2)
                Spacer(minLength: 0)
            }
        }
        .padding(.leading, 4)
        .frame(height: 36)
        .contentShape(Rectangle())
        .contextMenu { if let c = store.current { SongMenu(tracks: [c], playing: true) } }
    }
}

/// The player's song: the cover (it opens the big player), the title (it opens the album), the
/// artists (each its own link) and album, and the seek line with both times and the badge.
struct NowScreen: View {
    private var store: Store { .shared }
    /// Smaller, for the title bar.
    var small = false
    @State private var held: Double?

    var body: some View {
        let colors = store.colors
        let side: CGFloat = small ? 22 : 40
        let p = store.playback
        let has = p?.hasSong == true
        // No box inside the bar: the cover, the song, and its seek line lie on the bar itself.
        HStack(spacing: 10) {
            if let p, has {
                Button { store.openBig() } label: { Cover(path: p.artwork, seed: p.album + p.artist, side: side, corner: small ? 4 : 6) }
                    .buttonStyle(.plain)
                    .help("Open the big player · ⌘P")
                VStack(alignment: .leading, spacing: 1) {
                    Button { if let c = store.current { store.navigate(c.albumRoute) } } label: {
                        Text(p.title).font(.system(size: small ? 11.5 : 13, weight: .semibold)).foregroundStyle(colors.ink).lineLimit(1)
                    }
                    .buttonStyle(.plain)
                    .help("Go to the album")
                    HStack(spacing: 0) {
                        // Each artist its own link.
                        ArtistLinks(names: store.playingArtists, font: .system(size: small ? 10.5 : 12), color: colors.ink2)
                        if !p.album.isEmpty {
                            Text(" — " + p.album).font(.system(size: small ? 10.5 : 12)).foregroundStyle(colors.ink2).lineLimit(1)
                        }
                    }
                    SeekLine(held: $held, small: small)
                }
            } else {
                RoundedRectangle(cornerRadius: 6, style: .continuous).fill(colors.raised).frame(width: side, height: side)
                    .overlay { Image(systemName: "music.note").foregroundStyle(colors.ink3) }
                VStack(alignment: .leading, spacing: 1) {
                    Text("Nothing playing").font(.system(size: small ? 12 : 13, weight: .semibold)).foregroundStyle(colors.ink2)
                    Text("Double-click a track to start.").font(.system(size: small ? 11 : 12)).foregroundStyle(colors.ink3)
                }
            }
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .contextMenu { if let c = store.current { SongMenu(tracks: [c], playing: true) } }
    }
}

/// A bar's seek line: the time played, the line (thicker under the pointer, a knob while held),
/// the time left, and the quality badge (the bars' polish, 2026-11-23).
struct SeekLine: View {
    private var store: Store { .shared }
    @Binding var held: Double?
    var small = false

    var body: some View {
        let colors = store.colors
        let p = store.playback
        let has = p?.hasSong == true
        let duration = max(p?.duration ?? 0, 0.01)
        // A song with no known length: no times, and nothing to drag (rule A9).
        let known = (p?.duration ?? 0) > 0
        HStack(spacing: 6) {
            if known {
                PlayTimes(held: held, duration: p?.duration ?? 0, apart: true, part: .played)
                    .frame(minWidth: 28, alignment: .leading)
            }
            PositionBar(held: $held, duration: duration, tint: colors.accent, area: small ? 8 : 10)
                .disabled(!has || !known)
                .overlay { LoopMarks(duration: duration) }
            if known {
                PlayTimes(held: held, duration: p?.duration ?? 0, apart: true, part: .left)
                    .frame(minWidth: 32, alignment: .trailing)
            }
            if has, let p, let format = store.playingFormat {
                QualityBadge(level: p.qualityLevel, format: format, detail: store.playingFormatDetail, small: true, kbps: p.bitrateKbps)
            }
        }
        .font(.system(size: small ? 9 : 10).monospacedDigit())
        .foregroundStyle(colors.ink3)
    }
}

/// The song's times on a player's screen: "0:12 / 3:22", or "0:12" and "-3:10" at its two ends
/// (`apart`). Only this, of the screen, follows the playhead.
private struct PlayTimes: View {
    private var store: Store { .shared }
    /// The place held while dragging (0 to 1), shown in place of the song's.
    let held: Double?
    let duration: Double
    let apart: Bool
    /// One of the two times only (a seek line's ends).
    var part: Part = .both
    enum Part { case both, played, left }

    var body: some View {
        let position = held.map { $0 * duration } ?? store.playhead.position
        if part == .played {
            Text(clock(store.playback?.hasSong == true ? position : 0))
        } else if part == .left {
            Text("-" + clock(store.playback?.hasSong == true ? max(0, duration - position) : 0))
        } else if apart {
            HStack {
                Text(clock(position))
                Spacer()
                Text("-" + clock(max(0, duration - position)))
            }
        } else {
            Text("\(clock(position)) / \(clock(duration))")
        }
    }
}

/// Where the song is, along a player's screen, to click or drag: the only part of the screen
/// that follows the playhead. Let go, it jumps there; the place held stays a moment, until
/// the player has caught up (a new drag in that moment keeps its own).
private struct PositionBar: View {
    private var store: Store { .shared }
    @Binding var held: Double?
    let duration: Double
    let tint: Color
    var track: Color = Color.primary.opacity(0.16)
    let area: CGFloat
    @State private var release: Task<Void, Never>?

    var body: some View {
        let position = held.map { $0 * duration } ?? store.playhead.position
        ThinBar(value: min(1, position / duration), tint: tint, label: "Position",
                spoken: { spokenTime($0 * duration, of: duration) }, track: track, area: area) { held = $0 } began: {
            release?.cancel()
            store.core.scrub(held: true)
        } ended: { fraction in
            store.seek(fraction * duration)
            store.core.scrub(held: false)
            release?.cancel()
            release = Task { try? await Task.sleep(for: .milliseconds(400)); if !Task.isCancelled { held = nil } }
        }
    }
}

/// A place in a song as VoiceOver says it: "1 minute, 12 seconds of 3 minutes, 22 seconds".
func spokenTime(_ seconds: Double, of whole: Double) -> String {
    let words = DateComponentsFormatter()
    words.unitsStyle = .full
    words.allowedUnits = whole >= 3600 ? [.hour, .minute, .second] : [.minute, .second]
    words.zeroFormattingBehavior = .dropLeading
    let say = { (s: Double) in words.string(from: max(0, s).rounded(.down)) ?? clock(s) }
    return "\(say(seconds)) of \(say(whole))"
}

/// The player's other things, in a menu: what plays and how, the A–B loop, the mini player,
/// and the sound tools.
struct MoreButton: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings
    /// The buttons in the bar now: the menu holds every other one, as on Windows.
    let shown: [String]

    var body: some View {
        // Looping only once the core loops (with only point A set, the next step is point B).
        let looping = store.playback?.loopStart != nil
        let hidden = PlayerButtons.all.filter { $0 != "play" && !shown.contains($0) }
        Menu {
            if let p = store.playback, p.hasSong, let c = store.playingTrack {
                Button(SignalPath.describe(p, c).0) { openSettings() }
                Divider()
            }
            ForEach(hidden, id: \.self) { item($0) }
        } label: {
            Image(systemName: "ellipsis").foregroundStyle(looping ? store.colors.accent : store.colors.ink2)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .accessibilityLabel("More")
        // A borderless menu draws its label in the tint, not the label's colour.
        .tint(looping ? store.colors.accent : store.colors.ink2)
        .fixedSize()
        .help("More")
        // The panes of buttons not in the bar open here.
        .popover(isPresented: Binding(get: { store.tool.map { hidden.contains($0) } ?? false },
                                      set: { if !$0, let t = store.tool, hidden.contains(t) { store.tool = nil } }),
                 arrowEdge: .top) {
            switch store.tool {
            case "sleep": SleepPane()
            case "speed": SpeedPane()
            default: SpeakersPicker().environment(store)
            }
        }
    }

    /// A button not in the bar, as a menu item that does what it does.
    @ViewBuilder
    private func item(_ name: String) -> some View {
        let playing = store.playback?.hasSong == true
        let repeatMode = store.playback?.repeat ?? "off"
        switch name {
        case "shuffle":
            if store.settings.shuffleStays {
                Button(store.shuffleOn ? "Turn Shuffle Off" : "Turn Shuffle On", systemImage: "shuffle") { store.shuffleButton() }
            } else {
                Button(store.route.isSongs ? "Shuffle This View" : "Shuffle Up Next", systemImage: "shuffle") { store.shuffleView() }
            }
        case "previous": Button("Previous", systemImage: "backward.fill") { store.previous() }
        case "next": Button("Next", systemImage: "forward.fill") { store.next() }
        case "repeat":
            Button(repeatMode == "off" ? "Repeat" : repeatMode == "all" ? "Repeating the Queue" : "Repeating This Song",
                   systemImage: repeatMode == "one" ? "repeat.1" : "repeat") { store.cycleRepeat() }
        case "favorite":
            if let c = store.current {
                Button(c.favorite ? "Remove from Favorites" : "Add to Favorites", systemImage: c.favorite ? "heart.fill" : "heart") {
                    store.toggleFavorite([c])
                }
            }
        case "lyrics": Button("Lyrics", systemImage: "quote.bubble") { panel(.lyrics) }
        case "queue": Button("Queue", systemImage: "list.bullet") { panel(.queue) }
        case "speakers":
            let speaker = store.settings.outputDevice?.hasPrefix("speaker") == true
            Button(speaker ? "Playing on Another Speaker…" : "Play on Another Speaker…", systemImage: "airplayaudio") { store.tool = "speakers" }
        case "volume":
            let muted = store.mutedVolume != nil || (store.playback?.volume ?? 1) <= 0.001
            Button(muted ? "Unmute" : "Mute", systemImage: muted ? "speaker.wave.2.fill" : "speaker.slash.fill") { store.toggleMute() }
        case "sleep":
            Button(store.sleep.map { "Sleep Timer · \(sleepClock($0.remaining)) left" } ?? "Sleep Timer…", systemImage: "moon") { store.tool = "sleep" }
        case "speed": Button("Speed and Pitch…", systemImage: "gauge.with.dots.needle.67percent") { store.tool = "speed" }
        case "loop":
            Button(store.playback?.loopStart != nil ? "Clear the A–B Loop" : store.loopStart != nil ? "Set Point B" : "A–B Loop: Set Point A",
                   systemImage: "arrow.left.and.right") { store.loopButton() }
                .disabled(!playing)
        case "sound": Button("Equalizer and Sound Tools", systemImage: "slider.vertical.3") { store.navigate(.sound) }
        case "mini": Button("Mini Player", systemImage: "pip") { openWindow(id: "mini") }
        default: EmptyView()
        }
    }

    /// Opens a side panel, or closes it when it is the one open.
    private func panel(_ panel: Store.Panel) {
        store.togglePanel(panel, animated: true)
    }
}

/// A thin line for a value from 0 to 1 (where a song is, the volume), thicker under the
/// pointer; click or drag along it to change it.
struct ThinBar: View {
    let value: Double
    var tint: Color
    /// Its name for VoiceOver, and the text of its value.
    var label = "Position"
    var spoken: ((Double) -> String)? = nil
    var track: Color = Color.primary.opacity(0.16)
    /// The height that takes clicks; the line is drawn in its middle.
    var area: CGFloat = 12
    let changed: (Double) -> Void
    var began: () -> Void = {}
    var ended: (Double) -> Void = { _ in }
    @State private var hover = false
    @State private var dragged: Double?
    @GestureState private var pressing = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        GeometryReader { geo in
            let fraction = min(1, max(0, dragged ?? value))
            ZStack(alignment: .leading) {
                Capsule().fill(track)
                Capsule().fill(tint).frame(width: geo.size.width * fraction)
            }
            .frame(height: hover || dragged != nil ? 5 : 3)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0)
                .updating($pressing) { _, state, _ in state = true }
                .onChanged { drag in
                    let next = min(1, max(0, drag.location.x / max(1, geo.size.width)))
                    if dragged == nil { began() }
                    dragged = next
                    changed(next)
                }
                .onEnded { _ in
                    if let last = dragged { ended(last) }
                    dragged = nil
                })
        }
        .frame(height: area)
        .opacity(enabled ? 1 : 0.5)
        .onHover { hover = $0 }
        .animation(Store.shared.motion ? .easeOut(duration: 0.12) : nil, value: hover)
        .onChange(of: pressing) { _, now in if !now { finish() } }
        .onDisappear { finish() }
        .accessibilityElement()
        .accessibilityLabel(label)
        .accessibilityValue(spoken?(value) ?? "\(Int((value * 100).rounded())) percent")
        .accessibilityAdjustableAction { direction in
            let step: Double
            switch direction {
            case .increment: step = 0.05
            case .decrement: step = -0.05
            @unknown default: return
            }
            let next = min(1, max(0, value + step))
            began()
            changed(next)
            ended(next)
        }
    }

    /// Ends a drag that did not end by itself.
    private func finish() {
        guard let last = dragged else { return }
        dragged = nil
        ended(last)
    }
}

/// Shuffle, previous, play or pause, next, and repeat.
struct Transport: View {
    private var store: Store { .shared }
    let play: CGFloat
    var compact = false
    var light = false
    /// The play button as a plain sign, with no circle (the player bar's).
    var bare = false
    /// The size of the signs, when not the usual.
    var icons: CGFloat?
    /// Clicks on Shuffle, for its bounce.
    @State private var shuffles = 0
    /// Clicks on Repeat, for its bounce: ⌘R changes it with no bounce.
    @State private var repeats = 0
    /// The last click on Play (see `playMorph`).
    @State private var playClicked = Date.distantPast

    var body: some View {
        let colors = store.colors
        let playing = store.playback?.playing == true
        let repeatMode = store.playback?.repeat ?? "off"
        HStack(spacing: bare ? (icons ?? 16) * 0.85 : compact ? 4 : 10) {
            if !compact {
                Button { shuffles += 1; store.shuffleButton() } label: { Image(systemName: "shuffle").lit(store.shuffleOn, colors.accent).bounce(on: shuffles) }
                    .help(store.shuffleHelp)
                    .accessibilityLabel("Shuffle")
                    .accessibilityValue(store.settings.shuffleStays ? (store.shuffleOn ? "On" : "Off") : "")
            }
            Button { store.previous() } label: { Image(systemName: "backward.fill") }
                .help("Previous · ⌘←")
                .accessibilityLabel("Previous")
            Button { playClicked = .now; store.toggle() } label: {
                if bare {
                    Image(systemName: playing ? "pause.fill" : "play.fill")
                        .font(.system(size: play * 0.7))
                        .frame(width: play, height: play)
                        .contentShape(Rectangle())
                        .contentTransition(playMorph(clicked: playClicked))
                } else {
                    Image(systemName: playing ? "pause.fill" : "play.fill")
                        .font(.system(size: play * 0.42, weight: .bold))
                        .frame(width: play, height: play)
                        .foregroundStyle(light ? .black : colors.canvas)
                        .background(light ? .white : colors.ink, in: Circle())
                        .contentTransition(playMorph(clicked: playClicked))
                }
            }
            .help(playing ? "Pause · Space" : "Play · Space")
            .accessibilityLabel(playing ? "Pause" : "Play")
            Button { store.next() } label: { Image(systemName: "forward.fill") }
                .help("Next · ⌘→")
                .accessibilityLabel("Next")
            if !compact {
                Button { repeats += 1; store.cycleRepeat() } label: {
                    Image(systemName: repeatMode == "one" ? "repeat.1" : "repeat")
                        .foregroundStyle(repeatMode == "off" ? (light ? .white.opacity(0.8) : colors.ink2) : colors.accent)
                        .bounce(on: repeats)
                }
                .help(repeatMode == "off" ? "Repeat is off" : repeatMode == "all" ? "Repeating the queue" : "Repeating this track")
                .accessibilityLabel("Repeat")
                .accessibilityValue(repeatMode == "off" ? "Off" : repeatMode == "all" ? "All" : "One")
            }
        }
        .buttonStyle(.borderless)
        .font(.system(size: icons ?? (bare ? 16 : compact ? 13 : 15)))
        .foregroundStyle(light ? .white : colors.ink)
    }
}

/// The seek bar. While it is held the music is silent and the bar only moves; letting go
/// jumps once to where it was left and plays on.
struct SeekBar: View {
    private var store: Store { .shared }
    var small = false
    var light = false
    /// The big player's, as the phone's: what has played in the accent, and under the bar the
    /// time played at the left, the time left at the right, and `format` in a small pill
    /// between them (Song format on).
    var foot = false
    var format: String? = nil
    /// The format's tooltip: what plays and how.
    var formatDetail: String? = nil
    /// The quality badge's level (the core's `quality_level`): with `format`, the badge.
    var level = ""
    @State private var held: Double?
    /// The song's loud and quiet shape (the big seek bar only), once measured.
    @State private var shape: [Float] = []
    /// How much of the shape is known (a stream's fills in as it loads; 1: whole), and when each
    /// bar became known (for the loading wave's rise, DESIGN part 22).
    @State private var knownUntil: Double = 1
    @State private var rises: [Double] = []
    /// Lets go of the place held a moment after a drag ends; a new drag cancels it, so its own
    /// place is not taken back.
    @State private var release: Task<Void, Never>?

    var body: some View {
        let p = store.playback
        let duration = max(p?.duration ?? 0, 0.01)
        let position = held ?? store.playhead.position
        Group {
            if foot {
                VStack(spacing: 2) {
                    line(p, position: position, duration: duration)
                    ZStack {
                        // A song with no known length shows no time (rule A9).
                        HStack {
                            if (p?.duration ?? 0) > 0 {
                                Text(clock(p?.hasSong == true ? position : 0))
                                Spacer()
                                Text("-" + clock(p?.hasSong == true ? max(0, duration - position) : 0))
                            } else {
                                Spacer()
                            }
                        }
                        // No words known: no badge (never an empty box).
                        if let format, !format.isEmpty, p?.hasSong == true {
                            QualityBadge(level: level, format: format, detail: formatDetail, light: true, kbps: p?.bitrateKbps)
                                .frame(maxWidth: 180)
                        }
                    }
                    .monospacedDigit()
                    .foregroundStyle(.white.opacity(0.62))
                }
            } else {
                HStack(spacing: 8) {
                    if !small {
                        Text(clock(p?.hasSong == true ? position : 0)).monospacedDigit().frame(width: 42, alignment: .trailing)
                    }
                    line(p, position: position, duration: duration)
                    if !small {
                        Text(clock(p?.duration ?? 0)).monospacedDigit().frame(width: 42, alignment: .leading)
                    }
                }
            }
        }
        .font(.needle(.caption))
        .foregroundStyle(light ? .white.opacity(0.8) : store.colors.ink3)
        .task(id: small ? nil : store.current?.id ?? store.playback?.current) {
            shape = []
            knownUntil = 1
            rises = []
            guard !small, let id = store.current?.id ?? store.playback?.current else { return }
            // A song with a file of its own: its shape, measured once.
            if let track = store.current, track.id == id, !track.streamed {
                let found = await Waveforms.heights(track.id, store: store)
                if !Task.isCancelled { shape = found }
                return
            }
            knownUntil = 0
            // A stream (a server's, a source's): its shape fills in as it loads (the core's
            // `waveform_shape`): the known part drawn, the rest in the waiting form; "waiting"
            // the waiting form; "none" (an outside player, Apple Music) the quiet form, kept.
            let core = store.core
            while !Task.isCancelled {
                let got = await Task.detached { try? core.waveformShape(id: id, count: 140) }.value
                guard let got, !Task.isCancelled else { return }
                switch got.state {
                case "known":
                    rises = LoadingShapeSeek.rises(rises, count: got.heights.count, from: knownUntil, to: 1, now: CACurrentMediaTime())
                    shape = got.heights
                    knownUntil = 1
                    return
                case "partial":
                    let n = Double(max(1, got.heights.count))
                    rises = LoadingShapeSeek.rises(rises, count: got.heights.count, from: knownUntil, to: got.knownUntil, now: CACurrentMediaTime())
                    shape = got.heights.enumerated().map { i, h in (Double(i) + 0.5) / n <= got.knownUntil ? max(h, 0.06) : LoadingShapeSeek.dot }
                    knownUntil = got.knownUntil
                case "none":
                    shape = []
                    knownUntil = 1
                    return
                default:
                    shape = []
                    knownUntil = 0
                }
                // While the sound downloads, about each 0.5 s (a repeat ask is cheap); else 2 s.
                try? await Task.sleep(for: .seconds(store.playback?.soundLoading == true ? 0.5 : 2))
            }
        }
    }

    /// Shape's waiting form: low even bars, until the song's own shape is known.
    private static let waiting = [Float](repeating: 0.14, count: 96)

    /// The bar itself, in the chosen style.
    private func line(_ p: MacPlayback?, position: Double, duration: Double) -> some View {
        let lit: Color = foot ? store.colors.accent : light ? .white : store.colors.accent
        return Group {
                // The big player's Shape bar before the song's shape is known: the style's own
                // quiet waiting form (low even bars), never another style, never the system's slider.
                let style = store.settings.seekStyle
                let heights = foot && shape.isEmpty ? Self.waiting : shape
                if !small, style != "shape", p?.hasSong == true {
                    // Wave, Line, or Thick (Settings › Appearance › Seek bar).
                    StyledSeekLine(style: style, fraction: min(position / duration, 1),
                                   moving: p?.playing == true && held == nil && store.motion,
                                   lit: lit,
                                   dim: light ? .white.opacity(0.28) : store.colors.ink3.opacity(0.45))
                        .frame(height: 30)
                        .contentShape(Rectangle())
                        .overlay {
                            GeometryReader { geo in
                                Color.clear.contentShape(Rectangle())
                                    .gesture(DragGesture(minimumDistance: 0)
                                        .onChanged { value in
                                            release?.cancel()
                                            if held == nil { store.core.scrub(held: true) }
                                            held = min(max(0, value.location.x / max(geo.size.width, 1)), 1) * duration
                                        }
                                        .onEnded { _ in scrubbing(false) })
                            }
                        }
                        .accessibilityRepresentation { slider(position: position, duration: duration) }
                } else if !small, !heights.isEmpty, p?.hasSong == true {
                    // The shape, with the loading wave over its dots while the sound downloads.
                    LoadingShapeSeek(heights: heights, knownUntil: shape.isEmpty ? 0 : knownUntil,
                                     loading: p?.soundLoading == true && (shape.isEmpty || knownUntil < 1),
                                     rises: rises, fraction: min(position / duration, 1),
                                     lit: lit,
                                     dim: light ? .white.opacity(0.28) : store.colors.ink3.opacity(0.45)) { place in
                        if let place {
                            release?.cancel()
                            if held == nil { store.core.scrub(held: true) }
                            held = place * duration
                        } else {
                            scrubbing(false)
                        }
                    }
                    .frame(height: 30)
                    .accessibilityRepresentation { slider(position: position, duration: duration) }
                } else {
                    slider(position: position, duration: duration)
                        .controlSize(small ? .mini : .small)
                        .disabled(p?.hasSong != true)
                }
            }
            .overlay { LoopMarks(duration: duration) }
    }

    private func slider(position: Double, duration: Double) -> some View {
        Slider(value: Binding(get: { min(position, duration) }, set: { release?.cancel(); held = $0 }), in: 0...duration, onEditingChanged: { editing in
            if editing { release?.cancel(); store.core.scrub(held: true) } else { scrubbing(false) }
        })
        .accessibilityLabel("Position")
        .accessibilityValue(spokenTime(position, of: duration))
    }

    /// Let go: jumps once to where it was left and plays on.
    private func scrubbing(_ on: Bool) {
        if let to = held { store.seek(to) }
        store.core.scrub(held: false)
        release?.cancel()
        release = Task {
            try? await Task.sleep(for: .milliseconds(500))
            if !Task.isCancelled { held = nil }
        }
    }
}

/// The A–B loop's stretch, over the seek bar.
private struct LoopMarks: View {
    private var store: Store { .shared }
    let duration: Double

    var body: some View {
        GeometryReader { geo in
            if let p = store.playback, let a = p.loopStart, let b = p.loopEnd {
                let x = geo.size.width * a / duration, w = geo.size.width * (b - a) / duration
                Capsule().fill(store.colors.accent.opacity(0.35)).frame(width: max(2, w), height: 4)
                    .position(x: x + w / 2, y: geo.size.height / 2)
            } else if let a = store.loopStart {
                Capsule().fill(store.colors.accent).frame(width: 2, height: 10)
                    .position(x: geo.size.width * a / duration, y: geo.size.height / 2)
            }
        }
        .allowsHitTesting(false)
    }
}

/// What plays and how: "FLAC 24/96 → 48 kHz"; it opens Settings › Playback.
struct SignalPath: View {
    private var store: Store { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        if let p = store.playback, p.hasSong, let c = store.playingTrack {
            let (short, detail) = path(p, c)
            Button { openSettings() } label: {
                Label(short, systemImage: "waveform.path")
                    .font(.needle(.caption))
                    .lineLimit(1)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(store.colors.raised.opacity(0.8), in: Capsule())
            }
            .buttonStyle(.plain)
            .foregroundStyle(store.colors.ink2)
            .help(detail)
        }
    }

    private func path(_ p: MacPlayback, _ c: Track) -> (String, String) { Self.describe(p, c) }

    /// What plays and how, short ("FLAC 24/96 → 48 kHz") and in full.
    static func describe(_ p: MacPlayback, _ c: Track) -> (String, String) {
        let source = c.quality
        guard p.outputRate > 0 else { return (source, "\(source) · the output opens when playback starts") }
        let k = Double(p.outputRate) / 1000
        let rate = k.rounded() == k ? "\(Int(k)) kHz" : String(format: "%.1f kHz", k)
        let resampled = c.sampleRate != Int(p.outputRate)
        let gain = p.replayGain ? "ReplayGain and volume" : "volume"
        return ("\(source) → \(rate)", "\(source) →\(resampled ? " resampled →" : "") \(gain) → Core Audio at \(rate) → \(p.output)")
    }
}

struct LoopButton: View {
    private var store: Store { .shared }

    var body: some View {
        let looping = store.playback?.loopStart != nil
        Button { store.loopButton() } label: {
            Image(systemName: "repeat.circle")
                .foregroundStyle(looping || store.loopStart != nil ? store.colors.accent : store.colors.ink2)
        }
        .buttonStyle(.borderless)
        .disabled(store.playback?.hasSong != true)
        .help(looping ? "A–B loop on · click to clear" : store.loopStart != nil ? "Point A set · click again to set B and start looping" : "A–B loop · click to set point A")
        .accessibilityLabel(looping ? "Clear the A–B loop" : store.loopStart != nil ? "Set point B" : "Set point A")
    }
}

/// Mute and the volume slider.
struct VolumeControl: View {
    private var store: Store { .shared }
    let width: CGFloat
    var light = false

    var body: some View {
        let volume = store.playback?.volume ?? 0.65
        HStack(spacing: 4) {
            Button { store.toggleMute() } label: {
                Image(systemName: volume <= 0.001 ? "speaker.slash.fill" : volume < 0.5 ? "speaker.wave.1.fill" : "speaker.wave.3.fill")
                    .frame(width: 18)
            }
            .buttonStyle(.borderless)
            .help("Mute")
            .accessibilityLabel(volume <= 0.001 ? "Unmute" : "Mute")
            if width > 0 {
                ThinBar(value: Double(volume), tint: light ? .white : store.colors.ink2, label: "Volume",
                        track: light ? .white.opacity(0.25) : Color.primary.opacity(0.16)) { store.setVolume(Float($0)) }
                    .frame(width: width)
            }
        }
        .foregroundStyle(light ? .white : store.colors.ink2)
        // The wheel over the volume changes it.
        .background { VolumeArea(overCover: light) }
    }
}

/// A volume control's place, as a view of its own in the window (the title bar's included),
/// so the wheel finds it wherever it is.
private struct VolumeArea: NSViewRepresentable {
    /// The big player's (or the mini player's) own, over the cover.
    let overCover: Bool

    func makeNSView(context: Context) -> Area {
        let view = Area()
        view.overCover = overCover
        VolumeWheel.views.add(view)
        return view
    }

    func updateNSView(_ view: Area, context: Context) { view.overCover = overCover }

    static func dismantleNSView(_ view: Area, coordinator: ()) {
        VolumeWheel.views.remove(view)
    }

    final class Area: NSView {
        var overCover = false
    }
}

/// Where the volume controls are, so the scroll wheel over them changes the volume
/// (see `Keys`).
@MainActor
enum VolumeWheel {
    static let views = NSHashTable<NSView>.weakObjects()
    /// Part of a step from a touchpad, kept until it makes a whole one.
    static var partial: CGFloat = 0

    /// Whether `event` is over a volume control; it then changes the volume.
    static func handle(_ event: NSEvent, store: Store) -> Bool {
        guard let window = event.window else { return false }
        let over = views.allObjects.contains { view in
            // Under the big player, the bar's own volume is hidden by it.
            let covered = (store.big || store.immersive) && !((view as? VolumeArea.Area)?.overCover ?? false)
            return !covered && view.window === window && !view.isHiddenOrHasHiddenAncestor
                && view.bounds.insetBy(dx: -4, dy: -6).contains(view.convert(event.locationInWindow, from: nil))
        }
        guard over else { return false }
        var steps: CGFloat
        if event.hasPreciseScrollingDeltas {
            partial += event.scrollingDeltaY / 40
            steps = partial.rounded(.towardZero)
            partial -= steps
        } else {
            steps = event.scrollingDeltaY > 0 ? 1 : event.scrollingDeltaY < 0 ? -1 : 0
        }
        if event.isDirectionInvertedFromDevice { steps = -steps }
        if steps != 0 { store.nudgeVolume(Float(steps) * 0.05) }
        return true
    }
}

/// Opens the equalizer and sound tools (lit while any is on).
struct SoundButton: View {
    private var store: Store { .shared }

    var body: some View {
        // Lit from the store, which follows each change of the sound settings at once.
        Button { store.navigate(.sound) } label: {
            Image(systemName: "slider.vertical.3").foregroundStyle(store.soundOn ? store.colors.accent : store.colors.ink2)
        }
        .buttonStyle(.borderless)
        .help("Equalizer and sound tools")
        .accessibilityLabel("Equalizer and sound tools")
    }
}

/// Opens and closes a tab of the side panel.
struct PanelButton: View {
    private var store: Store { .shared }
    let panel: Store.Panel
    let icon: String
    let help: String

    var body: some View {
        let open = store.settings.showInspector && store.panel == panel
        Button {
            store.togglePanel(panel, animated: true)
        } label: {
            Image(systemName: icon).foregroundStyle(open ? store.colors.accent : store.colors.ink2)
        }
        .buttonStyle(.borderless)
        .help(help)
        .accessibilityLabel(help.components(separatedBy: " · ").first ?? help)
    }
}

/// The queue's button; songs dropped on it join the queue.
struct QueueButton: View {
    private var store: Store { .shared }

    var body: some View {
        PanelButton(panel: .queue, icon: "list.bullet", help: "Queue · ⌘J")
            .dropTarget(Circle(), outset: 6) { ids in
                store.enqueue(ids)
                return true
            }
    }
}

struct MiniButton: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button { openWindow(id: "mini") } label: { Image(systemName: "pip").foregroundStyle(store.colors.ink2) }
            .buttonStyle(.borderless)
            .help("Mini player · ⌥⌘M")
            .accessibilityLabel("Mini player")
    }
}

/// Play on this Mac or on speakers on the network (Chromecast, AirPlay, DLNA), one or several.
struct SpeakersButton: View {
    private var store: Store { .shared }
    @State private var open = false

    var body: some View {
        let speaker = store.settings.outputDevice?.hasPrefix("speaker") == true
        Button { open.toggle() } label: {
            Image(systemName: "airplayaudio").foregroundStyle(speaker ? store.colors.accent : store.colors.ink2)
        }
        .buttonStyle(.borderless)
        .help(speaker ? "Playing on another speaker" : "Play on another speaker")
        .accessibilityLabel("Play on another speaker")
        .popover(isPresented: $open, arrowEdge: .top) { SpeakersPicker().environment(store) }
    }
}

struct SpeakersPicker: View {
    private var store: Store { .shared }
    @Environment(\.dismiss) private var dismiss
    @State private var found: [Speaker]?
    @State private var picking = false
    @State private var chosen: Set<Speaker> = []
    @State private var thisMac = true

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(picking ? "Play together on" : "Play on").font(.needle(.headline))
            if picking {
                Toggle("This Mac", isOn: $thisMac)
                ForEach(found ?? [], id: \.id) { s in
                    Toggle("\(s.name) · \(s.label)", isOn: Binding(get: { chosen.contains(s) }, set: { if $0 { chosen.insert(s) } else { chosen.remove(s) } }))
                }
                if found == nil { ProgressView("Looking for speakers…").controlSize(.small) }
                HStack {
                    Button("Back") { picking = false }
                    Spacer()
                    Button("Play on These \(chosen.count + (thisMac ? 1 : 0))") { playOn(Array(chosen), thisMac) }
                        .disabled(chosen.count + (thisMac ? 1 : 0) < 2)
                        .buttonStyle(.borderedProminent)
                }
            } else {
                row("This Mac", on: store.settings.outputDevice.map { !$0.hasPrefix("speaker") } ?? true) { playOn([], true) }
                ForEach(found ?? [], id: \.id) { s in
                    row("\(s.name) · \(s.label)", on: store.settings.outputDevice?.contains(s.address) == true) { playOn([s], false) }
                }
                if found == nil {
                    ProgressView("Looking for speakers…").controlSize(.small)
                } else if found?.isEmpty == true {
                    Text("No speakers answered. Needle looks for Chromecast, AirPlay, and DLNA speakers on this network.")
                        .font(.needle(.caption)).foregroundStyle(.secondary).frame(width: 260, alignment: .leading)
                }
                Divider()
                Button("Play on Several at Once…") { picking = true }.buttonStyle(.borderless)
            }
        }
        .padding(14)
        .frame(minWidth: 280, alignment: .leading)
        .task {
            let json = await Task.detached { [core = store.core] in core.findSpeakersJson() }.value
            found = JSON.decode([Speaker].self, json, plain: true) ?? []
        }
    }

    private func row(_ name: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                Image(systemName: "hifispeaker").frame(width: 18)
                Text(name)
                Spacer()
                if on { Image(systemName: "checkmark").foregroundStyle(store.colors.accent) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.vertical, 3)
    }

    private func playOn(_ speakers: [Speaker], _ thisMac: Bool) {
        let json: String? = speakers.isEmpty ? nil : String(decoding: (try? JSONEncoder().encode(speakers)) ?? Data(), as: UTF8.self)
        Task {
            if let name = await store.ask({ try $0.playOn(speakers: json, thisComputer: thisMac) }) {
                store.reloadSettings()
                store.notify(speakers.isEmpty ? "Playing on this Mac." : "Playing on \(name). It may take a few seconds to start.")
            }
        }
        dismiss()
    }
}

/// The title bar player's tools (the buttons chosen after the song, the volume last), in one
/// glass pill of their own beside the player.
struct TopTools: View {
    private var store: Store { .shared }

    var body: some View {
        let shown = PlayerButtons.chosen(store.settings.playerButtons).filter { $0 != "speakers" }
        let (_, after) = PlayerButtons.split(shown)
        // The volume at the pill's end.
        let ordered = after.filter { $0 != "volume" } + (after.contains("volume") ? ["volume"] : [])
        HStack(spacing: 14) {
            ForEach(ordered.filter { $0 != "volume" }, id: \.self) { PlayerButton(name: $0, play: 24) }
            if shown.count < PlayerButtons.all.count { MoreButton(shown: shown) }
            if ordered.contains("volume") { PlayerButton(name: "volume", play: 24, volumeWidth: 60) }
        }
        .font(.system(size: 13))
        .fixedSize()
        .padding(.horizontal, 14)
    }
}
