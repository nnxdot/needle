import SwiftUI

/// The player's buttons you choose (Settings › Appearance › Layout › Player buttons): the
/// settings' `player_buttons`, in order, as on Windows. Those up to the last of Previous, Play,
/// and Next sit before the song's screen, the rest after it; every button not in the bar waits
/// in the ••• menu at its end.
enum PlayerButtons {
    /// The core's buttons for every system, in Needle's own order (`model::PLAYER_BUTTONS`),
    /// and the settings' list until it is changed.
    static let core = ["shuffle", "previous", "play", "next", "repeat", "favorite", "lyrics", "queue", "speakers"]
    /// Every button the Mac's player has: the core's, then the computers' (`MORE_BUTTONS`).
    static let all = core + ["volume", "sleep", "speed", "loop", "sound", "mini"]
    /// The bar out of the box, as on Windows: the rest are in the ••• menu.
    static let short = ["previous", "play", "next", "favorite", "lyrics", "queue", "volume"]

    /// The chosen buttons, known ones only, each once, with Play always there. A list never
    /// changed (the core's whole list, which every Needle before 2.0 kept) is the short one.
    static func chosen(_ list: [String]) -> [String] {
        if list == core { return short }
        var seen: [String] = []
        for name in list where all.contains(name) && !seen.contains(name) { seen.append(name) }
        if !seen.contains("play") { seen.insert("play", at: 0) }
        return seen
    }

    // MARK: The big player's pill of tools (`player_tools`, 2.1.0, as on the phones)

    /// Every tool the pill can hold, in Needle's own order (the core's `PLAYER_TOOLS`).
    static let tools = ["lyrics", "queue", "speakers", "sleep", "speed", "sound", "loop", "video", "timing"]
    /// The most tools in the pill; More always comes after them.
    static let maxTools = 4
    /// Needle's own pill.
    static let defaultTools = ["lyrics", "queue", "speakers", "sleep"]

    /// The pill's tools as chosen: known ones only, each once, at most four (the core cleans
    /// them the same way).
    static func chosenTools(_ list: [String]) -> [String] {
        var seen: [String] = []
        for name in list where tools.contains(name) && !seen.contains(name) { seen.append(name) }
        return Array(seen.prefix(maxTools))
    }

    static func toolName(_ tool: String) -> String {
        switch tool {
        case "queue": "Up next"
        case "speakers": "Play on"
        case "sound": "Equalizer"
        case "video": "Video"
        case "timing": "Time the lyrics"
        default: name(tool)
        }
    }

    static func toolSymbol(_ tool: String) -> String {
        switch tool {
        case "video": "play.rectangle"
        case "timing": "text.badge.checkmark"
        default: symbol(tool)
        }
    }

    /// The buttons before the screen, and after it, of a list already chosen.
    static func split(_ list: [String]) -> (before: [String], after: [String]) {
        let cut = (list.lastIndex { ["previous", "play", "next"].contains($0) } ?? 0) + 1
        return (Array(list[..<cut]), Array(list[cut...]))
    }

    static func name(_ button: String) -> String {
        switch button {
        case "shuffle": "Shuffle"
        case "previous": "Previous"
        case "play": "Play/Pause"
        case "next": "Next"
        case "repeat": "Repeat"
        case "favorite": "Favorite"
        case "lyrics": "Lyrics"
        case "queue": "Queue"
        case "volume": "Volume"
        case "sleep": "Sleep timer"
        case "speed": "Speed and pitch"
        case "loop": "A–B loop"
        case "sound": "Equalizer and sound tools"
        case "mini": "Mini player"
        default: "Speakers"
        }
    }

