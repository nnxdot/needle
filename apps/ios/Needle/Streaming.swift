import Foundation
import SwiftUI
import UIKit

/// Catalogue sources in the app (Apple Music, and plugins that are catalogues), copied from
/// what the Windows app does (`catalogue_ui.rs`) in the iPhone's own parts: a source's songs are
/// the app's song rows, its albums the app's album tiles and page, its artists the artist page,
/// its playlists the playlist page. No source has a place of its own (DESIGN part 9): its music
/// is in the library and on Home, and what the listener does not have yet comes through Search.
///
/// A source's item is shown as the app's own record: a song as a `Song` (with the id the core
/// gives it, so the playing row lights), an album as an `Album` whose key starts "source:", a
/// playlist as a `Playlist` whose id starts "source:". What the source said is kept here, by
/// that id, for the menus, the pages and the links.
@MainActor @Observable
final class Streaming {
    @ObservationIgnored unowned let store: Store
    let apple: AppleMusicLink
    /// The catalogue sources that are on, as the core lists them (built-in ones first).
    private(set) var sources: [CatalogueSource] = []
    /// Where each library album and artist is from, when all its songs are from one source.
    private(set) var index = SourceIndex()
    /// Home's shelves from the sources, at its end.
    private(set) var home: [HomeShelf] = []
    /// A source whose Home could not be read at the last ask: its plain line (with Try again).
    private(set) var homeProblems: [String: String] = [:]
    /// A reload after a source's rest, waiting (one at a time).
    @ObservationIgnored private var afterRest: Task<Void, Never>?
    /// A source's Home is being asked (Home keeps "No music yet" away until it answers).
    private(set) var homeLoading = false
    @ObservationIgnored private var homeAsked: Date?
    /// The reads after a plugin change or the start (see `settle`).
    @ObservationIgnored private var settling: Task<Void, Never>?
    @ObservationIgnored private var homeFor = ""
    @ObservationIgnored private var songsByID: [String: CatalogueSong] = [:]
    @ObservationIgnored private var albumsByKey: [String: CatalogueAlbum] = [:]
    @ObservationIgnored private var playlistsByID: [String: CataloguePlaylist] = [:]
    /// Pages answered this session: opened a second time, a page fills at once and asks again.
    @ObservationIgnored var albumPages: [String: CatalogueAlbumPage] = [:]
    @ObservationIgnored var artistPages: [String: CatalogueArtistPage] = [:]
    @ObservationIgnored var playlistPages: [String: CataloguePlaylistPage] = [:]

    #if DEBUG
    /// Test builds: made-up Apple Music answers, signed in (see `StreamingTest`).
    @ObservationIgnored var fake: StreamingFake?
    #endif

    struct HomeShelf: Identifiable {
        let source: CatalogueSource
        let shelf: CatalogueShelf
        var id: String { source.id + "|" + shelf.title }
    }

    init(store: Store) {
        self.store = store
        apple = AppleMusicLink(store: store, pass: AppleMusicPass())
    }

    /// At start: the device's memory for the plugins' heavy work, Apple Music's source and
    /// player, the sources that are on.
    func start() {
        let core = store.core
        WebSignIns.shared.store = store
        core.setDeviceMemory(bytes: ProcessInfo.processInfo.physicalMemory)
        #if DEBUG
        if let fake = StreamingFake.fromLaunch(self) {
            self.fake = fake
            fake.start(core)
        } else {
            apple.start(core)
        }
        #else
        apple.start(core)
        #endif
        refresh()
        // The core's plugin thread loads the plugins a moment after the start: read until it
        // has published them (or 10 s), whatever it takes.
        settleLater()
    }

    /// The sources again (a plugin turned on or off, a sign-in), and the tiles' marks.
    func refresh() {
        Task {
            await readSources()
            apple.refresh()
            await readLibraryIDs()
            await readIndex()
        }
    }

    /// The sources as the core has them now (it reads memory: cheap). Read before each search
    /// and when Home or Search shows, so no fixed wait decides what is asked. True when the
    /// list changed.
    @discardableResult
    func readSources() async -> Bool {
        let list = await store.load { $0.catalogueSources() } ?? []
        guard list != sources else { return false }
        // An account changed (a sign-in, a sign-out, a session that ended): every page of that
        // source is old; the library's lists (the account's playlists) are read again at once.
        let accountChanged = list.contains { now in sources.first { $0.id == now.id }.map { $0.accountChanges != now.accountChanges } ?? false }
        sources = list
        if accountChanged { store.libraryChanged() }
        return true
    }

