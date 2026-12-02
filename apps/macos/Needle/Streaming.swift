import AppKit
import SwiftUI

/// Catalogue sources on the Mac (Apple Music, and plugins that are catalogues), as the Windows
/// app has them (`catalogue_ui.rs`), in the Mac's own parts: a source's songs are the app's song
/// rows (`Track`), its albums the app's album tiles and album page, its artists the artist page,
/// its playlists the playlist page. No source has a place of its own (DESIGN part 9): its music
/// is in the library and on Home, and what the listener does not have yet comes through Search.
///
/// The phones' typed calls (`catalogue_search_source`, `catalogue_album`, …) work on the Mac too;
/// they are used here, as the iPhone app does. What a source said of an item is kept here, by the
/// id the app shows it under, for the menus, the pages and the links.
@MainActor @Observable
final class Streaming {
    static let shared = Streaming()

    let apple = AppleMusicLink()
    /// The catalogue sources that are on, as the core lists them (built-in ones first).
    private(set) var sources: [CatalogueSource] = []
    /// Where each library album and artist is from, when all its songs are from one source.
    private(set) var index = SourceIndex()
    /// Home's shelves from the sources, at its end.
    private(set) var home: [HomeShelf] = []
    /// The ids of the catalogue sources' songs that are in the library (the core's word).
    private(set) var inLibrary: Set<String> = []
    /// Where the item playing is from (the core's word, read with the video state away from
    /// the window: `VideoShow.follow`).
    @ObservationIgnored var playingSource: SongSource?

    @ObservationIgnored private var songsByID: [String: CatalogueSong] = [:]
    @ObservationIgnored private var homeAsked: Date?
    @ObservationIgnored private var homeFor = ""
    @ObservationIgnored private var indexRead: Date?
    @ObservationIgnored private var read = false
    /// Pages answered this run: opened a second time, a page fills at once and asks again.
    @ObservationIgnored var albumPages: [String: CatalogueAlbumPage] = [:]
    @ObservationIgnored var artistPages: [String: CatalogueArtistPage] = [:]
    @ObservationIgnored var playlistPages: [String: CataloguePlaylistPage] = [:]
    /// The songs a source page lists, by the page's rule (`pageRule`), for Play and Shuffle.
    @ObservationIgnored private var pageSongs: [String: [CatalogueSong]] = [:]
    /// Library albums made whole from their source (`whole`), by the album page's rule: the
    /// songs as the list shows them, for Play, Shuffle and a click on a row.
    @ObservationIgnored var wholeAlbums: [String: [CatalogueSong]] = [:]

    struct HomeShelf: Identifiable {
        let source: CatalogueSource
        let shelf: CatalogueShelf
        var id: String { source.id + "|" + shelf.title }
    }

    private var store: Store { .shared }

    /// At start (once the app has finished launching): the Mac's memory for the plugins' heavy
    /// work, Apple Music's source and player, the sources that are on.
    func start() {
        let core = store.core
        Task.detached { core.setDeviceMemory(bytes: ProcessInfo.processInfo.physicalMemory) }
        apple.start(core)
        refresh()
    }

    /// The sources again (a plugin turned on or off, a sign-in), and the tiles' marks; then read
    /// again for a while (`watch`).
    func refresh() {
        Task {
            await readSources()
            apple.refresh()
        }
        watch()
    }

    /// The core's list of sources now (a read of memory, cheap), kept when it changed.
    func readSources() async {
        // A read that fails keeps the list as it was: Home never falls back to the empty
        // library's welcome while a source is on.
        guard let list = await store.load({ $0.catalogueSources() }) else { return }
        guard list != sources || !read else { return }
        read = true
        // A source whose account changed (a sign-in, a sign-out, a session that ended): its
        // answers are old. Its pages, results and Home go and are read again at once.
        let before = Dictionary(sources.map { ($0.id, $0.accountChanges) }, uniquingKeysWith: { a, _ in a })
        let changed = list.filter { before[$0.id] != nil && before[$0.id] != $0.accountChanges }.map(\.id)
        sources = list
        if !changed.isEmpty { accountChanged(changed) }
        await readLibraryIDs()
        indexRead = nil
        await readIndex()
        watchAccounts()
        // A source that rests: read again by itself when its rest ends (Home and Search then ask
        // it again at once).
        if let rest = list.map(\.restingSeconds).filter({ $0 > 0 }).min(), restWake == nil {
            restWake = Task { [weak self] in
                try? await Task.sleep(for: .seconds(Double(rest) + 1))
                guard let self, !Task.isCancelled else { return }
                self.restWake = nil
                await self.loadHome(force: true)
            }
        }
    }

