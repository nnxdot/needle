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
                NowScreen()
                    .frame(maxWidth: .infinity)
                HStack(spacing: narrow ? 10 : 14) {
                    ForEach(after, id: \.self) { PlayerButton(name: $0, volumeWidth: wide ? 64 : 0) }
                    if shown.count < PlayerButtons.all.count { MoreButton(shown: shown) }
                }
                .font(.system(size: 14))
                .fixedSize()
            }
            .padding(.leading, narrow ? 16 : 22)
            .padding(.trailing, narrow ? 14 : 20)
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .frame(height: 56)
        .frame(maxWidth: 820)
        .pane(Capsule(), interactive: true, tinted: true, id: "player", in: space)
    }
}

/// The player in the title bar, after Apple Music's: the controls, then a small screen sunk
/// into the glass with the song in its middle and where it is along its foot, then the panels
/// and the volume.
struct TopPlayer: View {
    private var store: Store { .shared }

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
            HStack(spacing: 14) {
                ForEach(after, id: \.self) { PlayerButton(name: $0, play: 24, volumeWidth: 60) }
                if shown.count < PlayerButtons.all.count { MoreButton(shown: shown) }
            }
            .font(.system(size: 13))
            .fixedSize()
        }
        .padding(.leading, 12)
        .padding(.trailing, 14)
    }

    /// The screen's width, fixed.
    static let screen: CGFloat = 300
    /// About the whole player's width, for the window's least width.
    static let width: CGFloat = 700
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
                buttons
                    .frame(height: Self.height)
                    .pane(Capsule(), interactive: true, id: "buttons", in: glass)
                TopPlayer()
                    .frame(height: Self.height)
                    .pane(Capsule(), interactive: true, tinted: true, id: "player", in: glass)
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
            SidebarButton()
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

/// The title bar player's screen: a panel a little sunk into the glass, the cover at its left
/// (it opens the big player), the song and "artist — album" in its middle (they open the
/// album and the artist), and where the song is along its foot, to click or drag; the times
/// show at its ends while the pointer is over it.
struct TopScreen: View {
    private var store: Store { .shared }
    @State private var held: Double?
    @State private var hover = false

    var body: some View {
        let colors = store.colors
        let p = store.playback
        let has = p?.hasSong == true
        let duration = max(p?.duration ?? 0, 0.01)
        let shape = RoundedRectangle(cornerRadius: Radius.small, style: .continuous)
        HStack(spacing: 0) {
            Group {
                if let p, has {
                    Button { store.openBig() } label: {
                        Cover(path: p.artwork, seed: p.album + p.artist, side: 30, corner: 5)
                    }
                    .buttonStyle(.plain)
                    .help("Open the big player · ⌘P")
                } else {
                    RoundedRectangle(cornerRadius: 6, style: .continuous).fill(colors.raised).frame(width: 30, height: 30)
                        .overlay { Image(systemName: "music.note").font(.system(size: 12)).foregroundStyle(colors.ink3) }
                }
            }
            .padding(.leading, 4)
            ZStack {
                VStack(spacing: 0) {
                    if let p, has {
                        Button { if let c = store.current { store.navigate(c.albumRoute) } } label: {
                            Text(p.title).font(.system(size: 11.5, weight: .semibold)).foregroundStyle(colors.ink).lineLimit(1)
                        }
                        .buttonStyle(.plain)
                        Button { store.navigate(.artist(store.current?.artist ?? p.artist)) } label: {
                            Text([p.artist, p.album].filter { !$0.isEmpty }.joined(separator: " — "))
                                .font(.system(size: 10.5)).foregroundStyle(colors.ink2).lineLimit(1)
                        }
                        .buttonStyle(.plain)
                    } else {
                        Text("Needle").font(.system(size: 11.5, weight: .semibold)).foregroundStyle(colors.ink2)
                    }
                }
                // Room for the times kept while a song plays, so the title never moves or cuts
                // shorter under the pointer: only the times fade in.
                .padding(.horizontal, has ? 40 : 8)
                if hover, let p, has {
                    PlayTimes(held: held, duration: p.duration, apart: true)
                    .font(.system(size: 9.5, weight: .medium).monospacedDigit())
                    .foregroundStyle(colors.ink3)
                    .padding(.horizontal, 8)
                    .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity)
        }
        .frame(height: 36)
        .background(colors.ink.opacity(colors.dark ? 0.07 : 0.05), in: shape)
        .overlay(shape.strokeBorder(colors.ink.opacity(0.07), lineWidth: 0.5))
        // Where the song is, along the screen's foot.
        .overlay(alignment: .bottom) {
            PositionBar(held: $held, duration: duration, tint: colors.ink.opacity(0.7), track: .clear, area: 6)
            .disabled(!has)
            .overlay { LoopMarks(duration: duration) }
            // Under the words, not the cover.
            .padding(.leading, 40)
            .padding(.trailing, 8)
        }
        .clipShape(shape)
        .contentShape(shape)
        // Only an opacity fade (the times), so it stays with Reduce motion too.
        .onHover { h in withAnimation(.easeOut(duration: 0.15)) { hover = h } }
        .contextMenu { if let c = store.current { SongMenu(tracks: [c], playing: true) } }
    }
}

/// The player's small screen: the cover (it opens the big player), the title (it opens the
/// album) and artist, and along its foot a thin line for where the song is; click or drag the
/// line to move. The times show while the pointer is over it.
struct NowScreen: View {
    private var store: Store { .shared }
    /// Smaller, for the title bar.
    var small = false
    @State private var held: Double?
    @State private var hover = false