    /// Each source's account changes: in the keys of what a source's answers fill (Home, Search),
    /// so a sign-in or a sign-out loads them again at once (SIGNIN-APPS.md step 6).
    var accountsKey: String { sources.map { "\($0.id):\($0.accountChanges)" }.joined(separator: ",") }

    /// After a plugin is added, turned on or off, or updated, and at the start: the core's plugin
    /// thread loads it and publishes its source later, however long that takes. The list is
    /// read every 0.5 s until it agrees (the plugin `id` among the sources when `on` is true,
    /// gone when false) or 10 s have passed; with no plugin named, for the whole 10 s. Home and
    /// Search read it again when they show, so a later publish still counts.
    func settle(plugin id: String? = nil, on: Bool? = nil) async {
        let began = Date()
        while !Task.isCancelled, Date().timeIntervalSince(began) < 10 {
            if await readSources() {
                apple.refresh()
                await readIndex()
            }
            if let id, let on, sources.contains(where: { $0.id == id }) == on { return }
            try? await Task.sleep(for: .milliseconds(500))
        }
    }

    /// `settle` in its own task (the newest one counts).
    func settleLater(plugin id: String? = nil, on: Bool? = nil) {
        settling?.cancel()
        settling = Task { await settle(plugin: id, on: on) }
    }

    // MARK: Which sources may be asked

    /// Apple Music is asked anything (Search, Home, its pass) only while the listener is
    /// signed in. A plugin source is asked while it is on.
    func mayAsk(_ source: CatalogueSource) -> Bool {
        guard source.builtIn && source.id == AppleMusicLink.player else { return true }
        #if DEBUG
        if fake != nil { return true }
        #endif
        return apple.signedIn
    }

    /// The sources Search asks.
    var searching: [CatalogueSource] { sources.filter { $0.canSearch && mayAsk($0) } }

    /// Whether a source's songs only stream (no Keep, no Save): the core's flag for it. A source
    /// that is off is taken as stream-only (its songs stay so in the core too).
    func streamOnly(_ source: SongSource?) -> Bool {
        guard let source, SourceMark.isCatalogue(source) else { return false }
        return sources.first { $0.id == source.id }?.streamOnly ?? true
    }

    /// The song may be kept on this device and saved as a file: a server's song, or a
    /// catalogue song whose source allows it.
    func mayKeep(_ song: Song) -> Bool {
        if let abilities = song.abilities { return abilities.keep }
        return song.fromServer && !streamOnly(song.source)
    }

    // MARK: A source's items as the app's own

    /// A source's song as a row: the core's id for it (its library id when it is added).
    func song(_ c: CatalogueSong) -> Song {
        let id = c.libraryId ?? SourceIDs.trackID(source: c.source.id, id: c.id) ?? ("source:" + c.key)
        songsByID[id] = c
        return Song(id: id, title: c.title, artist: c.artist, album: c.album, duration: c.duration, trackNumber: c.track,
                    // A signed-in source's liked song starts as a favorite (the account's heart).
                    format: c.format, artwork: c.cover.isEmpty ? nil : c.cover, rating: c.liked == true ? 5 : 0, quality: "", source: c.source,
                    abilities: nil, isVideo: false, webUrl: c.webUrl, shownTitle: "", sourceItemId: c.id,
                    sourceArtistId: c.artistId, sourceAlbumId: c.albumId)
    }

    func songs(_ list: [CatalogueSong]) -> [Song] { list.map(song) }

    /// What a source said of a song shown as a row (none for the library's own rows).
    func catalogueSong(_ id: String) -> CatalogueSong? { songsByID[id] }

    /// A source's song that is not in the library (its menu is the source's: Add to library).
    func isSourceOnly(_ song: Song) -> Bool {
        // The core's own list of the sources' rows in the library (read at each library change).
        guard SourceMark.isCatalogue(song.source) && song.fromServer else { return false }
        return !inLibrary.contains(song.id)
    }

