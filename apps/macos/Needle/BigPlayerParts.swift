import SwiftUI

// The big player's parts, as the phone's player has them (apps/ios NowPlaying.swift): Play's six
// styles and the main buttons, the round glass buttons, the pill of tools, the lyric line, and
// More. The Mac's own code inside them: its seek bar, volume, sleep timer, speakers, speed and
// pitch, stars, heart, and the looks.

/// Play's six styles (Settings › Appearance › Buttons), with the phone's names, order, and
/// values (its `control_style`). The Mac keeps the choice in its own defaults: the core's
/// desktop settings have no key for it. An unknown value is Accent, as the first time.
enum PlayStyle: String, CaseIterable {
    case accent, glass, wide, ring, square, trio

    static let key = "player-play-style"
    static func of(_ saved: String) -> PlayStyle { PlayStyle(rawValue: saved) ?? .accent }

    var name: String {
        switch self {
        case .accent: "Accent"
        case .glass: "Glass"
        case .wide: "Wide"
        case .ring: "Ring"
        case .square: "Soft square"
        case .trio: "Trio"
        }
    }
}

/// "Song format" (Settings › Appearance): the song's format in a small pill between the times
/// under the seek bar; on at first, as on the phone.
enum SongFormat {
    static let key = "player-song-format"
}

extension PlayerButtons {
    /// The big player's main row: Shuffle, Previous, Play, Next, and Repeat in the order of
    /// Settings › Player buttons. One not in that list goes where the big player always had it
    /// (Shuffle and Repeat at the two ends, Previous and Next beside Play), so none is lost.
    static func mainRow(_ list: [String]) -> [String] {
        var row = chosen(list).filter { ["shuffle", "previous", "play", "next", "repeat"].contains($0) }
        if !row.contains("previous") { row.insert("previous", at: row.firstIndex(of: "play") ?? 0) }
        if !row.contains("next") { row.insert("next", at: (row.firstIndex(of: "play") ?? row.count - 1) + 1) }
        if !row.contains("shuffle") { row.insert("shuffle", at: 0) }
        if !row.contains("repeat") { row.append("repeat") }
        return row
    }
}

// MARK: - Glass

extension View {
    /// The big player's glass over the cover's colours: Needle's glass (Liquid Glass on macOS 26,
    /// a thin material before), with the cover's faint colour and a little dark in it, so white
    /// signs read on a bright cover too; a dark fill with the Plain background.
    @MainActor @ViewBuilder
    func playerGlass<S: Shape>(_ shape: S, interactive: Bool = false) -> some View {
        let store = Store.shared
        if store.liquidGlass {
            if #available(macOS 26, *) {
                let tint = (store.paneTint ?? .black).opacity(0.5)
                glassEffect(interactive ? Glass.regular.tint(tint).interactive() : Glass.regular.tint(tint), in: shape)
            } else {
                background(.black.opacity(0.22), in: shape).background(.ultraThinMaterial, in: shape)
            }
        } else {
            background(.black.opacity(0.42), in: shape)
        }
    }
}

/// A press on a sign of the player: a little smaller while held (not with Reduce motion), and
/// a little brighter under the pointer.
struct PlayerPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        PressBody(configuration: configuration)
    }

    private struct PressBody: View {
        let configuration: Configuration
        @State private var hover = false

        var body: some View {
            let motion = Store.shared.motion
            configuration.label
                .brightness(hover ? 0.08 : 0)
                .scaleEffect(configuration.isPressed && motion ? 0.92 : 1)
                .animation(motion ? .easeOut(duration: 0.12) : nil, value: configuration.isPressed)
                .onHover { hover = $0 }
        }
    }
}

/// A round button of glass at the player's top (36): its sign white, or in the accent while on.
struct RoundGlass: View {
    private var store: Store { .shared }
    let symbol: String
    let label: String
    var help: String?
    var on = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(on ? store.colors.accent : .white)
                .frame(width: 36, height: 36)
                .playerGlass(Circle(), interactive: true)
                .contentShape(Circle())
        }
        .buttonStyle(PlayerPress())
        .contentShape(.focusEffect, Circle())
        .help(help ?? label)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

