import SwiftUI
import UniformTypeIdentifiers

/// A row of cards that scrolls sideways and stops at each one.
struct Shelf<Content: View>: View {
    @Environment(\.wide) private var wide
    @ViewBuilder let content: () -> Content

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(alignment: .top, spacing: wide ? 18 : 12) { content() }
                .scrollTargetLayout()
                .padding(.vertical, 6)
        }
        .scrollTargetBehavior(.viewAligned)
        .scrollIndicators(.hidden)
        .contentMargins(.horizontal, Tiles.margin(wide), for: .scrollContent)
        // The cards' shadows go past the row; cut off there, they made a band across the page.
        .scrollClipDisabled()
    }
}

/// Needle reading the music folder, on glass, over the top of the page while it works: only
/// for a read that takes more than about a second (a quick look at start came and went, and
/// pushed the page down and back up).
struct ScanPill: View {
    @Environment(Store.self) private var store
    @State private var shown = false

    var body: some View {
        ZStack {
            if shown {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(store.scan.imported > 0 ? "Reading your music… \(count(Int(store.scan.imported), "song"))" : "Reading your music…")
                        .font(.needle(.footnote).weight(.medium))
                }
                .padding(.horizontal, 14).padding(.vertical, 9)
                .glassEffect(.regular, in: .capsule)
                .padding(.top, 4)
                .transition(Motion.transition(.move(edge: .top).combined(with: .opacity)))
            }
        }
        .frame(maxWidth: .infinity)
        .allowsHitTesting(false)
        .task(id: store.scan.running) {
            guard store.scan.running else {
                if shown { withFade { shown = false } }
                return
            }
            try? await Task.sleep(for: .seconds(1.2))
            guard !Task.isCancelled, store.scan.running else { return }
            withMotion(.snappy) { shown = true }
        }
    }
}

// MARK: - Home

/// Home: the greeting as its title, "Start fast" (up to six quick starts), and shelves of albums
/// and artists, each with a line saying what it holds.
struct HomeView: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    @Environment(\.wide) private var wide
    @State private var home: Home?
    /// "Start fast": loaded with `home`, so both come in together.
    @State private var starts: [QuickStart] = []
    @State private var favorites: [Album] = []
    /// What played on this day one and five years ago.
    @State private var days: [OnThisDay] = []
    /// The artists played most this month, with their pictures.
    @State private var artists: [TopArtist] = []
    @State private var importing = false
    /// In December and January, the year for Your year in music, and its story for the card.
    @State private var reviewYear: Int32?
    @State private var yearStory: (story: StoryData, images: [String: UIImage])?
    /// The hour the greeting is for: read again each time Home shows and when the app comes
    /// back, so a Home left open past noon does not keep "Good morning".
    @State private var hour = Calendar.current.component(.hour, from: Date())
    @Environment(\.scenePhase) private var phase

    /// A greeting, the quick starts, then shelves of covers.
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let home {
                    // "No music yet" only when Home has nothing at all to show. Before, a library
                    // with no local shelves (only a plugin's songs, say) got this card, and it
                    // also hid Start fast, Favorites, On this day and the artists; the desktop
                    // shows each shelf that has something (ios-fixes-1126).
                    if nothing(home) {
                        empty
                    } else {
                        // There whether music plays or not: the player bar shows the song.
                        if !starts.isEmpty { QuickStartGrid(starts: starts) }
                        if let yearStory {
                            YearStoryCard(story: yearStory.story, images: yearStory.images)
                                .frame(maxWidth: wide ? 620 : .infinity)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, Tiles.margin(wide)).padding(.top, 14)
                        }
                        shelf("Jump back in", "Albums you played last", home.recent, route: .history)
                        shelf("New in your library", "Added most recently", home.added, route: .albums)
                        // The arrows open the lists the shelves come from: the most played (in
                        // Listening), and the songs you love.
                        shelf("On repeat", "Your most played albums", home.mostPlayed, route: .stats)
                        shelf("Favorites", "Albums with the songs you love", favorites, route: .favorites)
                        ForEach(days, id: \.yearsAgo) { day in
                            shelf(day.yearsAgo == 1 ? "A year ago today" : "\(day.yearsAgo) years ago today",
                                  Date(timeIntervalSince1970: TimeInterval(day.day)).formatted(date: .long, time: .omitted) + " · " + count(Int(day.listens), "song"),
                                  day.albums, route: nil)
                        }
                        if !artists.isEmpty {
                            SectionTitle(title: "Artists you play most", route: .artists)
                            Shelf {
                                ForEach(artists) { artist in
                                    ArtistBubble(name: artist.name, artwork: artist.artwork)
                                }
                            }
                        }
                    }
                }
                // The sources' shelves (Apple Music while signed in, plugins that are on), at
                // the end of Home, in Home's own shelves.
                SourceShelves()
            }
            .padding(.bottom, 24)
        }
        .overlay(alignment: .top) { ScanPill() }
        .navigationTitle(Self.greeting(hour: hour))
        .onAppear { hour = Calendar.current.component(.hour, from: Date()) }
        .onChange(of: phase) { _, now in
            if now == .active { hour = Calendar.current.component(.hour, from: Date()) }
        }
        .themed()
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                // In a wide window Settings is a large sheet of its own, as on the Mac.
                if wide {
                    Button { window.showSettings = true } label: { Image(systemName: "gearshape") }
                        .accessibilityLabel("Settings")
                } else {
                    NavigationLink(value: Route.settings) { Image(systemName: "gearshape") }
                        .accessibilityLabel("Settings")
                }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.audio, .folder], allowsMultipleSelection: true) { result in
            if case .success(let urls) = result { store.importFiles(urls) }
        }
        .task(id: store.libraryVersion) {
            let offset = Int32(TimeZone.current.secondsFromGMT())
            async let loaded = store.load { core -> (Home, [Album], [QuickStart]) in
                let shelves = try core.homeShelves(limit: 20)
                let home = Home(recent: shelves.recent, added: shelves.added, mostPlayed: shelves.mostPlayed)
                return (home, shelves.favorites, QuickStart.all(core, home: home))
            }
            async let loadedDays = store.load { try $0.onThisDay(utcOffset: offset, limit: 12) }
            async let loadedReviewYear = store.load { try $0.homeReviewYear() }
            async let loadedBig = store.load { $0.yearCardBig() }
            async let loadedArtists = store.load { core -> [TopArtist] in
                let top = try core.stats(days: 30).topArtists.filter { !$0.artist.isEmpty && !isPlaceholderArtist($0.artist) }.prefix(12)
                let pictures = Dictionary(try core.artists().map { ($0.name, $0.artwork) }, uniquingKeysWith: { a, _ in a })
                return top.map { TopArtist(name: $0.artist, artwork: (pictures[$0.artist] ?? nil) ?? $0.artwork) }
            }
            if let value = await loaded {
                home = value.0
                favorites = value.1
                starts = value.2
            } else {
                home = nil
                favorites = []
                starts = []
            }
            days = await loadedDays ?? []
            // For tests, `-year-card` shows the card in any month.
            reviewYear = await loadedReviewYear ?? nil
            if reviewYear == nil, CommandLine.arguments.contains("-year-card") { reviewYear = store.reviewYear }
            // Only the big card (December) is on Home; the rest of the year History has the small one.
            let big = await loadedBig ?? false
            if let reviewYear, big || CommandLine.arguments.contains("-year-card") {
                yearStory = await StoryData.card(year: reviewYear, store: store)
            } else {
                yearStory = nil
            }
            artists = await loadedArtists ?? []
        }
        // The sources as the core has them now, each time Home shows (a change starts the next
        // task: the sources' shelves).
        .task { await store.streaming.readSources() }
        .task(id: "\(store.libraryVersion)|\(store.streaming.accountsKey)|\(store.streaming.apple.signedIn)") { await store.streaming.loadHome() }
        .refreshable { store.rescan() }
    }

    /// Nothing on Home: no shelf of the library's, no quick start, and no source's shelf (nor
    /// one still on its way).
    private func nothing(_ home: Home) -> Bool {
        home.recent.isEmpty && home.added.isEmpty && home.mostPlayed.isEmpty && starts.isEmpty
            && favorites.isEmpty && days.isEmpty && artists.isEmpty && reviewYear == nil
            && store.streaming.home.isEmpty && !store.streaming.homeLoading && store.streaming.homeSources.isEmpty
    }

    /// The greeting for an hour of the day: night runs from 22 to 4, so 1 in the morning is
    /// not "Good evening".
    static func greeting(hour: Int) -> String {
        switch hour {
        case 5..<12: "Good morning"
        case 12..<18: "Good afternoon"
        case 18..<22: "Good evening"
        default: "Good night"
        }
    }

    @ViewBuilder
    private func shelf(_ title: String, _ detail: String, _ albums: [Album], route: Route?) -> some View {
        if !albums.isEmpty {
            SectionTitle(title: title, route: route, detail: detail)
            Shelf {
                ForEach(albums) { AlbumTile(album: $0, shelf: title) }
            }
        }
    }

    private var empty: some View {
        VStack(spacing: 16) {
            ContentUnavailableView {
                Label("No music yet", systemImage: "music.note.house")
            } description: {
                Text("Import songs from the Files app, or put them in Files › On My \(Device.name) › Needle. Music servers and your computer are in Settings.")
            }
            Button { importing = true } label: {
                Label("Import from Files", systemImage: "folder").padding(.horizontal, 8).padding(.vertical, 4)
            }
            .buttonStyle(.glassProminent)
            .foregroundStyle(store.colors.onAccent)
        }
        .padding(.top, 60)
    }
}