    /// Goes up when a source's account changes: the pages that show a source's answers have it
    /// in their task's key, so they read again at once.
    private(set) var accountEpoch = 0

    private func accountChanged(_ ids: [String]) {
        for id in ids {
            let prefix = id + "|"
            albumPages = albumPages.filter { !$0.key.hasPrefix(prefix) }
            artistPages = artistPages.filter { !$0.key.hasPrefix(prefix) }
            playlistPages = playlistPages.filter { !$0.key.hasPrefix(prefix) }
            pageSongs = pageSongs.filter { !$0.key.hasPrefix("source-page:" + prefix) }
            pageRows = pageRows.filter { !$0.key.hasPrefix("source-page:" + prefix) }
        }
        accountEpoch += 1
        // Home at once, not after the "once a minute" rule (`account_changes` is in its key).
        Task { await loadHome(force: true) }
    }

    /// While a source signs in on its service's page, the core may end its session by itself
    /// (`account_changes` goes up, with "Signed out of …"): the list is read now and then.
    @ObservationIgnored private var accountWatch: Task<Void, Never>?

    private func watchAccounts() {
        guard sources.contains(where: { $0.webSignIn != nil }) else { accountWatch?.cancel(); accountWatch = nil; return }
        guard accountWatch == nil else { return }
        accountWatch = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(15))
                guard let self else { return }
                await self.readSources()
            }
        }
    }

    /// The account part's key for a page that shows one source's answers.
    func accountKey(_ source: String) -> String {
        "\(accountEpoch)|\(sources.first { $0.id == source }?.accountChanges ?? 0)"
    }

    /// The core publishes its list of sources (and of plugins) only when its plugin thread is
    /// done: after a start, an add, a switch on or off, or an update it may first load big
    /// scripts or wait for a link's check. No fixed wait decides what the app knows: the lists
    /// are read again each 0.5 s for 10 s after each of those (and before each search and each
    /// Home), so the app ends with the core's list however long it takes.
    @ObservationIgnored private var watching: Task<Void, Never>?

    func watch() {
        watching?.cancel()
        watching = Task { [weak self] in
            for _ in 0..<20 {
                try? await Task.sleep(for: .milliseconds(500))
                guard let self, !Task.isCancelled else { return }
                await self.readSources()
                // The plugins' list too (Settings › Plugins, the lyrics plugins). A change there
                // starts this watch again (`Store.reloadPlugins`).
                self.store.reloadPlugins()
            }
        }
    }

    /// The library changed: which source songs are in it, and the tiles' marks.
    func libraryChanged() {
        guard !sources.isEmpty else { return }
        Task {
            await readLibraryIDs()
            await readIndex()
        }
    }

    // MARK: Which sources may be asked

    /// Apple Music is asked anything (Search, Home, its pass) only while the listener is signed
    /// in. A plugin source is asked while it is on.
    func mayAsk(_ source: CatalogueSource) -> Bool {
        guard source.builtIn && source.id == AppleMusicLink.player else { return true }
        return apple.signedIn
    }

    /// The sources Search asks.
    var searching: [CatalogueSource] { sources.filter { $0.canSearch && mayAsk($0) } }

    /// Whether a source's songs only stream (no Keep, no Save): the core's flag for it. A source
    /// that is off is taken as stream-only (its songs stay so in the core too).
    func streamOnly(_ sourceID: String) -> Bool {
        sources.first { $0.id == sourceID }?.streamOnly ?? true
    }

    /// The source of a song from a catalogue (not a music server, not a file), by its path.
    func catalogueSource(of track: Track) -> CatalogueSource? {
        guard let plugin = track.sourcePlugin else { return nil }
        return sources.first { $0.id == plugin }
    }

    /// The song may be kept on this Mac and saved as a file: a music server's song, or a
    /// catalogue song whose source allows it. The core refuses the rest too.
    func mayKeep(_ track: Track) -> Bool {
        guard let plugin = track.sourcePlugin else { return true }
        guard sources.contains(where: { $0.id == plugin }) || songsByID[track.id] != nil else { return true }
        return !streamOnly(plugin)
    }

    // MARK: A source's items as the app's own

    /// A source's song as the app's own row: the core's id for it (its library id when it is
    /// added), so the playing row lights.
    func track(_ c: CatalogueSong) -> Track {
        let id = c.libraryId ?? SourceIDs.trackID(source: c.source.id, id: c.id) ?? ("source:" + c.key)
        songsByID[id] = c
        return Track(id: id, path: SourceIDs.path(source: c.source.id, id: c.id), title: c.title, artist: c.artist, album: c.album,
                     albumArtist: "", genre: "", year: Int(c.year), trackNumber: Int(c.track), disc: Int(c.disc), duration: c.duration,
                     // Liked on the service (a signed-in source with likes): the heart starts filled.
                     sampleRate: 0, bitDepth: 0, channels: 0, format: c.format, bitrate: 0, bpm: nil, rating: c.liked == true ? 5 : 0, addedAt: 0, fileSize: 0,
                     artwork: c.cover.isEmpty ? nil : c.cover, replayGain: nil, albumReplayGain: nil, musicbrainzId: nil, playCount: 0,
                     lastPlayed: nil, missing: false, cue: nil,
                     catalogue: CatalogueIDs(artistId: c.artistId, albumId: c.albumId, videoId: c.videoId, songId: nil, webUrl: c.webUrl))
    }

    func tracks(_ list: [CatalogueSong]) -> [Track] { list.map(track) }

    /// What a source said of a song shown as a row (none for the library's own rows).
    func catalogueSong(_ id: String) -> CatalogueSong? { songsByID[id] }

    /// A source's song that is not in the library (its menu is the source's: Add to Library).
    func isSourceOnly(_ track: Track) -> Bool {
        // A row made from a source's list (its id is known here), or a catalogue source's row.
        let known = songsByID[track.id] != nil || (track.streamed && sources.contains(where: { $0.id == track.sourcePlugin }))
        return known && !inLibrary.contains(track.id)
    }

    /// The source's record of a song shown as a row: what a list said, else made from the row.
    func sourceSong(_ track: Track) -> CatalogueSong? {
        if let c = songsByID[track.id] { return c }
        guard let source = catalogueSource(of: track), let item = SourceIDs.item(of: track.path, source: source.id) else { return nil }
        let made = CatalogueSong(key: source.id + ":" + item, source: source.source, id: item, title: track.title, artist: track.artist,
                                 artistId: track.catalogue?.artistId ?? "", album: track.album, albumId: track.catalogue?.albumId ?? "",
                                 duration: track.duration, cover: track.artwork ?? "", year: Int64(track.year), track: Int64(track.trackNumber),
                                 disc: Int64(track.disc), format: track.format, explicit: false,
                                 libraryId: inLibrary.contains(track.id) ? track.id : nil, webUrl: track.catalogue?.webUrl ?? "")
        songsByID[track.id] = made
        return made
    }

    /// Not out yet: greyed, a click starts nothing, Play and Shuffle leave it out.
    func notOut(_ track: Track) -> Bool { songsByID[track.id]?.playable == false }

    /// The source has a radio from a song (Apple Music has none in Needle).
    func hasRadio(_ sourceID: String?) -> Bool { sources.first { $0.id == sourceID }?.canRadio == true }

    /// A source's album as the app's own album tile; its page is the app's album page.
    func album(_ a: CatalogueAlbum) -> AlbumSummary {
        AlbumSummary(key: "source:" + a.key, query: "source:" + a.key, album: a.title, artist: a.artist, year: Int(a.year),
                     tracks: Int(max(0, a.count)), duration: 0, artwork: a.cover.isEmpty ? nil : a.cover, formats: "", addedAt: 0,
                     playCount: 0, source: SourceRef(a.source, id: a.id, web: a.webUrl, release: a.release, artistID: a.artistId))
    }

    /// A source's playlist as the app's own tile (a playlist's square picture, its owner under
    /// it); its page is the app's playlist page.
    func playlistTile(_ p: CataloguePlaylist) -> AlbumSummary {
        AlbumSummary(key: "source-playlist:" + p.key, query: "source-playlist:" + p.key, album: p.title, artist: p.owner, year: 0,
                     tracks: Int(max(0, p.count)), duration: 0, artwork: p.cover.isEmpty ? nil : p.cover, formats: "", addedAt: 0,
                     playCount: 0, source: SourceRef(p.source, id: p.id, web: p.webUrl, playlist: true))
    }

    /// A source's playlist as the app's own playlist record, for the playlist page's header.
    func playlistRecord(_ ref: SourceRef, title: String) -> Playlist {
        let page = playlistPages[ref.key]
        let cover = page?.playlist.cover ?? ""
        return Playlist(id: "source:" + ref.key, name: title, description: page?.playlist.owner ?? "", smart: false,
                        artwork: cover.isEmpty ? nil : cover, songs: UInt32(max(0, page?.playlist.count ?? 0)), mosaic: [], picture: nil,
                        server: true, readOnly: true, source: ref.songSource,
                        canRename: false, canReorder: false, canRemoveSongs: false, canDelete: false, canAddSongs: false)
    }

    /// A source's artist as the app's own artist tile.
    func artist(_ a: CatalogueArtist) -> ArtistSummary {
        ArtistSummary(name: a.name, albums: 0, tracks: 0, artwork: a.cover.isEmpty ? nil : a.cover, letter: "",
                      source: SourceRef(a.source, id: a.id, web: a.webUrl))
    }

    /// "Single", "EP", "Compilation" for a source's album (an album says none).
    static func releaseLabel(_ release: String) -> String? {
        switch release {
        case "single": "Single"
        case "ep": "EP"
        case "compilation": "Compilation"
        default: nil
        }
    }

    // MARK: Playing and adding

    /// Plays a source's songs from the one clicked: those not out yet are left out, and a click
    /// on one of them starts none.
    func play(_ list: [CatalogueSong], from start: Int, shuffled: Bool = false) {
        guard list.indices.contains(start) || shuffled else { return }
        if !shuffled, !list[start].playable { return }
        var playable = list.filter(\.playable)
        guard !playable.isEmpty else { return }
        var at = shuffled ? 0 : playable.firstIndex { $0.key == list[start].key } ?? 0
        if shuffled { playable.shuffle(); at = 0 }
        let (songs, index) = (playable, UInt32(at))
        store.run { $0.playCatalogueSongs(songs: songs, start: index) }
    }

    /// Rows played from a list (the song table, Search): when they are a source's songs, they
    /// play through the source; true when this took the click.
    func play(_ tracks: [Track], from start: Int) -> Bool {
        guard tracks.contains(where: isSourceOnly) else { return false }
        let known = tracks.compactMap(sourceSong)
        guard known.count == tracks.count, !known.isEmpty else { return false }
        play(known, from: min(max(0, start), known.count - 1))
        return true
    }

    /// "Play next" (`next`) or "Add to queue" for rows; true when they are a source's songs not
    /// in the library, which go through the source. The words are the Windows app's.
    func queue(_ ids: [String], next: Bool) -> Bool {
        let songs = ids.compactMap { id in songsByID[id].flatMap { inLibrary.contains(id) ? nil : $0 } }
        guard !songs.isEmpty, songs.count == ids.count else { return false }
        queue(songs, next: next)
        return true
    }

    func queue(_ list: [CatalogueSong], next: Bool) {
        let songs = list.filter(\.playable)
        guard !songs.isEmpty else { return }
        Task {
            let n = Int(await store.load { $0.queueCatalogueSongs(songs: songs, next: next) } ?? 0)
            guard n > 0 else { return }
            store.notify(next ? (n == 1 ? "Playing next." : "\(n) tracks play next.")
                : (n == 1 ? "Added to the queue." : "Added \(n) tracks to the queue."))
        }
    }

    /// "Add to library": the songs become library songs (rows keep their source).
    func add(_ list: [CatalogueSong]) {
        let list = list.filter(\.playable)
        guard !list.isEmpty else { return }
        Task {
            if let ids = await store.ask({ try $0.catalogueAddToLibrary(songs: list) }) {
                store.notify(ids.count == 1 ? "Added 1 song to your library." : "Added \(ids.count) songs to your library.")
                for (song, id) in zip(list, ids) {
                    var added = song
                    added.libraryId = id
                    songsByID[id] = added
                }
                inLibrary.formUnion(ids)
                store.libraryChanged()
            }
        }
    }

    /// "Open in <source>": the words, and the page, when the source gave one (https only).
    static func openIn(_ sourceName: String, _ url: String) -> (String, URL)? {
        guard url.hasPrefix("https://"), let link = URL(string: url), link.host?.contains(".") == true else { return nil }
        return ("Open in \(sourceName)", link)
    }

    // MARK: Source pages in the app's own pages

    /// The rule a source page's song list carries, so Play and Shuffle (`Store.playPage`) play
    /// its songs through the source.
    static func pageRule(_ ref: SourceRef) -> String { "source-page:" + ref.key }

    /// Play or Shuffle of a source page; true when `rule` is a source page's.
    func playPage(rule: String, start: Int, shuffle: Bool) -> Bool {
        // A library album made whole from its source: the list as shown, through the source.
        if let songs = wholeAlbums[rule], !songs.isEmpty {
            play(songs, from: min(max(0, start), songs.count - 1), shuffled: shuffle)
            return true
        }
        guard rule.hasPrefix("source-page:") else { return false }
        // A source playlist is one list of songs and videos in its own order: a row plays the
        // page's rows from it, in order, songs as songs and videos as video items (the core's
        // `play_catalogue_rows`); Shuffle plays them all in a random order.
        if let rows = pageRows[rule], !rows.isEmpty {
            let list = shuffle ? rows.shuffled() : rows
            let at = shuffle ? 0 : min(max(0, start), rows.count - 1)
            store.run { $0.playCatalogueRows(rows: list, start: UInt32(at)) }
            VideoShow.shared.readSoon()
            return true
        }
        guard let songs = pageSongs[rule], !songs.isEmpty else { return true }
        play(songs, from: min(max(0, start), songs.count - 1), shuffled: shuffle)
        return true
    }

    /// A source playlist's rows in its own order (songs and videos), by the page's rule.
    @ObservationIgnored private var pageRows: [String: [CataloguePlaylistRow]] = [:]

    /// A playlist page's rows: the core's `rows` (in the playlist's order, every page), else its
    /// songs then its videos (an older answer).
    static func rows(_ page: CataloguePlaylistPage) -> [CataloguePlaylistRow] {
        page.rows.isEmpty ? page.songs.map { .song(song: $0) } + page.videos.map { .video(video: $0) } : page.rows
    }

    /// A source's music video as the app's own row: its wide picture, its length, the Video
    /// sign (`Track.isVideo`); the core's id for it, so the playing row lights.
    func videoTrack(_ v: CatalogueVideo) -> Track {
        let item = "video:" + v.id
        let id = SourceIDs.trackID(source: v.source.id, id: item) ?? ("source:" + v.key)
        return Track(id: id, path: SourceIDs.path(source: v.source.id, id: item), title: v.title, artist: v.artist, album: "",
                     albumArtist: "", genre: "", year: 0, trackNumber: 0, disc: 0, duration: v.duration,
                     sampleRate: 0, bitDepth: 0, channels: 0, format: "", bitrate: 0, bpm: nil, rating: 0, addedAt: 0, fileSize: 0,
                     artwork: v.cover.isEmpty ? nil : v.cover, replayGain: nil, albumReplayGain: nil, musicbrainzId: nil, playCount: 0,
                     lastPlayed: nil, missing: false, cue: nil,
                     catalogue: CatalogueIDs(artistId: nil, albumId: nil, videoId: v.id, songId: nil, webUrl: v.webUrl,
                                             picture: v.cover.isEmpty ? nil : v.cover))
    }

    /// A source's album or playlist, into the app's song list (`SongsModel`): asked of its source,
    /// shown at once when this run has its answer, and asked again.
    func load(_ model: SongsModel, _ route: Route) async {
        guard let ref = route.sourceRef else { return }
        let rule = Self.pageRule(ref)
        model.rule = rule
        model.playlist = nil
        model.playlistID = nil
        model.explanation = nil
        let playlist = { if case .sourcePlaylist = route { true } else { false } }()
        if playlist, let known = playlistPages[ref.key] {
            fill(model, Self.rows(known), rule: rule, unavailable: Int(known.unavailable))
        } else if !playlist, let known = albumPages[ref.key]?.songs {
            fill(model, known.map { .song(song: $0) }, rule: rule, unavailable: 0)
        } else {
            model.loading = true
        }
        let (source, id) = (ref.source, ref.id)
        let rows: Result<([CataloguePlaylistRow], Int), Failure>
        if playlist {
            let page = await store.read { try $0.cataloguePlaylist(source: source, id: id, page: 0) }
            if case .success(let p) = page { playlistPages[ref.key] = p; VideoShow.shared.remember(p.videos + Self.rows(p).compactMap { if case .video(let v) = $0 { v } else { nil } }) }
            rows = page.map { (Self.rows($0), Int($0.unavailable)) }
        } else {
            let page = await store.read { try $0.catalogueAlbum(source: source, id: id) }
            if case .success(let p) = page { albumPages[ref.key] = p; VideoShow.shared.remember(p.videos) }
            rows = page.map { ($0.songs.map { .song(song: $0) }, 0) }
        }
        model.loading = false
        switch rows {
        case .success(let (list, unavailable)):
            model.error = nil
            fill(model, list, rule: rule, unavailable: unavailable)
        case .failure(let failure):
            if model.tracks.isEmpty { model.error = failure.message }
        }
    }

    private func fill(_ model: SongsModel, _ list: [CataloguePlaylistRow], rule: String, unavailable: Int) {
        let songs = list.compactMap { row -> CatalogueSong? in if case .song(let s) = row { s } else { nil } }
        pageSongs[rule] = songs
        pageRows[rule] = list
        model.sourceSongs = songs.count
        model.sourceVideos = list.count - songs.count
        model.unavailable = unavailable
        let rows = list.map { row -> Track in
            switch row {
            case .song(let s): track(s)
            case .video(let v): videoTrack(v)
            }
        }
        guard rows.map(\.id) != model.tracks.map(\.id) || model.total != rows.count else { return }
        model.tracks = rows
        model.total = rows.count
        model.version += 1
    }

    /// A source's artist page.
    func artistPage(_ ref: SourceRef) async -> Result<CatalogueArtistPage, Failure> {
        let (source, id) = (ref.source, ref.id)
        let page = await store.read { try $0.catalogueArtist(source: source, id: id) }
        if case .success(let p) = page { artistPages[ref.key] = p; VideoShow.shared.remember(p.videos) }
        return page
    }

    /// All of an artist's songs, for Play and Shuffle (a few requests).
    func artistSongs(_ ref: SourceRef) async -> [CatalogueSong]? {
        let (source, id) = (ref.source, ref.id)
        return await store.ask { try $0.catalogueArtistSongs(source: source, id: id) }
    }

    /// The id of the artist or album named `name` on a source: the first whose name is the same
    /// (in any case), else the first found. For a song whose ids are not known here.
    func find(_ kind: String, named name: String, on source: String) async -> String? {
        guard let group = await searchOne(name, source: source) else { return nil }
        let wanted = name.lowercased()
        if kind == "artist" { return (group.artists.first { $0.name.lowercased() == wanted } ?? group.artists.first)?.id }
        return (group.albums.first { $0.title.lowercased() == wanted } ?? group.albums.first)?.id
    }

    // MARK: Search and Home

    /// One source's search, on its own (each group shows when it comes).
    func searchOne(_ query: String, source id: String) async -> CatalogueGroup? {
        await store.load { try $0.catalogueSearchSource(source: id, query: query, page: 0) }
    }

    /// One source's search for Search: its group, or (it could not be asked) a group that says
    /// why, so Search never shows a silent nothing.
    func searchOneOrError(_ query: String, source: CatalogueSource) async -> CatalogueGroup {
        let id = source.id
        // The source asked Needle to wait: it is not asked; its group says so.
        if source.restingSeconds > 0 {
            return CatalogueGroup(source: source, songs: [], albums: [], artists: [], playlists: [], more: false,
                                  error: "\(source.name) asked Needle to wait. Try again in \(source.restingSeconds) s.", videos: [])
        }
        switch await store.read({ try $0.catalogueSearchSource(source: id, query: query, page: 0) }) {
        case .success(let group): return group
        case .failure(let failure):
            return CatalogueGroup(source: source, songs: [], albums: [], artists: [], playlists: [], more: false,
                                  error: failure.message.isEmpty ? "\(source.name) could not search." : failure.message, videos: [])
        }
    }

    /// Each source's home shelves (its first three), at most once a minute. A source that is not
    /// asked (Apple Music signed out) shows none.
    func loadHome(force: Bool = false) async {
        // The core's list now (a source may have come on since the last read).
        await readSources()
        let asked = sources.filter { $0.canHome && mayAsk($0) }
        // Each source's account changes in the key: a sign-in or a sign-out reads Home at once.
        let key = asked.map { "\($0.id):\($0.accountChanges)" }.joined(separator: "|")
        if !force, key == homeFor, let homeAsked, Date().timeIntervalSince(homeAsked) < 60 { return }
        homeAsked = Date()
        homeFor = key
        guard !asked.isEmpty else {
            if !home.isEmpty { home = [] }
            if !homeLines.isEmpty { homeLines = [:] }
            return
        }
        var shelves: [HomeShelf] = []
        var lines: [String: String] = [:]
        var soonest: UInt32?
        for source in asked {
            let id = source.id
            // A failed or resting read keeps that source's last good shelves.
            let kept = home.filter { $0.source.id == id }
            if source.restingSeconds > 0 {
                // The source asked Needle to wait: not asked now; read again when the rest ends.
                lines[id] = "\(source.name) asked Needle to wait. Try again in \(source.restingSeconds) s."
                soonest = min(soonest ?? source.restingSeconds, source.restingSeconds)
                shelves += kept
                continue
            }
            switch await store.read({ try $0.catalogueHome(source: id) }) {
            case .success(let found):
                for shelf in found.prefix(3) where !(shelf.songs.isEmpty && shelf.albums.isEmpty && shelf.artists.isEmpty
                                                    && shelf.playlists.isEmpty && shelf.videos.isEmpty) {
                    shelves.append(HomeShelf(source: source, shelf: shelf))
                }
            case .failure(let failure):
                lines[id] = failure.message.isEmpty ? "\(source.name) could not load its Home." : failure.message
                shelves += kept
            }
        }
        withAnimation(store.motion ? .easeOut(duration: 0.15) : nil) { home = shelves }
        homeLines = lines
        restWake?.cancel()
        restWake = nil
        if let soonest {
            restWake = Task { [weak self] in
                try? await Task.sleep(for: .seconds(Double(soonest) + 1))
                guard let self, !Task.isCancelled else { return }
                self.restWake = nil
                await self.loadHome(force: true)
            }
        }
    }

    /// Each source's line above its shelves on Home: a rest ("asked Needle to wait") or a failed
    /// read (with Try Again beside it), by source id.
    private(set) var homeLines: [String: String] = [:]
    @ObservationIgnored private var restWake: Task<Void, Never>?

    // MARK: Links from a song

    /// Where a click on the artist or album of the song playing goes: the source's page when it
    /// is a source's song that is not in the library; else nil (the library's page).
    func redirect(_ to: Route) -> Route {
        guard let p = store.playback, let id = p.current, !inLibrary.contains(id) else { return to }
        let sourceID = songsByID[id]?.source.id ?? playingSource?.id
        guard let source = sources.first(where: { $0.id == sourceID }) else { return to }
        switch to {
        case .artist(let name) where p.artists.contains { $0.name == name && !$0.id.isEmpty }:
            // One of the song's several artists (each its own link): THAT artist's page on the
            // source, by the id the source gave with the song.
            guard let one = p.artists.first(where: { $0.name == name && !$0.id.isEmpty }) else { return to }
            return .sourceArtist(SourceRef(source.source, id: one.id), name: name)
        case .artist(let name) where name == p.artist || name == p.albumArtist:
            let artistID = p.sourceArtistId.isEmpty ? songsByID[id]?.artistId ?? "" : p.sourceArtistId
            guard !artistID.isEmpty else { return to }
            return .sourceArtist(SourceRef(source.source, id: artistID), name: name)
        case .album(let album, let artist, _) where album == p.album:
            let albumID = p.sourceAlbumId.isEmpty ? songsByID[id]?.albumId ?? "" : p.sourceAlbumId
            guard !albumID.isEmpty else { return to }
            return .sourceAlbum(SourceRef(source.source, id: albumID), title: album, artist: artist)
        default:
            return to
        }
    }

    /// The artist page of a row's artist: the source's for a source's song not in the library.
    func artistRoute(_ track: Track) -> Route {
        guard isSourceOnly(track), let c = sourceSong(track), !c.artistId.isEmpty else { return .artist(track.displayArtist) }
        return .sourceArtist(SourceRef(c.source, id: c.artistId), name: c.artist)
    }

    /// The album page of a row's album: the source's for a source's song not in the library.
    func albumRoute(_ track: Track) -> Route {
        guard isSourceOnly(track), let c = sourceSong(track), !c.albumId.isEmpty else { return track.albumRoute }
        return .sourceAlbum(SourceRef(c.source, id: c.albumId), title: c.album, artist: c.artist)
    }

    // MARK: Marks on tiles

    /// Reads which source songs are in the library (every library change; one call per source).
    func readLibraryIDs() async {
        var found: Set<String> = []
        for id in sources.map(\.id) {
            let rule = "path starts with \"\(SourceIDs.scheme)\(id)/\""
            found.formUnion(await store.load { try $0.searchSongIds(query: rule) } ?? [])
        }
        if found != inLibrary { inLibrary = found }
    }

    /// Where library albums and artists are from (on a library change, at most every 3 s).
    func readIndex() async {
        let ids = sources.map(\.id)
        if ids.isEmpty { if !index.isEmpty { index = SourceIndex() }; return }
        if let at = indexRead, Date().timeIntervalSince(at) < 3 { return }
        indexRead = Date()
        let next = await SourceIndex.read(store, sources: ids)
        if next != index { index = next }
    }

    /// The mark of a library album tile: its source, when all its songs come from one.
    func tileSource(_ album: AlbumSummary) -> SongSource? {
        album.source?.songSource ?? index.of(album)
    }

    func tileSource(_ artist: ArtistSummary) -> SongSource? {
        artist.source?.songSource ?? index.of(artist: artist)
    }

    /// The mark of a row: its catalogue source's.
    func mark(of track: Track) -> SongSource? {
        guard track.streamed else { return nil }
        if let c = songsByID[track.id] { return c.source }
        return catalogueSource(of: track)?.source
    }
}

