import SwiftUI

/// Home: what played lately, what is new, and what is loved most.
struct HomePage: View {
    private var store: Store { .shared }
    @State private var home: HomeData?
    /// What played on this day one and five years ago.
    @State private var days: [PastDay] = []
    /// In December, the year for Your year in music.
    @State private var reviewYear: Int32?
    /// For Start fast: how many favorite songs and songs there are, and the song Your station
    /// starts from (as on the Radio page).
    @State private var start = StartData()
    /// The hour the greeting is for: read again each time Home shows and when Needle comes to
    /// the front, so a Home left open past noon does not keep "Good morning".
    @State private var hour = Calendar.current.component(.hour, from: Date())

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                Text(Self.greeting(hour: hour)).font(store.display(34)).tracking(store.displayTracking(34))
                // There whether music plays or not: it never shows and hides with the player.
                let quick = quickStarts
                if !quick.isEmpty { StartFast(items: quick) }
                if let reviewYear { YearStoryCard(year: Int(reviewYear)) }
                if let home {
                    Shelf(title: "Jump back in", detail: "Albums you played last", albums: home.recent)
                    Shelf(title: "New in your library", detail: "Added most recently", albums: home.added)
                    Shelf(title: "On repeat", detail: "Your most played albums", albums: home.mostPlayed)
                    Shelf(title: "Favorites", detail: "Albums with the songs you love", albums: home.favorites)
                    ForEach(days) { day in
                        Shelf(title: day.title, detail: day.detail, albums: day.albums)
                    }
                    if !home.artists.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            ShelfTitle(title: "Artists you play most", detail: nil, all: .artists)
                            PagedRow(tile: 132, spacing: 20, middle: 66) {
                                LazyHStack(alignment: .top, spacing: 20) {
                                    ForEach(home.artists) { artist in ArtistTile(artist: artist, side: 132) }
                                }
                                .padding(.horizontal, 2)
                            }
                        }
                    }
                }
                // The music sources' shelves (Apple Music, plugins), at the end of Home.
                SourceShelves()
            }
            .padding(28)
        }
        .scrollContentBackground(.hidden)
        .onAppear { hour = Calendar.current.component(.hour, from: Date()) }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            hour = Calendar.current.component(.hour, from: Date())
        }
        .task(id: Streaming.shared.searching.map(\.id)) { await Streaming.shared.loadHome() }
        .task(id: store.libraryVersion) {
            // Read together in parallel and shown together, so Start fast never grows tile by tile.
            let offset = Int32(TimeZone.current.secondsFromGMT())
            async let homeJson = store.load { try $0.homeJson() }
            async let favCount = store.load { try Int($0.searchSongsCount(query: "rating >= 4")) }
            async let songCount = store.load { try $0.songCount() }
            async let topSeed = store.load { try $0.stats(days: 90).topSongs.first { $0.songId != nil } }
            async let daysJson = store.load { try $0.onThisDayJson(offset: offset) }
            async let year = store.load { try $0.homeReviewYear() }
            let nextHome = JSON.decode(HomeData.self, await homeJson)
            let nextStart = StartData(
                favorites: await favCount ?? 0,
                songs: await songCount ?? 0,
                seed: await topSeed ?? nil)
            home = nextHome
            start = nextStart
            days = JSON.decode([PastDay].self, await daysJson) ?? []
            // For tests, `--year-card` shows the card in any month.
            reviewYear = await year ?? nil
            if reviewYear == nil, CommandLine.arguments.contains("--year-card") { reviewYear = Int32(store.reviewYear) }
        }
    }

    /// Start fast's tiles, in order: Favorites, Your station, the two albums played most, the
    /// first two playlists; then the albums played last that are not there yet, up to six. An
    /// even number, and none at all below two.
    private var quickStarts: [QuickStart] {
        guard let home else { return [] }
        var items: [QuickStart] = []
        if start.favorites > 0 { items.append(.favorites) }
        if start.songs > 0 { items.append(.station(start.seed)) }
        var albums = Set<String>()
        for album in home.mostPlayed.prefix(2) where albums.insert(album.key).inserted { items.append(.album(album)) }
        items += store.playlists.filter { $0.songs > 0 }.prefix(2).map { QuickStart.playlist($0) }
        for album in home.recent where items.count < 6 && albums.insert(album.key).inserted { items.append(.album(album)) }
        if items.count % 2 == 1 { items.removeLast() }
        return items.count >= 2 ? items : []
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
}

/// What Start fast needs beyond Home's albums.
private struct StartData {
    var favorites = 0
    var songs: UInt32 = 0
    var seed: Ranked?
}

/// One of Start fast's quick starts.
enum QuickStart: Identifiable {
    case favorites
    /// Your station, from this song (the Radio page's), or as the Radio page picks one.
    case station(Ranked?)
    case album(AlbumSummary)
    case playlist(Playlist)

    var id: String {
        switch self {
        case .favorites: "favorites"
        case .station: "station"
        case .album(let album): "album|" + album.key
        case .playlist(let playlist): "playlist|" + playlist.id
        }
    }

    var name: String {
        switch self {
        case .favorites: "Favorites"
        case .station: "Your station"
        case .album(let album): album.title
        case .playlist(let playlist): playlist.name
        }
    }

    /// The song playing comes from this (by the reason it plays for; the core puts "Shuffled · "
    /// before the reason of a shuffled play).
    func holds(_ playback: MacPlayback?) -> Bool {
        guard let p = playback, p.hasSong else { return false }
        let shuffled = "Shuffled · "
        let reason = p.reason.hasPrefix(shuffled) ? String(p.reason.dropFirst(shuffled.count)) : p.reason
        switch self {
        case .favorites: return reason == "From your favorites" || reason == "From favorites"
        case .station: return reason.hasPrefix("Radio")
        case .album(let album): return p.album == album.album && reason == "From the album \(album.album)"
        case .playlist(let playlist): return reason == "From your playlist \(playlist.name)"
        }
    }

