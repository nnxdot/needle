import SwiftUI
import UniformTypeIdentifiers

/// Settings › Appearance, calm, as an inset grouped list: pictures only for the looks, the
/// cover's shape and the buttons beside play as rows with two small sketches, and the rest as
/// rows with a small icon, one short line, and a switch.
struct AppearanceView: View {
    @Environment(Store.self) private var store
    @State private var addingTheme = false

    private let two = [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)]

    var body: some View {
        let app = store.app
        ScrollViewReader { reader in
        Form {
            Section {
                LazyVGrid(columns: two, spacing: 14) {
                    ForEach([("night", "Night", "Charcoal gray"), ("midnight", "Midnight", "True black"), ("day", "Day", "Light and airy")], id: \.0) { id, name, about in
                        LookCard(name: name, note: about, chosen: app.theme == id, colors: ThemeColors.base(id)) {
                            store.updateApp { $0.theme = id }
                        }
                    }
                    ForEach(store.themes, id: \.id) { theme in
                        LookCard(name: theme.name, note: theme.readOnly ? "Comes with Needle" : "Your theme", chosen: app.theme == theme.id, colors: colors(of: theme)) {
                            store.updateApp { $0.theme = theme.id }
                        }
                    }
                }
                .padding(.vertical, 6)
                NavigationLink(value: Route.themeEditor(nil)) { Label("New theme", systemImage: "plus") }
                Button("Add a theme file…", systemImage: "doc.badge.plus") { addingTheme = true }
                ForEach(store.themes.filter { !$0.readOnly }, id: \.id) { theme in
                    NavigationLink(value: Route.themeEditor(theme.id)) { Label("Edit \(theme.name)", systemImage: "pencil") }
                }
            } header: {
                Text("Look")
            }
            Section("Colors") {
                toggle("Colors from the music", "Tint Needle with the cover that plays.", "paintpalette.fill", .pink, \.ambientColors)
                toggle("Colors from covers", "Album and artist pages take their cover's colors.", "square.on.circle", .orange, \.coverColors)
                ColorPicker(selection: Binding(
                    get: { Color(hex: app.accentColor) ?? ThemeColors.amber },
                    set: { c in store.updateApp { $0.accentColor = c.hex } }), supportsOpacity: false) {
                    // Says when Colors from the music takes its place (issue 10 of 2.1.0); it still acts
                    // while nothing plays, so it is not greyed.
                    SettingLabel(title: "Accent", detail: (app.accentColor.isEmpty ? "The theme's own" : "Your color") + (app.ambientColors ? "; the cover's while a song plays" : ""), icon: "circle.lefthalf.filled", tint: .blue)
                }
                if !app.accentColor.isEmpty {
                    Button("Use the theme's accent") { store.updateApp { $0.accentColor = "" } }
                }
                // As on the Mac and Android: a fine texture over everything, 0 (off) to 100%.
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        SettingLabel(title: "Film grain", detail: "A fine texture over the app.", icon: "circle.dotted", tint: .brown)
                        Spacer()
                        Text(app.grain <= 0.001 ? "Off" : "\(Int((app.grain * 100).rounded()))%").foregroundStyle(.secondary).monospacedDigit()
                    }
                    Slider(value: Binding(get: { Double(app.grain) }, set: { v in store.updateApp { $0.grain = v < 0.03 ? 0 : Float((v * 100).rounded() / 100) } }), in: 0...1)
                        .accessibilityLabel("Film grain")
                        .accessibilityValue(app.grain <= 0.001 ? "Off" : "\(Int((app.grain * 100).rounded())) percent")
                }
            }
            .id("colors")
            Section("The player") {
                toggle("Immersive cover", "The cover fills the top of the player.", "rectangle.tophalf.inset.filled", .indigo, \.immersiveCover)
                if !app.immersiveCover {
                    SketchRow(title: "The cover", detail: "Its shape in the player.") {
                        SketchChoice(caption: "Square", chosen: app.coverShape != "round", part: .square) { store.updateApp { $0.coverShape = "square" } }
                        SketchChoice(caption: "Record", chosen: app.coverShape == "round", part: .record) { store.updateApp { $0.coverShape = "round" } }
                    }
                }
                NavigationLink(value: Route.playerButtons) {
                    HStack {
                        SettingLabel(title: "Player buttons", detail: "Which buttons the player shows, in which order.", icon: "playpause.fill", tint: .orange)
                        Spacer(minLength: 8)
                        Text("\(PlayerButtons.chosen(store.choices.playerButtons).filter { PlayerButtons.shown.contains($0) }.count) of \(PlayerButtons.editable.count)")
                            .foregroundStyle(.secondary).fixedSize()
                    }
                }
                Picker(selection: Binding(get: { store.choices.seekStyle }, set: { v in store.updateChoices { $0.seekStyle = v } })) {
                    Text("Shape").tag("shape")
                    Text("Wave").tag("wave")
                    Text("Line").tag("line")
                    Text("Thick").tag("thick")
                } label: {
                    SettingLabel(title: "Seek bar", detail: "In the player.", icon: "slider.horizontal.below.rectangle", tint: .orange)
                }
                // Six styles of Play (the other buttons stay plain icons), saved as on Android.
                PlayButtonsRow()
                SketchRow(title: "Beside play", detail: "The two buttons either side.") {
                    SketchChoice(caption: "Skip", chosen: app.sideButtons != "jump", part: .skip) { store.updateApp { $0.sideButtons = "skip" } }
                    SketchChoice(caption: "10 s", chosen: app.sideButtons == "jump", part: .jump) { store.updateApp { $0.sideButtons = "jump" } }
                }
                toggle("Cover behind the player", app.immersiveCover ? "Behind the lyrics and the queue, blurred." : "The player's background, blurred.", "photo.fill", .teal, \.coverBackdrop)
                if app.coverBackdrop {
                    toggle("Moving cover", "The blurred cover drifts slowly.", "wind", .teal, \.movingBackdrop)
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            SettingLabel(title: "Softness", icon: "drop.fill", tint: .teal)
                            Spacer()
                            Text("\(Int(app.backdropBlur))").foregroundStyle(.secondary).monospacedDigit()
                        }
                        Slider(value: Binding(get: { Double(app.backdropBlur) }, set: { v in store.updateApp { $0.backdropBlur = Float(v.rounded()) } }), in: 20...120)
                            .accessibilityLabel("Softness")
                    }
                }
                // The Windows words (PORT-1123 P4); kept on this device.
                Toggle(isOn: $videoGlow) {
                    SettingLabel(title: "Video glow", detail: "The playing video, blurred, behind the player.", icon: "sparkles.tv", tint: .purple)
                }
                toggle("Moving covers", "A video, or an animated WebP or GIF, beside the songs.", "play.rectangle.fill", .purple, \.animatedCovers)
                // A dependent row (SETTINGS-STYLE.md): only while Moving covers is on.
                if app.animatedCovers {
                    toggle("On mobile data", "Downloads moving covers without Wi-Fi.", "antenna.radiowaves.left.and.right", .green, \.movingCoversOnMobileData)
                        .padding(.leading, 16)
                }
                toggle("Volume slider", "Under the controls.", "speaker.wave.2.fill", .gray, \.volumeSlider)
                toggle("Swipe the cover to skip", "Next or last song.", "hand.draw.fill", .gray, \.swipeCover)
                // Kept on this device (2.1.0), as Video glow.
                Toggle(isOn: $swipeUpQueue) {
                    SettingLabel(title: "Swipe up for Up next", detail: "On the cover, as down closes the player.", icon: "hand.point.up.left.fill", tint: .gray)
                }
                toggle("Open the player on play", "When you choose a song.", "arrow.up.forward.app.fill", .gray, \.openPlayerOnPlay)
                // One row, with when under it while on (issue 11 of 2.1.0, as on Android). The two
                // saved switches stay: "While the player shows" is the player's, "Only with
                // lyrics" the lyrics' alone, so a choice made before keeps its meaning.
                Toggle(isOn: Binding(get: { app.keepScreenOnPlayer || app.keepScreenOnLyrics }, set: { on in
                    withAnimation(Motion.of(.snappy(duration: 0.3))) {
                        store.updateApp { $0.keepScreenOnPlayer = on; if !on { $0.keepScreenOnLyrics = false } }
                    }
                })) {
                    SettingLabel(title: "Keep the screen on", detail: "While Needle's player is open.", icon: "sun.max.fill", tint: .yellow)
                }
                if app.keepScreenOnPlayer || app.keepScreenOnLyrics {
                    Picker("When", selection: Binding(get: { app.keepScreenOnPlayer ? "player" : "lyrics" }, set: { v in
                        store.updateApp { $0.keepScreenOnPlayer = v == "player"; $0.keepScreenOnLyrics = true }
                    })) {
                        Text("While the player shows").tag("player")
                        Text("Only with lyrics").tag("lyrics")
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                    .padding(.leading, 16)
                }
            }
            .id("player")
            Section("The mini player and lists") {
                toggle("Lyrics in the mini player", "The line being sung, in place of the artist.", "quote.bubble.fill", .pink, \.miniPlayerLyrics)
                toggle("Mark where songs are from", "A small mark beside a song from a music server, Apple Music, or a plugin.", "server.rack", .cyan, \.serverMark)
                SketchRow(title: "Song rows", detail: "Compact fits more songs on screen.") {
                    SketchChoice(caption: "Roomy", chosen: app.density != "compact", part: .rowsRoomy) { store.updateApp { $0.density = "comfortable" } }
                    SketchChoice(caption: "Compact", chosen: app.density == "compact", part: .rowsCompact) { store.updateApp { $0.density = "compact" } }
                }
            }
            .id("lists")
            Section {
                toggle("Live lyrics", "They move with the song, the line playing lit.", "quote.bubble", .orange, \.liveLyrics)
            } header: {
                Text("Lyrics")
            } footer: {
                // Keeping the screen on with the lyrics is one choice of the player's row above.
                Text("Keep the screen on, under The player, can be set to only with lyrics.")
            }
            Section("Text") {
                NavigationLink(value: Route.fonts(true)) {
                    HStack {
                        SettingLabel(title: "Titles", detail: "The font of page titles and big names.", icon: "textformat.size.larger", tint: .indigo)
                        Spacer(minLength: 8)
                        Text(NeedleFonts.name(store.choices.displayFont, in: NeedleFonts.titles))
                            .foregroundStyle(.secondary).fixedSize()
                    }
                }
                NavigationLink(value: Route.fonts(false)) {
                    HStack {
                        SettingLabel(title: "Text", detail: "The font of lists, menus, and everything else.", icon: "textformat", tint: .indigo)
                        Spacer(minLength: 8)
                        Text(NeedleFonts.name(store.choices.textFont, in: NeedleFonts.texts))
                            .foregroundStyle(.secondary).fixedSize()
                    }
                }
            }
            Section("Motion and touch") {
                toggle("Haptics", "A little tap on play, pause, and long presses.", "hand.tap.fill", .green, \.haptics)
                toggle("Reduce motion", "No slides or movement. Short fades stay.", "figure.walk.motion", .blue, \.reduceMotion)
            }
        }
        #if DEBUG
        // Test builds: -appearance-scroll player|colors|lists opens the page at that group.
        .task {
            guard let group = UserDefaults.standard.string(forKey: "appearance-scroll") else { return }
            try? await Task.sleep(for: .milliseconds(700))
            reader.scrollTo(group, anchor: .top)
        }
        #endif
        }
        .navigationTitle("Appearance")
        .themed()
        .fileImporter(isPresented: $addingTheme, allowedContentTypes: [UTType(filenameExtension: "toml") ?? .plainText, .plainText]) { result in
            guard case .success(let url) = result, let path = store.copyIn(url) else { return }
            Task {
                if let id = await store.ask({ try $0.importTheme(path: path) }) {
                    store.reloadThemes()
                    store.updateApp { $0.theme = id }
                }
            }
        }
    }

    @AppStorage(VideoShow.glowKey) private var videoGlow = true
    @AppStorage(NowPlayingView.swipeUpKey) private var swipeUpQueue = true

    private func toggle(_ title: String, _ detail: String, _ icon: String, _ tint: Color, _ key: WritableKeyPath<AppSettings, Bool>) -> some View {
        // Animated, so a row that shows under a switch (On mobile data, Softness) grows in.
        Toggle(isOn: Binding(get: { store.app[keyPath: key] }, set: { v in
            withAnimation(Motion.of(.snappy(duration: 0.3))) { store.updateApp { $0[keyPath: key] = v } }
        })) {
            SettingLabel(title: title, detail: detail, icon: icon, tint: tint)
        }
    }

    /// A theme file's colours, over its base.
    private func colors(of theme: ThemeInfo) -> ThemeColors {
        var c = ThemeColors.base(theme.base)
        if let v = theme.colors["page"].flatMap(Color.init(hex:)) { c.page = v }
        if let v = theme.colors["card"].flatMap(Color.init(hex:)) { c.card = v }
        if let v = theme.colors["text"].flatMap(Color.init(hex:)) { c.text = v }
        if let v = theme.colors["text_muted"].flatMap(Color.init(hex:)) { c.muted = v }
        if let v = theme.colors["accent"].flatMap(Color.init(hex:)) { c.accent = v }
        return c
    }
}

