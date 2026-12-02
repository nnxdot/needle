import SwiftUI
import UniformTypeIdentifiers

/// The sidebar: the library, collections, and playlists; songs dropped on a
/// playlist join it, and on Favorites become favorites. Folded to a strip of icons with the
/// compact sidebar.
struct Sidebar: View {
    private var store: Store { .shared }

    var body: some View {
        let rail = false
        List(selection: Binding<Route?>(get: { store.route.sidebarRoute }, set: { if let to = $0 { store.navigate(to) } })) {
            Section {
                item("Home", "house", .home)
                item("Radio", "dot.radiowaves.left.and.right", .radio)
                item("Songs", "music.note", .songs)
                item("Albums", "square.stack", .albums)
                item("Artists", "music.mic", .artists)
                item("Folders", "folder", .folders)
            }
            Section {
                item("Favorites", "heart", .favorites)
                    .dropTarget(RoundedRectangle(cornerRadius: 6, style: .continuous), outset: 8) { ids in
                        store.addToFavorites(ids)
                        return true
                    }
                item("Recently added", "clock", .recent)
                item("Listening history", "chart.line.uptrend.xyaxis", .history)
                item("Genre map", "circle.hexagongrid", .genreMap)
                item("Library in numbers", "chart.bar", .numbers)
                ForEach(store.settings.layout.collections, id: \.self) { key in
                    if let c = Collections.find(key) {
                        item(c.name, c.icon, .collection(key))
                            .contextMenu {
                                Button("Remove from the Sidebar") { setCollection(key, on: false) }
                            }
                    }
                }
            } header: {
                if !rail {
                    HStack {
                        Text("Collections")
                        Spacer()
                        Menu {
                            Text("Show in the sidebar")
                            ForEach(Collections.more, id: \.key) { c in
                                Toggle(c.name, isOn: Binding(
                                    get: { store.settings.layout.collections.contains(c.key) },
                                    set: { setCollection(c.key, on: $0) }))
                            }
                        } label: {
                            HeaderPlus()
                        }
                        // Drawn as plainly as the Playlists +: a borderless menu had its own
                        // size and shape beside the button's.
                        .menuStyle(.button)
                        .buttonStyle(.plain)
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .help("Add a collection")
                        .accessibilityLabel("Add a collection")
                    }
                }
            }
            Section {
                ForEach(store.playlists, id: \.id) { playlist in
                    PlaylistRow(playlist: playlist, rail: rail)
                        .tag(Route.playlist(playlist.id))
                }
                if store.playlists.isEmpty && !rail {
                    Text("Save a search or a set of tracks and it will appear here.")
                        .font(.needle(.caption))
                        .foregroundStyle(.secondary)
                        .selectionDisabled()
                }
            } header: {
                if !rail {
                    HStack {
                        Text("Playlists")
                        Spacer()
                        Button { store.editor = .new() } label: { HeaderPlus() }
                            .buttonStyle(.plain)
                            .help("New playlist")
                            .accessibilityLabel("New playlist")
                    }
                }
            }
        }
        .listStyle(.sidebar)
        // The theme's accent, not an open page's. The list is never made anew for a colour:
        // a list replaced while AppKit still drew its rows crashed Needle (SwiftUI's
        // AGGraphGetAttributeSubgraph). AppKit keeps the highlight's colour from when the list
        // was made, so a new accent shows there at the next start.
        .tint(store.playerAccent)
        .listItemTint(.fixed(store.playerAccent))
        .safeAreaInset(edge: .bottom, spacing: 0) { footer(rail: rail) }
    }

    private func item(_ name: String, _ icon: String, _ route: Route) -> some View {
        Label(name, systemImage: icon)
            .labelStyle(SidebarLabel(rail: store.settings.layout.sidebarHidden && store.settings.layout.compactSidebar,
                                     ink: store.colors.ink2, selected: store.route.sidebarRoute == route))
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
            .tag(route)
            .help(name)
            // On an album's page Albums is already chosen, so choosing it again is no change:
            // a click on it goes back to all the albums.
            .simultaneousGesture(TapGesture().onEnded {
                if store.route != route, store.route.sidebarRoute == route { store.navigate(route) }
            })
    }

