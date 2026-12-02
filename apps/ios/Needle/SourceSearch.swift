import SwiftUI

/// What Search shows of the sources, apart from the screen so it can be tested: the groups
/// shown, in the order they came, the sources still asked, and the shape of each source's last
/// answer (its placeholders take that size).
///
/// - Each source answers on its own. A group comes in once (one short fade); a later answer
///   for the same source changes it in place. The groups shown keep their places; a new one
///   comes after them.
/// - An answer for an older text is never shown.
/// - A source with nothing shown that has not answered after 300 ms shows placeholders.
struct SearchArrivals {
    struct Shape: Equatable {
        var songs = 4
        var parts = ["albums"]
    }

    /// The text the groups are for (what was searched last).
    private(set) var query = ""
    /// The groups shown, in the order they came.
    private(set) var groups: [CatalogueGroup] = []
    /// Sources asked for `query` that have not answered yet.
    private(set) var waiting: [CatalogueSource] = []
    /// When the search for `query` was asked.
    private(set) var startedAt = Date.distantPast
    /// Each source's last answer's shape.
    private(set) var shapes: [String: Shape] = [:]
    /// The sources whose group has come in (so it never fades in again for this text).
    private(set) var arrived: Set<String> = []

    /// A new text is asked of these sources. What is shown stays until each answers.
    mutating func begin(_ text: String, asking sources: [CatalogueSource], at now: Date = Date()) {
        query = text
        waiting = sources
        startedAt = now
        // A source no longer asked (turned off, signed out) leaves.
        let ids = Set(sources.map(\.id))
        groups.removeAll { !ids.contains($0.source.id) }
    }

    /// Nothing is searched (the field is empty).
    mutating func clear() {
        self = SearchArrivals(shapes: shapes)
    }

    private init(shapes: [String: Shape]) { self.shapes = shapes }
    init() {}

    /// A source's answer for `text`. False (and nothing changes) when it is for an older text.
    /// `fresh` is true when its group comes in now (the one fade).
    @discardableResult
    mutating func arrive(_ group: CatalogueGroup, for text: String) -> (shown: Bool, fresh: Bool) {
        guard text == query else { return (false, false) }
        let id = group.source.id
        waiting.removeAll { $0.id == id }
        shapes[id] = Self.shape(of: group)
        let fresh = !groups.contains { $0.source.id == id }
        if let at = groups.firstIndex(where: { $0.source.id == id }) {
            groups[at] = group
        } else {
            groups.append(group)
        }
        arrived.insert(id)
        return (true, fresh)
    }

    /// Sources to draw placeholders for: still out after 300 ms, with nothing shown.
    func late(at now: Date = Date()) -> [CatalogueSource] {
        guard now.timeIntervalSince(startedAt) >= 0.3 else { return [] }
        return waiting.filter { w in !groups.contains { $0.source.id == w.id } }
    }

    static func shape(of group: CatalogueGroup) -> Shape {
        var parts: [String] = []
        if !group.albums.isEmpty { parts.append("albums") }
        if !group.artists.isEmpty { parts.append("artists") }
        if !group.playlists.isEmpty { parts.append("playlists") }
        return Shape(songs: min(4, group.songs.count), parts: parts)
    }

    /// Something to show (a group with results, or one still out).
    var hasAny: Bool { !waiting.isEmpty || groups.contains { $0.error != nil || !SourceGroupView.empty($0) } }
}

/// Search's sources, under the library's own results: one group per source that answers.
@MainActor @Observable
final class SourceSearch {
    private(set) var arrivals = SearchArrivals()
    /// Redraws once at 300 ms, for the placeholders.
    private(set) var tick = 0
    @ObservationIgnored private var asked = 0