/// Where a source's album, artist or playlist is, kept on the app's own records (an album tile,
/// an artist tile) and in the routes of its pages.
struct SourceRef: Codable, Hashable {
    var source: String
    var name: String
    var kind: String
    var mark: String?
    /// The item's own id on its source.
    var id: String
    var web = ""
    var release = ""
    var artistID = ""
    var playlist = false

    init(_ s: SongSource, id: String, web: String = "", release: String = "", artistID: String = "", playlist: Bool = false) {
        source = s.id
        name = s.name
        kind = s.kind
        mark = s.mark
        self.id = id
        self.web = web
        self.release = release
        self.artistID = artistID
        self.playlist = playlist
    }

    var songSource: SongSource { SongSource(id: source, name: name, mark: mark, kind: kind) }
    /// "<source>|<id>": the key of its page.
    var key: String { source + "|" + id }
}

/// A source song's own ids, as the core keeps them on a library row (`Track.catalogue`).
struct CatalogueIDs: Codable, Hashable {
    var artistId: String?
    var albumId: String?
    var videoId: String?
    var songId: String?
    var webUrl: String?
    /// A music video's wide picture (the core's `picture`).
    var picture: String? = nil
}

extension Track {
    /// A source's music video kept for a playlist (its item id starts with "video:", the core's
    /// `video::is_video`): its row shows its wide picture and it plays as a video.
    var isVideo: Bool {
        guard path.hasPrefix(SourceIDs.scheme) else { return false }
        let rest = path.dropFirst(SourceIDs.scheme.count)
        guard let slash = rest.firstIndex(of: "/") else { return false }
        return rest[rest.index(after: slash)...].hasPrefix("video:")
    }
}