    private func setCollection(_ key: String, on: Bool) {
        var list = store.settings.layout.collections.filter { $0 != key }
        if on { list.append(key) }
        store.setLayout(["collections": list])
    }

    @ViewBuilder
    private func footer(rail: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            if store.scan.running {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    if !rail {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(store.scan.scanned == 0 ? "Importing…" : "Importing · \(store.scan.scanned.formatted()) files")
                                .font(.needle(.callout).weight(.medium))
                            Text(store.scan.current).font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                        }
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .pane(RoundedRectangle(cornerRadius: Radius.small, style: .continuous))
                .padding(.bottom, 4)
            }
            footerButton("Add music folder", "folder.badge.plus", rail) { store.addFolder() }
            footerButton("Fix my library", "wrench.and.screwdriver", rail) { store.navigate(.doctor) }
            footerButton("Import", "square.and.arrow.down", rail) { store.navigate(.importing) }
            SettingsLink {
                footerLabel("Settings", "gearshape", rail)
            }
            .buttonStyle(.plain)
            .padding(.vertical, 4)
            .padding(.horizontal, 8)
            .help("Settings · ⌘,")
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
    }

    private func footerButton(_ name: String, _ icon: String, _ rail: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            footerLabel(name, icon, rail)
        }
        .buttonStyle(.plain)
        .padding(.vertical, 4)
        .padding(.horizontal, 8)
        .help(name)
        .accessibilityLabel(name)
    }
}

/// A footer button's icon and name. The icons sit in one column, so the names line up with each
/// other and with the rows above.
private func footerLabel(_ name: String, _ icon: String, _ rail: Bool) -> some View {
    HStack(spacing: 7) {
        Image(systemName: icon)
            .font(rail ? .title3 : .body)
            .foregroundStyle(.secondary)
            .frame(width: 20)
        if !rail { Text(name) }
    }
    .frame(maxWidth: .infinity, alignment: rail ? .center : .leading)
    .contentShape(Rectangle())
}

/// A sidebar label, or its icon alone on the folded strip.
struct SidebarLabel: LabelStyle {
    let rail: Bool
    /// The icon's colour: the window's own second ink (the main window's look, or the Settings
    /// window's, which never takes an album's colours).
    let ink: Color
    /// The chosen row: its icon takes the colour the row's words take when chosen.
    var selected = false

    func makeBody(configuration: Configuration) -> some View {
        // The icons in a solid colour of the theme's, not the sidebar's see-through glass
        // (vibrancy): in Mission Control's picture of the window that glass is dropped, and the
        // icons vanished and flickered while the words stayed. The chosen row's in the words'
        // own style, which the list changes for the chosen row.
        let style = selected ? AnyShapeStyle(.primary) : AnyShapeStyle(ink)
        if rail {
            configuration.icon.font(.needle(.title3)).foregroundStyle(style).frame(maxWidth: .infinity)
        } else {
            Label { configuration.title } icon: { configuration.icon.foregroundStyle(style) }
        }
    }
}

/// A playlist in the sidebar: its covers, its name, a menu, and a place to drop songs.
struct PlaylistRow: View {
    private var store: Store { .shared }
    let playlist: Playlist
    let rail: Bool
    @State private var confirmDelete = false