/// One of Home's quick starts ("Start fast"): one press plays it.
struct QuickStart: Identifiable, Equatable, Sendable {
    enum Kind: Equatable, Sendable {
        /// The favorite songs, shuffled.
        case favorites
        /// Your station, as the Radio page starts it; the cover of the song it likely starts
        /// from gives the tile its picture.
        case station(MixCover?)
        case album(Album)
        case playlist(Playlist)
    }

    let kind: Kind

    /// As `Store.startedFrom` names what began the music.
    var id: String {
        switch kind {
        case .favorites: "favorites"
        case .station: "station"
        case .album(let album): "album:" + album.key
        case .playlist(let playlist): "playlist:" + playlist.id
        }
    }

    var name: String {
        switch kind {
        case .favorites: "Favorites"
        case .station: "Your station"
        case .album(let album): album.shownTitle
        case .playlist(let playlist): playlist.name
        }
    }

    /// Up to six, in this order, leaving out what the library does not have: the favorites,
    /// your station, the two albums played most, the first two playlists; then the albums
    /// played last that are not there yet. An even number, and none with fewer than two.
    nonisolated static func all(_ core: Needle, home: Home) -> [QuickStart] {
        var starts: [QuickStart] = []
        if ((try? core.searchSongsCount(query: "rating >= 4")) ?? 0) > 0 { starts.append(QuickStart(kind: .favorites)) }
        if ((try? core.songCount()) ?? 0) > 0 {
            let seed = (try? core.stats(days: 90).topSongs.first { $0.songId != nil }) ?? nil
            starts.append(QuickStart(kind: .station(seed.map { MixCover(path: $0.artwork, seed: $0.album + $0.artist) })))
        }
        starts += home.mostPlayed.prefix(2).map { QuickStart(kind: .album($0)) }
        // A playlist with no songs would play nothing.
        let playlists = ((try? core.playlists()) ?? []).filter { $0.smart || $0.songs > 0 }
        starts += playlists.prefix(2).map { QuickStart(kind: .playlist($0)) }
        for album in home.recent where starts.count < 6 {
            let start = QuickStart(kind: .album(album))
            if !starts.contains(where: { $0.id == start.id }) { starts.append(start) }
        }
        starts = Array(starts.prefix(6))
        if starts.count % 2 == 1 { starts.removeLast() }
        return starts.count >= 2 ? starts : []
    }
}

/// "Start fast" at the top of Home: two across on a phone, three in a wide window. The tile of
/// what plays now is lit.
struct QuickStartGrid: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let starts: [QuickStart]
    /// The song playing, read when the song changes (not with every tick of `playback`).
    @State private var song: Song?

    var body: some View {
        let lit = litID
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: wide ? 12 : 9), count: wide ? 3 : 2),
                  spacing: wide ? 12 : 9) {
            ForEach(starts) { QuickStartTile(start: $0, lit: $0.id == lit) }
        }
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, 10)
        .task(id: store.playingID) { song = store.playback?.current }
    }

    /// The tile of what plays now: the one that began it, or else the album the song is from.
    private var litID: String? {
        guard store.playingID != nil else { return nil }
        if let from = store.startedFrom { return from }
        guard let song else { return nil }
        return starts.first { start in
            guard case .album(let album) = start.kind else { return false }
            return song.album == album.title
                && (song.artist == album.artist || isPlaceholderArtist(album.artist) || song.artist.contains(album.artist))
        }?.id
    }
}

/// A quick start: its cover as a square at the left, the full height of the tile, then its
/// name, on the page's raised colour. A press plays it; a long press gives its menu.
private struct QuickStartTile: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    /// The tile grows with the text size, so two lines of the name always fit.
    @ScaledMetric(relativeTo: .subheadline) private var side: CGFloat = 58
    let start: QuickStart
    let lit: Bool

    var body: some View {
        let colors = store.colors
        Button(action: play) {
            HStack(spacing: 10) {
                cover
                    .frame(width: side, height: side)
                    .clipped()
                Text(start.name)
                    .font(.needle(.subheadline).weight(.semibold))
                    .foregroundStyle(lit ? colors.accent : colors.text)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                // The app's own playing mark; its room is kept, so the name never moves.
                Image(systemName: "waveform")
                    .font(.needle(.footnote).weight(.semibold))
                    .foregroundStyle(colors.accent)
                    .symbolEffect(.variableColor.iterative, isActive: lit && store.isPlaying)
                    .opacity(lit ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .padding(.trailing, 10)
            .frame(height: side)
            .background(colors.card)
            .clipShape(.soft(Corner.middle))
            .contentShape(.soft(Corner.middle))
            .animation(Motion.fade(), value: lit)
        }
        .buttonStyle(Pressable())
        .hoverEffect(.lift)
        .contextMenu { menu }
        .accessibilityLabel("Play \(start.name)")
        .accessibilityValue(lit ? "Playing" : "")
    }

    @ViewBuilder
    private var cover: some View {
        let colors = store.colors
        switch start.kind {
        case .favorites:
            Image(systemName: "heart.fill")
                .font(.needle(.title3).weight(.semibold))
                .foregroundStyle(colors.onAccent)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(colors.accent.gradient)
        case .station(let seed):
            Artwork(path: seed?.path, seed: seed?.seed ?? "Needle", size: 200)
                .overlay(Color.black.opacity(0.35))
                .overlay {
                    Image(systemName: "dot.radiowaves.left.and.right")
                        .font(.needle(.title3).weight(.semibold))
                        .foregroundStyle(.white)
                }
        case .album(let album):
            Artwork(path: album.artwork, seed: album.title + album.artist, size: 200)
        case .playlist(let playlist):
            PlaylistCover(playlist: playlist)
        }
    }

    /// The item's own menu, with Open (a press plays).
    @ViewBuilder
    private var menu: some View {
        switch start.kind {
        case .favorites:
            Button("Open", systemImage: "heart") { window.opening = .favorites }
        case .station:
            EmptyView()
        case .album(let album):
            Button("Open", systemImage: "square.stack") { window.opening = .album(album) }
            Divider()
            AlbumMenu(album: album)
        case .playlist(let playlist):
            Button("Open", systemImage: "music.note.list") { window.opening = .playlist(playlist) }
            Button("Shuffle", systemImage: "shuffle") { playPlaylist(playlist, shuffled: true) }
        }
    }

    private func play() {
        switch start.kind {
        case .favorites:
            store.starting(start.id)
            store.playIDs({ try $0.favorites().map(\.id) }, shuffled: true)
        case .station:
            store.starting(start.id)
            store.startYourStation()
        case .album(let album):
            store.playAlbum(album)
        case .playlist(let playlist):
            playPlaylist(playlist, shuffled: false)
        }
    }

    private func playPlaylist(_ playlist: Playlist, shuffled: Bool) {
        let id = playlist.id
        store.starting(start.id)
        // The core reads an account playlist whose songs wait first (play_playlist).
        store.playPlaylist(id, shuffled: shuffled)
    }
}

/// An artist played most, with their picture.
struct TopArtist: Identifiable, Hashable, Sendable {
    let name: String
    let artwork: String?
    var id: String { name }
}

/// An artist as a round picture with their name under it.
struct ArtistBubble: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let name: String
    let artwork: String?
    /// Search: the words typed, lit in the name.
    var match: String?
    /// Where it opens: the library's artist page, or a source's artist in the same page.
    var route: Route?
    /// A source's artist: its mark beside the name.
    var source: SongSource?

    @Environment(\.displayScale) private var scale

    var body: some View {
        let side = Tiles.bubble(wide)
        NavigationLink(value: route ?? Route.artist(name)) {
            VStack(spacing: 7) {
                // At the tile's real pixel size, cut to a square from the whole picture (never a
                // small copy scaled up: PORT-1123 A11).
                Artwork(path: artwork, seed: name, size: Int(side * max(2, scale)), square: true)
                    .frame(width: side, height: side)
                    .clipShape(.circle)
                    .shadow(color: .black.opacity(0.25), radius: 8, y: 4)
                HStack(spacing: 4) {
                    if let source, store.app.serverMark { SourceMark(source: source, size: 10).foregroundStyle(.secondary) }
                    Text(litMatches(name, match, accent: store.colors.accent)).font(.needle(.footnote).weight(.medium)).lineLimit(1)
                }
            }
            .frame(width: side + 6)
            .contentShape(.rect)
        }
        .buttonStyle(Pressable())
        .hoverEffect(.lift)
    }
}