    /// Plays it: the favorites shuffled, the station as the Radio page starts it, an album or a
    /// playlist from its first song.
    @MainActor
    func play(shuffle: Bool = false) {
        let store = Store.shared
        switch self {
        case .favorites:
            let rule = Route.favorites.base
            Task { _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: true, reason: "From your favorites") } }
        case .station(let seed):
            RadioPage.startYourStation(from: seed)
        case .album(let album):
            let (rule, reason) = (album.query, "From the album \(album.album)")
            Task { _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: shuffle, reason: reason) } }
        case .playlist(let playlist):
            let id = playlist.id
            // Gone meanwhile: never an empty rule, which plays the whole library.
            guard let model = store.playlistModel(id) else { store.playlistGone(id); return }
            let rule = model.query ?? ""
            let reason = "From your playlist \(playlist.name)"
            // Picked songs: the core's play of the playlist (a waiting account playlist is read first).
            if rule.isEmpty { store.playPlaylist(id, shuffle: shuffle); return }
            Task { _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: shuffle, reason: reason) } }
        }
    }
}

/// Start fast: up to six quick starts under the greeting, three across. A click plays one; a
/// right click gives its menu.
private struct StartFast: View {
    let items: [QuickStart]

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10, alignment: .top), count: 3), spacing: 10) {
            ForEach(items) { QuickTile(item: $0) }
        }
    }
}

/// A quick start: its cover square at the left, its name. The one the song playing comes from
/// shows the playing bars and its name in the accent; nothing moves when it lights.
private struct QuickTile: View {
    private var store: Store { .shared }
    let item: QuickStart
    @State private var hover = false

    private static let side: CGFloat = 56

    var body: some View {
        let colors = store.colors
        let lit = item.holds(store.playback)
        let shape = RoundedRectangle(cornerRadius: Radius.medium, style: .continuous)
        Button { item.play() } label: {
            HStack(spacing: 12) {
                art
                Text(item.name)
                    .font(.needle(.callout).weight(.semibold))
                    .foregroundStyle(lit ? colors.accent : colors.ink)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    // The playing bars' room is kept always, so a name never rewraps as it lights.
                    .padding(.trailing, 32)
            }
            .frame(height: Self.side)
            .background(hover ? colors.raisedHover : colors.raised)
            .overlay(alignment: .trailing) {
                if lit {
                    Equalizer(color: colors.accent, playing: store.isPlaying)
                        .frame(width: 14, height: 12)
                        .padding(.trailing, 12)
                        .accessibilityHidden(true)
                }
            }
            .clipShape(shape)
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help("Play \(item.name)")
        .accessibilityLabel("Play \(item.name)")
        .accessibilityValue(lit ? "Playing now" : "")
        .contextMenu { menu }
    }

    @ViewBuilder
    private var art: some View {
        let side = Self.side
        let colors = store.colors
        switch item {
        case .favorites:
            Image(systemName: "heart.fill")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(colors.accentInk)
                .frame(width: side, height: side)
                .background(colors.accent)
        case .station(let seed):
            // The song it starts from is its colour, as on the Radio page.
            Cover(path: seed?.artwork, seed: (seed?.album ?? "") + (seed?.artist ?? "radio"), side: side, corner: 0)
                .overlay(Color.black.opacity(0.35))
                .overlay {
                    Image(systemName: "dot.radiowaves.left.and.right")
                        .font(.system(size: 19, weight: .semibold))
                        .foregroundStyle(.white)
                }
        case .album(let album):
            Cover(path: album.artwork, seed: album.album + album.artist, side: side, corner: 0)
        case .playlist(let playlist):
            PlaylistArt(playlist: playlist, side: side, corner: 0)
        }
    }

    /// The item's own menu, with Open.
    @ViewBuilder
    private var menu: some View {
        switch item {
        case .favorites:
            Button("Open Favorites") { store.navigate(.favorites) }
            Divider()
            GroupMenu(route: .favorites, title: "Favorites")
        case .station:
            Button("Open Radio") { store.navigate(.radio) }
        case .album(let album):
            GroupMenu(route: album.route, title: album.title)
        case .playlist(let playlist):
            Button("Open Playlist") { store.navigate(.playlist(playlist.id)) }
            Divider()
            Button("Play") { item.play() }
            Button("Shuffle") { item.play(shuffle: true) }
        }
    }
}

struct ShelfTitle: View {
    private var store: Store { .shared }
    let title: String
    let detail: String?
    let all: Route?

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.needle(.title3).weight(.semibold))
                if let detail { Text(detail).font(.needle(.callout)).foregroundStyle(store.colors.ink2) }
            }
            Spacer()
            if let all { Button("See all") { store.navigate(all) }.buttonStyle(.link) }
        }
    }
}

/// A row of album covers.
struct Shelf: View {
    let title: String
    let detail: String
    let albums: [AlbumSummary]

    var body: some View {
        if !albums.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                ShelfTitle(title: title, detail: detail, all: .albums)
                PagedRow(tile: 156, spacing: 18, middle: 78) {
                    LazyHStack(alignment: .top, spacing: 18) {
                        ForEach(albums) { album in AlbumTile(album: album, side: 156, place: title) }
                    }
                    .padding(.horizontal, 2)
                    .padding(.bottom, 4)
                }
            }
        }
    }
}