    /// The source's record of a song not in the library, for its menu: what a list said, else
    /// made from the core's fields on the song.
    func sourceSong(_ song: Song) -> CatalogueSong? {
        guard isSourceOnly(song), let source = song.source else { return nil }
        if let c = songsByID[song.id] { return c }
        let made = CatalogueSong(key: source.id + ":" + song.sourceItemId, source: source, id: song.sourceItemId, title: song.title,
                                 artist: song.artist, artistId: song.sourceArtistId, album: song.album, albumId: song.sourceAlbumId,
                                 duration: song.duration, cover: song.coverUrl, year: 0, track: song.trackNumber, disc: 0,
                                 format: song.format, explicit: false, libraryId: nil, webUrl: song.webUrl)
        songsByID[song.id] = made
        return made
    }

    /// The source has a radio from a song (Apple Music has none in Needle).
    func hasRadio(_ source: SongSource?) -> Bool {
        sources.first { $0.id == source?.id }?.canRadio == true
    }

    /// Not out yet: greyed, a press starts nothing, Play and Shuffle leave it out.
    func notOut(_ song: Song) -> Bool { songsByID[song.id]?.playable == false }

    static let albumPrefix = "source:"

    func album(_ a: CatalogueAlbum) -> Album {
        let key = Self.albumPrefix + a.key
        albumsByKey[key] = a
        return Album(key: key, title: a.title, artist: a.artist, year: a.year, songs: UInt32(max(0, a.count)), duration: 0,
                     artwork: a.cover.isEmpty ? nil : a.cover, addedAt: 0)
    }

    /// What a source said of an album shown as a tile.
    func catalogueAlbum(_ album: Album) -> CatalogueAlbum? { albumsByKey[album.key] }
    func albums(_ key: String) -> CatalogueAlbum? { albumsByKey[key] }

    static func isSourceAlbum(_ album: Album) -> Bool { album.key.hasPrefix(albumPrefix) }

    func playlist(_ p: CataloguePlaylist) -> Playlist {
        let id = Self.albumPrefix + p.key
        playlistsByID[id] = p
        return Playlist(id: id, name: p.title, description: p.owner, smart: false, artwork: p.cover.isEmpty ? nil : p.cover,
                        songs: UInt32(max(0, p.count)), mosaic: [], picture: nil, server: true, readOnly: true, source: p.source,
                        canRename: false, canReorder: false, canRemoveSongs: false, canDelete: false, canAddSongs: false)
    }

    func cataloguePlaylist(_ playlist: Playlist) -> CataloguePlaylist? { playlistsByID[playlist.id] }

    static func isSourcePlaylist(_ playlist: Playlist) -> Bool { playlist.id.hasPrefix(albumPrefix) }

    /// "Single", "EP", "Compilation" for a source's album (an album says none).
    static func releaseLabel(_ release: String) -> String? {
        switch release {
        case "single": "Single"
        case "ep": "EP"
        case "compilation": "Compilation"
        default: nil
        }
    }

    /// An album tile's second line: "Single · 2024", "EP", or its artist.
    func tileLine(_ album: Album) -> String? {
        guard let a = albumsByKey[album.key], let label = Self.releaseLabel(a.release) else { return nil }
        return a.year > 0 ? "\(label) · \(a.year)" : label
    }

    // MARK: Playing and adding

    /// Plays a source's songs from the one pressed: those not out yet are left out, and a press
    /// on one of them starts none.
    func play(_ list: [CatalogueSong], from start: Int, shuffled: Bool = false) {
        guard list.indices.contains(start) || shuffled else { return }
        if !shuffled, !list[start].playable { return }
        var playable = list.filter(\.playable)
        guard !playable.isEmpty else { return }
        var at = shuffled ? 0 : playable.firstIndex { $0.key == list[start].key } ?? 0
        if shuffled { playable.shuffle(); at = 0 }
        list.forEach { _ = song($0) }
        let (songs, index) = (playable, UInt32(at))
        store.activateAudioUnlessOutside(playable[at])
        store.run { $0.playCatalogueSongs(songs: songs, start: index) }
        store.played()
    }