    static func symbol(_ button: String) -> String {
        switch button {
        case "shuffle": "shuffle"
        case "previous": "backward.fill"
        case "play": "playpause.fill"
        case "next": "forward.fill"
        case "repeat": "repeat"
        case "favorite": "heart"
        case "lyrics": "quote.bubble"
        case "queue": "list.bullet"
        case "volume": "speaker.wave.2.fill"
        case "sleep": "moon"
        case "speed": "gauge.with.dots.needle.67percent"
        case "loop": "arrow.left.and.right"
        case "sound": "slider.vertical.3"
        case "mini": "pip"
        default: "airplayaudio"
        }
    }
}

/// One of the player's buttons, as the player bar draws it.
struct PlayerButton: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow
    let name: String
    /// The play sign's size.
    var play: CGFloat = 30
    /// The volume's slider width (none: only its button).
    var volumeWidth: CGFloat = 64
    /// Clicks on Shuffle, for its bounce (shuffling a view changes nothing it shows).
    @State private var shuffles = 0
    /// Clicks on Repeat, for its bounce: ⌘R changes it with no bounce.
    @State private var repeats = 0
    @State private var playClicked = Date.distantPast

    var body: some View {
        let colors = store.colors
        let repeatMode = store.playback?.repeat ?? "off"
        switch name {
        case "shuffle":
            Button { shuffles += 1; store.shuffleButton() } label: { Image(systemName: "shuffle").lit(store.shuffleOn, colors.accent).bounce(on: shuffles) }
                .buttonStyle(.borderless)
                .help(store.shuffleHelp)
                .accessibilityLabel("Shuffle")
                .accessibilityValue(store.settings.shuffleStays ? (store.shuffleOn ? "On" : "Off") : "")
        case "previous":
            Button { store.previous() } label: { Image(systemName: "backward.fill") }
                .buttonStyle(.borderless)
                .help("Previous · ⌘←")
                .accessibilityLabel("Previous")
        case "play":
            // Play has its shape, in the listener's Play style and the accent, as in the big
            // player (the bars' polish, 2026-11-23).
            BarPlay(size: play + 8)
        case "next":
            Button { store.next() } label: { Image(systemName: "forward.fill") }
                .buttonStyle(.borderless)
                .help("Next · ⌘→")
                .accessibilityLabel("Next")
        case "repeat":
            Button { repeats += 1; store.cycleRepeat() } label: {
                Image(systemName: repeatMode == "one" ? "repeat.1" : "repeat")
                    .foregroundStyle(repeatMode == "off" ? colors.ink2 : colors.accent)
                    .bounce(on: repeats)
            }
            .buttonStyle(.borderless)
            .help(repeatMode == "off" ? "Repeat is off" : repeatMode == "all" ? "Repeating the queue" : "Repeating this track")
            .accessibilityLabel("Repeat")
            .accessibilityValue(repeatMode == "off" ? "Off" : repeatMode == "all" ? "All" : "One")
        case "favorite":
            if store.likeSource != nil {
                // A signed-in source's song (in the library or not): the heart likes it there.
                LikeHeart(size: 14)
            } else if store.current == nil, store.playback?.hasSong == true {
                // A source's song that cannot be liked: no heart.
                EmptyView()
            } else {
                // Always there (dimmed with nothing playing), so the bar keeps its width.
                Heart(on: store.current?.favorite ?? false, size: 14) {
                    if let c = store.current { store.toggleFavorite([c]) }
                }
                .disabled(store.current == nil)
            }
        case "lyrics": PanelButton(panel: .lyrics, icon: "quote.bubble", help: "Lyrics · ⌘L")
        case "queue": QueueButton()
        case "speakers": SpeakersButton()
        case "volume": VolumeControl(width: volumeWidth)
        case "sleep": SleepButton()
        case "speed": SpeedButton()
        case "loop":
            let looping = store.playback?.loopStart != nil
            Button { store.loopButton() } label: {
                Image(systemName: "arrow.left.and.right").foregroundStyle(looping || store.loopStart != nil ? colors.accent : colors.ink2)
            }
            .buttonStyle(.borderless)
            .disabled(store.playback?.hasSong != true)
            .help(looping ? "Clear the A–B loop" : store.loopStart != nil ? "Set point B" : "A–B loop: set point A")
            .accessibilityLabel("A–B loop")
        case "sound":
            Button { store.navigate(.sound) } label: { Image(systemName: "slider.vertical.3").foregroundStyle(colors.ink2) }
                .buttonStyle(.borderless)
                .help("Equalizer and sound tools")
                .accessibilityLabel("Equalizer and sound tools")
        case "mini":
            Button { openWindow(id: "mini") } label: { Image(systemName: "pip").foregroundStyle(colors.ink2) }
                .buttonStyle(.borderless)
                .help("Mini player · ⌥⌘M")
                .accessibilityLabel("Mini player")
        default: EmptyView()
        }
    }
}