/// A sideways row of tiles with an arrow at each end while the pointer is over it, only
/// toward more: a click moves one page, as many whole tiles as the row shows (at least one).
struct PagedRow<Content: View>: View {
    private var store: Store { .shared }
    /// A tile's width, and the room between two.
    let tile: CGFloat
    let spacing: CGFloat
    /// The middle of the covers, from the row's top: the arrows are centred on it.
    let middle: CGFloat
    @ViewBuilder let content: Content
    @State private var position = ScrollPosition(edge: .leading)
    @State private var offset: CGFloat = 0
    @State private var extent: CGFloat = 0
    @State private var visible: CGFloat = 0
    @State private var hover = false

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) { content }
            .scrollPosition($position)
            .onScrollGeometryChange(for: [CGFloat].self) { g in
                [g.contentOffset.x, g.contentSize.width, g.containerSize.width]
            } action: { _, now in
                offset = now[0]; extent = now[1]; visible = now[2]
            }
            .overlay(alignment: .topLeading) {
                if hover && offset > 1 { arrow(-1).padding(.leading, 6).offset(y: middle - 28) }
            }
            .overlay(alignment: .topTrailing) {
                if hover && offset < extent - visible - 1 { arrow(1).padding(.trailing, 6).offset(y: middle - 28) }
            }
            .animation(.easeOut(duration: 0.15), value: hover)
            .onHover { hover = $0 }
    }

    private func arrow(_ way: CGFloat) -> some View {
        Button { page(way) } label: {
            Image(systemName: way < 0 ? "chevron.left" : "chevron.right")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(store.colors.ink)
                .frame(width: 30, height: 56)
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .pane(Capsule(), interactive: true)
        .shadow(color: .black.opacity(0.18), radius: 6, y: 2)
        .help(way < 0 ? "Back" : "More")
        .accessibilityLabel(way < 0 ? "Scroll back" : "Scroll for more")
        .transition(.opacity)
    }

    /// One page on, from the tile at the edge now, kept within the row.
    private func page(_ way: CGFloat) {
        let step = tile + spacing
        let tiles = max(1, ((visible + spacing) / step).rounded(.down))
        let first = (offset / step).rounded()
        let target = min(max((first + way * tiles) * step, 0), max(extent - visible, 0))
        withAnimation(store.motion ? .smooth(duration: 0.35) : nil) { position.scrollTo(x: target) }
    }
}

/// An album: its cover (with a play button on hover), name, and artist.
struct AlbumTile: View {
    private var store: Store { .shared }
    let album: AlbumSummary
    let side: CGFloat
    /// Where on its page the tile is (a shelf's title, "albums"): the same album may show on
    /// two shelves, and only the one clicked is the cover that flies to the album and back.
    var place = ""
    /// Search's words: their letters lit in the name.
    var words: [String] = []
    /// Search: told when the album is opened or played, to remember it.
    var opened: (() -> Void)?
    @State private var hover = false
    /// The cover's own colour, for the light behind it under the pointer.
    @State private var glow: Color?

    init(album: AlbumSummary, side: CGFloat, place: String = "", words: [String] = [], opened: (() -> Void)? = nil) {
        self.album = album
        self.side = side
        self.place = place
        self.words = words
        self.opened = opened
        // A colour found before shows at once, so the light never starts black.
        if let known = Covers.knownPageColor(album.artwork, seed: album.album + album.artist) {
            _glow = State(initialValue: Color(nsColor: known))
        }
    }

    /// This tile, among others showing the same album (see `Store.travelingTile`).
    private var me: String { place + "|" + album.query }

