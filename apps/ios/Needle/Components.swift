import SwiftUI

extension Song: Identifiable {
    /// A song on a music server (not a file on this phone).
    var fromServer: Bool { id.hasPrefix("src-") }
    /// A song on the computer, while the phone shows the computer's player.
    var onComputer: Bool { id.hasPrefix(Store.pcPrefix) }
}
extension Album: Identifiable { public var id: String { key } }
extension Artist: Identifiable { public var id: String { name } }
extension Playlist: Identifiable {}
extension Genre: Identifiable { public var id: String { name } }

/// The places a screen can open.
/// The core's name for songs without an artist.
let unknownArtist = "Unknown artist"

/// Not a real artist (none, or the core's name for none): it has no page.
func isPlaceholderArtist(_ name: String) -> Bool {
    name.trimmingCharacters(in: .whitespaces).isEmpty || name == unknownArtist
}

extension Album {
    /// Its name as shown: "Unknown album" when its songs have none, as on the Mac (and in the
    /// core's own words), never an empty line.
    var shownTitle: String { title.trimmingCharacters(in: .whitespaces).isEmpty ? "Unknown album" : title }
    /// Its artist as shown: the core's name for none when it has none.
    var shownArtist: String { artist.trimmingCharacters(in: .whitespaces).isEmpty ? unknownArtist : artist }
}

enum Route: Hashable {
    case album(Album)
    /// An album opened from its tile: the page grows out of that tile's cover (its zoom id).
    case albumFrom(Album, String)
    case albumOf(String)
    case artist(String)
    /// A source's artist in the artist page: source id, the artist's id there, its name.
    case sourceArtist(String, String, String)
    case appleMusic
    case playlist(Playlist)
    case genre(String)
    /// The songs a rule finds (Fix my library's cards: songs with no genre, …): title, rule.
    case rule(String, String)
    case folder(String)
    case albums, artists, songs, playlists, genres, favorites, recent, folders
    case history, stats, wrapped, crate, playerButtons, numbers, genreMap, fonts(Bool)
    case settings, settingsLibrary, settingsPlayback, settingsSound, settingsAppearance, settingsScrobbling, settingsDiscord
    case plugins, plugin(String), server(String), computer, sources, sync, whatsNew, about
    case fixLibrary, duplicates, missingCovers, albumProblems, tidy, importing
    case themeEditor(String?)
}

extension View {
    /// Opens the screens of [`Route`] from any navigation stack.
    func routes() -> some View {
        navigationDestination(for: Route.self) { route in
            Self.page(route).modifier(ZoomScope()).modifier(PageSlot())
        }
    }

    @ViewBuilder
    fileprivate static func page(_ route: Route) -> some View {
            switch route {
            // Opened another way (Search, a menu, a link): it simply comes in.
            case .album(let album): AlbumView(album: album)
            case .albumFrom(let album, let source): AlbumView(album: album).modifier(CoverZoom(id: source))
            case .albumOf(let id): AlbumOfView(songId: id)
            case .artist(let name): ArtistView(name: name)
            case .sourceArtist(let source, let id, let name): ArtistView(name: name, from: .init(source: source, id: id))
            case .appleMusic: AppleMusicSettingsView()
            case .playlist(let playlist): PlaylistView(playlist: playlist)
            case .genre(let name): GenreView(name: name)
            case .rule(let title, let query): PagedSongs(title: title, query: query)
            case .folder(let path): FoldersView(path: path)
            case .folders: FoldersView(path: nil)
            case .albums: AlbumsView()
            case .artists: ArtistsView()
            case .songs: SongsView()
            case .playlists: PlaylistsView()
            case .genres: GenresView()
            case .favorites: FavoritesView()
            case .recent: RecentSongsView()
            case .history: HistoryView()
            case .stats: StatsView()
            case .wrapped: HistoryView(opensYear: true)
            case .crate: RecordCrateView()
            case .playerButtons: PlayerButtonsView()
            case .numbers: NumbersView()
            case .genreMap: GenreMapView()
            case .fonts(let titles): FontsView(titles: titles)
            case .settings: SettingsView()
            case .settingsLibrary: LibrarySettingsView()
            case .settingsPlayback: PlaybackSettingsView()
            case .settingsSound: SoundView()
            case .settingsAppearance: AppearanceView()
            case .settingsScrobbling: ScrobblingView()
            case .settingsDiscord: DiscordView()
            case .plugins: PluginsView()
            case .plugin(let id): PluginView(id: id)
            case .server(let id): ServerView(plugin: id)
            case .computer: ComputerView()
            case .sources: SourcesView()
            case .sync: SyncView()
            case .whatsNew: WhatsNewView()
            case .about: AboutView()
            case .fixLibrary: FixLibraryView()
            case .duplicates: DuplicatesView()
            case .missingCovers: MissingCoversView()
            case .albumProblems: AlbumProblemsView()
            case .tidy: TidyView()
            case .importing: ImportView()
            case .themeEditor(let id): ThemeEditorView(id: id)
            }
    }
}

/// The page a route opens, as the root of a stack (an iPad sidebar's entry, a column of
/// Settings).
struct RoutePage: View {
    let route: Route