/// Player buttons, as a row that opens: a small copy of the player bar to drag buttons into,
/// out of, and along, and the buttons not in it on one line below. A click on one also takes
/// it out or puts it at the end.
struct PlayerButtonsEditor: View {
    private var store: Store { .shared }

    var body: some View {
        let list = PlayerButtons.chosen(store.settings.playerButtons)
        let (before, after) = PlayerButtons.split(list)
        let unused = PlayerButtons.all.filter { !list.contains($0) }
        VStack(alignment: .leading, spacing: 12) {
            // The bar.
            HStack(spacing: 6) {
                ForEach(before, id: \.self) { slot($0, in: list) }
                RoundedRectangle(cornerRadius: Radius.small, style: .continuous)
                    .fill(Color.primary.opacity(0.07))
                    .frame(width: 120, height: 26)
                    .overlay(Text("Song").font(.needle(.caption2)).foregroundStyle(.tertiary))
                    .dropTarget(RoundedRectangle(cornerRadius: Radius.small, style: .continuous)) { names in
                        guard let name = names.first else { return false }
                        save(insert(name, at: before.count, into: list))
                        return true
                    }
                    .accessibilityHidden(true)
                ForEach(after, id: \.self) { slot($0, in: list) }
                Image(systemName: "ellipsis").foregroundStyle(.tertiary).frame(width: 26)
                    .accessibilityHidden(true)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Capsule().fill(Color.primary.opacity(0.05)))
            .overlay(Capsule().strokeBorder(Color.primary.opacity(0.1)))
            .dropTarget(Capsule(), ring: true) { names in
                guard let name = names.first else { return false }
                save(insert(name, at: list.count, into: list))
                return true
            }
            // The buttons not in the bar.
            HStack(spacing: 6) {
                Text(unused.isEmpty ? "Every button is in the bar." : "Not in the bar:")
                    .font(.needle(.callout)).foregroundStyle(.secondary)
                ForEach(unused, id: \.self) { name in
                    icon(name)
                        .onTapGesture { save(list + [name]) }
                        .draggable(name)
                        .help("Add \(PlayerButtons.name(name))")
                        .accessibilityElement()
                        .accessibilityLabel("Add \(PlayerButtons.name(name))")
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction { save(list + [name]) }
                }
                Spacer()
                Button("Reset") { save(PlayerButtons.short) }
                    .disabled(list == PlayerButtons.short)
            }
            .frame(minHeight: 30)
            .dropTarget(RoundedRectangle(cornerRadius: Radius.small, style: .continuous), outset: 6) { names in
                guard let name = names.first, name != "play" else { return false }
                save(list.filter { $0 != name })
                return true
            }
            Text("Drag buttons along the bar, or out of it. Play/Pause always stays.")
                .font(.needle(.caption)).foregroundStyle(.secondary)
            Divider().padding(.vertical, 2)
            BigPlayerToolsEditor()
        }
        .padding(.vertical, 4)
    }