// MARK: - Pieces

/// The round accent check on a chosen card's corner.
private struct CheckBadge: View {
    @Environment(Store.self) private var store

    var body: some View {
        Image(systemName: "checkmark")
            .font(.system(size: 10, weight: .heavy))
            .foregroundStyle(store.colors.onAccent)
            .frame(width: 22, height: 22)
            .background(store.colors.accent, in: .circle)
            .overlay(Circle().strokeBorder(store.colors.card, lineWidth: 2))
            .accessibilityHidden(true)
    }
}

/// A look: a phone in its colours and its name; a tap chooses it.
private struct LookCard: View {
    @Environment(Store.self) private var store
    let name: String
    let note: String
    let chosen: Bool
    let colors: ThemeColors
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 6) {
                ThemeSketch(colors: colors)
                    .frame(height: 86)
                    .clipShape(.rect(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(chosen ? store.colors.accent : Color.secondary.opacity(0.25), lineWidth: chosen ? 2 : 1))
                    .overlay(alignment: .topTrailing) { if chosen { CheckBadge().offset(x: 6, y: -6) } }
                VStack(alignment: .leading, spacing: 1) {
                    Text(name).font(.needle(.subheadline).weight(.semibold)).lineLimit(1)
                    Text(note).font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .sensoryFeedback(.selection, trigger: chosen) { _, _ in store.app.haptics }
        .accessibilityLabel("\(name), \(note)")
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// A question as a row: its name and one line, and its two answers as small sketches.
private struct SketchRow<Choices: View>: View {
    let title: String
    let detail: String
    @ViewBuilder let choices: Choices

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 1) {
                Text(title)
                Text(detail).font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(2)
            }
            Spacer(minLength: 8)
            HStack(spacing: 8) { choices }
        }
        .padding(.vertical, 2)
    }
}