    var body: some View {
        EmptyView.page(route)
    }
}

func clock(_ seconds: Double) -> String {
    guard seconds.isFinite, seconds >= 0 else { return "0:00" }
    let s = Int(seconds)
    return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
}

func count(_ n: Int, _ one: String, _ many: String? = nil) -> String {
    n == 1 ? "1 \(one)" : "\(n.formatted()) \(many ?? one + "s")"
}

/// `text` with each place that holds one of the typed words in the accent and bold: Search's
/// lit letters. Case does not matter. No words (nil or empty): the text as it is.
func litMatches(_ text: String, _ words: String?, accent: Color) -> AttributedString {
    var out = AttributedString(text)
    guard let words, !words.isEmpty else { return out }
    for word in words.split(whereSeparator: \.isWhitespace) {
        var from = text.startIndex
        while from < text.endIndex, let range = text.range(of: word, options: [.caseInsensitive, .diacriticInsensitive], range: from..<text.endIndex) {
            if let start = AttributedString.Index(range.lowerBound, within: out),
               let end = AttributedString.Index(range.upperBound, within: out) {
                out[start..<end].foregroundColor = accent
                out[start..<end].inlinePresentationIntent = .stronglyEmphasized
            }
            from = range.upperBound
        }
    }
    return out
}

/// A section's title, with an arrow when it opens a full list.
struct SectionTitle: View {
    @Environment(\.wide) private var wide
    let title: String
    var route: Route?
    /// A short grey line under the title.
    var detail: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Group {
                if let route {
                    NavigationLink(value: route) {
                        HStack(spacing: 4) {
                            Text(title)
                            Image(systemName: "chevron.right").font(.needle(.subheadline).weight(.bold)).foregroundStyle(.secondary)
                        }
                    }
                    .buttonStyle(.plain)
                } else {
                    Text(title)
                }
            }
            .font(.needleTitle(size: 22))
            .accessibilityAddTraits(.isHeader)
            if let detail {
                Text(detail).font(.needle(.subheadline)).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, wide ? 28 : 22)
    }
}

/// An album as a square cover with its name under it; its page grows out of this cover.
struct AlbumTile: View {
    @Environment(Store.self) private var store
    @Environment(\.zoomScope) private var scope
    @Environment(\.wide) private var wide
    let album: Album
    /// Its width on a shelf (nil in a grid, where the grid sizes it); wider in a wide window.
    var width: CGFloat? = Tiles.phoneShelf
    /// Which shelf or grid on the page holds it: an album can be on two shelves at once.
    var shelf = "grid"
    /// Search: the words typed, lit in the album's name.
    var match: String?
    /// The pointer is over the tile (an iPad's): Play shows on its cover, as on the Mac.
    @State private var hovered = false

    var body: some View {
        let source = CoverSource.id(album, shelf: shelf, in: scope)
        NavigationLink(value: Route.albumFrom(album, source)) {
            VStack(alignment: .leading, spacing: 3) {
                Artwork(path: album.artwork, seed: album.title + album.artist, size: 400)
                    .aspectRatio(1, contentMode: .fit)
                    .clipShape(.soft(Corner.cover))
                    .modifier(CoverSource(id: source))
                    .shadow(color: .black.opacity(0.35), radius: 10, y: 6)
                    .padding(.bottom, 5)
                Text(litMatches(album.shownTitle, match, accent: store.colors.accent)).font(.needle(.subheadline).weight(.medium)).lineLimit(1)
                HStack(spacing: 4) {
                    // Where it is from: a source's album, or a library album whose songs all
                    // come from one source.
                    if store.app.serverMark, let source = markSource { SourceMark(source: source, size: 10) }
                    Text(store.streaming.tileLine(album) ?? album.shownArtist).lineLimit(1)
                }
                .font(.needle(.footnote)).foregroundStyle(.secondary)
            }
            // Its own height, whatever the others on the row: a lazy row measured by a shorter
            // tile made the rest smaller.
            .fixedSize(horizontal: false, vertical: true)
            .frame(width: width == Tiles.phoneShelf ? Tiles.shelf(wide) : width)
            .contentShape(.rect)
        }
        .buttonStyle(Pressable())
        // Play on the cover's corner while the pointer is over the tile: a button of its own
        // beside the link (inside it, it was part of the link's one button).
        .overlay(alignment: .topLeading) {
            if hovered {
                GeometryReader { geo in
                    Button { store.playAlbum(album) } label: {
                        Image(systemName: "play.fill")
                            .font(.system(size: 15, weight: .bold))
                            .foregroundStyle(store.colors.onAccent)
                            .offset(x: 1)
                            .frame(width: 40, height: 40)
                            .background(store.colors.accent, in: .circle)
                            .shadow(color: .black.opacity(0.3), radius: 6, y: 3)
                    }
                    .buttonStyle(Pressable())
                    .padding(10)
                    .accessibilityLabel("Play \(album.shownTitle)")
                    // The cover is the tile's width, square, at its top.
                    .frame(width: geo.size.width, height: geo.size.width, alignment: .bottomTrailing)
                }
                .transition(.opacity)
            }
        }
        .hoverEffect(.lift)
        .onHover { over in withFade(.easeOut(duration: 0.15)) { hovered = over } }
        .contextMenu { AlbumMenu(album: album) }
        .draggableAlbum(album)
    }