    var body: some View {
        // A real button, so the keyboard (Tab, with keyboard navigation on) reaches it and
        // Space opens it; the play button sits beside it over the cover, not inside it.
        Button { open() } label: {
            VStack(alignment: .leading, spacing: 5) {
                Cover(path: album.artwork, seed: album.album + album.artist, side: side, corner: 8)
                    .modifier(TravelingCover(id: album.query, on: store.travelingTile == me))
                    // Under the pointer the cover lifts a little, with a plain shadow (a coloured
                    // glow was cut by the rows and pages round it).
                    .shadow(color: .black.opacity(hover ? 0.3 : 0.15), radius: hover ? 10 : 6, y: hover ? 7 : 4)
                    .offset(y: hover && store.motion ? -2 : 0)
                Text(words.isEmpty ? AttributedString(album.title) : litText(album.title, words)).font(.needle(.callout).weight(.medium)).lineLimit(1)
                HStack(spacing: 4) {
                    // Where it is from, when all its songs come from one source (DESIGN part 7).
                    if store.settings.serverMark, let source = Streaming.shared.tileSource(album) { SourceMark(source: source, size: 9) }
                    Text(Streaming.shared.tileLine(album) ?? (album.year > 0 ? "\(album.artist) · \(album.year)" : album.artist)).lineLimit(1)
                }
                .font(.needle(.caption)).foregroundStyle(store.colors.ink2)
            }
            .frame(width: side, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .overlay(alignment: .topLeading) {
            if hover {
                Button { play() } label: {
                    Image(systemName: "play.fill").font(.system(size: 14, weight: .bold)).foregroundStyle(store.colors.accentInk)
                        .frame(width: 34, height: 34)
                        .background(store.colors.accent, in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Play \(album.title)")
                .padding(8)
                .frame(width: side, height: side, alignment: .bottomTrailing)
                .offset(y: store.motion ? -2 : 0)
                // From its corner, never from nothing.
                .transition(store.motion ? .scale(scale: 0.85, anchor: .bottomTrailing).combined(with: .opacity) : .opacity)
            }
        }
        .onHover { h in withAnimation(store.motion ? .snappy(duration: 0.15) : nil) { hover = h } }
        // The light's colour is found when the tile shows, not under the pointer, so the light
        // lifts in its own colour and never turns from black to it.
        .task(id: album.artwork ?? album.album + album.artist) {
            guard glow == nil else { return }
            let found = Color(nsColor: await Covers.pageColor(album.artwork, seed: album.album + album.artist))
            withAnimation(hover ? .easeOut(duration: 0.15) : nil) { glow = found }
        }
        .accessibilityAction(named: "Play") { play() }
        .contextMenu { GroupMenu(route: album.route, title: album.title) }
    }

    private func open() {
        opened?()
        store.travelingTile = me
        // The one page change that animates: the clicked cover flies to the album's page.
        withAnimation(store.motion ? .smooth(duration: 0.3) : nil) { store.navigate(album.route) }
    }

    private func play() {
        opened?()
        if album.source != nil { Streaming.shared.playGroup(album.route); return }
        let (rule, reason) = (album.query, "From the album \(album.album)")
        Task { _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: false, reason: reason) } }
    }
}

/// An artist: a round photo and their name.
struct ArtistTile: View {
    private var store: Store { .shared }
    let artist: ArtistSummary
    let side: CGFloat
    /// Search's words: their letters lit in the name.
    var words: [String] = []
    /// Search: told when the artist is opened, to remember it.
    var opened: (() -> Void)?
    @State private var hover = false

    var body: some View {
        // A real button, so the keyboard reaches it.
        Button {
            opened?()
            store.navigate(artist.route)
        } label: {
            VStack(spacing: 6) {
                // Lifts a little under the pointer, as an album's tile does.
                Group {
                    if let picture = artist.source != nil ? artist.artwork : nil {
                        // A source's artist: its own picture.
                        Artwork(path: picture, seed: artist.name, size: Int(side * 2), focus: .top).frame(width: side, height: side).clipShape(Circle())
                    } else {
                        ArtistPhoto(name: artist.name, side: side)
                    }
                }
                    .shadow(color: .black.opacity(hover ? 0.3 : 0.15), radius: hover ? 10 : 6, y: hover ? 7 : 3)
                    .offset(y: hover && store.motion ? -2 : 0)
                Text(words.isEmpty ? AttributedString(artist.title) : litText(artist.title, words)).font(.needle(.callout).weight(.medium)).lineLimit(1)
                HStack(spacing: 4) {
                    if store.settings.serverMark, let source = Streaming.shared.tileSource(artist) { SourceMark(source: source, size: 9) }
                    Text(artist.source.map { _ in "Artist" } ?? (artist.albums == 1 ? count(artist.tracks, "track") : "\(artist.albums) albums · \(count(artist.tracks, "track"))"))
                        .lineLimit(1)
                }
                .font(.needle(.caption)).foregroundStyle(store.colors.ink2)
            }
            .frame(width: side)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { h in withAnimation(store.motion ? .snappy(duration: 0.15) : nil) { hover = h } }
        .contextMenu { GroupMenu(route: artist.route, title: artist.title) }
    }
}

/// Every album, as covers; the search narrows them.
struct AlbumsPage: View {
    private var store: Store { .shared }
    @State private var albums: [AlbumSummary]?
    /// The albums as a record crate to flip through, not a grid.
    @AppStorage("albumsAsCrate") private var crate = false

    var body: some View {
        Group {
            if crate {
                RecordCrate(albums: albums ?? [])
            } else {
                TileGrid(title: "Albums", summary: albums.map { count($0.count, "album") }) {
                    ForEach(albums ?? []) { AlbumTile(album: $0, side: 172, place: "albums") }
                }
            }
        }
        .overlay(alignment: .topTrailing) {
            Picker("View", selection: $crate) {
                Image(systemName: "square.grid.2x2").help("Grid").tag(false)
                Image(systemName: "square.stack.3d.down.forward").help("Record crate").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            .padding(.top, 34)
            .padding(.trailing, 28)
            .accessibilityLabel("Show albums as")
        }
        .task(id: "\(store.search)\(store.libraryVersion)") {
            try? await Task.sleep(for: .milliseconds(store.search.isEmpty ? 0 : 150))
            guard !Task.isCancelled else { return }
            let q = store.search.trimmingCharacters(in: .whitespaces)
            let found = JSON.decode([AlbumSummary].self, await store.load { try $0.albumsJson(query: q) }) ?? []
            guard !Task.isCancelled else { return }
            albums = found
        }
    }
}

/// Every artist, as photos, in the order chosen (by name with an A–Z bar at the side, most
/// played, most songs, or recently added), and only album artists when asked; the search
/// narrows them.
struct ArtistsPage: View {
    private var store: Store { .shared }
    @State private var artists: [ArtistSummary]?
    /// The header's width: narrow, its buttons show only their icons.
    @State private var width: CGFloat = 1000

    var body: some View {
        let s = store.settings
        let letters = s.artistOrder == "name" ? Self.letters(artists ?? []) : []
        ScrollViewReader { reader in
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(alignment: .firstTextBaseline) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(store.search.isEmpty ? "Artists" : "Artists matching “\(store.search)”").font(store.display(28)).tracking(store.displayTracking(28))
                            Text(artists.map { count($0.count, "artist") } ?? "Loading…").font(.needle(.callout)).foregroundStyle(store.colors.ink2)
                        }
                        Spacer()
                        // In sight, as on Windows: inside the sort menu they went unseen. In a
                        // narrow page only their icons show (their names stay for VoiceOver and
                        // in their tips), so the title keeps its room.
                        Toggle(isOn: Binding(get: { s.albumArtistsOnly }, set: { store.set(["album_artists_only": $0]) })) {
                            Label("Only album artists", systemImage: "square.stack")
                        }
                        .toggleStyle(.button)
                        .help("Only album artists: only artists with albums of their own")
                        Toggle(isOn: Binding(get: { s.hideCompilationArtists }, set: { store.set(["hide_compilation_artists": $0]) })) {
                            Label("Hide Various Artists-only", systemImage: "person.3")
                        }
                        .toggleStyle(.button)
                        .help("Hide Various Artists-only: artists who are only on Various Artists albums")
                        Menu {
                            Picker("Sort by", selection: Binding(get: { s.artistOrder }, set: { store.set(["artist_order": $0]) })) {
                                Text("A–Z").tag("name")
                                Text("Most played").tag("most_played")
                                Text("Most songs").tag("most_songs")
                                Text("Newest").tag("recently_added")
                            }
                            .pickerStyle(.inline)
                        } label: {
                            Label(Self.orderName(s.artistOrder), systemImage: "arrow.up.arrow.down")
                        }
                        .menuStyle(.button)
                        .fixedSize()
                        .padding(.trailing, letters.isEmpty ? 0 : 22)
                        .help("Sort artists")
                    }
                    .modifier(IconsWhenNarrow(narrow: width < 820))
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22, alignment: .top)], spacing: 26) {
                        ForEach(artists ?? []) { artist in
                            ArtistTile(artist: artist, side: 160).id("artist:" + artist.name)
                        }
                    }
                    .padding(.trailing, letters.isEmpty ? 0 : 22)
                }
                .padding(28)
            }
            .overlay(alignment: .trailing) {
                if letters.count > 1 {
                    LetterBar(letters: letters) { letter in
                        guard let first = artists?.first(where: { $0.letter == letter }) else { return }
                        withAnimation(store.motion ? .easeOut(duration: 0.25) : nil) { reader.scrollTo("artist:" + first.name, anchor: .top) }
                    }
                    .padding(.trailing, 6)
                }
            }
        }
        .task(id: "\(store.search)\(store.libraryVersion)\(s.artistOrder)\(s.albumArtistsOnly)\(s.hideCompilationArtists)") {
            try? await Task.sleep(for: .milliseconds(store.search.isEmpty ? 0 : 150))
            guard !Task.isCancelled else { return }
            let q = store.search.trimmingCharacters(in: .whitespaces)
            let found = JSON.decode([ArtistSummary].self, await store.load { try $0.artistsJson(query: q) }) ?? []
            guard !Task.isCancelled else { return }
            artists = found
        }
    }

    /// The letters the artists file under, in their order, each once.
    private static func letters(_ artists: [ArtistSummary]) -> [String] {
        var seen: [String] = []
        for artist in artists where !artist.letter.isEmpty && !seen.contains(artist.letter) {
            seen.append(artist.letter)
        }
        return seen
    }

    private static func orderName(_ order: String) -> String {
        switch order {
        case "most_played": "Most played"
        case "most_songs": "Most songs"
        case "recently_added": "Newest"
        default: "A–Z"
        }
    }
}