    var body: some View {
        HStack(spacing: 8) {
            PlaylistArt(playlist: playlist, side: rail ? 28 : 20)
            if !rail {
                Text(playlist.name).lineLimit(1)
                // A playlist on a music server, marked as its songs are.
                if store.settings.serverMark, let source = playlist.source, SourceMark.isCatalogue(source) {
                    // An Apple Music (or a plugin's) playlist: its source's mark.
                    SourceMark(source: source, size: 10).foregroundStyle(.secondary).help("From \(source.name)")
                } else if playlist.server && store.settings.serverMark {
                    let words = playlist.readOnly ? "Read-only on the server" : "On your music server"
                    Image(systemName: "server.rack").font(.needle(.caption2)).foregroundStyle(.secondary)
                        .help(words).accessibilityLabel(words)
                }
                if playlist.smart {
                    Spacer()
                    Image(systemName: "sparkles").font(.needle(.caption2)).foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: rail ? .center : .leading)
        .help(playlist.name)
        .modifier(PlaylistDrop(playlist: playlist, shape: RoundedRectangle(cornerRadius: 6, style: .continuous), outset: rail ? 0 : 8))
        .contextMenu {
            Button("Play") { playAll(shuffle: false) }
            Button("Shuffle") { playAll(shuffle: true) }
            Button("Add to Queue") { enqueue() }
            Divider()
            if !playlist.readOnly && playlist.canRename {
                Button(playlist.smart ? "Edit Playlist or Rules…" : "Edit Playlist…") {
                    store.editor = store.playlistModel(playlist.id)
                }
            }
            Button("Export as M3U8…") { export() }
            if !playlist.readOnly && playlist.canDelete {
                Divider()
                Button("Delete Playlist…", role: .destructive) { confirmDelete = true }
            }
        }
        .confirmationDialog("Delete “\(playlist.name)”?", isPresented: $confirmDelete) {
            Button("Delete Playlist", role: .destructive) { store.deletePlaylist(playlist.id) }
        } message: {
            Text(playlist.server ? "It is deleted on your music server too. Your music files are untouched." : "Your music files are untouched.")
        }
    }

    private func playAll(shuffle: Bool) {
        let id = playlist.id
        // Gone meanwhile: never an empty rule, which plays the whole library.
        guard let model = store.playlistModel(id) else { store.playlistGone(id); return }
        let rule = model.query ?? ""
        let reason = "From your playlist \(playlist.name)"
        // Picked songs: the core's play of the playlist (a waiting account playlist is read first).
        if rule.isEmpty { store.playPlaylist(id, shuffle: shuffle); return }
        Task {
            _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: shuffle, reason: reason) }
        }
    }

    private func enqueue() {
        let id = playlist.id
        guard let model = store.playlistModel(id) else { store.playlistGone(id); return }
        // Picked songs: `queue_playlist` (a waiting account playlist is read first).
        if model.query == nil { store.queuePlaylist(id, next: false); return }
        Task {
            if let songs = await store.ask({ try $0.playlistSongs(id: id) }) {
                store.enqueue(songs.map(\.id))
            }
        }
    }

    private func export() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "\(playlist.name).m3u8"
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        let id = playlist.id
        store.job { try $0.exportPlaylist(id: id, path: path); return "Playlist exported." }
    }
}

/// The folded compact sidebar: a strip of icons beside the page, as in Apple Music, on the
/// window's own background. Search opens the palette; the pages and playlists go there.
struct Rail: View {
    private var store: Store { .shared }
    static let width: CGFloat = 56

