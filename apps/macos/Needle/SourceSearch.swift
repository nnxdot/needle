import SwiftUI

/// What Search shows of the sources, apart from the page so it can be followed: the groups shown,
/// in the order they came, the sources still asked, and the shape of each source's last answer
/// (its placeholders take that size). As the iPhone app's.
///
/// - Each source answers on its own. A group comes in once (one short fade); a later answer for
///   the same source changes it in place. The groups shown keep their places; a new one comes
///   after them.
/// - An answer for an older text is never shown.
/// - A source with nothing shown that has not answered after 300 ms shows placeholders.
struct SearchArrivals {
    struct Shape: Equatable {
        var songs = 4
        var parts = ["albums"]
    }

    private(set) var query = ""
    private(set) var groups: [CatalogueGroup] = []
    private(set) var waiting: [CatalogueSource] = []
    private(set) var startedAt = Date.distantPast
    private(set) var shapes: [String: Shape] = [:]

    mutating func begin(_ text: String, asking sources: [CatalogueSource], at now: Date = Date()) {
        query = text
        waiting = sources
        startedAt = now
        let ids = Set(sources.map(\.id))
        groups.removeAll { !ids.contains($0.source.id) }
    }

    mutating func clear() {
        let kept = shapes
        self = SearchArrivals()
        shapes = kept
    }

    /// A source's answer for `text`. False (and nothing changes) when it is for an older text.
    @discardableResult
    mutating func arrive(_ group: CatalogueGroup, for text: String) -> (shown: Bool, fresh: Bool) {
        guard text == query else { return (false, false) }
        let id = group.source.id
        waiting.removeAll { $0.id == id }
        shapes[id] = Self.shape(of: group)
        let fresh = !groups.contains { $0.source.id == id }
        if let at = groups.firstIndex(where: { $0.source.id == id }) { groups[at] = group } else { groups.append(group) }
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
}

/// Search's sources, under the library's own results: one group per source that answers.
@MainActor @Observable
final class SourceSearch {
    private(set) var arrivals = SearchArrivals()
    /// Redraws once at 300 ms, for the placeholders.
    private(set) var tick = 0

    /// Asks the sources that may be asked for `text`, after typing has paused (450 ms). An older
    /// text's answers are dropped.
    func run(_ text: String) async {
        let words = text.trimmingCharacters(in: .whitespaces)
        let streaming = Streaming.shared
        guard !words.isEmpty else { arrivals.clear(); return }
        // The core's list now: a source that came on since the last read is asked too.
        await streaming.readSources()
        let sources = streaming.searching
        guard !sources.isEmpty else { arrivals.clear(); return }
        try? await Task.sleep(for: .milliseconds(450))
        guard !Task.isCancelled else { return }
        arrivals.begin(words, asking: sources)
        Task {
            try? await Task.sleep(for: .milliseconds(320))
            tick += 1
        }
        // Each source on its own (`catalogue_search_source`): its group shows when it comes.
        await withTaskGroup(of: Void.self) { all in
            for source in sources {
                all.addTask { @MainActor in
                    // A failed ask shows its sentence in the group (never a silent nothing).
                    let group = await streaming.searchOneOrError(words, source: source)
                    self.arrive(group,
                                for: words)
                }
            }
        }
    }

    /// The sources have nothing to show for `text`: none is asked, or every one asked has
    /// answered with nothing. While one is still asked (or about to be, while typing pauses),
    /// this is false: Search then never shows its empty state above a source's coming answer.
    func quiet(_ text: String) -> Bool {
        let words = text.trimmingCharacters(in: .whitespaces)
        guard !Streaming.shared.searching.isEmpty else { return true }
        guard arrivals.query == words, arrivals.waiting.isEmpty else { return false }
        return arrivals.groups.allSatisfy { $0.error == nil && SourceGroupView.empty($0) }
    }