extension Route {
    /// The source item a page shows, for a source's album, artist or playlist.
    var sourceRef: SourceRef? {
        switch self {
        case .sourceAlbum(let ref, _, _), .sourceArtist(let ref, _), .sourcePlaylist(let ref, _): ref
        default: nil
        }
    }

    /// An album's page: the library's or a source's.
    var isAlbumPage: Bool {
        switch self {
        case .album, .sourceAlbum: true
        default: false
        }
    }
}

extension ArtistSummary {
    /// The artist's page: the library's, or the source's for a source's artist.
    var route: Route { source.map { .sourceArtist($0, name: name) } ?? .artist(name) }
}

extension SourceIDs {
    /// The service's id of a source song's path (`source://<source>/<id>`), decoded.
    static func item(of path: String, source: String) -> String? {
        let prefix = scheme + source + "/"
        guard path.hasPrefix(prefix) else { return nil }
        return String(path.dropFirst(prefix.count)).removingPercentEncoding
    }
}

/// Where each library album and artist is from, when every one of its songs comes from one
/// catalogue source (worked out here from the library's streamed songs; the core's summaries do
/// not say). As `marks.rs`'s `SourceIndex`.
struct SourceIndex: Equatable {
    /// (album, its artist) in lower case: the source and how many of its songs come from it.
    var albums: [String: (SongSource, Int)] = [:]
    var artists: [String: (SongSource, Int)] = [:]

