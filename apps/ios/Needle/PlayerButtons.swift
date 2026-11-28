import SwiftUI

/// The player's buttons you choose (Settings › Appearance › Player buttons): the library's
/// `player_buttons`, in order. In the player, Shuffle, Previous, Play, Next, and Repeat sit in
/// its middle row, Favorite beside the song's name, and Lyrics, Speakers, and Queue at its foot,
/// each in the order chosen.
enum PlayerButtons {
    /// Every button, in Needle's own order.
    static let all = ["shuffle", "previous", "play", "next", "repeat", "favorite", "lyrics", "queue", "speakers"]
    /// The ones in the middle row.
    static let transport: Set<String> = ["shuffle", "previous", "play", "next", "repeat"]
    /// The ones at the foot (the player before 2.0.7; its pill of tools is fixed now).
    static let foot: Set<String> = ["lyrics", "speakers", "queue"]
    /// The ones the player obeys in this list: the main row. The heart beside the song's name
    /// has its own switch since 2.1.0 (`player_heart`; "favorite" stays in this list, so an
    /// older choice to hide it holds). The others stay in the saved list, in their places, for
    /// an older or a later version.
    static let shown: Set<String> = transport
    /// Those, in Needle's own order: what Settings shows and counts.
    static let editable = all.filter { shown.contains($0) }

    /// `full` with the shown buttons in `order` (in the shown ones' places); a hidden button
    /// keeps its place, and one added goes at the end.
    static func merged(_ full: [String], order: [String]) -> [String] {
        var rest = order[...]
        var result: [String] = []
        for name in full {
            if shown.contains(name) {
                if let next = rest.popFirst() { result.append(next) }
            } else {
                result.append(name)
            }
        }
        result.append(contentsOf: rest)
        return result
    }
    /// The iPhone's own first choice, as Apple Music's: Previous, Play, and Next in the middle,
    /// no Shuffle or Repeat (they are in Up Next).
    static let phoneDefault = all.filter { $0 != "shuffle" && $0 != "repeat" }

    /// The chosen buttons, known ones only, each once, with Play always there. The core's
    /// untouched default (every button, for the computers) is the iPhone's own default here.
    static func chosen(_ list: [String]) -> [String] {
        if list == all { return phoneDefault }
        var seen: [String] = []
        for name in list where all.contains(name) && !seen.contains(name) { seen.append(name) }
        if !seen.contains("play") { seen.insert("play", at: 0) }
        return seen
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
        default: "Speakers"
        }
    }

    /// The heart beside the song's name shows: its switch on, and not taken out of this list
    /// before 2.1.0.
    static func heart(_ choices: LibraryChoices) -> Bool {
        choices.playerHeart && chosen(choices.playerButtons).contains("favorite")
    }

    // MARK: The pill of tools under the player (`player_tools`, 2.1.0)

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
        case "lyrics": "Lyrics"
        case "queue": "Up Next"
        case "speakers": "Play on"
        case "sleep": "Sleep timer"
        case "speed": "Speed and pitch"
        case "sound": "Equalizer"
        case "loop": "A-B loop"
        case "video": "Video"
        default: "Time the lyrics"
        }
    }

    static func toolSymbol(_ tool: String) -> String {
        switch tool {
        case "lyrics": "quote.bubble"
        case "queue": "list.bullet"
        case "speakers": "airplayaudio"
        case "sleep": "moon"
        case "speed": "gauge.with.dots.needle.67percent"
        case "sound": "slider.vertical.3"
        case "loop": "repeat.1"
        case "video": "play.rectangle"
        default: "text.badge.checkmark"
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
        default: "airplayaudio"
        }
    }
}

/// Settings › Appearance › Player buttons: the ones in the player, to drag into order or take
/// out (Play/Pause always stays), and the ones not in it, to add.
struct PlayerButtonsView: View {
    @Environment(Store.self) private var store