/// The A–Z bar: the letters down the page's side; a click, or a drag along it, goes to the
/// first artist under that letter.
struct LetterBar: View {
    private var store: Store { .shared }
    let letters: [String]
    let go: (String) -> Void
    @State private var last: String?

    var body: some View {
        // Letters keep one readable size. When they do not all fit the window's height (Korean,
        // Japanese, and Chinese letters after A to Z, or a short window), every few are shown,
        // spread evenly, the first and the last always, as on Windows: squeezed, they shrank
        // until they could not be read.
        GeometryReader { geo in
            let shown = Self.fit(letters, room: Int((geo.size.height - 12) / Self.pitch))
            bar(shown, row: Self.pitch).frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(width: 18)
    }

    /// One letter's height, with its gap.
    static let pitch: CGFloat = 15

    /// At most `room` letters, spread evenly: the first and the last always (Windows' fit_letters).
    static func fit(_ letters: [String], room: Int) -> [String] {
        let n = letters.count
        guard n > room, room >= 3 else { return letters }
        // One place kept for the last letter, which may fall between steps.
        let step = (n - 1 + (room - 2) - 1) / max(room - 2, 1)
        return letters.enumerated().filter { $0.offset % step == 0 || $0.offset == n - 1 }.map(\.element)
    }

    private func bar(_ letters: [String], row: CGFloat) -> some View {
        VStack(spacing: 0) {
            ForEach(letters, id: \.self) { letter in
                Text(letter)
                    .font(.system(size: min(10, row * 0.75), weight: .semibold))
                    .foregroundStyle(last == letter ? store.colors.accent : store.colors.ink2)
                    .frame(width: 18, height: row)
            }
        }
        .padding(.vertical, 6)
        .background(Capsule().fill(store.colors.raised.opacity(0.6)))
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { value in
            let index = Int((value.location.y - 6) / row)
            guard letters.indices.contains(index), letters[index] != last else { return }
            last = letters[index]
            go(letters[index])
        }.onEnded { _ in last = nil })
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Go to a letter")
        .accessibilityAdjustableAction { direction in
            let at = last.flatMap { letters.firstIndex(of: $0) } ?? -1
            let next = direction == .increment ? min(at + 1, letters.count - 1) : max(at - 1, 0)
            last = letters[next]
            go(letters[next])
        }
    }
}