    /// "Play next" (`next`) or "Add to queue" for a source's songs, in the library or not. With
    /// nothing playing they start to play (the core's rule). The words are the Windows app's.
    func queue(_ list: [CatalogueSong], next: Bool) {
        let songs = list.filter(\.playable)
        guard !songs.isEmpty else { return }
        list.forEach { _ = song($0) }
        Task {
            let n = Int(await store.load { $0.queueCatalogueSongs(songs: songs, next: next) } ?? 0)
            guard n > 0 else { return }
            store.message = next ? (n == 1 ? "Playing next." : "\(n) tracks play next.")
                : (n == 1 ? "Added to the queue." : "Added \(n) tracks to the queue.")
        }
    }

    /// "Add to library": the songs become library songs (rows keep their source).
    func add(_ list: [CatalogueSong]) {
        guard !list.isEmpty else { return }
        Task {
            if let ids = await store.ask({ try $0.catalogueAddToLibrary(songs: list) }) {
                store.message = ids.count == 1 ? "Added 1 song to your library." : "Added \(ids.count) songs to your library."
                for (song, id) in zip(list, ids) {
                    var added = song
                    added.libraryId = id
                    songsByID[id] = added
                }
                store.libraryChanged()
            }
        }
    }

    /// "Open in <source>": the words, and the page, when the source gave one (https only).
    static func openIn(_ sourceName: String, _ url: String) -> (String, URL)? {
        guard url.hasPrefix("https://"), let link = URL(string: url), link.host?.contains(".") == true else { return nil }
        return ("Open in \(sourceName)", link)
    }

    // MARK: Search

    /// One search of the sources, for `query`: the core's groups for those that may be asked,
    /// in the core's order. (The bridge asks every source in one call; each group comes back
    /// with the rest.)
    func search(_ query: String, among ids: Set<String>) async -> [CatalogueGroup] {
        #if DEBUG
        if let fake, let id = ids.first(where: fake.answers), let info = sources.first(where: { $0.id == id }) {
            var groups = [await fake.search(query, source: info)]
            let rest = ids.subtracting([id])
            if !rest.isEmpty { groups += await search(query, among: rest) }
            return groups
        }
        #endif
        var groups: [CatalogueGroup] = []
        await withTaskGroup(of: CatalogueGroup?.self) { all in
            for id in ids { all.addTask { [store] in await store.load { try $0.catalogueSearchSource(source: id, query: query, page: 0) } } }
            for await group in all { if let group { groups.append(group) } }
        }
        // In the core's order of sources.
        let order = sources.map(\.id)
        return groups.sorted { (order.firstIndex(of: $0.source.id) ?? 99) < (order.firstIndex(of: $1.source.id) ?? 99) }
    }

    /// One source's search, on its own (each group shows when it comes).
    func searchOne(_ query: String, source id: String) async -> CatalogueGroup? {
        #if DEBUG
        if let fake, fake.answers(id), let info = sources.first(where: { $0.id == id }) { return await fake.search(query, source: info) }
        #endif
        // A source that could not be asked says so in its group, never a silent nothing.
        switch await store.attempt({ try $0.catalogueSearchSource(source: id, query: query, page: 0) }) {
        case .success(let group):
            return group
        case .failure(let problem):
            guard let info = sources.first(where: { $0.id == id }) else { return nil }
            return CatalogueGroup(source: info, songs: [], albums: [], artists: [], playlists: [], more: false, error: problem.words, videos: [])
        }
    }

    // MARK: Home