    /// Asks the sources that may be asked for `text`, after typing has paused (450 ms). An
    /// older text's answers are dropped.
    func run(_ text: String, streaming: Streaming) async {
        let words = text.trimmingCharacters(in: .whitespaces)
        guard !words.isEmpty else { arrivals.clear(); return }
        // The sources as the core has them now (a plugin may have been published since).
        await streaming.readSources()
        let sources = streaming.searching
        #if DEBUG
        if sources.isEmpty { streaming.store.core.logInfo(message: "Search: no source to ask (\(streaming.sources.count) on)") }
        #endif
        guard !sources.isEmpty else { arrivals.clear(); return }
        try? await Task.sleep(for: .milliseconds(450))
        guard !Task.isCancelled else { return }
        #if DEBUG
        streaming.store.core.logInfo(message: "Search: asking \(sources.count) sources")
        #endif
        asked += 1
        arrivals.begin(words, asking: sources)
        Task {
            try? await Task.sleep(for: .milliseconds(320))
            tick += 1
        }
        // Each source on its own (`catalogue_search_source`): its group shows when it comes.
        await withTaskGroup(of: Void.self) { all in
            for source in sources {
                all.addTask { @MainActor in
                    let group = await streaming.searchOne(words, source: source.id)
                    // A source that gave no group (it went off meanwhile) is no longer waited for.
                    self.arrive(group ?? CatalogueGroup(source: source, songs: [], albums: [], artists: [], playlists: [], more: false, error: nil, videos: []),
                                for: words)
                }
            }
        }
    }

    /// One source's answer: in, with one short fade when its group is new (none with Reduce
    /// motion); for an older text, dropped.
    func arrive(_ group: CatalogueGroup, for text: String) {
        var next = arrivals
        let (shown, fresh) = next.arrive(group, for: text)
        guard shown else { return }
        if fresh && !Motion.reduced {
            withAnimation(.easeOut(duration: 0.15)) { arrivals = next }
        } else {
            var t = Transaction()
            t.disablesAnimations = true
            withTransaction(t) { arrivals = next }
        }
    }
}

/// The sources' part of Search (the All chip): one group per source, then the placeholders of
/// those still out.
struct SourceResults: View {
    @Environment(Store.self) private var store
    let search: SourceSearch
    /// The words typed, lit in names.
    var match: String?

    var body: some View {
        let arrivals = search.arrivals
        let _ = search.tick
        VStack(alignment: .leading, spacing: 0) {
            ForEach(arrivals.groups, id: \.source.id) { group in
                SourceGroupView(group: group, match: match)
                    .transition(.opacity)
            }
            ForEach(arrivals.late(), id: \.id) { source in
                SourcePlaceholder(source: source, shape: arrivals.shapes[source.id] ?? .init())
            }
        }
    }
}

/// A source's head in Search: its mark and name, and where its songs play from. The same for
/// its placeholder, so it stays still when the answer comes.
struct SourceHead: View {
    @Environment(\.wide) private var wide
    let source: CatalogueSource

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                SourceMark(source: source.source, size: 17).foregroundStyle(.secondary)
                Text(source.name).font(.needleTitle(size: 22)).lineLimit(1)
            }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isHeader)
            Text(source.streamOnly ? "Plays from \(source.name). Not in your library." : "Not in your library until you add it.")
                .font(.needle(.subheadline)).foregroundStyle(.secondary).lineLimit(2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, wide ? 34 : 28)
    }
}