/// A page of tiles, under its title.
struct TileGrid<Content: View>: View {
    private var store: Store { .shared }
    let title: String
    let summary: String?
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(store.search.isEmpty ? title : "\(title) matching “\(store.search)”").font(store.display(28)).tracking(store.displayTracking(28))
                    Text(summary ?? "Loading…").font(.needle(.callout)).foregroundStyle(store.colors.ink2)
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22, alignment: .top)], spacing: 26) {
                    content
                }
            }
            .padding(28)
        }
    }
}

/// An artist, after Apple Music's: their picture tall across the top, under the bar's and
/// sidebar's glass too, fading into a page (the whole window) of its colour; their logo (or
/// name) in the middle near its foot, and under it a large Play between Shuffle, Radio, and
/// Blend; then the newest album beside the top songs, and the albums.
struct ArtistPage: View {
    private var store: Store { .shared }
    @Environment(\.panelInset) private var panelInset
    let name: String
    /// A music source's artist (Apple Music, a plugin): this page, filled with the source's data.
    var source: SourceRef? = nil
    /// What the source says (a source's artist), or has more of (a library artist).
    @State private var streamed = SourceArtistData()
    @State private var albums: [AlbumSummary]?
    @State private var top: [Song] = []
    @State private var similar: [String]?
    @State private var photo: String?
    @State private var logo: String?
    /// A wide picture of them from fanart.tv, for the top of the page before their photo.
    @State private var hero: String?
    /// Goes up when one of their pictures is chosen or reset, to read them again.
    @State private var pictures = 0