// MARK: - The main buttons

/// The main buttons in the user's order: plain signs with no circles; Shuffle and Repeat, when
/// on, in the accent with a small dot under them; Play in the chosen style.
struct MainButtons: View {
    private var store: Store { .shared }
    let order: [String]
    /// The layout's size: 1 in a roomy window, less in a short one.
    var scale: CGFloat = 1
    @AppStorage(PlayStyle.key) private var saved = PlayStyle.accent.rawValue
    @State private var shuffles = 0
    @State private var repeats = 0
    /// The last click on Play: only a click morphs its sign (see `playMorph`).
    @State private var playClicked = Date.distantPast

    var body: some View {
        let style = PlayStyle.of(saved)
        let i = order.firstIndex(of: "play") ?? 0
        // Trio: Play and the button at each side of it, in one glass pill.
        let trio = style == .trio ? Array(order[max(0, i - 1)...min(order.count - 1, i + 1)]) : []
        HStack(spacing: 0) {
            ForEach(Array(order.enumerated()), id: \.element) { k, name in
                if trio.contains(name) {
                    if name == trio.first {
                        if k > 0 { Spacer(minLength: 0) }
                        trioPill(trio)
                    }
                } else {
                    if k > 0 { Spacer(minLength: 0) }
                    button(name, style: style)
                }
            }
        }
        .padding(.horizontal, order.count <= 3 ? 30 * scale : -6 * scale)
    }

    private func trioPill(_ names: [String]) -> some View {
        HStack(spacing: 4 * scale) {
            ForEach(names, id: \.self) { name in
                if name == "play" { play(.trio) } else { button(name, style: .trio).frame(width: 50 * scale) }
            }
        }
        .padding(.horizontal, 4 * scale)
        .frame(height: 60 * scale)
        .playerGlass(Capsule())
    }

    @ViewBuilder
    private func button(_ name: String, style: PlayStyle) -> some View {
        let repeatMode = store.playback?.repeat ?? "off"
        switch name {
        case "previous":
            icon("backward.fill", big: true) { store.previous() }
                .help("Previous · ⌘←")
                .accessibilityLabel("Previous")
        case "next":
            icon("forward.fill", big: true) { store.next() }
                .help("Next · ⌘→")
                .accessibilityLabel("Next")
        case "shuffle":
            icon("shuffle", big: false, on: store.shuffleOn, bounce: shuffles) { shuffles += 1; store.shuffleButton() }
                .help(store.shuffleHelp)
                .accessibilityLabel("Shuffle")
                .accessibilityValue(store.settings.shuffleStays ? (store.shuffleOn ? "On" : "Off") : "")
        case "repeat":
            icon(repeatMode == "one" ? "repeat.1" : "repeat", big: false, on: repeatMode != "off", bounce: repeats) { repeats += 1; store.cycleRepeat() }
                .help(repeatMode == "off" ? "Repeat is off · ⌘R" : repeatMode == "all" ? "Repeating the queue · ⌘R" : "Repeating this track · ⌘R")
                .accessibilityLabel("Repeat")
                .accessibilityValue(repeatMode == "off" ? "Off" : repeatMode == "all" ? "All" : "One")
        default:
            play(style)
        }
    }