    var body: some View {
        VStack(spacing: 4) {
            button("Search · ⌘F", "magnifyingglass", selected: false) { store.palette = true }
                .padding(.bottom, 6)
            ScrollView(showsIndicators: false) {
                VStack(spacing: 4) {
                    page("Home", "house", .home)
                    page("Radio", "dot.radiowaves.left.and.right", .radio)
                    page("Songs", "music.note", .songs)
                    page("Albums", "square.stack", .albums)
                    page("Artists", "music.mic", .artists)
                    page("Folders", "folder", .folders)
                    Divider().padding(.vertical, 4).padding(.horizontal, 12)
                    page("Favorites", "heart", .favorites)
                        .dropTarget(Capsule()) { ids in
                            store.addToFavorites(ids)
                            return true
                        }
                    page("Recently added", "clock", .recent)
                    page("Listening history", "chart.line.uptrend.xyaxis", .history)
                    page("Genre map", "circle.hexagongrid", .genreMap)
                    page("Library in numbers", "chart.bar", .numbers)
                    ForEach(store.settings.layout.collections, id: \.self) { key in
                        if let c = Collections.find(key) { page(c.name, c.icon, .collection(key)) }
                    }
                    if !store.playlists.isEmpty {
                        Divider().padding(.vertical, 4).padding(.horizontal, 12)
                        ForEach(store.playlists, id: \.id) { playlist in
                            Button { store.navigate(.playlist(playlist.id)) } label: {
                                PlaylistArt(playlist: playlist, side: 26)
                                    .frame(width: 40, height: 36)
                                    .background(selectedBackground(store.route == .playlist(playlist.id)))
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .help(playlist.name)
                            .accessibilityLabel(playlist.name)
                            .accessibilityAddTraits(store.route == .playlist(playlist.id) ? .isSelected : [])
                            .modifier(PlaylistDrop(playlist: playlist, shape: Capsule(), outset: 0))
                        }
                    }
                }
            }
            Spacer(minLength: 8)
            button("Add music folder", "folder.badge.plus", selected: false) { store.addFolder() }
            button("Fix my library", "wrench.and.screwdriver", selected: store.route == .doctor) { store.navigate(.doctor) }
            button("Import", "square.and.arrow.down", selected: store.route == .importing) { store.navigate(.importing) }
            SettingsLink { icon("gearshape", selected: false) }
                .buttonStyle(.plain)
                .help("Settings · ⌘,")
                .accessibilityLabel("Settings")
        }
        .padding(.vertical, 10)
        .frame(width: Self.width)
        .frame(maxHeight: .infinity)
        // No line beside it: the look has no lines between the parts of the window.
    }

    private func page(_ name: String, _ symbol: String, _ route: Route) -> some View {
        button(name, symbol, selected: store.route.sidebarRoute == route) { store.navigate(route) }
    }

    private func button(_ name: String, _ symbol: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) { icon(symbol, selected: selected) }
            .buttonStyle(.plain)
            .help(name)
            .accessibilityLabel(name)
            .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func icon(_ symbol: String, selected: Bool) -> some View {
        Image(systemName: symbol)
            .font(.system(size: 16))
            .foregroundStyle(selected ? store.colors.accent : store.colors.ink2)
            .frame(width: 40, height: 36)
            .background(selectedBackground(selected))
            .contentShape(Rectangle())
    }

    /// The chosen icon's light capsule, as the open sidebar's chosen row.
    private func selectedBackground(_ selected: Bool) -> some View {
        Capsule().fill(selected ? store.colors.ink.opacity(store.colors.dark ? 0.12 : 0.08) : .clear)
    }
}

/// Songs dropped on a playlist join it; it lights up while they are dragged over it. Smart and
/// read-only server playlists take none, so they never light up.
private struct PlaylistDrop<S: InsettableShape>: ViewModifier {
    let playlist: Playlist
    let shape: S
    let outset: CGFloat

    func body(content: Content) -> some View {
        if playlist.smart || playlist.readOnly {
            content
        } else {
            content.dropTarget(shape, outset: outset) { ids in
                Store.shared.addToPlaylist(playlist, ids)
                return true
            }
        }
    }
}

/** The + beside a sidebar heading (Collections, Playlists): one size and shape for both. */
private struct HeaderPlus: View {
    @State private var hovering = false

    var body: some View {
        Image(systemName: "plus")
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(hovering ? .primary : .secondary)
            .frame(width: 20, height: 20)
            .background(hovering ? Color.primary.opacity(0.08) : .clear, in: RoundedRectangle(cornerRadius: Radius.small, style: .continuous))
            .contentShape(Rectangle())
            .onHover { hovering = $0 }
    }
}