    /// A button in the bar: dragged along it or out of it; a click takes it out.
    private func slot(_ name: String, in list: [String]) -> some View {
        icon(name, lit: true)
            .onTapGesture { if name != "play" { save(list.filter { $0 != name }) } }
            .draggable(name)
            .dropTarget(RoundedRectangle(cornerRadius: Radius.small, style: .continuous)) { names in
                guard let moved = names.first, moved != name else { return false }
                save(insert(moved, at: list.firstIndex(of: name) ?? list.count, into: list))
                return true
            }
            .help(name == "play" ? "Play/Pause always stays" : "Drag to move · click to take out")
            .accessibilityElement()
            .accessibilityLabel(PlayerButtons.name(name))
            .accessibilityHint(name == "play" ? "" : "In the player bar")
            .accessibilityAction(named: "Move left") { move(name, by: -1, in: list) }
            .accessibilityAction(named: "Move right") { move(name, by: 1, in: list) }
            .accessibilityAction(named: "Take out") { if name != "play" { save(list.filter { $0 != name }) } }
    }

    private func icon(_ name: String, lit: Bool = false) -> some View {
        Image(systemName: PlayerButtons.symbol(name))
            .font(.system(size: 13))
            .foregroundStyle(lit ? Color.primary : .secondary)
            .frame(width: 26, height: 26)
            .background(RoundedRectangle(cornerRadius: Radius.small, style: .continuous).fill(Color.primary.opacity(lit ? 0 : 0.06)))
            .contentShape(Rectangle())
    }

    /// `list` with `name` at `index` (moved there when it is in the list already).
    private func insert(_ name: String, at index: Int, into list: [String]) -> [String] {
        var next = list
        var at = index
        if let old = next.firstIndex(of: name) {
            next.remove(at: old)
            if old < at { at -= 1 }
        }
        next.insert(name, at: min(max(0, at), next.count))
        return next
    }

    private func move(_ name: String, by step: Int, in list: [String]) {
        guard let i = list.firstIndex(of: name) else { return }
        let to = min(max(0, i + step), list.count - 1)
        var next = list
        next.swapAt(i, to)
        save(next)
    }

    private func save(_ list: [String]) {
        store.set(["player_buttons": PlayerButtons.chosen(list)])
    }
}

/// The big player's own buttons (2.1.0, as on the phones): a small copy of its pill of tools,
/// up to four and then More, which holds the rest; the tools not in it on one line below; and
/// the heart beside the song's name. A click takes a tool out or puts it at the end; a drag
/// moves it along.
struct BigPlayerToolsEditor: View {
    private var store: Store { .shared }

    var body: some View {
        let tools = PlayerButtons.chosenTools(store.settings.playerTools)
        let unused = PlayerButtons.tools.filter { !tools.contains($0) }
        let full = tools.count >= PlayerButtons.maxTools
        VStack(alignment: .leading, spacing: 12) {
            Text("The big player").font(.needle(.callout).weight(.semibold))
            // The pill.
            HStack(spacing: 6) {
                ForEach(tools, id: \.self) { slot($0, in: tools) }
                Image(systemName: "ellipsis").foregroundStyle(.tertiary).frame(width: 26)
                    .help("More: every tool not in the pill")
                    .accessibilityLabel("More, always last")
            }
            .frame(minWidth: 160, minHeight: 26, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Capsule().fill(Color.primary.opacity(0.05)))
            .overlay(Capsule().strokeBorder(Color.primary.opacity(0.1)))
            .dropTarget(Capsule(), ring: true) { names in
                guard let name = names.first, PlayerButtons.tools.contains(name), tools.contains(name) || !full else { return false }
                save(tools.filter { $0 != name } + [name])
                return true
            }
            HStack(spacing: 6) {
                Text(unused.isEmpty ? "Every tool is in the pill." : full ? "In More (the pill is full):" : "In More:")
                    .font(.needle(.callout)).foregroundStyle(.secondary)
                ForEach(unused, id: \.self) { name in
                    icon(name)
                        .opacity(full ? 0.45 : 1)
                        .onTapGesture { if !full { save(tools + [name]) } }
                        .draggable(name)
                        .help(full ? "\(PlayerButtons.toolName(name)): take one out of the pill first" : "Add \(PlayerButtons.toolName(name))")
                        .accessibilityElement()
                        .accessibilityLabel("Add \(PlayerButtons.toolName(name))")
                        .accessibilityAddTraits(.isButton)
                        .accessibilityAction { if !full { save(tools + [name]) } }
                }
                Spacer()
                Button("Reset") { store.set(["player_tools": PlayerButtons.defaultTools, "player_heart": true]) }
                    .disabled(tools == PlayerButtons.defaultTools && store.settings.playerHeart)
            }
            .frame(minHeight: 30)
            .dropTarget(RoundedRectangle(cornerRadius: Radius.small, style: .continuous), outset: 6) { names in
                guard let name = names.first, tools.contains(name) else { return false }
                save(tools.filter { $0 != name })
                return true
            }
            Toggle("Heart beside the song's name", isOn: Binding(get: { store.settings.playerHeart }, set: { store.set(["player_heart": $0]) }))
                .toggleStyle(.switch)
                .controlSize(.small)
            Text("Up to \(PlayerButtons.maxTools) tools, then More.")
                .font(.needle(.caption)).foregroundStyle(.secondary)
        }
    }