    var body: some View {
        let colors = store.colors
        let side: CGFloat = small ? 22 : 34
        let p = store.playback
        let has = p?.hasSong == true
        let duration = max(p?.duration ?? 0, 0.01)
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if let p, has {
                    Button { store.openBig() } label: { Cover(path: p.artwork, seed: p.album + p.artist, side: side, corner: small ? 4 : 5) }
                        .buttonStyle(.plain)
                        .help("Open the big player · ⌘P")
                    VStack(alignment: .leading, spacing: small ? 0 : 1) {
                        HStack(spacing: 8) {
                            Button { if let c = store.current { store.navigate(c.albumRoute) } } label: {
                                Text(p.title).font(.system(size: small ? 11.5 : 13, weight: .semibold)).foregroundStyle(colors.ink).lineLimit(1)
                            }
                            .buttonStyle(.plain)
                            Spacer(minLength: 0)
                            if hover {
                                PlayTimes(held: held, duration: p.duration, apart: false)
                                    .font(.system(size: small ? 9 : 10).monospacedDigit())
                                    .foregroundStyle(colors.ink3)
                                    .fixedSize()
                            }
                        }
                        Button { store.navigate(.artist(store.current?.artist ?? p.artist)) } label: {
                            Text([p.artist, p.album].filter { !$0.isEmpty }.joined(separator: " — "))
                                .font(.system(size: small ? 10.5 : 12))
                                .foregroundStyle(colors.ink2)
                                .lineLimit(1)
                        }
                        .buttonStyle(.plain)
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
            // In the title bar it takes only the height its words need: the bar is low.
            .frame(height: small ? nil : 38)
            PositionBar(held: $held, duration: duration, tint: colors.accent, area: small ? 4 : 10)
            .disabled(!has)
            .overlay { LoopMarks(duration: duration) }
        }
        .contentShape(Rectangle())
        .onHover { hover = $0 }
        .contextMenu { if let c = store.current { SongMenu(tracks: [c], playing: true) } }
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

    var body: some View {
        let position = held.map { $0 * duration } ?? store.playhead.position
        if apart {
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
            if let p = store.playback, p.hasSong, let c = store.current {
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
    @State private var held: Double?
    /// The song's loud and quiet shape (the big seek bar only), once measured.
    @State private var shape: [Float] = []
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
                        HStack {
                            Text(clock(p?.hasSong == true ? position : 0))
                            Spacer()
                            Text("-" + clock(p?.hasSong == true ? max(0, duration - position) : 0))
                        }
                        if let format, p?.hasSong == true {
                            Text(format)
                                .font(.system(size: 10.5, weight: .semibold))
                                .lineLimit(1)
                                .padding(.horizontal, 7)
                                .padding(.vertical, 1.5)
                                .overlay(Capsule().strokeBorder(.white.opacity(0.42), lineWidth: 1))
                                .frame(maxWidth: 180)
                                .help(formatDetail ?? format)
                                .accessibilityLabel("Format, \(format)")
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
        .task(id: small ? nil : store.current?.id) {
            shape = []
            guard !small, let track = store.current else { return }
            while !Task.isCancelled {
                let found = await Waveforms.heights(track.id, store: store)
                if !found.isEmpty {
                    if !Task.isCancelled { shape = found }
                    return
                }
                // A server song's shape is measured once its whole file is here: the plain
                // slider until then, asked again every 10 s.
                guard track.streamed else { return }
                try? await Task.sleep(for: .seconds(10))
            }
        }
    }

    /// The bar itself, in the chosen style.
    private func line(_ p: MacPlayback?, position: Double, duration: Double) -> some View {
        let lit: Color = foot ? store.colors.accent : light ? .white : store.colors.accent
        return Group {
                // The big player's Shape bar before the song's shape is measured: its own Line, not the
                // system's slider.
                let style = foot && store.settings.seekStyle == "shape" && shape.isEmpty ? "line" : store.settings.seekStyle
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
                } else if !small, !shape.isEmpty, p?.hasSong == true {
                    WaveformSeek(heights: shape, fraction: min(position / duration, 1),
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
        if let p = store.playback, p.hasSong, let c = store.current {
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