/// A playlist's picture, or a mosaic of four of its covers.
struct PlaylistCover: View {
    let playlist: Playlist

    var body: some View {
        if let picture = playlist.picture {
            Artwork(path: picture, seed: playlist.name, size: 400)
        } else if playlist.artwork == nil || playlist.mosaic.count < 4 {
            Artwork(path: playlist.artwork, seed: playlist.name, size: 400)
                .overlay {
                    if playlist.smart {
                        Image(systemName: "gearshape.2.fill").font(.needle(.title)).foregroundStyle(.white.opacity(0.85))
                    }
                }
        } else {
            Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    Artwork(path: playlist.mosaic[0], seed: "", size: 200)
                    Artwork(path: playlist.mosaic[1], seed: "", size: 200)
                }
                GridRow {
                    Artwork(path: playlist.mosaic[2], seed: "", size: 200)
                    Artwork(path: playlist.mosaic[3], seed: "", size: 200)
                }
            }
        }
    }
}

// MARK: - Library

struct LibraryView: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    @State private var added: [Album] = []

    private var rows: [(String, String, Route)] { Self.parts }

    /// The Library's parts: its page's rows, and their own entries in an iPad's sidebar.
    static let parts: [(String, String, Route)] = [
        ("Playlists", "music.note.list", .playlists),
        ("Artists", "music.microphone", .artists),
        ("Albums", "square.stack", .albums),
        ("Songs", "music.note", .songs),
        ("Genres", "guitars", .genres),
        ("Favorites", "heart", .favorites),
        ("Recently added", "clock", .recent),
        ("Folders", "folder", .folders),
        ("Listening history", "clock.arrow.circlepath", .history),
        ("Library in numbers", "chart.bar", .numbers),
    ]

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                VStack(spacing: 0) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { i, row in
                        NavigationLink(value: row.2) {
                            HStack(spacing: 14) {
                                Image(systemName: row.1).font(.needle(.title3)).foregroundStyle(Color.accentColor).frame(width: 28)
                                Text(row.0).font(.needle(.body))
                                Spacer()
                                Image(systemName: "chevron.right").font(.needle(.footnote).weight(.bold)).foregroundStyle(.tertiary)
                            }
                            .padding(.horizontal, 16).padding(.vertical, 14)
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .hoverEffect(.highlight)
                        if i < rows.count - 1 { Divider().padding(.leading, 58) }
                    }
                }
                // A plain group in the page's raised colour: rows are content, and glass is kept
                // for the controls over it.
                .background(store.colors.card, in: .soft(Corner.large))
                // A group of a readable width in a wide window, not a band across it.
                .frame(maxWidth: wide ? 640 : .infinity)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Tiles.margin(wide))
                .padding(.top, 8)
                if !added.isEmpty {
                    SectionTitle(title: "Recently added")
                    AlbumGrid(albums: Array(added.prefix(12)), shelf: "recently added").padding(.top, 10)
                }
            }
            .padding(.bottom, 24)
        }
        .overlay(alignment: .top) { ScanPill() }
        .navigationTitle("Library")
        .themed()
        .refreshable { store.rescan() }
        .task(id: store.libraryVersion) {
            added = await store.load { try $0.home().added } ?? []
        }
    }
}

struct AlbumGrid: View {
    @Environment(\.wide) private var wide
    let albums: [Album]
    /// Which grid on the page, for the cover the album's page grows from.
    var shelf = "grid"

    var body: some View {
        // Two to a row on a phone held upright, more on its side; on an iPad as many as fit
        // tiles of a good size.
        LazyVGrid(columns: [GridItem(.adaptive(minimum: Tiles.least(wide)), spacing: Tiles.gap(wide), alignment: .top)], spacing: wide ? 26 : 18) {
            ForEach(albums) { AlbumTile(album: $0, width: nil, shelf: shelf) }
        }
        .padding(.horizontal, Tiles.margin(wide))
    }
}

struct AlbumsView: View {
    @Environment(Store.self) private var store
    @State private var albums: [Album]?
    @State private var filter = ""

    var body: some View {
        ScrollView {
            AlbumGrid(albums: shown).padding(.vertical, 8)
        }
        .overlay { if albums == nil { ProgressView() } else if albums?.isEmpty == true { ContentUnavailableView("No albums", systemImage: "square.stack") } }
        .navigationTitle("Albums")
        .themed()
        .searchable(text: $filter, placement: .navigationBarDrawer, prompt: "Find in Albums")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                NavigationLink(value: Route.crate) { Image(systemName: "square.stack.3d.down.forward") }
                    .accessibilityLabel("Record crate")
            }
        }
        .task(id: store.libraryVersion) { albums = await store.load { try $0.albums() } ?? [] }
    }

    private var shown: [Album] {
        let all = albums ?? []
        guard !filter.isEmpty else { return all }
        return all.filter { $0.title.localizedCaseInsensitiveContains(filter) || $0.artist.localizedCaseInsensitiveContains(filter) }
    }
}

struct PlaylistsView: View {
    @Environment(Store.self) private var store
    @State private var playlists: [Playlist]?
    @State private var making = false