    private var markSource: SongSource? {
        store.streaming.catalogueAlbum(album)?.source ?? store.streaming.index.of(album)
    }
}

struct AlbumMenu: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    let album: Album

    var body: some View {
        if let source = store.streaming.catalogueAlbum(album) {
            sourceMenu(source)
        } else {
            libraryMenu
        }
    }

    /// A source's album: Play, Shuffle, Add to library, Open in its source, its artist.
    @ViewBuilder
    private func sourceMenu(_ a: CatalogueAlbum) -> some View {
        Button("Play", systemImage: "play.fill") { store.playAlbum(album) }
        Button("Shuffle", systemImage: "shuffle") { store.playAlbum(album, shuffled: true) }
        Button("Add to Library", systemImage: "plus.circle") {
            Task {
                if case .success(let page) = await store.streaming.albumPage(a.source.id, a.id) { store.streaming.add(page.songs) }
            }
        }
        OpenInButton(source: a.source.name, url: a.webUrl)
        Divider()
        Button("Go to Artist", systemImage: "music.microphone") {
            // No id: the page finds the artist of that name on the source.
            window.opening = .sourceArtist(a.source.id, a.artistId, a.artist)
        }
        .disabled(isPlaceholderArtist(a.artist))
    }

    @ViewBuilder
    private var libraryMenu: some View {
        Button("Play", systemImage: "play.fill") { store.playAlbum(album) }
        Button("Shuffle", systemImage: "shuffle") { store.playAlbum(album, shuffled: true) }
        Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { withSongs(store.playNext) }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") { withSongs(store.enqueue) }
        Button("Add to Playlist", systemImage: "music.note.list") { withSongs { window.sheet = .addToPlaylist($0) } }
        Button("Edit Tags", systemImage: "tag") {
            withSongs { songs in
                let own = songs.filter { !$0.fromServer }.map(\.id)
                if own.isEmpty { store.message = "These songs are on your music server: edit their tags there." } else { window.sheet = .tags(own) }
            }
        }
        Divider()
        Button("Go to Artist", systemImage: "music.microphone") { window.opening = .artist(album.artist) }
            .disabled(isPlaceholderArtist(album.artist))
    }

    private func withSongs(_ then: @escaping ([Song]) -> Void) {
        let key = album.key
        Task { if let songs = await store.load({ try $0.albumSongs(key: key) }), !songs.isEmpty { then(songs) } }
    }
}