    /// A plain sign: large for Back and Next, small (a little dim) for Shuffle and Repeat.
    private func icon(_ symbol: String, big: Bool, on: Bool = false, bounce: Int = 0, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: (big ? 28 : 17) * scale, weight: big ? .regular : .semibold))
                .foregroundStyle(on ? store.colors.accent : .white.opacity(big ? 1 : 0.66))
                .bounce(on: bounce)
                .frame(width: 48 * scale, height: 48 * scale)
                .overlay(alignment: .bottom) {
                    if on { Circle().fill(store.colors.accent).frame(width: 4, height: 4).padding(.bottom, 4 * scale) }
                }
                .contentShape(Circle())
        }
        .buttonStyle(PlayerPress())
        .contentShape(.focusEffect, Circle())
    }

    /// Play in the chosen style; only its shape changes, the press and the names stay.
    private func play(_ style: PlayStyle) -> some View {
        let playing = store.playback?.playing == true
        let colors = store.colors
        let side = 66 * scale
        return Button { playClicked = .now; store.toggle() } label: {
            Image(systemName: playing ? "pause.fill" : "play.fill")
                .font(.system(size: (style == .trio ? 21 : 26) * scale, weight: .semibold))
                .contentTransition(playMorph(clicked: playClicked))
                .foregroundStyle(style == .glass ? Color.white : style == .ring ? colors.accent : colors.accentInk)
                .frame(width: style == .wide ? 104 * scale : style == .trio ? 60 * scale : side,
                       height: style == .wide ? 60 * scale : style == .trio ? 46 * scale : side)
                .background { playShape(style) }
                .contentShape(Rectangle())
        }
        .buttonStyle(PlayerPress())
        .contentShape(.focusEffect, focusShape(style))
        .help(playing ? "Pause · Space" : "Play · Space")
        .accessibilityLabel(playing ? "Pause" : "Play")
    }

    private func focusShape(_ style: PlayStyle) -> AnyShape {
        switch style {
        case .wide, .trio: AnyShape(Capsule())
        case .square: AnyShape(RoundedRectangle(cornerRadius: 22 * scale, style: .continuous))
        default: AnyShape(Circle())
        }
    }

    @ViewBuilder
    private func playShape(_ style: PlayStyle) -> some View {
        let accent = store.colors.accent
        switch style {
        case .accent:
            Circle().fill(accent).shadow(color: .black.opacity(0.28), radius: 12, y: 8)
        case .glass:
            Circle().fill(.clear).playerGlass(Circle(), interactive: true)
        case .wide, .trio:
            Capsule().fill(accent).shadow(color: .black.opacity(style == .trio ? 0 : 0.28), radius: 12, y: 8)
        case .ring:
            Circle().strokeBorder(accent, lineWidth: 2.5)
        case .square:
            RoundedRectangle(cornerRadius: 22 * scale, style: .continuous).fill(accent).shadow(color: .black.opacity(0.28), radius: 12, y: 8)
        }
    }
}

// MARK: - The pill of tools

/// The pill of tools: ONE glass pill, icons with no names (Lyrics, Up next, Play on, Sleep
/// timer, More), a thin line, and the volume. A tool that is on or open is in the accent.
struct ToolsPill: View {
    private var store: Store { .shared }
    /// The panes of Play on and the sleep timer (their own here: the bar's, under the big
    /// player, opens from `Store.tool`).
    @State private var speakers = false
    @State private var sleep = false

    var body: some View {
        let colors = store.colors
        let running = store.sleep
        let speaker = store.settings.outputDevice?.hasPrefix("speaker") == true
        HStack(spacing: 0) {
            tool("quote.bubble", "Lyrics", help: "Lyrics · ⌘L", on: store.bigPane == .lyrics) { store.toggleBigPane(.lyrics, animated: true) }
            tool("list.bullet", "Up next", help: "Up next · ⌘J", on: store.bigPane == .queue) { store.toggleBigPane(.queue, animated: true) }
                .dropTarget(Circle(), outset: 4) { ids in store.enqueue(ids); return true }
            tool("airplayaudio", "Play on", help: speaker ? "Playing on another speaker" : "Play on another speaker", on: speaker || speakers) { speakers.toggle() }
                .popover(isPresented: $speakers, arrowEdge: .top) { SpeakersPicker().environment(store).themedPane() }
            tool(running == nil ? "moon" : "moon.fill", "Sleep timer",
                 help: running.map { "Sleep timer · \(sleepClock($0.remaining)) left" } ?? "Sleep timer", on: running != nil || sleep) { sleep.toggle() }
                .accessibilityValue(running.map { "\(sleepClock($0.remaining)) left" } ?? "Off")
                .popover(isPresented: $sleep, arrowEdge: .top) { SleepPane().themedPane() }
            tool("ellipsis", "More", help: "More", on: store.bigMore == .pill) {
                withAnimation(store.motion ? .easeOut(duration: 0.2) : nil) { store.bigMore = store.bigMore == nil ? .pill : nil }
            }
            Rectangle().fill(.white.opacity(0.2)).frame(width: 1, height: 20).padding(.horizontal, 10)
            VolumeControl(width: 96, light: true)
                .padding(.trailing, 6)
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 8)
        .frame(height: 46)
        .playerGlass(Capsule())
        .tint(colors.accent)
    }