    /// Each source's home shelves (its recently played and its first picks), at most once a
    /// minute. A source that is not asked (Apple Music signed out) shows none.
    func loadHome() async {
        let asked = searchingHome
        // The account's changes are in the key: a sign-in or a sign-out asks again at once, not
        // a minute later.
        let key = asked.map { "\($0.id):\($0.accountChanges)" }.joined(separator: "|")
        if key == homeFor, let homeAsked, Date().timeIntervalSince(homeAsked) < 60 { return }
        homeAsked = Date()
        homeFor = key
        guard !asked.isEmpty else { if !home.isEmpty { home = [] }; return }
        homeLoading = true
        defer { homeLoading = false }
        var shelves: [HomeShelf] = []
        var answered = false
        var problems: [String: String] = [:]
        defer {
            // No source answered (its plugin not loaded yet, no network): asked again the next
            // time Home shows, not a minute later.
            if !answered { homeAsked = nil }
        }
        for source in asked {
            let id = source.id
            // Resting (the source asked Needle to wait): not asked now; its last good shelves stay,
            // and Home asks again by itself when the rest ends.
            if source.restingSeconds > 0 {
                shelves += home.filter { $0.source.id == id }
                askAfterRest(source.restingSeconds)
                continue
            }
            var found: [CatalogueShelf]?
            #if DEBUG
            if let fake, fake.answers(id) { found = await fake.home(id) }
            #endif
            if found == nil {
                switch await store.attempt({ try $0.catalogueHome(source: id) }) {
                case .success(let read): found = read
                case .failure(let problem): problems[id] = problem.words
                }
            }
            guard let found else {
                // A failed reload keeps the last good shelves (never the empty welcome).
                shelves += home.filter { $0.source.id == id }
                continue
            }
            answered = true
            for shelf in found.prefix(3) where !(shelf.songs.isEmpty && shelf.albums.isEmpty && shelf.artists.isEmpty && shelf.playlists.isEmpty) {
                shelves.append(HomeShelf(source: source, shelf: shelf))
            }
        }
        if problems != homeProblems { homeProblems = problems }
        withFade(.easeOut(duration: 0.15)) { home = shelves }
    }