    var isEmpty: Bool { albums.isEmpty && artists.isEmpty }

    static func == (a: SourceIndex, b: SourceIndex) -> Bool {
        a.albums.mapValues(\.1) == b.albums.mapValues(\.1) && a.artists.mapValues(\.1) == b.artists.mapValues(\.1)
            && a.albums.mapValues(\.0.id) == b.albums.mapValues(\.0.id)
    }

    static func read(_ store: Store, sources: [String]) async -> SourceIndex {
        var index = SourceIndex()
        for id in sources {
            let rule = "path starts with \"\(SourceIDs.scheme)\(id)/\""
            var offset: UInt32 = 0
            while true {
                let at = offset
                let page = await store.load { try $0.searchSongsPage(query: rule, offset: at, size: 1000) } ?? []
                for song in page {
                    guard let source = song.source else { continue }
                    let album = song.album.lowercased() + "\u{1}" + song.artist.lowercased()
                    index.albums[album] = (source, (index.albums[album]?.1 ?? 0) + 1)
                    let artist = song.artist.lowercased()
                    index.artists[artist] = (source, (index.artists[artist]?.1 ?? 0) + 1)
                }
                if page.count < 1000 { break }
                offset += 1000
            }
        }
        return index
    }

    /// The source of a library album, when all its songs are from it.
    func of(_ album: AlbumSummary) -> SongSource? {
        guard let (source, n) = albums[album.album.lowercased() + "\u{1}" + album.artist.lowercased()], n >= album.tracks, album.tracks > 0 else { return nil }
        return source
    }

    func of(artist: ArtistSummary) -> SongSource? {
        guard let (source, n) = artists[artist.name.lowercased()], n >= artist.tracks, artist.tracks > 0 else { return nil }
        return source
    }
}