    var body: some View {
        List(playlists ?? []) { playlist in
            NavigationLink(value: Route.playlist(playlist)) {
                HStack(spacing: 14) {
                    PlaylistCover(playlist: playlist).frame(width: 56, height: 56).clipShape(.soft(Corner.cover))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(playlist.name).lineLimit(1)
                        HStack(spacing: 4) {
                            // A playlist on a music server, marked as its songs are.
                            // Read-only ones always: they behave differently.
                            if playlist.server && (store.app.serverMark || playlist.readOnly) {
                                // Its own place's mark: Apple Music's for one there.
                                if let source = playlist.source {
                                    SourceMark(source: source, size: 11)
                                } else {
                                    Image(systemName: "server.rack").font(.needle(.caption2)).accessibilityLabel("On your music server")
                                }
                            }
                            // A source's playlist whose count is not known yet says no "0 songs".
                            if playlist.songsWaiting {
                                // Listed by the account, its songs not read yet (read on open or play).
                                Text(playlist.listedCount > 0 ? count(Int(playlist.listedCount), "song") : (playlist.source?.name ?? "")).foregroundStyle(.tertiary)
                            } else {
                                Text(playlist.smart ? "Smart playlist" : playlist.source != nil && playlist.songs == 0 ? (playlist.source?.name ?? "") : count(Int(playlist.songs), "song"))
                            }
                            if playlist.readOnly { Text("· Read-only on the server") }
                        }
                        .font(.needle(.subheadline)).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
            .pageRow()
        }
        .listStyle(.plain)
        .readableWidth()
        .overlay {
            if playlists == nil { ProgressView() }
            else if playlists?.isEmpty == true {
                ContentUnavailableView("No playlists", systemImage: "music.note.list", description: Text("Make one with +, or bring yours from Needle on your computer with a sync file."))
            }
        }
        .navigationTitle("Playlists")
        .themed()
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button { making = true } label: { Image(systemName: "plus") }
            }
        }
        .sheet(isPresented: $making) { NavigationStack { PlaylistEditor {} } }
        .task(id: store.libraryVersion) { playlists = await store.load { try $0.playlists() } ?? [] }
    }
}

struct GenresView: View {
    @Environment(Store.self) private var store
    @State private var genres: [Genre]?

    var body: some View {
        ScrollView {
            GenreTiles(genres: genres ?? []).padding(.vertical, 8)
        }
        .overlay { if genres == nil { ProgressView() } }
        .navigationTitle("Genres")
        .themed()
        .task(id: store.libraryVersion) { genres = await store.load { try $0.genres() } ?? [] }
    }
}

/// Genres as tiles of their covers, with their name on a plain label in the page's raised
/// colour (content, not glass).
struct GenreTiles: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let genres: [Genre]
    /// So many across (Search's Browse, which shows whole lines); nil: as many as fit.
    var across: Int?

    var body: some View {
        let gap: CGFloat = wide ? 16 : 12
        let columns = across.map { Array(repeating: GridItem(.flexible(), spacing: gap), count: $0) }
            ?? [GridItem(.adaptive(minimum: wide ? 200 : 150), spacing: gap)]
        LazyVGrid(columns: columns, spacing: gap) {
            ForEach(genres) { genre in
                NavigationLink(value: Route.genre(genre.name)) {
                    BrowseTile(name: genre.name, artwork: genre.artwork)
                }
                .buttonStyle(Pressable())
                .hoverEffect(.lift)
            }
        }
        .padding(.horizontal, Tiles.margin(wide))
    }
}

/// A genre's or a decade's tile: one of its covers, with its name on the page's raised colour.
struct BrowseTile: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let name: String
    let artwork: String?

    var body: some View {
        let colors = store.colors
        Artwork(path: artwork, seed: name, size: 300)
            .frame(height: wide ? 124 : 104)
            .frame(maxWidth: .infinity)
            .overlay(alignment: .bottomLeading) {
                Text(name).font(.needle(.subheadline).bold()).lineLimit(1)
                    .foregroundStyle(colors.text)
                    .padding(.horizontal, 10).padding(.vertical, 6)
                    .background(colors.card.opacity(0.92), in: .soft(Corner.small))
                    .padding(8)
            }
            .clipShape(.soft(Corner.middle))
    }
}

struct SongsView: View {
    var body: some View { PagedSongs(title: "Songs", query: "") }
}

struct FavoritesView: View {
    var body: some View { SongList(title: "Favorites") { try $0.favorites() } }
}

struct RecentSongsView: View {
    var body: some View { SongList(title: "Recently added") { try $0.recentlyAdded() } }
}

struct GenreView: View {
    let name: String
    var body: some View {
        let name = name
        SongList(title: name) { try $0.genreSongs(name: name) }
    }
}

// MARK: - An album, an artist, a playlist