    /// One source's answer: in, with one short fade when its group is new (none with Reduce
    /// motion); for an older text, dropped.
    func arrive(_ group: CatalogueGroup, for text: String) {
        var next = arrivals
        let (shown, fresh) = next.arrive(group, for: text)
        guard shown else { return }
        VideoShow.shared.remember(group.videos)
        if fresh && Store.shared.motion {
            withAnimation(.easeOut(duration: 0.15)) { arrivals = next }
        } else {
            withTransaction(Transaction(animation: nil)) { arrivals = next }
        }
    }
}

/// The sources' part of Search (the All chip): one group per source, then the placeholders of
/// those still out.
struct SourceResults: View {
    let search: SourceSearch
    /// The words typed, lit in names.
    var words: [String] = []

    var body: some View {
        let arrivals = search.arrivals
        let _ = search.tick
        VStack(alignment: .leading, spacing: 26) {
            ForEach(arrivals.groups, id: \.source.id) { group in
                SourceGroupView(group: group, words: words)
                    .transition(.opacity)
            }
            ForEach(arrivals.late(), id: \.id) { source in
                SourcePlaceholder(source: source, shape: arrivals.shapes[source.id] ?? .init())
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A source's head in Search: its mark and name, and where its songs play from. The same for its
/// placeholder, so it stays still when the answer comes.
struct SourceHead: View {
    private var store: Store { .shared }
    let source: CatalogueSource

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            SourceMark(source: source.source, size: 15).foregroundStyle(store.colors.ink2)
            Text(source.name).font(.needle(.title2).weight(.semibold)).lineLimit(1)
            Text(source.streamOnly ? "Plays from \(source.name). Not in your library." : "Not in your library until you add it.")
                .font(.needle(.callout)).foregroundStyle(store.colors.ink2).lineLimit(1)
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// One source's group: Songs, Videos, Albums, Artists, Playlists, each with "All N ›" when it
/// shows fewer than it found (a click shows them all here; "Fewer ›" goes back).
struct SourceGroupView: View {
    private var store: Store { .shared }
    let group: CatalogueGroup
    var words: [String] = []
    @State private var open: Set<String> = []

    static func empty(_ group: CatalogueGroup) -> Bool {
        group.songs.isEmpty && group.albums.isEmpty && group.artists.isEmpty && group.playlists.isEmpty
            && (group.videos.isEmpty || !VideoShow.shared.offered)
    }

    var body: some View {
        let streaming = Streaming.shared
        VStack(alignment: .leading, spacing: 10) {
            SourceHead(source: group.source)
            if let error = group.error {
                Text(Self.plainError(group.source.name, error)).font(.needle(.callout)).foregroundStyle(store.colors.ink2)
            } else if Self.empty(group) {
                Text("\(group.source.name) found nothing.").font(.needle(.callout)).foregroundStyle(store.colors.ink2)
            } else {
                if !group.songs.isEmpty {
                    let all = open.contains("songs")
                    let shown = all ? group.songs : Array(group.songs.prefix(5))
                    let rows = streaming.tracks(shown)
                    partHead("Songs", "songs", total: group.songs.count, shown: 5)
                    VStack(spacing: 2) {
                        ForEach(Array(rows.enumerated()), id: \.element.id) { i, track in
                            SearchSongRow(track: track, title: litText(track.title, words), detail: track.artist) {
                                streaming.play(shown, from: i)
                            }
                        }
                    }
                }
                // Music videos: a kind of their own, never in the songs' place.
                if !group.videos.isEmpty, VideoShow.shared.offered {
                    partHead("Videos", "videos", total: group.videos.count, shown: 12)
                    let videos = Array(group.videos.prefix(open.contains("videos") ? 500 : 12))
                    PagedRow(tile: VideoTile.width, spacing: 18, middle: VideoTile.width * 9 / 32) {
                        HStack(alignment: .top, spacing: 18) {
                            ForEach(Array(videos.enumerated()), id: \.element.key) { i, _ in VideoTile(videos: videos, index: i) }
                        }
                        .padding(.horizontal, 2).padding(.bottom, 6)
                    }
                }
                if !group.albums.isEmpty {
                    partHead("Albums", "albums", total: group.albums.count, shown: 12)
                    tiles(group.albums.prefix(open.contains("albums") ? 500 : 12).map(streaming.album), place: "source-" + group.source.id)
                }
                if !group.artists.isEmpty {
                    partHead("Artists", "artists", total: group.artists.count, shown: 12)
                    PagedRow(tile: 112, spacing: 16, middle: 56) {
                        HStack(alignment: .top, spacing: 16) {
                            ForEach(group.artists.prefix(open.contains("artists") ? 500 : 12).map(streaming.artist)) { artist in
                                ArtistTile(artist: artist, side: 112, words: words)
                            }
                        }
                        .padding(.horizontal, 2).padding(.bottom, 6)
                    }
                }
                if !group.playlists.isEmpty {
                    partHead("Playlists", "playlists", total: group.playlists.count, shown: 12)
                    tiles(group.playlists.prefix(open.contains("playlists") ? 500 : 12).map(streaming.playlistTile), place: "source-playlists-" + group.source.id)
                }
            }
        }
    }

    /// A part's small title, with "All N ›" (or "Fewer ›") at its end.
    private func partHead(_ title: String, _ kind: String, total: Int, shown: Int) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title).font(.needle(.title3).weight(.semibold))
            Spacer()
            if total > shown || open.contains(kind) {
                Button(open.contains(kind) ? "Fewer ›" : "All \(total.formatted()) ›") {
                    var next = open
                    if !next.insert(kind).inserted { next.remove(kind) }
                    open = next
                }
                .buttonStyle(.plain)
                .font(.needle(.callout))
                .foregroundStyle(store.colors.ink2)
            }
        }
        .padding(.top, 6)
    }

    /// A row of the app's own album tiles, or all of them in the page's grid after "All N".
    @ViewBuilder
    private func tiles(_ albums: [AlbumSummary], place: String) -> some View {
        PagedRow(tile: 156, spacing: 18, middle: 78) {
            HStack(alignment: .top, spacing: 18) {
                ForEach(albums) { album in AlbumTile(album: album, side: 156, place: place, words: words) }
            }
            .padding(.horizontal, 2).padding(.bottom, 6)
        }
    }

    /// A source's search error in plain words (as the Windows app says it).
    static func plainError(_ name: String, _ error: String) -> String {
        let lower = error.lowercased()
        if lower.contains("could not reach") || lower.contains("network") || lower.contains("connect") {
            return "\(name) cannot be reached. Check the network."
        }
        if lower.contains("not set up") { return "\(name) is not set up in this build." }
        return error
    }
}

/// A source still searching: its head, and plain rows and tiles where its answer will be (the
/// size of its last answer). No spinner, no motion.
struct SourcePlaceholder: View {
    private var store: Store { .shared }
    let source: CatalogueSource
    let shape: SearchArrivals.Shape

    var body: some View {
        let fill = store.colors.raised
        VStack(alignment: .leading, spacing: 10) {
            SourceHead(source: source)
            if shape.songs > 0 {
                Text("Songs").font(.needle(.title3).weight(.semibold)).hidden().padding(.top, 6)
                VStack(spacing: 2) {
                    ForEach(0..<shape.songs, id: \.self) { _ in
                        HStack(spacing: 12) {
                            RoundedRectangle(cornerRadius: 6, style: .continuous).fill(fill).frame(width: 38, height: 38)
                            VStack(alignment: .leading, spacing: 6) {
                                Capsule().fill(fill).frame(width: 150, height: 10)
                                Capsule().fill(fill.opacity(0.7)).frame(width: 96, height: 8)
                            }
                            Spacer()
                        }
                        .padding(.horizontal, 8).padding(.vertical, 4)
                    }
                }
            }
            ForEach(shape.parts, id: \.self) { _ in
                Text("Albums").font(.needle(.title3).weight(.semibold)).hidden().padding(.top, 6)
                Color.clear
                    .frame(maxWidth: .infinity)
                    .frame(height: 156 + 40)
                    .overlay(alignment: .topLeading) {
                        HStack(alignment: .top, spacing: 18) {
                            ForEach(0..<6, id: \.self) { _ in
                                VStack(alignment: .leading, spacing: 6) {
                                    RoundedRectangle(cornerRadius: 8, style: .continuous).fill(fill).frame(width: 156, height: 156)
                                    Capsule().fill(fill).frame(width: 90, height: 10)
                                }
                            }
                        }
                        .fixedSize()
                    }
                    .clipped()
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(source.name), still searching")
    }
}

/// Home's shelves from the sources, at its end: each titled with its source's mark, in the app's
/// own shelf, with the app's own tiles and song rows.
struct SourceShelves: View {
    private var store: Store { .shared }

    var body: some View {
        let streaming = Streaming.shared
        // A source that signs in on its service's own page, signed out: one quiet line above
        // the shelves (its Home is the plain one until then).
        ForEach(streaming.sources.filter { $0.webSignIn != nil && !$0.signedIn && $0.canHome }, id: \.id) { source in
            SourceSignInLine(source: source)
        }
        // A source that rests ("asked Needle to wait": it loads again by itself) or could not
        // load its Home (Try Again): one plain line; its last good shelves stay under it.
        ForEach(streaming.sources.filter { streaming.homeLines[$0.id] != nil }, id: \.id) { source in
            HStack(spacing: 10) {
                Text(streaming.homeLines[source.id] ?? "").font(.needle(.callout)).foregroundStyle(store.colors.ink2).lineLimit(2)
                Spacer(minLength: 8)
                if source.restingSeconds == 0 {
                    Button("Try Again") { Task { await streaming.loadHome(force: true) } }.buttonStyle(.link)
                }
            }
        }
        ForEach(streaming.home) { item in
            let shelf = item.shelf
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .firstTextBaseline, spacing: 7) {
                    SourceMark(source: item.source.source, size: 13).foregroundStyle(store.colors.ink2)
                    Text(shelf.title).font(.needle(.title3).weight(.semibold)).lineLimit(1)
                    Spacer()
                }
                .accessibilityElement(children: .combine)
                .accessibilityAddTraits(.isHeader)
                if !shelf.songs.isEmpty {
                    let rows = streaming.tracks(Array(shelf.songs.prefix(8)))
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 280), spacing: 18)], alignment: .leading, spacing: 2) {
                        ForEach(Array(rows.enumerated()), id: \.element.id) { i, track in
                            SearchSongRow(track: track, title: AttributedString(track.title), detail: track.artist) {
                                streaming.play(Array(shelf.songs.prefix(8)), from: i)
                            }
                        }
                    }
                }
                let tiles = shelf.albums.prefix(12).map(streaming.album) + shelf.playlists.prefix(12).map(streaming.playlistTile)
                if !tiles.isEmpty {
                    PagedRow(tile: 156, spacing: 18, middle: 78) {
                        LazyHStack(alignment: .top, spacing: 18) {
                            ForEach(tiles) { album in AlbumTile(album: album, side: 156, place: "home-" + item.id) }
                        }
                        .padding(.horizontal, 2).padding(.bottom, 4)
                    }
                }
                if !shelf.artists.isEmpty {
                    PagedRow(tile: 132, spacing: 20, middle: 66) {
                        LazyHStack(alignment: .top, spacing: 20) {
                            ForEach(shelf.artists.prefix(12).map(streaming.artist)) { artist in ArtistTile(artist: artist, side: 132) }
                        }
                        .padding(.horizontal, 2)
                    }
                }
                if !shelf.videos.isEmpty, VideoShow.shared.offered {
                    let videos = Array(shelf.videos.prefix(12))
                    PagedRow(tile: VideoTile.width, spacing: 18, middle: VideoTile.width * 9 / 32) {
                        HStack(alignment: .top, spacing: 18) {
                            ForEach(Array(videos.enumerated()), id: \.element.key) { i, _ in VideoTile(videos: videos, index: i) }
                        }
                        .padding(.horizontal, 2).padding(.bottom, 6)
                    }
                }
            }
            .transition(.opacity)
        }
    }
}

/// Home with an empty library and a music source on (as on Windows): the welcome part (add a
/// folder, the demo, an import) and under it the source's own shelves. Before, the welcome page
/// stood in Home's place alone and no shelf was ever asked.
struct EmptyHome: View {
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                Onboarding().frame(minHeight: 380)
                SourceShelves()
            }
            .padding(28)
        }
        .scrollContentBackground(.hidden)
        .task(id: Streaming.shared.searching.map(\.id)) { await Streaming.shared.loadHome() }
    }
}