    /// A tool in the pill: dragged along it or out of it; a click takes it out.
    private func slot(_ name: String, in tools: [String]) -> some View {
        icon(name, lit: true)
            .onTapGesture { save(tools.filter { $0 != name }) }
            .draggable(name)
            .dropTarget(RoundedRectangle(cornerRadius: Radius.small, style: .continuous)) { names in
                guard let moved = names.first, moved != name, PlayerButtons.tools.contains(moved),
                      tools.contains(moved) || tools.count < PlayerButtons.maxTools else { return false }
                var next = tools.filter { $0 != moved }
                next.insert(moved, at: next.firstIndex(of: name) ?? next.count)
                save(next)
                return true
            }
            .help("\(PlayerButtons.toolName(name)) · drag to move · click to take out")
            .accessibilityElement()
            .accessibilityLabel(PlayerButtons.toolName(name))
            .accessibilityHint("In the big player's pill")
            .accessibilityAction(named: "Take out") { save(tools.filter { $0 != name }) }
    }

    private func icon(_ name: String, lit: Bool = false) -> some View {
        Image(systemName: PlayerButtons.toolSymbol(name))
            .font(.system(size: 13))
            .foregroundStyle(lit ? Color.primary : .secondary)
            .frame(width: 26, height: 26)
            .background(RoundedRectangle(cornerRadius: Radius.small, style: .continuous).fill(Color.primary.opacity(lit ? 0 : 0.06)))
            .contentShape(Rectangle())
    }

    private func save(_ tools: [String]) {
        store.set(["player_tools": PlayerButtons.chosenTools(tools)])
    }
}

extension View {
    /// In the accent colour while `on` (a button that is lit), as it is otherwise.
    @ViewBuilder
    func lit(_ on: Bool, _ color: Color) -> some View {
        if on { foregroundStyle(color) } else { self }
    }
}

/// The play sign's change to pause and back: a morph only just after a click on it (and not
/// with Reduce motion); Space, a media key or the song's end change it at once.
@MainActor
func playMorph(clicked: Date) -> ContentTransition {
    Store.shared.motion && clicked.timeIntervalSinceNow > -2 ? .symbolEffect(.replace) : .identity
}

extension View {
    /// A small bounce of the symbol each time `value` changes (a click on Shuffle, Repeat, or
    /// the heart); none with Reduce motion.
    @MainActor
    func bounce<V: Equatable>(on value: V) -> some View {
        symbolEffect(.bounce, options: .nonRepeating, value: value)
            .symbolEffectsRemoved(!Store.shared.motion)
    }
}
