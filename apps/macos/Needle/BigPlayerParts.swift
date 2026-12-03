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
        let access = PlayerAccess.now
        if access.solid {
            // Reduce transparency: a solid dark fill with the cover's faint colour in it.
            background(shape.fill(store.paneTint ?? .clear).opacity(0.35))
                .background(Color(white: 0.11).opacity(0.94), in: shape)
                .overlay(shape.stroke(.white.opacity(access.contrast ? 0.55 : 0.12), lineWidth: 1))
        } else if access.contrast {
            // Increase contrast: the glass a little darker, with a clear edge.
            plainGlass(shape, interactive: interactive, dark: 0.7)
                .overlay(shape.stroke(.white.opacity(0.55), lineWidth: 1))
        } else {
            plainGlass(shape, interactive: interactive, dark: 0.5)
        }
    }

    @MainActor @ViewBuilder
    private func plainGlass<S: Shape>(_ shape: S, interactive: Bool, dark: Double) -> some View {
        let store = Store.shared
        if store.liquidGlass {
            if #available(macOS 26, *) {
                let tint = (store.paneTint ?? .black).opacity(dark)
                glassEffect(interactive ? Glass.regular.tint(tint).interactive() : Glass.regular.tint(tint), in: shape)
            } else {
                background(.black.opacity(dark * 0.44), in: shape).background(.ultraThinMaterial, in: shape)
            }
        } else {
            // The Plain background: solid, as the app's other panes are with it (a see-through
            // dark let More's rows mix with the player under it).
            background(shape.fill(store.paneTint ?? .clear).opacity(0.3))
                .background(Color(white: 0.1).opacity(0.95), in: shape)
        }
    }
}