/// An album, after Apple Music's: the cover across the top fades into a page of its colour,
/// with the album's name, Play and Shuffle over the fade, the songs on the colour, and more
/// by the artist at the foot.
struct AlbumView: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    @Environment(\.wide) private var wide
    let album: Album
    @State private var songs: [Song]?
    @State private var more: [Album] = []
    @State private var colors: PageColors?
    @State private var selecting = false
    @State private var selected = Set<String>()
    @State private var pastHeader = false
    /// The page's height: the cover at its top is never taller than about 60% of it (on a
    /// phone on its side, a square cover the width of the page put the songs two screens down).
    @State private var pageHeight: CGFloat = 0

    /// The cover's side at the top of the page.
    private var headerSide: CGFloat { pageHeight > 0 ? pageHeight * 0.6 : .infinity }
    @State private var pageWidth: CGFloat = 0

    /// A wide window with room: the Mac's album page, the cover beside the name and buttons,
    /// the songs as a table under them.
    private var beside: Bool { wide && pageWidth >= 600 }

    /// The songs' own artists, where some are not the album's (a wide window's table shows them).
    private var mixedArtists: Bool { songs?.contains { $0.artist != album.artist } ?? false }

    /// The whole album as its source has it (a source's album, or a library album partly added
    /// from a source): the rows play from it, in its order.
    @State private var whole: [CatalogueSong]?
    /// The source's sentence when it could not be asked (with Try again).
    @State private var problem: String?
    @State private var tries = 0
    /// The page has waited 300 ms for its source: placeholder rows show.
    @State private var late = false
    /// A source's album: what its tile said.
    private var source: CatalogueAlbum? { store.streaming.catalogueAlbum(album) }
    /// Songs of a library album its source has and the library does not yet.
    private var rest: [CatalogueSong] { (whole ?? []).filter { $0.libraryId == nil } }

    init(album: Album) {
        self.album = album
        _colors = State(initialValue: PageColors.cached(album.artwork, seed: album.title + album.artist))
    }

    var body: some View {
        let look = store.app.coverColors ? colors ?? .plain(store.colors) : .plain(store.colors)
        List(selection: selecting ? $selected : nil) {
            Group {
                if beside { besideHeader(look) } else { header(look) }
            }
                .listRowInsets(EdgeInsets())
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
                .selectionDisabled()
            ForEach(Array((songs ?? []).enumerated()), id: \.element.id) { i, song in
                SongRow(song: song, number: Int(song.trackNumber > 0 ? song.trackNumber : Int64(i + 1)),
                        albumArtist: mixedArtists ? album.artist : nil) {
                    play(from: i)
                }
                .tag(song.id)
                .listRowBackground(Color.clear)
                .listRowSeparatorTint(look.line)
            }
            if let state = sourceState {
                SourcePageLine(state: state, retry: { problem = nil; tries += 1 })
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .selectionDisabled()
            } else if songs == nil && late && source != nil {
                PlaceholderRows(count: max(4, min(12, Int(album.songs))))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .selectionDisabled()
            }
            footer(look)
                .listRowInsets(EdgeInsets())
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
                .selectionDisabled()
        }
        .listStyle(.plain)
        // The cover runs up under the bar on a phone; beside the name it starts under it.
        .ignoresSafeArea(edges: beside ? [] : .top)
        .scrollEdgeEffectStyle(.soft, for: .top)
        .readableWidth(1180)
        .background(alignment: .top) {
            if beside || album.artwork != nil {
                HeaderGlow(path: album.artwork, seed: album.title + album.artist, look: look)
            }
        }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { pageHeight = $0.height; pageWidth = $0.width }
        .onScrollGeometryChange(for: Bool.self) { [beside] in $0.contentOffset.y > (beside ? 240 : min($0.containerSize.width, headerSide) * 0.8) } action: { _, past in
            withFade(.easeOut(duration: 0.2)) { pastHeader = past }
        }
        .paged(look)
        // The name moves into the bar once the cover has scrolled away.
        .navigationTitle(pastHeader ? album.shownTitle : "")
        .navigationBarTitleDisplayMode(.inline)
        .environment(\.editMode, .constant(selecting ? .active : .inactive))
        .toolbar {
            // A source's album has no Select: its songs are not the library's yet.
            SelectToolbar(selecting: $selecting, selected: $selected, songs: source != nil ? [] : songs ?? [], tint: look.ink)
            if !selecting {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu { AlbumMenu(album: album) } label: { Image(systemName: "ellipsis") }
                        .tint(look.ink)
                }
            }
        }
        // A song's menu here has no "Go to Album": it is the page open.
        .environment(\.onAlbumPage, true)
        .task(id: "\(store.libraryVersion)|\(tries)") { await load() }
        .task { colors = await PageColors.of(album.artwork, seed: album.title + album.artist) }
    }

    /// The album's songs: the library's, or its source's (asked when the page opens; a page
    /// opened again fills at once with the last answer, then asks again).
    private func load() async {
        let streaming = store.streaming
        if let source {
            late = false
            let key = album.key
            if let kept = streaming.albumPages[key] { fill(kept.songs) }
            let wait = Task { try? await Task.sleep(for: .milliseconds(300)); if !Task.isCancelled { late = true } }
            let answer = await streaming.albumPage(source.source.id, source.id)
            wait.cancel()
            switch answer {
            case .success(let page):
                streaming.albumPages[key] = page
                problem = nil
                fill(page.songs)
            case .failure(let error):
                if songs == nil { problem = error.words }
            }
            return
        }
        let (key, artist) = (album.key, album.artist)
        let own = await store.load { try $0.albumSongs(key: key) } ?? []
        // A library album whose songs came from a source: the source's whole album, its other
        // songs in their place (at most 1.5 s is waited, so the list is drawn once, whole).
        if let from = own.compactMap(\.source).first(where: { SourceMark.isCatalogue($0) }),
           let info = streaming.sources.first(where: { $0.id == from.id }), streaming.mayAsk(info), info.canAlbum {
            let ask = Task { () -> [CatalogueSong]? in
                guard let id = await streaming.find("album", named: album.title, on: from.id),
                      case .success(let page) = await streaming.albumPage(from.id, id) else { return nil }
                return page.songs
            }
            let raced: [CatalogueSong]?? = await Race.first(ask, within: 1.5)
            if let done = raced {
                if let found = done { merge(own, found) } else { songs = own; whole = nil }
            } else {
                songs = own
                if let found = await ask.value { merge(own, found) }
            }
        } else {
            songs = own
            whole = nil
        }
        more = (await store.load { try $0.artistAlbums(name: artist) } ?? []).filter { $0.key != key }
    }

    private func fill(_ list: [CatalogueSong]) {
        whole = list
        songs = store.streaming.songs(list)
    }

    /// A library album with its source's other songs, in the source's order; the library's own
    /// rows stay the library's.
    private func merge(_ own: [Song], _ found: [CatalogueSong]) {
        let titles = Set(own.map { $0.title.lowercased() })
        let missing = found.filter { $0.libraryId == nil && !titles.contains($0.title.lowercased()) }
        guard !missing.isEmpty else { songs = own; whole = nil; return }
        whole = found
        var rows: [Song] = []
        var left = own
        for c in found {
            if let at = left.firstIndex(where: { $0.id == c.libraryId || $0.title.lowercased() == c.title.lowercased() }) {
                rows.append(left.remove(at: at))
            } else {
                rows.append(store.streaming.song(c))
            }
        }
        songs = rows + left
    }

    /// Plays from the row pressed: a source's album (or one partly added) from its source's
    /// whole list, else the library's rows.
    private func play(from i: Int) {
        guard let rows = songs, rows.indices.contains(i) else { return }
        if let whole, rows.count == whole.count {
            store.streaming.play(whole, from: i)
        } else {
            store.play(rows, from: i)
        }
    }

    /// What the page says where its songs would be: its source gave nothing, or the request
    /// failed (the sentence, and Try again).
    private var sourceState: SourcePageLine.State? {
        guard let source, songs?.isEmpty ?? true else { return nil }
        if let problem { return .failed(problem) }
        if songs != nil { return .empty("\(source.source.name) gave no songs for this album.") }
        return nil
    }

    private func header(_ look: PageColors) -> some View {
        VStack(spacing: 0) {
            Artwork(path: album.artwork, seed: album.title + album.artist, size: 1200)
                .aspectRatio(1, contentMode: .fit)
                .frame(maxWidth: headerSide, maxHeight: headerSide)
                .frame(maxWidth: .infinity)
                // The album's moving cover, as in the player: Moving covers on, no Reduce motion,
                // and on mobile data only one already here unless On mobile data is on.
                .overlay {
                    MovingCoverLayer(song: songs?.first, on: store.app.animatedCovers && !systemReduceMotion && !store.app.reduceMotion)
                        .clipped()
                }
                // Let the page glow show through the artwork. Painting the page
                // colour here would leave a seam where the scrolling image ends.
                .mask {
                    VStack(spacing: 0) {
                        Color.black
                        LinearGradient(stops: [
                            .init(color: .black, location: 0),
                            .init(color: .black.opacity(0.45), location: 0.45),
                            .init(color: .black.opacity(0.1), location: 0.78),
                            .init(color: .clear, location: 1),
                        ], startPoint: .top, endPoint: .bottom)
                        .frame(height: min(230, headerSide * 0.5))
                    }
                }
                .modifier(Stretchy())
            VStack(spacing: 5) {
                Text(album.shownTitle).font(.needle(.title).bold()).multilineTextAlignment(.center).padding(.bottom, 3)
                // A button, not a link: a link in a list row is laid out as a row, at the left
                // with an arrow.
                Button { openArtist() } label: {
                    Text(album.shownArtist).font(.needle(.title3).weight(.medium)).foregroundStyle(look.ink.opacity(0.82)).multilineTextAlignment(.center)
                }
                .buttonStyle(.borderless)
                .disabled(isPlaceholderArtist(album.artist))
                if let source { SourceLine(source: source.source, color: look.muted) }
                Text(details).font(.needle(.footnote).weight(.medium)).foregroundStyle(look.muted)
                buttons(look).padding(.top, 10)
            }
            .padding(.horizontal, 22)
            // Over the foot of the fading cover.
            .padding(.top, -86)
            .padding(.bottom, 10)
        }
    }

    /// A wide window's header, as the Mac's: the cover at the left, and beside it "Album", the
    /// name, the artist, what it holds, and Play, Shuffle, and the album's menu.
    private func besideHeader(_ look: PageColors) -> some View {
        let side = min(260, max(180, pageHeight * 0.36))
        return HStack(alignment: .bottom, spacing: 28) {
            Artwork(path: album.artwork, seed: album.title + album.artist, size: 800)
                .aspectRatio(1, contentMode: .fill)
                .frame(width: side, height: side)
                .overlay {
                    MovingCoverLayer(song: songs?.first, on: store.app.animatedCovers && !systemReduceMotion && !store.app.reduceMotion)
                        .clipped()
                }
                .clipShape(.soft(Corner.cover))
                .shadow(color: .black.opacity(look.dark ? 0.45 : 0.25), radius: 26, y: 14)
            VStack(alignment: .leading, spacing: 5) {
                Text("Album").font(.needle(.subheadline).weight(.semibold)).foregroundStyle(look.muted)
                Text(album.shownTitle).font(.needleTitle(size: 38, relativeTo: .largeTitle)).lineLimit(2).minimumScaleFactor(0.7).padding(.bottom, 3)
                Button { openArtist() } label: {
                    Text(album.shownArtist).font(.needle(.title3).weight(.medium)).foregroundStyle(look.ink.opacity(0.82)).lineLimit(1)
                }
                .buttonStyle(.borderless)
                .hoverEffect(.highlight)
                .disabled(isPlaceholderArtist(album.artist))
                if let source { SourceLine(source: source.source, color: look.muted) }
                Text(([details] + [summary]).filter { !$0.isEmpty }.joined(separator: " · "))
                    .font(.needle(.footnote).weight(.medium)).foregroundStyle(look.muted)
                buttons(look).padding(.top, 10)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 28)
        .padding(.top, 20)
        .padding(.bottom, 18)
    }

    @ViewBuilder
    private func footer(_ look: PageColors) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if !beside {
                Text(summary).font(.needle(.footnote)).foregroundStyle(look.muted)
                    .padding(.horizontal).padding(.top, 14)
            }
            if !more.isEmpty, !isPlaceholderArtist(album.artist), source == nil {
                SectionTitle(title: "More by \(album.artist)", route: .artist(album.artist))
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: Tiles.gap(wide)) {
                        ForEach(more) { AlbumTile(album: $0, width: Tiles.shelf(wide), shelf: "more by") }
                    }
                    .padding(.horizontal)
                    .padding(.vertical, 10)
                }
            }
            // A source's album with tracks it has only as music videos: their own shelf.
            if source != nil, let page = store.streaming.albumPages[album.key] { VideoShelf(videos: page.videos) }
        }
        .padding(.bottom, 30)
    }

    /// Play and Shuffle (from the source's list on a source's album), and Add to Library for
    /// what is not in the library yet.
    @ViewBuilder
    private func buttons(_ look: PageColors) -> some View {
        if let songs, !songs.isEmpty {
            VStack(alignment: beside ? .leading : .center, spacing: 10) {
                PlayButtons(songs: songs, look: look, catalogue: whole)
                if source != nil, let whole, whole.contains(where: { $0.libraryId == nil }) {
                    AddToLibraryPill(songs: whole.filter { $0.libraryId == nil }, rest: whole.contains { $0.libraryId != nil })
                } else if source == nil, !rest.isEmpty {
                    AddToLibraryPill(songs: rest, rest: true)
                }
            }
        }
    }

    /// The album's artist: the source's artist for a source's album.
    private func openArtist() {
        if let source {
            window.opening = .sourceArtist(source.source.id, source.artistId, album.artist)
        } else {
            window.opening = .artist(album.artist)
        }
    }

    private var details: String {
        var parts: [String] = []
        if let source, let label = Streaming.releaseLabel(source.release) { parts.append(label) }
        if album.year > 0 { parts.append(String(album.year)) }
        // The format (the core's text, "FLAC 24/48"), when every song has the same one.
        let text = { (song: Song) in song.quality.isEmpty ? song.format.uppercased() : song.quality }
        if let songs, let format = songs.first.map(text), !format.isEmpty, songs.allSatisfy({ text($0) == format }) {
            parts.append(format)
        }
        return parts.joined(separator: " · ")
    }

    /// What the page lists (songs whose files are gone are left out).
    private var summary: String {
        // A source's album says nothing until its songs are here (never "0 songs"), and its
        // own line when it has none.
        if source != nil {
            guard let songs, !songs.isEmpty else { return "" }
            let seconds = songs.reduce(0) { $0 + $1.duration }
            return seconds > 0 ? "\(count(songs.count, "song")), \(clock(seconds))" : count(songs.count, "song")
        }
        guard let songs else { return "\(count(Int(album.songs), "song")), \(clock(album.duration))" }
        if songs.isEmpty { return "These songs are not on this \(Device.name)." }
        return "\(count(songs.count, "song")), \(clock(songs.reduce(0) { $0 + $1.duration }))"
    }
}