/// One answer: a small grey sketch with only what changes in the accent, and its name.
private struct SketchChoice: View {
    @Environment(Store.self) private var store
    let caption: String
    let chosen: Bool
    let part: PlayerSketch.Part
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(spacing: 3) {
                PlayerSketch(part: part)
                    .frame(width: 58, height: 52)
                    .clipShape(.rect(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(chosen ? store.colors.accent : Color.secondary.opacity(0.25), lineWidth: chosen ? 2 : 1))
                Text(caption).font(.needle(.caption2)).foregroundStyle(chosen ? .primary : .secondary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .sensoryFeedback(.selection, trigger: chosen) { _, _ in store.app.haptics }
        .accessibilityLabel(caption)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// Buttons: Play's six styles, two lines of three small sketches, each its Play in the accent
/// between two grey skips. An older Round or Minimal shows (and plays) as Accent.
private struct PlayButtonsRow: View {
    @Environment(Store.self) private var store
    private let three = Array(repeating: GridItem(.flexible(), spacing: 8), count: 3)

    var body: some View {
        let chosen = PlayStyle.of(store.app.controlStyle)
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 1) {
                Text("Buttons")
                Text("Play, pause, and skip").font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(2)
            }
            LazyVGrid(columns: three, spacing: 10) {
                ForEach(PlayStyle.allCases, id: \.self) { style in
                    Button { store.updateApp { $0.controlStyle = style.rawValue } } label: {
                        VStack(spacing: 3) {
                            PlaySketch(style: style)
                                .frame(height: 44)
                                .frame(maxWidth: .infinity)
                                .clipShape(.rect(cornerRadius: 8))
                                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(chosen == style ? store.colors.accent : Color.secondary.opacity(0.25), lineWidth: chosen == style ? 2 : 1))
                            Text(style.name).font(.needle(.caption2)).foregroundStyle(chosen == style ? .primary : .secondary).lineLimit(1)
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .sensoryFeedback(.selection, trigger: chosen == style) { _, _ in store.app.haptics }
                    .accessibilityLabel(style.name)
                    .accessibilityAddTraits(chosen == style ? .isSelected : [])
                }
            }
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Buttons")
    }
}

/// A sketch of the main buttons: a grey skip at each side of Play, the part that changes.
private struct PlaySketch: View {
    @Environment(Store.self) private var store
    let style: PlayStyle

    var body: some View {
        let ink = Ink(store)
        HStack(spacing: style == .wide ? 3 : 5) {
            Image(systemName: "backward.fill").font(.system(size: 7, weight: .bold)).foregroundStyle(ink.part)
            play(ink)
            Image(systemName: "forward.fill").font(.system(size: 7, weight: .bold)).foregroundStyle(ink.part)
        }
        .padding(.horizontal, style == .trio ? 5 : 0)
        .padding(.vertical, style == .trio ? 3 : 0)
        .overlay { if style == .trio { Capsule().strokeBorder(ink.part, lineWidth: 1) } }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ink.back)
        .accessibilityHidden(true)
    }

    @ViewBuilder
    private func play(_ ink: Ink) -> some View {
        switch style {
        case .accent: Circle().fill(ink.accent).frame(width: 18, height: 18)
        case .glass: Circle().fill(ink.accent.opacity(0.22)).overlay(Circle().strokeBorder(ink.accent.opacity(0.7), lineWidth: 1)).frame(width: 18, height: 18)
        case .wide: Capsule().fill(ink.accent).frame(width: 28, height: 16)
        case .ring: Circle().strokeBorder(ink.accent, lineWidth: 2).frame(width: 18, height: 18)
        case .square: RoundedRectangle(cornerRadius: 6, style: .continuous).fill(ink.accent).frame(width: 18, height: 18)
        case .trio: Capsule().fill(ink.accent).frame(width: 18, height: 13)
        }
    }
}

// MARK: - Pictures

/// Greys for the sketches, and the accent for the one part that changes.
private struct Ink {
    let back: Color
    let part: Color
    let soft: Color
    let accent: Color

    @MainActor init(_ store: Store) {
        let c = store.colors
        back = c.dark ? Color(white: 0.14) : Color(white: 0.9)
        part = c.muted.opacity(0.5)
        soft = c.muted.opacity(0.22)
        accent = c.accent
    }
}

/// A phone in a look's own colours: a title, a row of cards, and an accent button.
private struct ThemeSketch: View {
    let colors: ThemeColors

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Capsule().fill(colors.text).frame(width: 42, height: 5)
            HStack(spacing: 5) {
                ForEach(0..<3, id: \.self) { _ in RoundedRectangle(cornerRadius: 4).fill(colors.card) }
            }
            .frame(height: 26)
            Capsule().fill(colors.muted.opacity(0.7)).frame(width: 54, height: 3)
            Capsule().fill(colors.accent).frame(width: 34, height: 10)
        }
        .padding(9)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(colors.page)
        .accessibilityHidden(true)
    }
}

/// The parts of the player's sketch an answer changes.
private struct PlayerSketch: View {
    @Environment(Store.self) private var store
    enum Part { case square, record, skip, jump, rowsRoomy, rowsCompact }
    let part: Part