    var body: some View {
        let colors = store.colors
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                banner
                VStack(alignment: .leading, spacing: 32) {
                    HStack(alignment: .top, spacing: 36) {
                        if let latest { featured(latest) }
                        if !top.isEmpty { topSongs }
                    }
                    VStack(alignment: .leading, spacing: 12) {
                        Text("Albums").font(.needle(.title3).weight(.semibold))
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22, alignment: .top)], spacing: 26) {
                            ForEach(albums ?? []) { AlbumTile(album: $0, side: 172, place: "artist") }
                        }
                    }
                    SourceArtistShelves(data: streamed, name: name)
                }
                .padding(.horizontal, 32)
                .padding(.trailing, panelInset)
            }
            .padding(.bottom, 28)
        }
        // Under the bar's glass (and the side panel's: see MainWindow.runsUnder).
        .ignoresSafeArea(edges: .top)
        .foregroundStyle(colors.ink)
        .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y > 360 } action: { _, folded in
            if store.headerFolded != folded { store.headerFolded = folded }
        }
        // A source's artist reads again at once when the source's account changes.
        .task(id: "\(name)\(store.libraryVersion)\(pictures)\(source.map { Streaming.shared.accountKey($0.source) } ?? "")") {
            let name = name
            if let source {
                // A source's artist: its page from the source, its picture as the photo.
                let route = Route.sourceArtist(source, name: name)
                await streamed.load(source)
                albums = streamed.albums
                top = streamed.top
                let own = streamed.page.flatMap { $0.artist.cover.isEmpty ? nil : $0.artist.cover }
                photo = own
                store.setPageTint(await Covers.pageColor(photo ?? albums?.first?.artwork, seed: name), for: route)
                // Needle's own picture rules, as a library artist's page has them: the
                // listener's own picture and fanart.tv's first, the source's picture after them.
                guard !placeholder else { return }
                async let wide = store.load { $0.artistBanner(name: name) } ?? nil
                async let portrait = Photos.find(name, online: store.settings.onlineMedia, store: store)
                let (foundHero, foundPhoto) = await (wide, portrait)
                guard !Task.isCancelled else { return }
                hero = foundHero
                photo = foundPhoto ?? own
                if let picture = hero ?? photo, picture != own {
                    store.setPageTint(await Covers.pageColor(picture, seed: name), for: route)
                }
                return
            }
            // What the library has first: it never waits on the web.
            albums = JSON.decode([AlbumSummary].self, await store.load { try $0.artistAlbumsJson(name: name) }) ?? []
            top = await store.load { try $0.artistSongs(name: name) } ?? []
            // The colour at once, from their first album; the picture's when it comes (a first
            // visit downloads it).
            store.setPageTint(await Covers.pageColor(albums?.first?.artwork, seed: name), for: .artist(name))
            guard !placeholder else { return }
            // Looked up side by side, and let go of when the page closes.
            async let wide = store.load { $0.artistBanner(name: name) } ?? nil
            async let portrait = Photos.find(name, online: store.settings.onlineMedia, store: store)
            (hero, photo) = await (wide, portrait)
            if !Task.isCancelled, let picture = hero ?? photo {
                store.setPageTint(await Covers.pageColor(picture, seed: name), for: .artist(name))
            }
            // What a catalogue source has of this artist that the library does not.
            await streamed.loadMore(name: name, library: albums ?? [])
        }
        // Similar artists measure the whole library: once for the page, not on each change of
        // the library (a play, a heart), and not before the pictures.
        .task(id: name) {
            guard source == nil else { return }
            let name = name
            similar = await store.load { $0.similarArtists(artist: name) } ?? []
        }
        // The logo on its own: it shows as soon as it is found, not after the pictures.
        .task(id: "\(name)\(store.libraryVersion)\(pictures)") {
            // A source's artist too: their logo is Needle's (fanart.tv), by their name.
            guard !placeholder else { return }
            let name = name
            let found = await store.load { $0.artistLogo(name: name) } ?? nil
            if !Task.isCancelled { logo = found }
        }
    }

    /// Not a real artist: songs without one. Nothing is looked up for it.
    private var placeholder: Bool { name.isEmpty || name == "Unknown artist" }

    /// The newest album, for the box beside the top songs: only among albums with a year (with
    /// none, there is no box).
    private var latest: AlbumSummary? {
        albums?.filter { $0.year > 0 }.max { ($0.year, $0.album) < ($1.year, $1.album) }
    }

    private var banner: some View {
        let colors = store.colors
        return Color.clear
            .frame(maxWidth: .infinity)
            // Two thirds of the window, as in Apple Music, but never short.
            .containerRelativeFrame(.vertical) { height, _ in max(460, height * 0.66) }
            .overlay {
                Group {
                    // A wide picture of them, or their photo.
                    if let picture = hero ?? photo {
                        Artwork(path: picture, seed: name, size: 1800)
                            .overlay {
                                LinearGradient(stops: [
                                    .init(color: colors.canvas.opacity(0), location: 0.4),
                                    .init(color: colors.canvas.opacity(0.7), location: 0.78),
                                    .init(color: colors.canvas, location: 1),
                                ], startPoint: .top, endPoint: .bottom)
                            }
                            // No background extension here: it blurred the photo's side
                            // beside the side panel.
                    } else {
                        // No picture: their first album's cover, blurred across the top.
                        GeometryReader { geo in
                            HeaderBackdrop(path: albums?.first?.artwork, seed: name, height: geo.size.height)
                        }
                    }
                }
                .allowsHitTesting(false)
            }
            .clipped()
            .overlay(alignment: .bottom) {
                VStack(spacing: 18) {
                    // Their logo when fanart.tv has one, as Apple Music shows artists' own.
                    if let logo {
                        // Logos are mostly white: on a light page, the logo takes the page's ink.
                        Logo(path: logo, ink: colors.dark ? nil : colors.ink)
                            .frame(maxWidth: 420, maxHeight: 140)
                            .shadow(color: colors.canvas.opacity(0.5), radius: 18)
                            .accessibilityLabel(name)
                    } else {
                        Text(name.isEmpty ? "Unknown artist" : name)
                            .font(store.display(64))
                            .tracking(store.displayTracking(64, system: -1.2))
                            .multilineTextAlignment(.center)
                            .lineLimit(2)
                            .minimumScaleFactor(0.5)
                            .shadow(color: colors.canvas.opacity(0.35), radius: 14)
                    }
                    HStack(spacing: 20) {
                        round("shuffle", "Shuffle") { play(shuffle: true) }
                        Button { play(shuffle: false) } label: {
                            Image(systemName: "play.fill")
                                .font(.system(size: 30, weight: .bold))
                                .foregroundStyle(colors.canvas)
                                .offset(x: 2)
                                .frame(width: 76, height: 76)
                                .background(colors.ink, in: Circle())
                                .shadow(color: .black.opacity(0.25), radius: 12, y: 5)
                                .contentShape(Circle())
                        }
                        .buttonStyle(.plain)
                        .help("Play")
                        if let source {
                            if Streaming.shared.hasRadio(source.source) {
                                round("dot.radiowaves.left.and.right", "Radio") { Streaming.shared.artistRadio(source, name: name) }
                            }
                        } else {
                            round("dot.radiowaves.left.and.right", "Radio") { store.artistRadio(name) }
                        }
                        if source == nil {
                        Menu {
                            if let similar {
                                if similar.isEmpty { Text("No other artists are measured yet.") }
                                ForEach(similar, id: \.self) { other in
                                    Button(other) { store.blend(name, other) }
                                }
                            } else {
                                Text("Listening for similar artists…")
                            }
                        } label: {
                            Image(systemName: "circle.lefthalf.filled").font(.system(size: 15, weight: .semibold))
                        }
                        .menuStyle(.button)
                        .menuIndicator(.hidden)
                        .buttonBorderShape(.circle)
                        .glassButton()
                        .controlSize(.extraLarge)
                        .help("Blend with another artist")
                        }
                        if !placeholder && source == nil {
                            ArtistPicturesMenu(name: name) {
                                Photos.forget(name)
                                pictures += 1
                            }
                        }
                    }
                    // Glass in the page's own ink, as Apple Music's.
                    .tint(colors.ink)
                }
                .padding(.horizontal, 32)
                .padding(.bottom, 6)
                .padding(.trailing, panelInset)
            }
    }

    /// A small round button of glass beside Play.
    private func round(_ symbol: String, _ help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 15, weight: .semibold))
        }
        .buttonBorderShape(.circle)
        .glassButton()
        .controlSize(.extraLarge)
        .help(help)
    }

    /// The newest album, as Apple Music's "Latest Release": its cover, then when, what, and
    /// how many songs.
    private func featured(_ album: AlbumSummary) -> some View {
        let colors = store.colors
        return VStack(alignment: .leading, spacing: 12) {
            Text("Latest Release").font(.needle(.title3).weight(.semibold))
            HStack(alignment: .center, spacing: 18) {
                Cover(path: album.artwork, seed: album.album + album.artist, side: 190, corner: 10)
                    .shadow(color: .black.opacity(0.25), radius: 12, y: 6)
                VStack(alignment: .leading, spacing: 4) {
                    if album.year > 0 {
                        Text(String(album.year)).font(.needle(.callout).weight(.semibold)).foregroundStyle(colors.ink2)
                    }
                    Text(album.title).font(store.display(20, weight: .semibold)).lineLimit(3)
                    // A source gives no count on artist pages: nothing, never "0 songs".
                    if album.tracks > 0 { Text(count(album.tracks, "song")).foregroundStyle(colors.ink2) }
                    Button { playAlbum(album) } label: { Label("Play", systemImage: "play.fill") }
                        .glassButton()
                        .tint(store.isPaged ? colors.ink : colors.accent)
                        .padding(.top, 6)
                }
                .frame(maxWidth: 220, alignment: .leading)
            }
            .contentShape(Rectangle())
            .onTapGesture { store.navigate(album.route) }
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { store.navigate(album.route) }
            .contextMenu { GroupMenu(route: album.route, title: album.title) }
        }
    }

    private var topSongs: some View {
        let colors = store.colors
        return VStack(alignment: .leading, spacing: 8) {
            Text("Top Songs").font(.needle(.title3).weight(.semibold))
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 280), spacing: 18)], alignment: .leading, spacing: 4) {
                ForEach(Array(top.prefix(8).enumerated()), id: \.element.id) { index, song in
                    HStack(spacing: 12) {
                        Cover(path: song.artwork, seed: song.album + name, side: 44, corner: 5)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(song.title).lineLimit(1)
                            Text(song.album).font(.needle(.caption)).foregroundStyle(colors.ink2).lineLimit(1)
                        }
                        Spacer()
                        // No length known (a source's artist page): none shown, never "0:00".
                        if song.duration > 0 { Text(clock(song.duration)).font(.needle(.caption)).monospacedDigit().foregroundStyle(colors.ink3) }
                    }
                    .padding(.vertical, 5)
                    .overlay(alignment: .bottom) { Rectangle().fill(colors.lineSoft).frame(height: 1).padding(.leading, 56) }
                    .contentShape(Rectangle())
                    .hoverHighlight(outset: 6)
                    // One click plays, as on search songs.
                    .onTapGesture { store.play(top.map(\.asTrack), from: index, reason: "From \(name)") }
                    .accessibilityAddTraits(.isButton)
                    .contextMenu { SongMenu(tracks: [song.fullTrack]) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func play(shuffle: Bool) {
        // A source's artist: all of its songs from the source (`catalogue_artist_songs`).
        if let source { Streaming.shared.playGroup(.sourceArtist(source, name: name), shuffled: shuffle); return }
        let (rule, reason) = (Route.artist(name).base, "From \(name)")
        Task { _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: shuffle, reason: reason) } }
    }

    private func playAlbum(_ album: AlbumSummary) {
        if album.source != nil { Streaming.shared.playGroup(album.route); return }
        let (rule, reason) = (album.query, "From the album \(album.album)")
        Task { _ = await store.ask { try $0.playView(query: rule, playlist: nil, filter: "", start: 0, shuffle: false, reason: reason) } }
    }
}