/// One source's group: Songs, Albums, Artists, Playlists, each with "All N ›" when it shows
/// fewer than it found (a press shows them all here; "Fewer ›" goes back).
struct SourceGroupView: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let group: CatalogueGroup
    var match: String?
    @State private var open: Set<String> = []

    static func empty(_ group: CatalogueGroup) -> Bool {
        group.songs.isEmpty && group.albums.isEmpty && group.artists.isEmpty && group.playlists.isEmpty
            && (group.videos.isEmpty || !VideoShow.shared.offered)
    }

    var body: some View {
        let streaming = store.streaming
        VStack(alignment: .leading, spacing: 0) {
            SourceHead(source: group.source)
            if let error = group.error {
                Text(Self.plainError(group.source.name, error))
                    .font(.needle(.subheadline)).foregroundStyle(.secondary)
                    .padding(.horizontal, Tiles.margin(wide)).padding(.top, 8)
            } else if Self.empty(group) {
                Text("\(group.source.name) found nothing.")
                    .font(.needle(.subheadline)).foregroundStyle(.secondary)
                    .padding(.horizontal, Tiles.margin(wide)).padding(.top, 8)
            } else {
                if !group.songs.isEmpty {
                    let all = open.contains("songs")
                    let shown = all ? group.songs : Array(group.songs.prefix(4))
                    let rows = streaming.songs(shown)
                    partHead("Songs", "songs", total: group.songs.count, shown: 4)
                    LazyVStack(spacing: wide ? 2 : 10) {
                        ForEach(Array(rows.enumerated()), id: \.element.id) { i, song in
                            SongRow(song: song, match: match) { streaming.play(group.songs, from: i) }
                        }
                    }
                    .padding(.horizontal, Tiles.margin(wide)).padding(.top, 6)
                }
                // Music videos: a kind of their own, never in the songs' place.
                if !group.videos.isEmpty, VideoShow.shared.offered {
                    partHead("Videos", "videos", total: group.videos.count, shown: 12)
                    let videos = Array(group.videos.prefix(open.contains("videos") ? 500 : 12))
                    Shelf {
                        ForEach(Array(videos.enumerated()), id: \.element.key) { i, _ in VideoTile(videos: videos, index: i) }
                    }
                    .onAppear { VideoShow.shared.remember(group.videos) }
                }
                if !group.albums.isEmpty {
                    partHead("Albums", "albums", total: group.albums.count, shown: 12)
                    tiles("albums") {
                        ForEach(group.albums.prefix(open.contains("albums") ? 500 : 12), id: \.key) { a in
                            AlbumTile(album: streaming.album(a), width: open.contains("albums") ? nil : Tiles.phoneShelf,
                                      shelf: "source-" + group.source.id, match: match)
                        }
                    }
                }
                if !group.artists.isEmpty {
                    partHead("Artists", "artists", total: group.artists.count, shown: 12)
                    Shelf {
                        ForEach(group.artists.prefix(open.contains("artists") ? 500 : 12), id: \.key) { a in
                            ArtistBubble(name: a.name, artwork: a.cover.isEmpty ? nil : a.cover, match: match,
                                         route: .sourceArtist(a.source.id, a.id, a.name), source: a.source)
                        }
                    }
                }
                if !group.playlists.isEmpty {
                    partHead("Playlists", "playlists", total: group.playlists.count, shown: 12)
                    tiles("playlists") {
                        ForEach(group.playlists.prefix(open.contains("playlists") ? 500 : 12), id: \.key) { p in
                            PlaylistTile(playlist: streaming.playlist(p), width: open.contains("playlists") ? nil : Tiles.phoneShelf)
                        }
                    }
                }
            }
        }
    }

    /// A part's small title, with "All N ›" (or "Fewer ›") at its end.
    private func partHead(_ title: String, _ kind: String, total: Int, shown: Int) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title).font(.needle(.headline)).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 8)
            if total > shown || open.contains(kind) {
                Button {
                    var next = open
                    if !next.insert(kind).inserted { next.remove(kind) }
                    open = next
                } label: {
                    Text(open.contains(kind) ? "Fewer ›" : "All \(total.formatted()) ›")
                        .font(.needle(.subheadline)).foregroundStyle(.secondary).lineLimit(1)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, 16)
    }

    /// A short row of tiles, or all of them in the page's grid after "All N".
    @ViewBuilder
    private func tiles<Content: View>(_ kind: String, @ViewBuilder content: @escaping () -> Content) -> some View {
        if open.contains(kind) {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: Tiles.least(wide)), spacing: Tiles.gap(wide), alignment: .top)], spacing: wide ? 26 : 18) {
                content()
            }
            .padding(.horizontal, Tiles.margin(wide))
            .padding(.top, 8)
        } else {
            Shelf { content() }
        }
    }

    /// A source's search error in plain words (as the Windows app says it).
    static func plainError(_ name: String, _ error: String) -> String {
        let lower = error.lowercased()
        if lower.contains("could not reach") || lower.contains("network") || lower.contains("connect") {
            return "\(name) cannot be reached. Check the network."
        }
        if lower.contains("not set up") { return "\(name) is not set up in this build." }
        return "\(name) could not search: \(error)"
    }
}