/// A song in a list: its cover (or its number on an album), its name, and a menu. In a wide
/// window, a row of a table, as on the Mac: the number or cover, the title, the artist and the
/// album in columns, the time, and the heart.
struct SongRow: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    /// The table's time and number columns grow with the text size ("1:02:45", track 112).
    @ScaledMetric(relativeTo: .subheadline) var timeWidth: CGFloat = 56
    @ScaledMetric(relativeTo: .subheadline) var numberWidth: CGFloat = 28
    let song: Song
    var number: Int?
    var showCover = true
    /// On an album's page: the album's artist, so a song's own artist shows only where it
    /// differs (in a wide window's table).
    var albumArtist: String?
    /// In a wide window, a short row for a narrow column (Search's Songs beside Top Result):
    /// the title over the artist, as the phone's row, with no album column.
    var stacked = false
    /// Search: the words typed, lit in the title (see `litMatches`).
    var match: String?
    /// On a phone, the album after the artist on the second line (Search's Songs chip).
    var showAlbum = false
    let play: () -> Void

    var body: some View {
        if wide { tableRow } else { phoneRow }
    }

    /// The playing song's colour: the app's accent, not the tint. On a page in its cover's
    /// colours the tint is the text's own colour, and the playing song did not stand out.
    private var lit: AnyShapeStyle { AnyShapeStyle(store.colors.accent) }

    /// The title, in the accent while it plays, and the mark of where it is from.
    private func title(_ playing: Bool) -> some View {
        HStack(spacing: 5) {
            Text(litMatches(song.title, match, accent: store.colors.accent)).foregroundStyle(playing ? lit : AnyShapeStyle(.primary)).lineLimit(1)
            if song.signsVideo { VideoSign() }
            if let source = mark {
                SourceMark(source: source, size: 11).foregroundStyle(.secondary)
            }
        }
    }

    /// Where the song is from, for its mark (Settings › Mark where songs are from): its source,
    /// or a server's when the core did not say. A file on this device has none.
    private var mark: SongSource? {
        guard store.app.serverMark else { return nil }
        if let source = song.source { return source }
        return song.fromServer ? SongSource(id: "", name: "your music server", mark: nil, kind: "server") : nil
    }

    /// A source's song not out yet: greyed, and a press starts nothing.
    private var notOut: Bool { store.streaming.notOut(song) }

    /// The length, or nothing while it is not known (never "0:00").
    private var length: String { song.duration > 0 ? clock(song.duration) : "" }

    /// A source's song that is not in the library has no heart (nothing to keep it on).
    private var hearted: Bool { !song.onComputer }

    /// A source's song that is not in the library: a small "+" adds it (and shows which songs
    /// of a partly added album are not in the library yet).
    @ViewBuilder
    private var addButton: some View {
        if store.streaming.isSourceOnly(song), let c = store.streaming.sourceSong(song) {
            Button { store.streaming.add([c]) } label: {
                Image(systemName: "plus.circle").font(.needle(.body)).foregroundStyle(.secondary)
                    .frame(width: 36, height: 36).contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Add \(song.title) to your library")
        }
    }

    /// A row of the wide window's table.
    private var tableRow: some View {
        let playing = store.playingID == song.id
        let onAlbum = number != nil
        return Button(action: play) {
            HStack(spacing: 14) {
                if let number {
                    Group {
                        if playing { Image(systemName: "waveform").symbolEffect(.variableColor.iterative, isActive: store.isPlaying) }
                        else { Text("\(number)").lineLimit(1).minimumScaleFactor(0.6) } // 126, 1203: one line, smaller, never wrapped
                    }
                    .font(.needle(.subheadline).monospacedDigit()).foregroundStyle(playing ? lit : AnyShapeStyle(.secondary))
                    .frame(width: numberWidth)
                } else if showCover {
                    Artwork(path: song.cover, seed: song.album + song.artist, size: 120)
                        // A music video (in a playlist): its wide picture.
                        .frame(width: song.isVideo ? 72 : 40, height: 40)
                        .clipShape(.soft(Corner.smallCover))
                }
                if stacked {
                    VStack(alignment: .leading, spacing: 2) {
                        title(playing)
                        Text(song.artist).foregroundStyle(.secondary).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    // The last column to shrink: the three share the row equally while there
                    // is room, and in a narrow table the title keeps this much of it.
                    title(playing)
                        .frame(minWidth: 130, maxWidth: .infinity, alignment: .leading)
                }
                // The artist: always in a list, on an album only where it is not the album's.
                if !stacked && (!onAlbum || albumArtist != nil) {
                    Text(onAlbum && song.artist == albumArtist ? "" : song.artist)
                        .foregroundStyle(.secondary).lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if !onAlbum && !stacked {
                    // As the Mac's table: a song with no album says so.
                    Text(song.album.trimmingCharacters(in: .whitespaces).isEmpty ? "Unknown album" : song.album).foregroundStyle(.secondary).lineLimit(1)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                Text(length).font(.needle(.subheadline).monospacedDigit()).foregroundStyle(.secondary)
                    .frame(width: timeWidth, alignment: .trailing)
                addButton
                if hearted { HeartButton(song: song) }
                Menu {
                    SongMenu(song: song)
                } label: {
                    Image(systemName: "ellipsis").frame(width: 36, height: 36).contentShape(.rect)
                }
                .foregroundStyle(.secondary)
                .accessibilityLabel("More for \(song.title)")
            }
            .font(.needle(.subheadline))
            .frame(minHeight: 44)
            .contentShape(.rect)
            .opacity(notOut ? 0.45 : 1)
        }
        .buttonStyle(.plain)
        .disabled(notOut)
        // One line under each row, from the row's own edge, whatever its first column holds.
        .alignmentGuide(.listRowSeparatorLeading) { _ in 0 }
        .pageRow()
        .hoverEffect(.highlight)
        .contextMenu { SongMenu(song: song) }
        .draggableSongs([song])
    }

    @ViewBuilder
    private var phoneRow: some View {
        let playing = store.playingID == song.id
        // Settings › Appearance › Song rows: Compact fits more on the screen.
        let compact = store.app.density == "compact"
        Button(action: play) {
            HStack(spacing: 12) {
                if let number {
                    Group {
                        if playing { Image(systemName: "waveform").symbolEffect(.variableColor.iterative, isActive: store.isPlaying) }
                        else { Text("\(number)").lineLimit(1).minimumScaleFactor(0.6) } // 126, 1203: one line, smaller, never wrapped
                    }
                    .font(.needle(.subheadline).monospacedDigit()).foregroundStyle(playing ? lit : AnyShapeStyle(.secondary))
                    .frame(width: 24)
                } else if showCover {
                    Artwork(path: song.cover, seed: song.album + song.artist, size: 120)
                        // A music video (in a playlist): its wide picture.
                        .frame(width: (compact ? 36 : 48) * (song.isVideo ? 16 / 9 : 1), height: compact ? 36 : 48)
                        .clipShape(.soft(compact ? Corner.smallCover : Corner.cover))
                }
                VStack(alignment: .leading, spacing: compact ? 0 : 2) {
                    Text(litMatches(song.title, match, accent: store.colors.accent)).foregroundStyle(playing ? lit : AnyShapeStyle(.primary)).lineLimit(1)
                    if number == nil {
                        HStack(spacing: 4) {
                            if let source = mark { SourceMark(source: source, size: 11) }
                            Text(showAlbum && !song.album.trimmingCharacters(in: .whitespaces).isEmpty ? "\(song.artist) · \(song.album)" : song.artist).lineLimit(1)
                        }
                        .font(.needle(.subheadline)).foregroundStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .opacity(notOut ? 0.45 : 1)
                // "+" and ••• as one tight group, the dots' end at the row's edge (issue 5 of
                // 2.1.0): no row gap between them, and their touch areas run into the margin.
                HStack(spacing: 0) {
                    addButton
                    Menu {
                        SongMenu(song: song)
                    } label: {
                        Image(systemName: "ellipsis").frame(width: 36, height: compact ? 36 : 44).contentShape(.rect)
                    }
                    .foregroundStyle(.secondary)
                    .accessibilityLabel("More for \(song.title)")
                }
                .padding(.trailing, -8)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(notOut)
        .contextMenu { SongMenu(song: song) }
    }
}

/// The heart of a song's row in a wide window: a favourite or not, at one press.
struct HeartButton: View {
    @Environment(Store.self) private var store
    let song: Song
    /// Pressed here, before the list is read again.
    @State private var chosen: Bool?
    @State private var presses = 0

    var body: some View {
        let on = chosen ?? (song.rating >= 4)
        Button {
            chosen = !on
            if !on { presses += 1 }
            // Read back (a source's song not in the library keeps no heart yet; Apple Music
            // keeps a heart it was given).
            Task { chosen = await store.streaming.toggleHeart(song, wasOn: on) }
        } label: {
            Image(systemName: on ? "heart.fill" : "heart")
                .foregroundStyle(on ? AnyShapeStyle(store.colors.accent) : AnyShapeStyle(.tertiary))
                .contentTransition(.symbolEffect(.replace))
                .pressBounce(presses)
                .frame(width: 36, height: 36)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .hoverEffect(.highlight)
        .accessibilityLabel(on ? "Remove from Favorites" : "Add to Favorites")
        .onChange(of: song.rating) { _, _ in chosen = nil }
    }
}

struct SongMenu: View {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    /// On an album's own page: no "Go to Album" (it is the page open).
    @Environment(\.onAlbumPage) private var onAlbumPage
    let song: Song
    var inPlayer = false

    var body: some View {
        if let source = store.streaming.sourceSong(song) {
            sourceMenu(source)
        } else if !song.onComputer {
            libraryMenu
        }
    }

    /// A source's song that is not in the library (as the Windows app's menu for one): Add to
    /// library, Open in its source, its album and artist there, and its radio where the source
    /// has one.
    @ViewBuilder
    private func sourceMenu(_ c: CatalogueSong) -> some View {
        if !inPlayer {
            Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { store.streaming.queue([c], next: true) }
            Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") { store.streaming.queue([c], next: false) }
        }
        Button("Add to Library", systemImage: "plus.circle") { store.streaming.add([c]) }
        OpenInButton(source: c.source.name, url: c.webUrl)
        if store.streaming.hasRadio(c.source) {
            Button("Start Radio", systemImage: "dot.radiowaves.left.and.right") {
                let (source, id) = (c.source.id, c.id)
                Task {
                    if let songs = await store.ask({ try $0.catalogueRadio(source: source, seedKind: "song", seedId: id) }), !songs.isEmpty {
                        store.streaming.play(songs, from: 0)
                    }
                }
            }
        }
        Divider()
        if !onAlbumPage { Button("Go to Album", systemImage: "square.stack") { go { await store.streaming.albumRoute(song) } } }
        artistRows
    }

    /// "Go to Artist", or one row for each of the song's artists (PORT-1123 A10), with how the
    /// joined credit counts.
    @ViewBuilder
    private var artistRows: some View {
        if song.artists.count > 1 {
            Menu("Go to Artist", systemImage: "music.microphone") {
                ForEach(Array(song.artists.enumerated()), id: \.offset) { _, artist in
                    Button(artist.name) { let route = store.streaming.route(of: artist, in: song); go { route } }
                }
                Divider()
                Button("This is one artist: \(song.artist)", systemImage: "person") { store.streaming.setCredit(song.artist, "one") }
                if store.core.artistCreditChoice(name: song.artist) != "" {
                    Button("Let Needle decide", systemImage: "arrow.uturn.backward") { store.streaming.setCredit(song.artist, "") }
                }
            }
        } else {
            Button("Go to Artist", systemImage: "music.microphone") { go { await store.streaming.artistRoute(song) } }
                .disabled(isPlaceholderArtist(song.artist))
        }
    }

    private func go(_ route: @escaping () async -> Route?) {
        Task { if let found = await route() { window.opening = found } }
    }

    @ViewBuilder
    private var libraryMenu: some View {
        Group {
            if !inPlayer {
                Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { store.playNext([song]) }
                Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") { store.enqueue([song]) }
            }
            Button("Add to Playlist", systemImage: "music.note.list") { window.sheet = .addToPlaylist([song]) }
            Button("Start Radio", systemImage: "dot.radiowaves.left.and.right") {
                let id = song.id
                store.run { try $0.startRadio(id: id) }
                store.playedWhenReady()
            }
            Menu {
                ForEach((0...5).reversed(), id: \.self) { stars in
                    Button {
                        let id = song.id
                        store.rate(id, stars: stars)
                        store.message = stars == 0 ? "Stars taken off" : "Rated \(count(stars, "star"))"
                    } label: {
                        Text(stars == 0 ? "No stars" : String(repeating: "★", count: stars))
                    }
                    .accessibilityLabel(stars == 0 ? "No stars" : count(stars, "star"))
                }
            } label: {
                Label("Rate", systemImage: "star")
            }
            Divider()
            if !onAlbumPage { Button("Go to Album", systemImage: "square.stack") { go { await store.streaming.albumRoute(song) } } }
            artistRows
            if let source = song.source, SourceMark.isCatalogue(source) {
                OpenInButton(source: source.name, url: song.webUrl)
            }
            Divider()
            if song.fromServer {
                // A source whose songs only stream (Apple Music, a plugin that says so): the core
                // allows no Keep and no Save, so neither is offered.
                if store.streaming.mayKeep(song) {
                    Button("Keep Offline", systemImage: "arrow.down.circle") { store.keepOffline([song], keep: true) }
                    Button("Save to This \(Device.name)", systemImage: "square.and.arrow.down") { store.saveToPhone([song]) }
                }
            } else {
                Button("Edit Tags", systemImage: "tag") { window.sheet = .tags([song.id]) }
                Button("Identify by Sound", systemImage: "waveform.badge.magnifyingglass") { window.sheet = .identify(song.id) }
            }
            Button("Time the Lyrics", systemImage: "text.badge.checkmark") { window.sheet = .timing(song) }
            if !store.songCommands.isEmpty {
                Menu {
                    ForEach(store.songCommands) { command in
                        Button(command.command.title) { store.runCommand(command, on: [song]) }
                    }
                } label: {
                    Label("Plugins", systemImage: "puzzlepiece.extension")
                }
            }
        }
    }
}

/// Opens the album a song is on.
struct AlbumOfView: View {
    @Environment(Store.self) private var store
    let songId: String
    @State private var album: Album?
    @State private var looked = false

    var body: some View {
        Group {
            if let album { AlbumView(album: album) }
            else if looked { ContentUnavailableView("Album not found", systemImage: "square.stack") }
            else { ProgressView() }
        }
        .task {
            let id = songId
            album = await store.load { try $0.albumOf(songId: id) } ?? nil
            looked = true
        }
    }
}

/// A list of songs, loaded away from the screen whenever the library changes, with a Select
/// mode for acting on several at once.
struct SongList: View {
    @Environment(Store.self) private var store
    let title: String
    let load: @Sendable (Needle) throws -> [Song]
    @State private var songs: [Song]?
    @State private var selecting = false
    @State private var selected = Set<String>()

    var body: some View {
        List(selection: selecting ? $selected : nil) {
            if let songs, !songs.isEmpty {
                PlayButtons(songs: songs).listRowSeparator(.hidden).listRowBackground(Color.clear).selectionDisabled()
                ForEach(Array(songs.enumerated()), id: \.element.id) { i, song in
                    SongRow(song: song) { store.play(songs, from: i) }.tag(song.id)
                        .listRowBackground(Color.clear)
                }
            } else if songs != nil {
                ContentUnavailableView("No songs", systemImage: "music.note", description: Text("Add music in Sources."))
                    .listRowBackground(Color.clear)
            }
        }
        .listStyle(.plain)
        .readableWidth(1180)
        .background(alignment: .top) {
            if let cover = songs?.prefix(32).lazy.compactMap(\.cover).first {
                HeaderGlow(path: cover, seed: title, look: .plain(store.colors), height: 400).opacity(0.7)
            }
        }
        .navigationTitle(title)
        .themed()
        .environment(\.editMode, .constant(selecting ? .active : .inactive))
        .toolbar { SelectToolbar(selecting: $selecting, selected: $selected, songs: songs ?? []) }
        .task(id: "\(store.libraryVersion)|\(store.ratingVersion)") { songs = await store.load(load) ?? [] }
        .overlay { if songs == nil { ProgressView() } }
    }
}

/// Select and Done, and what to do with the songs chosen.
struct SelectToolbar: ToolbarContent {
    @Binding var selecting: Bool
    @Binding var selected: Set<String>
    let songs: [Song]
    /// On a page in its picture's colours, the words in the page's ink.
    var tint: Color?

    var body: some ToolbarContent {
        ToolbarItem(placement: .topBarTrailing) {
            Group {
                if selecting {
                    Button("Done") { selecting = false; selected = [] }
                } else if !songs.isEmpty {
                    Button("Select") { selecting = true }
                }
            }
            .tint(tint)
        }
        if selecting && !selected.isEmpty {
            SelectionActions(songs: songs.filter { selected.contains($0.id) })
        }
    }
}

/// Every song matching a search (all of them with an empty one), a page at a time, for large
/// libraries.
struct PagedSongs: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let title: String
    let query: String
    @State private var songs: [Song] = []
    @State private var total: UInt32?
    @State private var selecting = false
    @State private var selected = Set<String>()
    private let page: UInt32 = 200

    var body: some View {
        List(selection: selecting ? $selected : nil) {
            if !songs.isEmpty {
                // The container's spacing under the gap: Play and Shuffle never melt together.
                GlassEffectContainer(spacing: 4) {
                    HStack(spacing: 12) {
                        // Two pills of their own size at the left in a wide window.
                        Button { playAll(shuffled: false) } label: {
                            Label("Play", systemImage: "play.fill").frame(maxWidth: wide ? nil : .infinity).padding(.vertical, 6).padding(.horizontal, wide ? 14 : 0)
                        }
                        .buttonStyle(.glassProminent)
                        .foregroundStyle(store.colors.onAccent)
                        Button { playAll(shuffled: true) } label: {
                            Label("Shuffle", systemImage: "shuffle").frame(maxWidth: wide ? nil : .infinity).padding(.vertical, 6).padding(.horizontal, wide ? 14 : 0)
                        }
                        .buttonStyle(.glass)
                        if wide { Spacer(minLength: 0) }
                    }
                }
                .font(.needle(.headline))
                .listRowSeparator(.hidden).listRowBackground(Color.clear).selectionDisabled()
            }
            ForEach(Array(songs.enumerated()), id: \.element.id) { i, song in
                SongRow(song: song) { store.playSearch(query, from: i) }
                    .tag(song.id)
                    .onAppear { if i == songs.count - 20 || i == songs.count - 1 { Task { await more() } } }
            }
        }
        .listStyle(.plain)
        .readableWidth(1180)
        .navigationTitle(title)
        .themed()
        .environment(\.editMode, .constant(selecting ? .active : .inactive))
        .toolbar { SelectToolbar(selecting: $selecting, selected: $selected, songs: songs) }
        .overlay {
            if total == nil { ProgressView() }
            else if total == 0 { ContentUnavailableView("No songs", systemImage: "music.note", description: Text("Add music in Sources.")) }
        }
        .task(id: store.libraryVersion) {
            let (q, want) = (query, max(Int(page), songs.count))
            total = await store.load { try $0.searchSongsCount(query: q) } ?? 0
            // As many as were shown, so the list stays where it was scrolled: in pages of at
            // most 1,000, the core's most at a time.
            var all: [Song] = []
            while all.count < want {
                let (offset, size) = (UInt32(all.count), UInt32(min(1000, want - all.count)))
                let next = await store.load { try $0.searchSongsPage(query: q, offset: offset, size: size) } ?? []
                all += next
                if next.count < Int(size) { break }
            }
            songs = all
        }
    }

    private func more() async {
        guard let total, songs.count < Int(total) else { return }
        let (q, offset, size) = (query, UInt32(songs.count), page)
        let next = await store.load { try $0.searchSongsPage(query: q, offset: offset, size: size) } ?? []
        if UInt32(songs.count) == offset { songs += next }
    }

    private func playAll(shuffled: Bool) {
        store.playSearch(query, shuffled: shuffled)
    }
}

/// Play and Shuffle, side by side, as glass buttons.
struct PlayButtons: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let songs: [Song]
    /// On a page in its picture's colours: Play in the page's ink, its words in the page's colour.
    var look: PageColors?
    /// A source's page: the source's own list, which plays through the source (the songs that
    /// are not out yet are left out).
    var catalogue: [CatalogueSong]?
    /// A source playlist's rows (songs and music videos): Play plays them all, in their order.
    var rows: [CataloguePlaylistRow]?

    var body: some View {
        // In a wide window two pills of their own size, at the left, as on the Mac; on a phone
        // two halves of the row.
        let most: CGFloat? = wide ? nil : .infinity
        // The container's spacing under the gap: Play and Shuffle never melt together.
        GlassEffectContainer(spacing: 4) {
            HStack(spacing: 12) {
                Button { play(shuffled: false) } label: {
                    Label("Play", systemImage: "play.fill").frame(maxWidth: most).padding(.vertical, 6).padding(.horizontal, wide ? 14 : 0)
                        .foregroundStyle(look?.page ?? .white)
                }
                .buttonStyle(.glassProminent)
                .tint(look?.ink)
                Button { play(shuffled: true) } label: {
                    Label("Shuffle", systemImage: "shuffle").frame(maxWidth: most).padding(.vertical, 6).padding(.horizontal, wide ? 14 : 0)
                }
                .buttonStyle(.glass)
                if wide { Spacer(minLength: 0) }
            }
        }
        .font(.needle(.headline))
        .padding(.vertical, 6)
    }

    private func play(shuffled: Bool) {
        if let rows, !rows.isEmpty {
            store.playRows(shuffled ? rows.shuffled() : rows, from: 0)
        } else if let catalogue, !catalogue.isEmpty {
            let first = catalogue.firstIndex(where: \.playable) ?? 0
            store.streaming.play(catalogue, from: first, shuffled: shuffled)
        } else if shuffled {
            store.shufflePlay(songs)
        } else {
            store.play(songs)
        }
    }
}

/// A page (or a part of one) that could not be read: what went wrong, in Needle's words, and
/// Try Again. Shown instead of an empty page.
struct LoadProblem: View {
    let title: String
    let words: String
    let retry: () -> Void

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: "exclamationmark.triangle")
        } description: {
            Text(words)
        } actions: {
            Button("Try Again", action: retry)
        }
    }
}

/// Goes down a little the moment it is touched (0.1 s, fast at first), and back up with a
/// spring that does not bounce: Needle's one press, for tiles, covers, and the player's
/// buttons. With Reduce motion it only dims a little.
struct Pressable: ButtonStyle {
    /// How small it goes while held: 0.96 for tiles, covers, and wide pills; 0.94 for round
    /// signs (`Pressable.sign`).
    var scale: CGFloat = 0.96

    /// The player's round signs.
    static let sign = Pressable(scale: 0.94)

    func makeBody(configuration: Configuration) -> some View {
        let reduced = Motion.reduced
        return configuration.label
            .scaleEffect(configuration.isPressed && !reduced ? scale : 1)
            .opacity(configuration.isPressed && reduced ? 0.7 : 1)
            .animation(Self.motion(pressed: configuration.isPressed), value: configuration.isPressed)
    }

    /// Down fast, up with no bounce.
    @MainActor
    static func motion(pressed: Bool) -> Animation {
        pressed || Motion.reduced ? .easeOut(duration: 0.1) : .spring(response: 0.3, dampingFraction: 1)
    }
}

/// A short message at the top of the screen, on glass, that goes after a few seconds (longer
/// for a long one). A tap or a swipe up puts it away at once, so it never hides the buttons
/// under it for long. A new message changes the words in place.
struct Toast: View {
    @Environment(Store.self) private var store

    var body: some View {
        VStack(spacing: 0) {
            if let text = store.message {
                Text(text)
                    .font(.needle(.subheadline).weight(.medium))
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                    .padding(.horizontal, 18).padding(.vertical, 12)
                    // A capsule for one line; a longer message keeps the same soft corners.
                    .glassEffect(.regular, in: .soft(Corner.large))
                    .contentShape(.soft(Corner.large))
                    .onTapGesture { close() }
                    .gesture(DragGesture(minimumDistance: 8).onEnded { g in if g.translation.height < -12 { close() } })
                    .accessibilityAddTraits(.isButton)
                    .accessibilityHint("Closes the message")
                    // Never against the screen's edges.
                    .padding(.horizontal, 16)
                    .padding(.top, 8)
                    .transition(Motion.transition(.move(edge: .top).combined(with: .opacity)))
                    .task(id: store.messageCount) {
                        // Time to read it: 0.3 s a word, and 2.5 s at least.
                        let words = text.split(whereSeparator: \.isWhitespace).count
                        try? await Task.sleep(for: .seconds(max(2.5, Double(words) * 0.3)))
                        if !Task.isCancelled { close() }
                    }
            }
        }
        // In with a soft spring; out faster (0.18 s), the way it came.
        .animation(Motion.fade(store.message == nil ? .easeOut(duration: 0.18) : .spring), value: store.message)
    }

    private func close() {
        withFade(.easeOut(duration: 0.18)) { store.message = nil }
    }
}

private struct CoverSpaceKey: EnvironmentKey {
    static let defaultValue: Namespace.ID? = nil
}

extension EnvironmentValues {
    /// Album covers zoom from their tile into the album's page in this namespace: one for each
    /// tab (see `TabStack`).
    var coverSpace: Namespace.ID? {
        get { self[CoverSpaceKey.self] }
        set { self[CoverSpaceKey.self] = newValue }
    }

    /// The page a tile is on, made up when the page opens: the same album on two pages of one
    /// tab (an artist, its album, the artist again) are two sources, never one.
    @Entry var zoomScope = "root"
}

/// Gives a page opened in a tab a place of its own in the tab's zoom namespace.
struct ZoomScope: ViewModifier {
    @State private var scope = UUID().uuidString

    func body(content: Content) -> some View {
        content.environment(\.zoomScope, scope)
    }
}

/// A tab's navigation stack, with its own namespace for covers that zoom into their album's
/// page (a namespace shared by the tabs zoomed from a tile of another tab).
struct TabStack<Root: View>: View {
    @Binding var path: NavigationPath
    @ViewBuilder let root: () -> Root
    @Namespace private var covers

    var body: some View {
        NavigationStack(path: $path) { root().modifier(PageSlot()).routes() }
            .environment(\.coverSpace, covers)
    }
}

/// An album tile's cover, where the album's page zooms from.
struct CoverSource: ViewModifier {
    @Environment(\.coverSpace) private var space
    let id: String

    /// The zoom id of an album's cover on a shelf (or grid) of a page.
    static func id(_ album: Album, shelf: String, in scope: String = "root") -> String {
        "\(scope)|\(shelf)|\(album.key)"
    }

    func body(content: Content) -> some View {
        if let space { content.matchedTransitionSource(id: id, in: space) } else { content }
    }
}

/// An album's page grows out of the cover chosen (the zoom transition); with Reduce motion
/// (Needle's or the iPhone's) it simply comes in.
struct CoverZoom: ViewModifier {
    @Environment(Store.self) private var store
    @Environment(\.coverSpace) private var space
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    let id: String

    func body(content: Content) -> some View {
        if let space, !systemReduceMotion, !store.app.reduceMotion {
            content.navigationTransition(.zoom(sourceID: id, in: space))
        } else {
            content
        }
    }
}

extension EnvironmentValues {
    /// The rows are on an album's own page.
    @Entry var onAlbumPage = false
}