    private func tool(_ symbol: String, _ label: String, help: String, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 15, weight: on ? .semibold : .regular))
                .foregroundStyle(on ? store.colors.accent : .white.opacity(0.9))
                .frame(width: 42, height: 36)
                .contentShape(Rectangle())
        }
        .buttonStyle(PlayerPress())
        .contentShape(.focusEffect, Capsule())
        .help(help)
        .accessibilityLabel(label)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

extension View {
    /// A tool's pane opened over the big player: in the app's own look (the player is always
    /// dark; a light look's words would not read on a dark pane).
    @MainActor
    func themedPane() -> some View {
        environment(\.colorScheme, Store.shared.colors.dark ? .dark : .light)
    }
}

// MARK: - The lyric line

/// One bold, centred line of the lyrics that moves with the song, as the strip under the
/// player has it (`LyricStrip`). A click opens the lyrics. With no timed lyrics there is no
/// line, and the parts close up.
struct PlayerLyricLine: View {
    private var store: Store { .shared }
    var scale: CGFloat = 1
    let open: () -> Void

    /// There is a line to show: timed lyrics, not instrumental.
    @MainActor static var shows: Bool {
        guard let lyrics = Store.shared.lyrics else { return false }
        return !lyrics.instrumental && !lyrics.lines.isEmpty
    }