    var body: some View {
        let ink = Ink(store)
        if part == .rowsRoomy || part == .rowsCompact {
            rows(ink, compact: part == .rowsCompact)
        } else {
            player(ink)
        }
    }

    /// Song rows: a cover and two lines each; Compact fits more of them, smaller, closer.
    private func rows(_ ink: Ink, compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: compact ? 3 : 6) {
            ForEach(0..<(compact ? 5 : 3), id: \.self) { _ in
                HStack(spacing: 4) {
                    RoundedRectangle(cornerRadius: 1.5).fill(ink.accent).frame(width: compact ? 6 : 10, height: compact ? 6 : 10)
                    VStack(alignment: .leading, spacing: 1.5) {
                        Capsule().fill(ink.part).frame(width: 26, height: 2.5)
                        if !compact { Capsule().fill(ink.soft).frame(width: 18, height: 2) }
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ink.back)
        .accessibilityHidden(true)
    }

    private func player(_ ink: Ink) -> some View {
        VStack(spacing: 5) {
            switch part {
            case .square:
                RoundedRectangle(cornerRadius: 3).fill(ink.accent).frame(width: 26, height: 26)
            case .record:
                Circle().fill(ink.accent).frame(width: 26, height: 26)
                    .overlay(Circle().fill(ink.back).frame(width: 6, height: 6))
            case .skip, .jump, .rowsRoomy, .rowsCompact:
                RoundedRectangle(cornerRadius: 3).fill(ink.soft).frame(width: 22, height: 22)
            }
            let sides = part == .skip || part == .jump
            HStack(spacing: 7) {
                Image(systemName: part == .jump ? "gobackward.10" : "backward.fill").foregroundStyle(sides ? ink.accent : ink.part)
                Image(systemName: "play.fill").foregroundStyle(ink.part)
                Image(systemName: part == .jump ? "goforward.10" : "forward.fill").foregroundStyle(sides ? ink.accent : ink.part)
            }
            .font(.system(size: sides ? 8 : 6, weight: .bold))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ink.back)
        .accessibilityHidden(true)
    }
}