    /// Home asks the sources again a moment after a rest ends (the sources read again first).
    private func askAfterRest(_ seconds: UInt32) {
        guard afterRest == nil else { return }
        afterRest = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Double(seconds) + 1))
            guard let self, !Task.isCancelled else { return }
            self.afterRest = nil
            await self.readSources()
            self.homeAsked = nil
            await self.loadHome()
        }
    }

    /// "Try again" on Home: the sources' shelves asked again now.
    func retryHome() {
        homeAsked = nil
        Task { await loadHome() }
    }

    private var searchingHome: [CatalogueSource] { sources.filter { $0.canHome && mayAsk($0) } }

    /// The sources whose shelves Home shows (on, with a Home): while any is on, Home never falls
    /// back to the empty-library welcome.
    var homeSources: [CatalogueSource] { searchingHome }

    /// A source's music video as a list row (a playlist's own order): it plays as a video item.
    func videoSong(_ v: CatalogueVideo) -> Song {
        Song(id: "video:" + v.key, title: v.title, artist: v.artist, album: "", duration: v.duration, trackNumber: 0,
             format: "", artwork: v.cover.isEmpty ? nil : v.cover, rating: 0, quality: "", source: v.source,
             abilities: nil, isVideo: true, webUrl: v.webUrl, shownTitle: "", sourceItemId: v.id,
             sourceArtistId: v.artistId, sourceAlbumId: "")
    }

    // MARK: Pages

    /// A source's album, artist or playlist page, asked of its source.
    func albumPage(_ source: String, _ id: String) async -> Result<CatalogueAlbumPage, Store.Problem> {
        #if DEBUG
        if let fake, fake.answers(source) { return await fake.album(id) }
        #endif
        return await store.attempt { try $0.catalogueAlbum(source: source, id: id) }
    }

    func artistPage(_ source: String, _ id: String) async -> Result<CatalogueArtistPage, Store.Problem> {
        #if DEBUG
        if let fake, fake.answers(source) { return await fake.artist(id) }
        #endif
        return await store.attempt { try $0.catalogueArtist(source: source, id: id) }
    }

    func playlistPage(_ source: String, _ id: String) async -> Result<CataloguePlaylistPage, Store.Problem> {
        #if DEBUG
        if let fake, fake.answers(source) { return await fake.playlist(id) }
        #endif
        return await store.attempt { try $0.cataloguePlaylist(source: source, id: id, page: 0) }
    }

    /// All of an artist's songs, for Play and Shuffle (a few requests).
    func artistSongs(_ source: String, _ id: String) async -> Result<[CatalogueSong], Store.Problem> {
        #if DEBUG
        if let fake, fake.answers(source) { return await fake.artistSongs(id) }
        #endif
        return await store.attempt { try $0.catalogueArtistSongs(source: source, id: id) }
    }

    /// The id of the artist or album named `name` on a source: the first whose name is the
    /// same (in any case), else the first found. For a song whose ids are not known here.
    func find(_ kind: String, named name: String, on source: String) async -> String? {
        let groups = await search(name, among: [source])
        let wanted = name.lowercased()
        guard let group = groups.first else { return nil }
        if kind == "artist" {
            return (group.artists.first { $0.name.lowercased() == wanted } ?? group.artists.first)?.id
        }
        return (group.albums.first { $0.title.lowercased() == wanted } ?? group.albums.first)?.id
    }

    // MARK: Links from a song

    /// The source of a song that is not in the library: its artist and album open the
    /// source's pages. A song in the library, a file, or a server's song goes to the library's.
    func outsideSource(_ song: Song) async -> SongSource? {
        guard let source = song.source, SourceMark.isCatalogue(source), song.fromServer else { return nil }
        return inLibrary.contains(song.id) ? nil : source
    }

    /// The song's ids on its source (artist, album): the core's fields on the song, what a list
    /// said of it, else (an older library row) one `catalogue_song` request, made only now that
    /// a link was pressed. Empty when none is known: the page then finds it by name.
    private func sourceIDs(_ song: Song, _ source: SongSource) async -> (artist: String, album: String) {
        var artist = song.sourceArtistId, album = song.sourceAlbumId
        if let c = songsByID[song.id] {
            if artist.isEmpty { artist = c.artistId }
            if album.isEmpty { album = c.albumId }
        }
        if artist.isEmpty || album.isEmpty, !song.sourceItemId.isEmpty, !song.sourceItemId.hasPrefix("video:"),
           sources.first(where: { $0.id == source.id })?.canSong == true {
            let (s, id) = (source.id, song.sourceItemId)
            if let found = await store.load({ try $0.catalogueSong(source: s, id: id) }) {
                if artist.isEmpty { artist = found.artistId }
                if album.isEmpty { album = found.albumId }
            }
        }
        return (artist, album)
    }

    /// Where a press on a song's artist goes.
    func artistRoute(_ song: Song) async -> Route? {
        guard !isPlaceholderArtist(song.artist) else { return nil }
        guard let source = await outsideSource(song) else { return .artist(song.artist) }
        var id = await sourceIDs(song, source).artist
        if id.isEmpty { id = await find("artist", named: song.artist, on: source.id) ?? "" }
        return .sourceArtist(source.id, id, song.artist)
    }

    /// Where one of a song's several artists opens (PORT-1123 A10, the core's list): a source's
    /// artist page by its id, else the library's artist page by its name.
    func route(of artist: SongArtist, in song: Song) -> Route {
        if !artist.id.isEmpty, let source = song.source, SourceMark.isCatalogue(source) {
            return .sourceArtist(source.id, artist.id, artist.name)
        }
        return .artist(artist.name)
    }

    /// How a joined artist name counts: "one", "separate", or "" (Needle decides). The lists
    /// are read again after it.
    func setCredit(_ name: String, _ choice: String) {
        let message = switch choice {
        case "one": "\(name) counts as one artist."
        case "separate": "\(name) counts as separate artists."
        default: "Needle decides how \(name) counts."
        }
        Task {
            guard await store.ask({ try $0.setArtistCreditChoice(name: name, choice: choice) }) != nil else { return }
            store.message = message
            store.libraryChanged()
        }
    }

    /// Whether a name reads as several joined ("A, B & C"), only to offer "Split into separate
    /// artists" (the split itself is the core's).
    static func looksJoined(_ name: String) -> Bool {
        [", ", " & ", " and ", " x ", " X ", " + "].contains { name.contains($0) }
    }

    /// Where a press on a song's album goes.
    func albumRoute(_ song: Song) async -> Route {
        guard let source = await outsideSource(song) else { return .albumOf(song.id) }
        let ids = await sourceIDs(song, source)
        var id = ids.album
        if id.isEmpty { id = await find("album", named: song.album, on: source.id) ?? "" }
        let made = CatalogueAlbum(key: source.id + ":" + id, source: source, id: id, title: song.album, artist: song.artist,
                                  artistId: ids.artist, cover: song.artwork ?? "", year: 0, count: 0,
                                  webUrl: "", release: "")
        return .album(album(made))
    }

    // MARK: Marks on tiles

    /// Read where library albums and artists are from (on a library change, at most every 3 s).
    @ObservationIgnored private var indexRead: Date?

    /// The ids of the catalogue sources' songs that are in the library (the core's word).
    private(set) var inLibrary: Set<String> = []

    /// Reads them again (every library change; one quick call per source).
    func readLibraryIDs() async {
        let ids = sources.map(\.id)
        var found: Set<String> = []
        for id in ids {
            let rule = "path starts with \"\(SourceIDs.scheme)\(id)/\""
            found.formUnion(await store.load { try $0.searchSongIds(query: rule) } ?? [])
        }
        if found != inLibrary { inLibrary = found }
    }

    func readIndex() async {
        // Only sources with a catalogue mark tiles; a music server's tiles stay as they were.
        let ids = sources.map(\.id)
        if ids.isEmpty { if !index.isEmpty { index = SourceIndex() }; return }
        if let at = indexRead, Date().timeIntervalSince(at) < 3 { return }
        indexRead = Date()
        let next = await Task.detached { [store] in await SourceIndex.read(store, sources: ids) }.value
        if next != index { index = next }
    }
}