/// The cover, softly blurred, glowing at the top of a wide window's album or playlist page and
/// fading into the page, as the Mac's.
struct HeaderGlow: View {
    let path: String?
    let seed: String
    let look: PageColors
    var height: CGFloat = 520
    @Environment(Store.self) private var store
    /// Reduce Transparency: no glow; the page's own plain colour.
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    var body: some View {
        if !reduceTransparency && store.app.coverColors { glow }
    }

    private var glow: some View {
        Artwork(path: path, seed: seed, size: 200)
            .aspectRatio(contentMode: .fill)
            .frame(height: height)
            .frame(maxWidth: .infinity)
            .clipped()
            .blur(radius: 60, opaque: true)
            .opacity(look.dark ? 0.40 : 0.28)
            .mask(LinearGradient(stops: [
                .init(color: .black, location: 0),
                .init(color: .black.opacity(0.8), location: 0.28),
                .init(color: .black.opacity(0.22), location: 0.7),
                .init(color: .black.opacity(0.04), location: 0.9),
                .init(color: .clear, location: 1),
            ], startPoint: .top, endPoint: .bottom))
            .ignoresSafeArea()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

/// A picture's foot fading into the page's colour.
struct Fade: View {
    let color: Color

    var body: some View {
        LinearGradient(stops: [
            .init(color: color.opacity(0), location: 0),
            .init(color: color.opacity(0.55), location: 0.45),
            .init(color: color.opacity(0.9), location: 0.78),
            .init(color: color, location: 1),
        ], startPoint: .top, endPoint: .bottom)
        .allowsHitTesting(false)
    }
}

/// An artist, after Apple Music's: their picture across the top fades into a page of its
/// colour, with the name large over it and Play, Shuffle, and Radio under it; then the newest
/// album in its own box, the top songs, and the albums.
struct ArtistView: View {
    @Environment(Store.self) private var store
    @Environment(\.zoomScope) private var scope
    @Environment(\.wide) private var wide
    let name: String
    /// A source's artist: the same page, filled from the source (DESIGN part 10: an artist only
    /// in a source and one partly in the library are the same page).
    let from: SourceRef?
    @State private var top: [Song] = []
    @State private var albums: [Album]?
    @State private var photo: String?
    @State private var logo: String?
    /// A wide picture of them from fanart.tv, for the top of the page before their photo.
    @State private var banner: String?
    @State private var colors: PageColors?
    @State private var pastHeader = false
    /// Goes up when one of their pictures is chosen or reset, to read them again.
    @State private var pictures = 0
    /// The page's height: the picture at its top is at most about 60% of it.
    @State private var pageHeight: CGFloat = 0
    /// The artists that sound nearest to them, for a blend (nil while they are measured).
    @State private var similar: [String]?
    /// A source's artist: its page as the source gave it, the sentence when it failed, and
    /// whether 300 ms have passed (placeholder rows).
    @State private var page: CatalogueArtistPage?
    @State private var problem: String?
    @State private var tries = 0
    @State private var late = false
    /// A library artist: "More from <source>" for each source that has more of them.
    @State private var more: [CatalogueArtistPage] = []

    struct SourceRef: Hashable {
        let source: String
        let id: String
    }

    init(name: String, from: SourceRef? = nil) {
        self.name = name
        self.from = from
        _colors = State(initialValue: PageColors.cached(key: "artist:" + (from.map { $0.source + ":" } ?? "") + name))
    }

    /// Not a real artist: songs without one. Nothing is looked up for it.
    private var placeholder: Bool { isPlaceholderArtist(name) }

    private var sourceInfo: CatalogueSource? { from.flatMap { f in store.streaming.sources.first { $0.id == f.source } } }

    var body: some View {
        let look = store.app.coverColors ? colors ?? .plain(store.colors) : .plain(store.colors)
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                header(look)
                if from != nil, let source = page?.artist.source ?? sourceInfo?.source {
                    SourceLine(source: source, color: look.muted)
                        .frame(maxWidth: .infinity)
                        .padding(.top, 10)
                }
                if let latest { featured(latest, look) }
                if !top.isEmpty {
                    SectionTitle(title: "Top Songs")
                    VStack(spacing: wide ? 2 : 10) {
                        ForEach(Array(top.prefix(5).enumerated()), id: \.element.id) { i, song in
                            SongRow(song: song) { playTop(from: i) }
                        }
                    }
                    .padding(.horizontal, Tiles.margin(wide))
                    .padding(.top, 8)
                }
                if from != nil, top.isEmpty, albums?.isEmpty ?? true {
                    sourceState
                        .padding(.horizontal, Tiles.margin(wide))
                        .padding(.top, 18)
                }
                if let albums, !albums.isEmpty {
                    SectionTitle(title: "Albums")
                    AlbumGrid(albums: albums, shelf: "albums").padding(.top, 10)
                }
                if let page, !page.appearsOn.isEmpty {
                    SectionTitle(title: "Appears On")
                    Shelf {
                        ForEach(page.appearsOn.prefix(24), id: \.key) { AlbumTile(album: store.streaming.album($0), shelf: "appears on") }
                    }
                }
                // The artist's music videos on the source: a shelf of their own.
                if let page { VideoShelf(videos: page.videos) }
                ForEach(more, id: \.artist.key) { MoreFromSource(page: $0) }
            }
            .padding(.bottom, 24)
        }
        .ignoresSafeArea(edges: .top)
        .scrollEdgeEffectStyle(.soft, for: .top)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { pageHeight = $0 }
        .onScrollGeometryChange(for: Bool.self) { [headerHeight] in $0.contentOffset.y > headerHeight - 140 } action: { _, past in
            withFade(.easeOut(duration: 0.2)) { pastHeader = past }
        }
        .paged(look)
        .navigationTitle(pastHeader ? name : "")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let from {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        if let page, !page.songs.isEmpty {
                            Button("Add Their Songs to Library", systemImage: "plus.circle") { addAll(from) }
                        }
                        OpenInButton(source: page?.artist.source.name ?? sourceInfo?.name ?? "", url: page?.artist.webUrl ?? "")
                    } label: { Image(systemName: "ellipsis") }
                    .tint(look.ink)
                }
            } else if !placeholder {
                ToolbarItem(placement: .topBarTrailing) {
                    ArtistPicturesMenu(name: name) { pictures += 1 }
                }
                // A name that reads as several joined (PORT-1123 A10).
                if Streaming.looksJoined(name) {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Button("Split into separate artists", systemImage: "person.2") { store.streaming.setCredit(name, "separate") }
                            if store.core.artistCreditChoice(name: name) != "" {
                                Button("Let Needle decide", systemImage: "arrow.uturn.backward") { store.streaming.setCredit(name, "") }
                            }
                        } label: { Image(systemName: "person.2") }
                        .accessibilityLabel("How this artist counts")
                    }
                }
            }
        }
        .task(id: "\(store.libraryVersion)|\(pictures)|\(tries)") {
            if let from { await loadSource(from) } else { await loadLibrary() }
        }
        // Similar artists measure the whole library: once for the page, as on the Mac.
        .task(id: name) {
            guard from == nil else { similar = []; return }
            let name = name
            similar = await store.load { $0.similarArtists(artist: name) } ?? []
        }
        // The logo on its own: it shows as soon as it is found, not after the pictures.
        .task(id: "\(store.libraryVersion)|\(pictures)") {
            guard !placeholder, from == nil else { return }
            let name = name
            let found = await store.load { $0.artistLogo(name: name) } ?? nil
            if !Task.isCancelled { logo = found }
        }
    }

    // MARK: Loading

    private func loadLibrary() async {
        let name = name
        top = await store.load { try $0.artistSongs(name: name) } ?? []
        albums = await store.load { try $0.artistAlbums(name: name) } ?? []
        // The colour at once, from their first album; the picture's when it comes (a first
        // visit downloads it).
        if colors == nil { colors = await PageColors.of(albums?.first?.artwork, seed: name) }
        guard !placeholder else { return }
        async let wide = store.load { $0.artistBanner(name: name) }
        async let portrait = store.load { $0.artistPhoto(name: name) }
        (banner, photo) = (await wide ?? nil, await portrait ?? nil)
        colors = await PageColors.of(picture, seed: name)
        if let colors { PageColors.keep(colors, as: "artist:" + name) }
        more = await moreFromSources()
    }

    /// A source's artist, asked of its source when the page opens (a page opened again fills
    /// at once with the last answer, then asks again).
    private func loadSource(_ from: SourceRef) async {
        let streaming = store.streaming
        let key = from.source + ":" + from.id
        late = false
        if let kept = streaming.artistPages[key] { fill(kept) }
        let wait = Task { try? await Task.sleep(for: .milliseconds(300)); if !Task.isCancelled { late = true } }
        var id = from.id
        // No id (a song that came without one): the artist of that name on the source.
        if id.isEmpty { id = await streaming.find("artist", named: name, on: from.source) ?? "" }
        guard !id.isEmpty else {
            wait.cancel()
            problem = "\(sourceInfo?.name ?? "The source") has no artist named “\(name)”."
            return
        }
        let answer = await streaming.artistPage(from.source, id)
        wait.cancel()
        switch answer {
        case .success(let found):
            streaming.artistPages[key] = found
            problem = nil
            fill(found)
            colors = await PageColors.of(picture, seed: name)
        case .failure(let error):
            if page == nil { problem = error.words }
        }
    }

    private func fill(_ found: CatalogueArtistPage) {
        let streaming = store.streaming
        page = found
        top = streaming.songs(found.songs)
        // Albums, then singles and EPs (their tiles say so).
        albums = (found.albums + found.singles).map(streaming.album)
        photo = found.artist.cover.isEmpty ? nil : found.artist.cover
    }

    /// "More from <source>": each source this library artist's songs came from, asked for the
    /// rest of the artist (once, when the page opens). Songs and albums already in the library
    /// are left out. With no network the library's part shows alone, with no error.
    private func moreFromSources() async -> [CatalogueArtistPage] {
        let streaming = store.streaming
        let quoted = "\"" + name.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"") + "\""
        let rule = "(artist = \(quoted) or album_artist = \(quoted)) and path starts with \"\(SourceIDs.scheme)\""
        let rows = await store.load { try $0.searchSongsPage(query: rule, offset: 0, size: 1000) } ?? []
        var seen: [String] = []
        for row in rows { if let s = row.source, SourceMark.isCatalogue(s), !seen.contains(s.id) { seen.append(s.id) } }
        let ownTitles = Set(rows.map { $0.title.lowercased() } + top.map { $0.title.lowercased() })
        let ownAlbums = Set((albums ?? []).map { $0.title.lowercased() })
        var found: [CatalogueArtistPage] = []
        for id in seen {
            guard let info = streaming.sources.first(where: { $0.id == id }), info.canArtist, streaming.mayAsk(info),
                  let artistID = await streaming.find("artist", named: name, on: id),
                  case .success(var page) = await streaming.artistPage(id, artistID) else { continue }
            page.songs.removeAll { $0.libraryId != nil || ownTitles.contains($0.title.lowercased()) }
            page.albums.removeAll { ownAlbums.contains($0.title.lowercased()) }
            page.singles.removeAll { ownAlbums.contains($0.title.lowercased()) }
            if !(page.songs.isEmpty && page.albums.isEmpty && page.singles.isEmpty) { found.append(page) }
        }
        return found
    }

    // MARK: Playing

    /// All their songs, for Play and Shuffle (the page lists only the top ones): a source's
    /// artist from the source's whole list (the songs that can play).
    private func playAll(shuffled: Bool) {
        guard let from else { store.playArtist(name, shuffled: shuffled); return }
        let id = page?.artist.id ?? from.id
        Task {
            switch await store.streaming.artistSongs(from.source, id) {
            case .success(let songs) where !songs.isEmpty:
                store.streaming.play(songs, from: songs.firstIndex(where: \.playable) ?? 0, shuffled: shuffled)
            case .failure(let error): store.message = error.words
            default: break
            }
        }
    }

    private func playTop(from i: Int) {
        if let page { store.streaming.play(page.songs, from: i) } else { store.play(top, from: i) }
    }

    private func addAll(_ from: SourceRef) {
        let id = page?.artist.id ?? from.id
        Task {
            if case .success(let songs) = await store.streaming.artistSongs(from.source, id) { store.streaming.add(songs) }
        }
    }

    private func startRadio() {
        if let from, let page {
            let (source, id) = (from.source, page.artist.id)
            store.message = "Starting radio from \(name)"
            Task {
                if let songs = await store.ask({ try $0.catalogueRadio(source: source, seedKind: "artist", seedId: id) }), !songs.isEmpty {
                    store.streaming.play(songs, from: 0)
                }
            }
            return
        }
        let name = name
        store.run { $0.startArtistRadio(name: name) }
        store.playedWhenReady()
        store.message = "Starting radio from \(name)"
    }

    /// Where a source's page has no rows: still loading (placeholder rows after 300 ms), what
    /// the source gave (nothing), or the sentence of a failed request with Try again.
    @ViewBuilder
    private var sourceState: some View {
        if let problem {
            SourcePageLine(state: .failed(problem)) { self.problem = nil; tries += 1 }
        } else if page != nil {
            SourcePageLine(state: .empty("\(page?.artist.source.name ?? "The source") gave no songs for this artist."), retry: {})
        } else if late {
            PlaceholderRows(count: 5)
        }
    }

    /// At the top: a wide picture of them, or their photo, or else their first album's cover.
    private var picture: String? {
        banner ?? photo ?? albums?.first?.artwork
    }

    /// The newest album, for the box under the name.
    private var latest: Album? {
        albums?.max { ($0.year, $0.title) < ($1.year, $1.title) }
    }

    /// The picture's height: 590 points, or about 60% of the page when that is less (a phone on
    /// its side), with room left for the name and the buttons over its foot.
    private var headerHeight: CGFloat {
        // A band in a wide window (an iPad's), never most of the screen.
        let most: CGFloat = wide ? 440 : 590
        let part: CGFloat = wide ? 0.5 : 0.6
        return pageHeight > 0 ? max(300, min(most, pageHeight * part)) : most
    }

    /// Radio: a library artist's (held: a blend), or the source's where it has one.
    private var hasRadio: Bool { from == nil || sourceInfo?.canRadio == true }

    /// As Apple Music's: the picture tall across the top, the logo (or name) in the middle
    /// near its foot, and under it a large Play between Shuffle and Radio.
    private func header(_ look: PageColors) -> some View {
        // The page's width, whatever the picture's shape: a picture laid out at its own width
        // made the whole page wider than the screen.
        Color.clear
            .frame(maxWidth: .infinity)
            .frame(height: headerHeight)
            .overlay { Artwork(path: picture, seed: name, size: 1400) }
            .clipped()
            .overlay(alignment: .bottom) { Fade(color: look.page).frame(height: headerHeight * 0.56) }
            .modifier(Stretchy())
            .overlay(alignment: .bottom) {
                VStack(spacing: 18) {
                    // Their logo when fanart.tv has one, as Apple Music shows artists' own.
                    if let logo {
                        // Logos are mostly white: on a light page, the logo takes the page's ink.
                        Logo(path: logo, ink: look.dark ? nil : look.ink)
                            .frame(maxWidth: 300, maxHeight: 130)
                            .shadow(color: look.page.opacity(0.5), radius: 16)
                            .accessibilityLabel(name)
                    } else {
                        Text(name)
                            .font(.needleTitle(size: headerHeight < 450 ? 34 : 46, relativeTo: .largeTitle))
                            .tracking(-1)
                            .multilineTextAlignment(.center)
                            .lineLimit(2)
                            .minimumScaleFactor(0.5)
                            .shadow(color: look.page.opacity(0.4), radius: 12)
                    }
                    // The container's spacing under the gap: the buttons never melt together.
                    GlassEffectContainer(spacing: 8) {
                        HStack(spacing: 26) {
                            Button { playAll(shuffled: true) } label: {
                                Image(systemName: "shuffle").font(.needle(.title3).weight(.semibold)).frame(width: 34, height: 34)
                            }
                            .buttonStyle(.glass)
                            .buttonBorderShape(.circle)
                            .accessibilityLabel("Shuffle")
                            Button { playAll(shuffled: false) } label: {
                                Image(systemName: "play.fill")
                                    .font(.system(size: 30, weight: .bold))
                                    .foregroundStyle(look.page)
                                    .offset(x: 2)
                                    .frame(width: 74, height: 74)
                                    .background(look.ink, in: .circle)
                                    .shadow(color: .black.opacity(0.2), radius: 10, y: 4)
                            }
                            .buttonStyle(Pressable())
                            .accessibilityLabel("Play")
                            // A tap starts their radio; held, it offers a blend with an
                            // artist that sounds near them (the Mac's Blend button). A source's
                            // artist: the source's radio, where it has one.
                            if hasRadio {
                                Menu {
                                    if from == nil {
                                        Section("Blend with another artist") {
                                            if let similar {
                                                if similar.isEmpty { Text("No other artists are measured yet.") }
                                                ForEach(similar, id: \.self) { other in
                                                    Button(other, systemImage: "circle.lefthalf.filled") { store.blend(name, other) }
                                                }
                                            } else {
                                                Text("Listening for similar artists…")
                                            }
                                        }
                                    }
                                } label: {
                                    Image(systemName: "dot.radiowaves.left.and.right").font(.needle(.title3).weight(.semibold)).frame(width: 34, height: 34)
                                } primaryAction: {
                                    startRadio()
                                }
                                .menuStyle(.button)
                                .buttonStyle(.glass)
                                .buttonBorderShape(.circle)
                                .accessibilityLabel("Radio")
                                .accessibilityHint(from == nil ? "Hold for a blend with another artist" : "")
                            } else {
                                // The room stays, so Play stays in the middle.
                                Color.clear.frame(width: 34 + 24, height: 34)
                            }
                        }
                    }
                    .disabled(top.isEmpty)
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 4)
            }
    }

    private func featured(_ album: Album, _ look: PageColors) -> some View {
        let source = CoverSource.id(album, shelf: "latest", in: scope)
        return NavigationLink(value: Route.albumFrom(album, source)) {
            HStack(spacing: 16) {
                Artwork(path: album.artwork, seed: album.title + album.artist, size: 300)
                    .frame(width: 100, height: 100)
                    .clipShape(.soft(Corner.cover))
                    .modifier(CoverSource(id: source))
                    .shadow(color: .black.opacity(0.3), radius: 8, y: 4)
                VStack(alignment: .leading, spacing: 3) {
                    if album.year > 0 {
                        Text(String(album.year)).font(.needle(.subheadline)).foregroundStyle(look.muted)
                    }
                    Text(album.shownTitle).font(.needle(.headline)).lineLimit(2)
                    Text(count(Int(album.songs), "Song")).font(.needle(.subheadline)).foregroundStyle(look.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                // Plain, in the page's ink: the card is the one glass here.
                Button { store.playAlbum(album) } label: {
                    Image(systemName: "play.fill")
                        .font(.needle(.body).weight(.semibold))
                        .foregroundStyle(look.page)
                        .offset(x: 1)
                        .frame(width: 44, height: 44)
                        .background(look.ink, in: .circle)
                }
                .buttonStyle(Pressable())
                .accessibilityLabel("Play \(album.shownTitle)")
            }
            .padding(14)
            .glassEffect(.regular.tint(look.ink.opacity(0.05)).interactive(), in: .soft(Corner.large))
            .contentShape(.rect)
        }
        .buttonStyle(Pressable())
        .contextMenu { AlbumMenu(album: album) }
        .frame(maxWidth: wide ? 620 : .infinity)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, 22)
    }
}