/// A source still searching: its head, and plain rows and tiles where its answer will be (the
/// size of its last answer). No spinner, no motion.
struct SourcePlaceholder: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let source: CatalogueSource
    let shape: SearchArrivals.Shape

    var body: some View {
        let fill = store.colors.card
        VStack(alignment: .leading, spacing: 0) {
            SourceHead(source: source)
            placeholders(fill).padding(.horizontal, Tiles.margin(wide))
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(source.name), still searching")
    }

    @ViewBuilder
    private func placeholders(_ fill: Color) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if shape.songs > 0 {
                Text("Songs").font(.needle(.headline)).hidden().padding(.top, 16)
                VStack(spacing: wide ? 2 : 10) {
                    ForEach(0..<shape.songs, id: \.self) { _ in
                        HStack(spacing: 12) {
                            RoundedRectangle(cornerRadius: Corner.cover, style: .continuous).fill(fill).frame(width: 48, height: 48)
                            VStack(alignment: .leading, spacing: 6) {
                                Capsule().fill(fill).frame(width: 150, height: 11)
                                Capsule().fill(fill).frame(width: 96, height: 9)
                            }
                            Spacer()
                        }
                    }
                }
                .padding(.top, 6)
            }
            ForEach(shape.parts, id: \.self) { _ in
                Text("Albums").font(.needle(.headline)).hidden().padding(.top, 16)
                // The row of four is wider than a phone: it is drawn over a strip of the page's
                // width, so it never widens the page (the page slid sideways while loading).
                Color.clear
                    .frame(maxWidth: .infinity)
                    .frame(height: Tiles.shelf(wide) + 16)
                    .overlay(alignment: .topLeading) {
                        HStack(alignment: .top, spacing: wide ? 18 : 12) {
                            ForEach(0..<4, id: \.self) { _ in
                                VStack(alignment: .leading, spacing: 6) {
                                    RoundedRectangle(cornerRadius: Corner.cover, style: .continuous).fill(fill)
                                        .frame(width: Tiles.shelf(wide), height: Tiles.shelf(wide))
                                    Capsule().fill(fill).frame(width: 90, height: 10)
                                }
                            }
                        }
                        .fixedSize()
                    }
                    .clipped()
                    .padding(.vertical, 6)
            }
        }
    }
}

/// A playlist as a square picture with its name and owner under it (a source's playlists in
/// Search and on Home); its page is the app's playlist page.
struct PlaylistTile: View {
    @Environment(\.wide) private var wide
    let playlist: Playlist
    var width: CGFloat? = Tiles.phoneShelf

    var body: some View {
        NavigationLink(value: Route.playlist(playlist)) {
            VStack(alignment: .leading, spacing: 3) {
                PlaylistCover(playlist: playlist)
                    .aspectRatio(1, contentMode: .fit)
                    .clipShape(.soft(Corner.cover))
                    .shadow(color: .black.opacity(0.35), radius: 10, y: 6)
                    .padding(.bottom, 5)
                Text(playlist.name).font(.needle(.subheadline).weight(.medium)).lineLimit(1)
                HStack(spacing: 4) {
                    if let source = playlist.source { SourceMark(source: source, size: 10) }
                    Text(playlist.description.isEmpty ? "Playlist" : playlist.description).lineLimit(1)
                }
                .font(.needle(.footnote)).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(width: width == Tiles.phoneShelf ? Tiles.shelf(wide) : width)
            .contentShape(.rect)
        }
        .buttonStyle(Pressable())
        .hoverEffect(.lift)
        .contextMenu { SourcePlaylistMenu(playlist: playlist) }
    }
}

/// Home's shelves from the sources, at its end: each titled with its source's mark, in the
/// app's own shelf, with the app's own tiles.
struct SourceShelves: View {
    @Environment(Store.self) private var store