/// Where each library album and artist is from, when every one of its songs comes from one
/// catalogue source (worked out here from the library's streamed songs; the core's summaries
/// do not say). As `marks.rs`'s `SourceIndex`.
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
    func of(_ album: Album) -> SongSource? {
        guard let (artist, title) = Self.parts(album.key),
              let (source, n) = albums[title.lowercased() + "\u{1}" + artist.lowercased()], n >= Int(album.songs) else { return nil }
        return source
    }

    func of(artist: Artist) -> SongSource? {
        guard let (source, n) = artists[artist.name.lowercased()], n >= Int(artist.songs) else { return nil }
        return source
    }

    /// An album key's artist and title (the core's key is the JSON `[artist, album]`).
    static func parts(_ key: String) -> (String, String)? {
        guard let data = key.data(using: .utf8), let list = try? JSONSerialization.jsonObject(with: data) as? [String], list.count == 2 else { return nil }
        return (list[0], list[1])
    }
}

extension Song {
    /// The title shown: the core's `shown_title` when it gives one (a video of a song shows its
    /// song's title), else the title.
    var shown: String { shownTitle.isEmpty ? title : shownTitle }
}

extension Song {
    /// The one small-cover rule (mini player, player, lock screen, queue, history, widgets):
    /// its picture file when it has one, else its source's cover link as it is (a source's song
    /// not in the library), else nil (the letter tile).
    var cover: String? { artwork ?? (coverUrl.isEmpty ? nil : coverUrl) }
}

extension Streaming {
    /// The words when a heart or stars on a source's song were not kept (the song is not in the
    /// library: the core keeps nothing for it yet).
    static let heartNotKept = "Add the song to your library to keep its heart."
    static let starsNotKept = "Add the song to your library to keep its stars."

    /// A heart pressed: the core's refusal first (taking a heart off an Apple Music song: "… Do
    /// this in Apple Music."), then the press, then the heart read back. Gives the heart as it is
    /// now, or nil when the press failed.
    func toggleHeart(_ song: Song, wasOn: Bool) async -> Bool? {
        let id = song.id
        if wasOn, let line = await store.load({ $0.songRefusal(id: id, change: "remove_favourite") }) ?? nil {
            store.message = line
            return true
        }
        guard await store.ask({ try $0.toggleFavorite(id: id) }) != nil else { return nil }
        let now = await store.load { $0.isFavorite(id: id) } ?? false
        if !wasOn, !now { store.message = Self.heartNotKept }
        store.ratingsChanged()
        return now
    }

    /// Stars given: read back; not kept for a song not in the library: said so.
    func rate(_ song: Song, stars: Int) async -> Int {
        let id = song.id
        _ = await store.ask { try $0.rate(id: id, stars: UInt8(stars)) }
        let now = Int(await store.load { $0.rating(id: id) } ?? 0)
        if stars > 0, now == 0 { store.message = Self.starsNotKept }
        store.ratingsChanged()
        return now
    }
}