    var body: some View {
        let full = PlayerButtons.chosen(store.choices.playerButtons)
        let list = full.filter { PlayerButtons.shown.contains($0) }
        let unused = PlayerButtons.editable.filter { !list.contains($0) }
        List {
            Section {
                ForEach(list, id: \.self) { name in
                    Label(PlayerButtons.name(name), systemImage: PlayerButtons.symbol(name))
                        .deleteDisabled(name == "play")
                }
                .onMove { from, to in
                    var next = list
                    next.move(fromOffsets: from, toOffset: to)
                    save(next)
                }
                .onDelete { at in
                    save(list.enumerated().filter { !at.contains($0.offset) || $0.element == "play" }.map(\.element))
                }
            } header: {
                Text("In the player")
            } footer: {
                Text("Drag to change the order of the middle row.")
            }
            if !unused.isEmpty {
                Section("Not in the player") {
                    ForEach(unused, id: \.self) { name in
                        Button { save(list + [name]) } label: {
                            HStack {
                                Label(PlayerButtons.name(name), systemImage: PlayerButtons.symbol(name))
                                Spacer()
                                Image(systemName: "plus.circle.fill").foregroundStyle(.green)
                            }
                        }
                        .foregroundStyle(.primary)
                        .accessibilityLabel("Add \(PlayerButtons.name(name))")
                    }
                }
            }
            Section {
                Toggle(isOn: Binding(get: { PlayerButtons.heart(store.choices) }, set: { on in
                    store.updateChoices {
                        $0.playerHeart = on
                        // A list from before 2.1.0 without the heart: put it back, so the switch
                        // means what it says.
                        if on, !PlayerButtons.chosen($0.playerButtons).contains("favorite") {
                            $0.playerButtons = PlayerButtons.chosen($0.playerButtons) + ["favorite"]
                        }
                    }
                })) {
                    Label("Heart", systemImage: "heart")
                }
            } footer: {
                Text("Beside the song's name in the player.")
            }
            toolsSections
            Section {
                Button("Reset") {
                    store.updateChoices {
                        $0.playerButtons = PlayerButtons.all
                        $0.playerHeart = true
                        $0.playerTools = PlayerButtons.defaultTools
                    }
                }
                .disabled(list == PlayerButtons.phoneDefault.filter { PlayerButtons.shown.contains($0) }
                    && PlayerButtons.heart(store.choices)
                    && PlayerButtons.chosenTools(store.choices.playerTools) == PlayerButtons.defaultTools)
            }
        }
        .environment(\.editMode, .constant(.active))
        .navigationTitle("Player buttons")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
    }

    /// The pill under the player: a small picture of it, its tools to drag into order or take
    /// out, and the others to add while there is room. More always ends it, with the rest.
    @ViewBuilder
    private var toolsSections: some View {
        let tools = PlayerButtons.chosenTools(store.choices.playerTools)
        let unused = PlayerButtons.tools.filter { !tools.contains($0) }
        let full = tools.count >= PlayerButtons.maxTools
        Section {
            // The picture: the pill as the player shows it.
            HStack(spacing: 0) {
                ForEach(tools + ["more"], id: \.self) { tool in
                    Image(systemName: tool == "more" ? "ellipsis" : PlayerButtons.toolSymbol(tool))
                        .font(.system(size: 17))
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(height: 44)
            .background(.secondary.opacity(0.18), in: .capsule)
            .padding(.vertical, 4)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("The pill: " + (tools.map(PlayerButtons.toolName) + ["More"]).joined(separator: ", "))
            .moveDisabled(true)
            .deleteDisabled(true)
            ForEach(tools, id: \.self) { tool in
                Label(PlayerButtons.toolName(tool), systemImage: PlayerButtons.toolSymbol(tool))
            }
            .onMove { from, to in
                var next = tools
                next.move(fromOffsets: from, toOffset: to)
                saveTools(next)
            }
            .onDelete { at in
                saveTools(tools.enumerated().filter { !at.contains($0.offset) }.map(\.element))
            }
            Label("More", systemImage: "ellipsis")
                .foregroundStyle(.secondary)
                .moveDisabled(true)
                .deleteDisabled(true)
        } header: {
            Text("Under the player")
        } footer: {
            Text("Up to \(PlayerButtons.maxTools), then More, which holds every tool not in the pill.")
        }
        if !unused.isEmpty {
            Section {
                ForEach(unused, id: \.self) { tool in
                    Button { saveTools(tools + [tool]) } label: {
                        HStack {
                            Label(PlayerButtons.toolName(tool), systemImage: PlayerButtons.toolSymbol(tool))
                            Spacer()
                            Image(systemName: "plus.circle.fill").foregroundStyle(full ? AnyShapeStyle(.secondary) : AnyShapeStyle(.green))
                        }
                    }
                    .foregroundStyle(.primary)
                    .disabled(full)
                    .accessibilityLabel("Add \(PlayerButtons.toolName(tool))")
                }
            } header: {
                Text("In More")
            } footer: {
                if full { Text("The pill is full: take one out to add another.") }
            }
        }
    }

    /// Saves the pill's tools, from the library's choices as they are (never a fresh record).
    private func saveTools(_ tools: [String]) {
        store.updateChoices { $0.playerTools = PlayerButtons.chosenTools(tools) }
    }

    /// Saves the shown buttons in this order; the hidden ones keep their places.
    private func save(_ list: [String]) {
        let full = PlayerButtons.chosen(store.choices.playerButtons)
        store.updateChoices { $0.playerButtons = PlayerButtons.chosen(PlayerButtons.merged(full, order: list)) }
    }
}