    var body: some View {
        let streaming = store.streaming
        // A source that rests or could not be read, with no shelves kept: one plain line.
        ForEach(streaming.homeSources.filter { s in !streaming.home.contains { $0.source.id == s.id } }, id: \.id) { source in
            if source.restingSeconds > 0 {
                SourceHomeLine(text: "\(source.name) asked Needle to wait. Try again in \(source.restingSeconds) s.", retry: nil)
            } else if let problem = streaming.homeProblems[source.id] {
                SourceHomeLine(text: "\(source.name): \(problem)", retry: { streaming.retryHome() })
            }
        }
        ForEach(streaming.home) { item in
            let shelf = item.shelf
            VStack(alignment: .leading, spacing: 0) {
                // Above a signed-out source's first shelf: "Sign in to <host> for <plugin>"; above a
                // resting one's kept shelves: its rest.
                if streaming.home.first(where: { $0.source.id == item.source.id })?.id == item.id,
                   let now = streaming.sources.first(where: { $0.id == item.source.id }) {
                    if now.webSignIn != nil, !now.signedIn { SourceSignInLine(source: now) }
                    if now.restingSeconds > 0 {
                        SourceHomeLine(text: "\(now.name) asked Needle to wait. Try again in \(now.restingSeconds) s.", retry: nil)
                    }
                }
                HStack(spacing: 7) {
                    SourceMark(source: item.source.source, size: 15).foregroundStyle(.secondary)
                    Text(shelf.title).font(.needleTitle(size: 22)).lineLimit(1)
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
                .frame(maxWidth: .infinity, alignment: .leading)
                .modifier(SectionInsets())
                Shelf {
                    let songs = streaming.songs(shelf.songs)
                    ForEach(Array(songs.enumerated()), id: \.element.id) { i, song in
                        SongTile(song: song) { streaming.play(shelf.songs, from: i) }
                    }
                    ForEach(shelf.albums.prefix(12), id: \.key) { a in
                        AlbumTile(album: streaming.album(a), shelf: "home-" + item.id)
                    }
                    ForEach(shelf.playlists.prefix(12), id: \.key) { p in
                        PlaylistTile(playlist: streaming.playlist(p))
                    }
                    ForEach(shelf.artists.prefix(12), id: \.key) { a in
                        ArtistBubble(name: a.name, artwork: a.cover.isEmpty ? nil : a.cover,
                                     route: .sourceArtist(a.source.id, a.id, a.name), source: a.source)
                    }
                }
            }
            .transition(.opacity)
        }
    }
}

/// One plain line on Home for a source: its rest, or why its shelves could not be read (with
/// Try again).
struct SourceHomeLine: View {
    @Environment(\.wide) private var wide
    let text: String
    let retry: (() -> Void)?

    var body: some View {
        HStack(spacing: 10) {
            Text(text).font(.needle(.footnote)).foregroundStyle(.secondary).lineLimit(3)
            Spacer(minLength: 0)
            if let retry { Button("Try Again", action: retry).font(.needle(.footnote)).buttonStyle(.bordered) }
        }
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, 14)
    }
}

/// A section title's insets, as `SectionTitle` has them.
struct SectionInsets: ViewModifier {
    @Environment(\.wide) private var wide
    func body(content: Content) -> some View {
        content.padding(.horizontal, Tiles.margin(wide)).padding(.top, wide ? 28 : 22)
    }
}

/// A song as a tile on a shelf (a source's Home shelf): its cover, its name, its artist; a
/// press plays it.
struct SongTile: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let song: Song
    let play: () -> Void

    var body: some View {
        Button(action: play) {
            VStack(alignment: .leading, spacing: 3) {
                Artwork(path: song.artwork, seed: song.album + song.artist, size: 400)
                    .aspectRatio(1, contentMode: .fit)
                    .clipShape(.soft(Corner.cover))
                    .shadow(color: .black.opacity(0.35), radius: 10, y: 6)
                    .padding(.bottom, 5)
                Text(song.title).font(.needle(.subheadline).weight(.medium)).lineLimit(1)
                    .foregroundStyle(store.playingID == song.id ? AnyShapeStyle(store.colors.accent) : AnyShapeStyle(.primary))
                HStack(spacing: 4) {
                    if let source = song.source, store.app.serverMark { SourceMark(source: source, size: 10) }
                    Text(song.artist).lineLimit(1)
                }
                .font(.needle(.footnote)).foregroundStyle(.secondary)
            }
            .fixedSize(horizontal: false, vertical: true)
            .frame(width: Tiles.shelf(wide))
            .contentShape(.rect)
        }
        .buttonStyle(Pressable())
        .hoverEffect(.lift)
        .contextMenu { SongMenu(song: song) }
        .opacity(store.streaming.notOut(song) ? 0.45 : 1)
    }
}