    var body: some View {
        let lines = store.lyrics?.lines ?? []
        let text = store.lyricLine.flatMap { $0 < lines.count ? lines[$0].text.trimmingCharacters(in: .whitespaces) : nil } ?? ""
        Button(action: open) {
            ZStack {
                Text(text.isEmpty ? "♪" : text)
                    .foregroundStyle(text.isEmpty ? .white.opacity(0.4) : .white)
                    .id(store.lyricLine ?? -1)
                    .transition(store.motion
                        ? .asymmetric(insertion: .offset(y: 8).combined(with: .opacity), removal: .offset(y: -8).combined(with: .opacity))
                        : .opacity)
            }
            .font(.system(size: 15 * max(scale, 0.9), weight: .bold))
            .lineLimit(1)
            .truncationMode(.tail)
            .frame(maxWidth: .infinity)
            .clipped()
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .animation(store.motion ? .easeOut(duration: 0.3) : nil, value: store.lyricLine)
        .help("Lyrics: click to see them all · ⌘L")
        .accessibilityLabel(text.isEmpty ? "Lyrics" : text)
        .accessibilityHint("Opens the lyrics")
    }
}

// MARK: - More

/// More (the phone's drawing A), a pane of Needle's glass: the song with its stars; four pills
/// (Playlist, Radio, the album, the artist); the player (the look, A-B loop, Speed and pitch,
/// Full screen, the mini player); then, under a thin line, the rare rows.
struct BigMore: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow
    @State private var speed = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let c = store.current, let p = store.playback, p.hasSong {
                head(c, p)
                pills(c)
                player(c)
                Divider().overlay(.white.opacity(0.13)).padding(.vertical, 6)
                rare(c)
            } else {
                Text("Nothing playing").font(.needle(.headline)).padding(.vertical, 8)
                player(nil)
            }
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 20)
        .padding(.vertical, 18)
        .frame(width: 360)
        .playerGlass(RoundedRectangle(cornerRadius: Radius.large, style: .continuous))
        .tint(store.colors.accent)
    }

    /// The cover, the title, and the stars under it.
    private func head(_ c: Track, _ p: MacPlayback) -> some View {
        HStack(spacing: 14) {
            Cover(path: p.artwork, seed: p.album + p.artist, side: 56, corner: 10)
                .shadow(color: .black.opacity(0.3), radius: 9, y: 4)
            VStack(alignment: .leading, spacing: 6) {
                Text(p.title).font(.needle(.title3).bold()).lineLimit(1).truncationMode(.tail)
                Stars(rating: c.rating, size: 16, light: true) { store.rate([c.id], $0) }
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Rating")
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// Four pills, two by two, on a faint flat fill (never glass on this pane's glass).
    private func pills(_ c: Track) -> some View {
        let lists = store.playlists.filter { !$0.smart && !$0.readOnly }
        return Grid(horizontalSpacing: 8, verticalSpacing: 8) {
            GridRow {
                Menu {
                    Button("New Playlist…") {
                        var playlist = PlaylistModel.new()
                        playlist.trackIds = [c.id]
                        close()
                        store.editor = playlist
                    }
                    if !lists.isEmpty { Divider() }
                    ForEach(lists, id: \.id) { list in
                        Button(list.name) { store.addToPlaylist(list, [c.id]) }
                    }
                } label: {
                    pillLabel("text.badge.plus", "Playlist")
                }
                .menuStyle(.button)
                .buttonStyle(PlayerPress())
                .menuIndicator(.hidden)
                .help("Add to a playlist")
                .accessibilityLabel("Add to a playlist")
                pill("dot.radiowaves.left.and.right", "Radio", spoken: "Start radio") {
                    close()
                    store.startRadio(c)
                }
            }
            GridRow {
                pill("square.stack", c.displayAlbum, spoken: "Go to the album, \(c.displayAlbum)") { leave { store.navigate(c.albumRoute) } }
                pill("music.microphone", c.displayArtist, spoken: "Go to the artist, \(c.displayArtist)") { leave { store.navigate(.artist(c.artist)) } }
            }
        }
        .padding(.top, 16)
    }

    private func pill(_ symbol: String, _ title: String, spoken: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { pillLabel(symbol, title) }
            .buttonStyle(PlayerPress())
            .help(spoken)
            .accessibilityLabel(spoken)
    }

    private func pillLabel(_ symbol: String, _ title: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: symbol).font(.system(size: 14, weight: .medium)).opacity(0.86).frame(width: 20)
            Text(title).font(.needle(.callout).weight(.medium)).lineLimit(1).truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .foregroundStyle(.white)
        .padding(.leading, 12).padding(.trailing, 12)
        .frame(height: 38)
        .frame(maxWidth: .infinity)
        .background(.white.opacity(0.1), in: Capsule())
        .contentShape(Capsule())
    }

    /// The player: the look, then plain rows.
    @ViewBuilder
    private func player(_ c: Track?) -> some View {
        Text("Look").font(.needle(.footnote)).foregroundStyle(.white.opacity(0.66)).padding(.top, 16)
        LookChoice().padding(.top, 6).padding(.bottom, 4)
        if c != nil {
            let looping = store.playback?.loopStart != nil
            let detail: String = {
                if let p = store.playback, let a = p.loopStart, let b = p.loopEnd { return "\(clock(a))–\(clock(b))" }
                if let a = store.loopStart { return "A at \(clock(a))" }
                return "Off"
            }()
            row(nil, text: "A-B", "A-B loop", detail: detail,
                help: looping ? "Clear the A-B loop" : store.loopStart != nil ? "Set point B" : "Set point A here") { store.loopButton() }
            let tempo = store.tempo
            row("gauge.with.dots.needle.67percent", "Speed and pitch", detail: speedName(tempo.speed), help: "Speed and pitch") { speed.toggle() }
                .popover(isPresented: $speed, arrowEdge: .leading) { SpeedPane().themedPane() }
        }
        row(store.immersive ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right",
            store.immersive ? "Leave full screen" : "Full screen", detail: "⌃⌘F", help: store.immersive ? "Leave full screen · Esc" : "Full screen · ⌃⌘F") {
            close()
            store.setImmersive(!store.immersive)
        }
        row("pip", "Mini player", detail: "⌥⌘M", help: "Mini player · ⌥⌘M") {
            close()
            openWindow(id: "mini")
            store.big = false
        }
    }

    /// The rare rows, each only where it applies.
    @ViewBuilder
    private func rare(_ c: Track) -> some View {
        if c.streamed {
            let kept = store.core.keptState(id: c.id).first == true
            row("arrow.down.circle", kept ? "Stop keeping on this computer" : "Keep on this computer") { close(); SongMenu.keep([c.id], !kept) }
            row("square.and.arrow.down", "Save to my music") { close(); SongMenu.save([c.id]) }
        } else {
            row("tag", "Edit tags") { close(); store.tagging = [c.id] }
        }
        row("text.badge.checkmark", "Time the lyrics") { leave { store.navigate(.timing) } }
        let commands = store.plugins.filter(\.enabled).flatMap { p in p.commands.filter(\.forSongs).map { (p.id, $0) } }
        ForEach(Array(commands.enumerated()), id: \.offset) { _, pair in
            row("puzzlepiece.extension", pair.1.title) {
                close()
                store.core.runPluginCommand(plugin: pair.0, command: pair.1.id, songs: [c.id])
            }
        }
    }

    private func row(_ symbol: String?, text: String? = nil, _ title: String, detail: String? = nil, help: String? = nil,
                     action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 14) {
                Group {
                    if let symbol { Image(systemName: symbol).font(.system(size: 15)) }
                    else { Text(text ?? "").font(.system(size: 11, weight: .bold)).fixedSize() }
                }
                .opacity(0.7)
                .frame(width: 24)
                Text(title).font(.needle(.body)).lineLimit(1)
                Spacer(minLength: 8)
                if let detail { Text(detail).font(.needle(.callout)).foregroundStyle(.white.opacity(0.6)).monospacedDigit() }
            }
            .frame(height: 36)
            .contentShape(Rectangle())
            .hoverHighlight(outset: 8)
        }
        .buttonStyle(.plain)
        .help(help ?? title)
        .accessibilityValue(detail ?? "")
    }

    private func close() {
        store.bigMore = nil
    }

    /// Closes More and the player, then opens a page.
    private func leave(_ then: () -> Void) {
        store.bigMore = nil
        store.big = false
        store.setImmersive(false)
        then()
    }
}

/// The four looks as one row (Cover, Record, Lyrics, Visualizer): the chosen one filled with
/// the accent. Kept in `big_look`, as the Look button kept it.
struct LookChoice: View {
    private var store: Store { .shared }
    @Namespace private var lit

    var body: some View {
        let chosen = store.settings.bigLook
        HStack(spacing: 0) {
            ForEach([("cover", "Cover"), ("record", "Record"), ("lyrics", "Lyrics"), ("visualizer", "Visualizer")], id: \.0) { id, name in
                let on = chosen == id
                Button {
                    withAnimation(store.motion ? .smooth(duration: 0.3) : nil) { store.set(["big_look": id]) }
                } label: {
                    Text(name)
                        .font(.needle(.callout).weight(.medium))
                        .lineLimit(1).minimumScaleFactor(0.8)
                        .foregroundStyle(on ? store.colors.accentInk : .white.opacity(0.75))
                        .frame(maxWidth: .infinity)
                        .frame(height: 30)
                        .background { if on { Capsule().fill(store.colors.accent).matchedGeometryEffect(id: "look", in: lit) } }
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .help("Look: \(name)")
                .accessibilityLabel(name)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(3)
        .background(.black.opacity(0.2), in: Capsule())
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Look")
    }
}