/// The Mac's Reduce transparency and Increase contrast (System Settings › Accessibility ›
/// Display), for the big player's glass. Test builds can ask for them with
/// `--reduce-transparency` and `--increase-contrast`, so the switches the person has stay as
/// they are.
@MainActor
enum PlayerAccess {
    static var now: (solid: Bool, contrast: Bool) {
        let workspace = NSWorkspace.shared
        var solid = workspace.accessibilityDisplayShouldReduceTransparency
        var contrast = workspace.accessibilityDisplayShouldIncreaseContrast
        #if DEBUG
        solid = solid || CommandLine.arguments.contains("--reduce-transparency")
        contrast = contrast || CommandLine.arguments.contains("--increase-contrast")
        #endif
        return (solid, contrast)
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

/// The pill of tools: ONE glass pill, icons with no names (the tools chosen in Settings ›
/// Appearance › Player buttons, `player_tools`: Lyrics, Up next, Play on, and Sleep timer at
/// first; then More, always, with the rest), a thin line, and the volume. A tool that is on or
/// open is in the accent.
struct ToolsPill: View {
    private var store: Store { .shared }
    /// The panes of Play on, the sleep timer, and Speed and pitch (their own here: the bar's,
    /// under the big player, opens from `Store.tool`).
    @State private var speakers = false
    @State private var sleep = false
    @State private var speed = false

    var body: some View {
        let colors = store.colors
        HStack(spacing: 0) {
            ForEach(PlayerButtons.chosenTools(store.settings.playerTools), id: \.self) { chosen($0) }
            tool("ellipsis", "More", help: "More", on: store.bigMore == .pill) {
                withAnimation(store.motion ? .easeOut(duration: 0.2) : nil) { store.bigMore = store.bigMore == nil ? .pill : nil }
            }
            Rectangle().fill(.white.opacity(0.2)).frame(width: 1, height: 20).padding(.horizontal, 10)
            VolumeControl(width: 96, light: true)
                .rests(Resting.now?.needleVolume == false)
                .padding(.trailing, 6)
        }
        .foregroundStyle(.white)
        .padding(.horizontal, 8)
        .frame(height: 46)
        .playerGlass(Capsule())
        .tint(colors.accent)
    }

    /// One chosen tool, as the bar's button of the same name does it.
    @ViewBuilder
    private func chosen(_ name: String) -> some View {
        switch name {
        case "lyrics":
            tool("quote.bubble", "Lyrics", help: "Lyrics · ⌘L", on: store.bigPane == .lyrics) { store.toggleBigPane(.lyrics, animated: true) }
        case "queue":
            tool("list.bullet", "Up next", help: "Up next · ⌘J", on: store.bigPane == .queue) { store.toggleBigPane(.queue, animated: true) }
                .dropTarget(Circle(), outset: 4) { ids in store.enqueue(ids); return true }
        case "speakers":
            let speaker = store.settings.outputDevice?.hasPrefix("speaker") == true
            tool("airplayaudio", "Play on", help: speaker ? "Playing on another speaker" : "Play on another speaker", on: speaker || speakers) { speakers.toggle() }
                .popover(isPresented: $speakers, arrowEdge: .top) { SpeakersPicker().environment(store).themedPane().closesOnEsc { speakers = false } }
                .rests(Resting.now?.needleSpeakers == false)
        case "sleep":
            let running = store.sleep
            tool(running == nil ? "moon" : "moon.fill", "Sleep timer",
                 help: running.map { "Sleep timer · \(sleepClock($0.remaining)) left" } ?? "Sleep timer", on: running != nil || sleep) { sleep.toggle() }
                .accessibilityValue(running.map { "\(sleepClock($0.remaining)) left" } ?? "Off")
                .popover(isPresented: $sleep, arrowEdge: .top) { SleepPane().themedPane().closesOnEsc { sleep = false } }
        case "speed":
            tool("gauge.with.dots.needle.67percent", "Speed and pitch", help: "Speed and pitch · \(speedName(store.tempo.speed))", on: !store.tempo.neutral || speed) { speed.toggle() }
                .popover(isPresented: $speed, arrowEdge: .top) { SpeedPane().themedPane().closesOnEsc { speed = false } }
                .rests(Resting.now?.speed == false)
        case "sound":
            // The equalizer is a page: the big player makes way for it, as the bar's button.
            tool("slider.vertical.3", "Equalizer", help: "Equalizer and sound tools", on: false) { leave { store.navigate(.sound) } }
                .rests(Resting.now?.eqAndEffects == false)
        case "loop":
            let looping = store.playback?.loopStart != nil
            tool("arrow.left.and.right", "A-B loop", help: looping ? "Clear the A-B loop" : store.loopStart != nil ? "Set point B" : "A-B loop: set point A",
                 on: looping || store.loopStart != nil) { store.loopButton() }
                .disabled(store.playback?.hasSong != true)
                .rests(Resting.now?.abLoop == false)
        case "video":
            // The Video chip's switch: only for an item that has both a song and a video.
            let show = VideoShow.shared
            tool("play.rectangle", "Video", help: show.lit ? "Show the song" : "Show the video", on: show.lit) { show.press(toVideo: !show.lit) }
                .disabled(!show.hasPair)
                .opacity(show.hasPair ? 1 : 0.4)
        default:
            tool("text.badge.checkmark", "Time the lyrics", help: "Time the lyrics", on: false) { leave { store.navigate(.timing) } }
                .disabled(store.current == nil)
                .rests(Resting.now?.lyricsTimingEditor == false || VideoShow.shared.playingVideo)
        }
    }

    /// Closes the big player, then opens a page.
    private func leave(_ then: () -> Void) {
        store.bigMore = nil
        store.big = false
        store.setImmersive(false)
        then()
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
        let store = Store.shared
        // A new song's lyrics are still being looked up: the line keeps its room (a faint ♪)
        // when the last song had one, so the parts do not jump at each song.
        guard let lyrics = store.lyrics else { return store.lyricsLooking && store.lyricsTimed }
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
    @State private var speakers = false
    @State private var sleep = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let c = store.current, let p = store.playback, p.hasSong {
                head(c, p)
                pills(c)
                player(c)
                Divider().overlay(.white.opacity(0.13)).padding(.vertical, 6)
                rare(c)
            } else if let p = store.playback, p.hasSong, let c = store.playingTrack {
                // A source's song or video that is not in the library (it said "Nothing
                // playing"): what can be done before it is added, as its menu has it.
                head(c, p, stars: false)
                sourcePills(c)
                player(c)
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
    private func head(_ c: Track, _ p: MacPlayback, stars: Bool = true) -> some View {
        HStack(spacing: 14) {
            Cover(path: p.artwork, seed: p.album + p.artist, side: 56, corner: 10)
                .shadow(color: .black.opacity(0.3), radius: 9, y: 4)
            VStack(alignment: .leading, spacing: 6) {
                Text(c.title).font(.needle(.title3).bold()).lineLimit(1).truncationMode(.tail)
                if stars {
                    Stars(rating: c.rating, size: 16, light: true) { store.rate([c.id], $0) }
                        .accessibilityElement(children: .contain)
                        .accessibilityLabel("Rating")
                } else {
                    Text(c.displayArtist).font(.needle(.callout)).foregroundStyle(.white.opacity(0.65)).lineLimit(1)
                }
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

    /// A source's song's pills: Add to Library and its radio, then its album and artist (the
    /// source's pages, see `Streaming.redirect`).
    private func sourcePills(_ c: Track) -> some View {
        let song = Streaming.shared.catalogueSong(c.id)
        return Grid(horizontalSpacing: 8, verticalSpacing: 8) {
            GridRow {
                // The playing music video: into a playlist by its own id (the core keeps it).
                if VideoShow.shared.playingVideo {
                    let id = c.id
                    let lists = store.playlists.filter { !$0.smart && !$0.readOnly && $0.canAddSongs }
                    Menu {
                        if lists.isEmpty { Text("No playlist takes songs yet") }
                        ForEach(lists, id: \.id) { list in
                            Button(list.name) { store.addToPlaylist(list, [id]) }
                        }
                    } label: {
                        pillLabel("text.badge.plus", "Playlist")
                    }
                    .menuStyle(.button)
                    .buttonStyle(PlayerPress())
                    .menuIndicator(.hidden)
                    .help("Add the video to a playlist")
                    .accessibilityLabel("Add the video to a playlist")
                }
                // A source's song (a video has no row of its own to add).
                if let song {
                    pill("plus", "Add to Library", spoken: "Add to Library") {
                        close()
                        Streaming.shared.add([song])
                    }
                }
                if let song, Streaming.shared.hasRadio(song.source.id), !song.id.hasPrefix("video:") {
                    pill("dot.radiowaves.left.and.right", "Radio", spoken: "Start radio") {
                        close()
                        let (source, id, title) = (song.source.id, song.id, song.title)
                        store.notify("Tuning in…")
                        Task {
                            if let songs = await store.ask({ try $0.catalogueRadio(source: source, seedKind: "song", seedId: id) }), !songs.isEmpty {
                                Streaming.shared.play(songs, from: 0)
                                store.notify("Radio from “\(title)”: \(songs.count) songs.")
                            }
                        }
                    }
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
                .rests(Resting.now?.abLoop == false)
            let tempo = store.tempo
            row("gauge.with.dots.needle.67percent", "Speed and pitch", detail: speedName(tempo.speed), help: "Speed and pitch") { speed.toggle() }
                .popover(isPresented: $speed, arrowEdge: .leading) { SpeedPane().themedPane().closesOnEsc { speed = false } }
                .rests(Resting.now?.speed == false)
        }
        // Every tool not in the pill is here too (Settings › Appearance › Player buttons; the
        // Video chip above the title is always there for Video).
        let inPill = Set(PlayerButtons.chosenTools(store.settings.playerTools))
        if !inPill.contains("lyrics") {
            row("quote.bubble", "Lyrics", detail: "⌘L") { close(); store.toggleBigPane(.lyrics, animated: true) }
        }
        if !inPill.contains("queue") {
            row("list.bullet", "Up next", detail: "⌘J") { close(); store.toggleBigPane(.queue, animated: true) }
        }
        if !inPill.contains("speakers") {
            row("airplayaudio", "Play on") { speakers.toggle() }
                .popover(isPresented: $speakers, arrowEdge: .leading) { SpeakersPicker().environment(store).themedPane().closesOnEsc { speakers = false } }
                .rests(Resting.now?.needleSpeakers == false)
        }
        if !inPill.contains("sleep") {
            row(store.sleep == nil ? "moon" : "moon.fill", "Sleep timer", detail: store.sleep.map { sleepClock($0.remaining) } ?? "Off") { sleep.toggle() }
                .popover(isPresented: $sleep, arrowEdge: .leading) { SleepPane().themedPane().closesOnEsc { sleep = false } }
        }
        if !inPill.contains("sound") {
            row("slider.vertical.3", "Equalizer") { leave { store.navigate(.sound) } }
                .rests(Resting.now?.eqAndEffects == false)
        }
        // A music video's picture: Video quality (only with two heights or more).
        VideoQualityRow()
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
        if (c.streamed && Streaming.shared.mayKeep(c)) || Self.pretendServer {
            let kept = store.core.keptState(id: c.id).first == true
            row("arrow.down.circle", kept ? "Stop keeping on this computer" : "Keep on this computer") { close(); SongMenu.keep([c.id], !kept) }
            row("square.and.arrow.down", "Save to my music") { close(); SongMenu.save([c.id]) }
        } else if !c.streamed {
            row("tag", "Edit tags") { close(); store.tagging = [c.id] }
        }
        row("text.badge.checkmark", "Time the lyrics") { leave { store.navigate(.timing) } }
            .rests(Resting.now?.lyricsTimingEditor == false || VideoShow.shared.playingVideo)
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

    /// Test builds (`--pretend-server`): the rows of a music server's song, for a picture
    /// with no server at hand.
    private static var pretendServer: Bool {
        #if DEBUG
        CommandLine.arguments.contains("--pretend-server")
        #else
        false
        #endif
    }

    /// Closes More and the player, then opens a page.
    private func leave(_ then: () -> Void) {
        store.bigMore = nil
        store.big = false
        store.setImmersive(false)
        then()
    }
}

/// The four looks as one row (Cover, Record, Lyrics, Visualizer), in Needle's own row of
/// choices. Kept in `big_look`, as the Look button kept it.
struct LookChoice: View {
    private var store: Store { .shared }

    var body: some View {
        ChoiceRow(choices: [("cover", "Cover", "Look: Cover"), ("record", "Record", "Look: Record"),
                            ("lyrics", "Lyrics", "Look: Lyrics"), ("visualizer", "Visualizer", "Look: Visualizer")],
                  chosen: store.settings.bigLook, fill: true) { id in
            withAnimation(store.motion ? .smooth(duration: 0.3) : nil) { store.set(["big_look": id]) }
        }
        .accessibilityLabel("Look")
    }
}

/// A row of choices in Needle's own look (the Look row in More, the big player's pane tabs),
/// never the system's segmented control: plain words in a quiet rounded holder (the text
/// colour at 10%, flat, no edge), the chosen one a pill filled with the accent that slides to
/// the next in 0.2 s (at once with Reduce motion), and a faint pill under the pointer.
struct ChoiceRow<ID: Hashable>: View {
    private var store: Store { .shared }
    /// Each choice: its id, its name, and its tooltip.
    let choices: [(ID, String, String)]
    let chosen: ID?
    /// Each choice takes an equal share of the width (else each is as wide as its name).
    var fill = false
    /// On a page or in a dialog (the look's own text colour), not over the dark player.
    var onPage = false
    let choose: (ID) -> Void
    @Namespace private var lit

    var body: some View {
        HStack(spacing: 2) {
            ForEach(choices, id: \.0) { choice in
                ChoiceButton(name: choice.1, help: choice.2, on: chosen == choice.0, fill: fill, onPage: onPage, lit: lit) { choose(choice.0) }
            }
        }
        .padding(3)
        .background((onPage ? store.colors.ink : .white).opacity(0.1), in: Capsule())
        .animation(store.motion ? .easeOut(duration: 0.2) : nil, value: chosen)
        .accessibilityElement(children: .contain)
    }
}

private struct ChoiceButton: View {
    private var store: Store { .shared }
    let name: String
    let help: String
    let on: Bool
    let fill: Bool
    var onPage = false
    let lit: Namespace.ID
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Text(name)
                .font(.needle(.callout).weight(.medium))
                .lineLimit(1).minimumScaleFactor(0.8)
                .foregroundStyle(on ? store.colors.accentInk : (onPage ? store.colors.ink : .white).opacity(hover ? 0.95 : 0.75))
                .padding(.horizontal, 12)
                .frame(maxWidth: fill ? .infinity : nil)
                .frame(height: 28)
                .background {
                    if on {
                        Capsule().fill(store.colors.accent).matchedGeometryEffect(id: "lit", in: lit)
                    } else if hover {
                        Capsule().fill((onPage ? store.colors.ink : .white).opacity(0.08))
                    }
                }
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .contentShape(.focusEffect, Capsule())
        .onHover { hover = $0 }
        .help(help)
        .accessibilityLabel(name)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

extension View {
    /// Esc closes the pane this is in (a tool's popover over the big player): the popover has
    /// the keys while it shows, so the app's own Esc does not reach it.
    func closesOnEsc(_ close: @escaping () -> Void) -> some View {
        background {
            Button("", action: close)
                .keyboardShortcut(.cancelAction)
                .opacity(0)
                .frame(width: 0, height: 0)
                .accessibilityHidden(true)
        }
    }
}