/// The music folders, as they are on disk.
struct FoldersPage: View {
    private var store: Store { .shared }
    @State private var roots: [String] = []
    @State private var inside: [String: [Folder]] = [:]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Folders").font(store.display(28)).tracking(store.displayTracking(28))
                    Text("Your music folders, as they are on disk.").foregroundStyle(store.colors.ink2)
                }
                if roots.isEmpty {
                    Text("Add a music folder to browse it here.").foregroundStyle(.secondary)
                    Button { store.addFolder() } label: { Label("Add music folder", systemImage: "folder.badge.plus") }.glassButton(prominent: true)
                }
                ForEach(roots, id: \.self) { root in
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(spacing: 8) {
                            Button { store.navigate(.folder(root)) } label: {
                                Label((root as NSString).lastPathComponent, systemImage: "folder.fill").font(.needle(.title3).weight(.semibold))
                            }
                            .buttonStyle(.plain)
                            .contextMenu { FolderPlaylistItems(path: root) }
                            FolderBusySign(path: root)
                        }
                        Text(root).font(.needle(.caption)).foregroundStyle(.secondary)
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 140, maximum: 180), spacing: 18, alignment: .top)], spacing: 20) {
                            ForEach(inside[root] ?? [], id: \.path) { folder in
                                Button { store.navigate(.folder(folder.path)) } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    ZStack {
                                        if let art = folder.artwork {
                                            Cover(path: art, seed: folder.name, side: 140, corner: 8)
                                        } else {
                                            RoundedRectangle(cornerRadius: 8, style: .continuous).fill(store.colors.raised).frame(width: 140, height: 140)
                                                .overlay { Image(systemName: "folder").font(.needle(.largeTitle)).foregroundStyle(store.colors.ink3) }
                                        }
                                    }
                                    HStack(spacing: 6) {
                                        Text(folder.name).font(.needle(.callout).weight(.medium)).lineLimit(1)
                                        FolderBusySign(path: folder.path)
                                    }
                                    Text(count(Int(folder.songs), "song")).font(.needle(.caption)).foregroundStyle(.secondary)
                                }
                                .frame(width: 140)
                                .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                // A whole folder into a playlist.
                                .contextMenu { FolderPlaylistItems(path: folder.path) }
                            }
                        }
                    }
                }
            }
            .padding(28)
        }
        .task(id: store.libraryVersion) {
            roots = await store.load { try $0.folders() } ?? []
            for root in roots {
                inside[root] = await store.load { try $0.subfolders(path: root) } ?? []
            }
        }
    }
}


/// A cover that moves to its page: the chosen album tile's cover and the album page's share one
/// place in the window's namespace, so the page's grows out of the tile's. Plain with Reduce
/// motion.
struct TravelingCover: ViewModifier {
    private var store: Store { .shared }
    let id: String
    let on: Bool

    func body(content: Content) -> some View {
        if on, store.motion, let space = store.coverSpace {
            content.matchedGeometryEffect(id: "cover:" + id, in: space)
        } else {
            content
        }
    }
}
