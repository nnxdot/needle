import SwiftUI

/// A source's artist in the app's own artist page, and the parts a library artist gets from a
/// source ("More from <source>", DESIGN part 10). Not shown without the owner's word: the
/// source's description, banner, related artists, playlists, "featured on", subscribers.
@MainActor @Observable
final class SourceArtistData {
    /// The source's artist page (a source's artist).
    private(set) var page: CatalogueArtistPage?
    /// The source's sentence when the page failed.
    private(set) var failed: String?
    /// A library artist: what its source has that the library does not.
    private(set) var more: More?

    struct More {
        let source: SongSource
        let ref: SourceRef
        let songs: [CatalogueSong]
        let albums: [CatalogueAlbum]
    }

    private var streaming: Streaming { .shared }

    /// A source's artist: its page (at once when this run has it), asked again.
    func load(_ ref: SourceRef) async {
        if let known = streaming.artistPages[ref.key] { page = known }
        switch await streaming.artistPage(ref) {
        case .success(let p): page = p; failed = nil
        case .failure(let f): if page == nil { failed = f.message }
        }
    }

    /// The top songs, as the app's song records (the core's ids: the playing row lights).
    var top: [Song] { (page?.songs ?? []).map(streaming.song) }
    var albums: [AlbumSummary] { (page?.albums ?? []).map(streaming.album) }

    /// A library artist with songs from a catalogue source: that source's songs and albums that
    /// are not in the library (one artist page request; the artist's id from a library row, else
    /// one search by name).
    func loadMore(name: String, library albums: [AlbumSummary]) async {
        guard !streaming.sources.isEmpty, !name.isEmpty else { more = nil; return }
        let store = Store.shared
        let rule = "(\(Route.artist(name).base)) and path starts with \"\(SourceIDs.scheme)\""
        let rows = await store.load { try $0.searchSongsPage(query: rule, offset: 0, size: 40) } ?? []
        guard let row = rows.first(where: { SourceMark.isCatalogue($0.source) }), let source = row.source,
              let info = streaming.sources.first(where: { $0.id == source.id }), info.canArtist, streaming.mayAsk(info) else { more = nil; return }
        var artistID = row.sourceArtistId
        if artistID.isEmpty, let track = JSON.decode(Track.self, await store.load({ try $0.trackJson(id: row.id) }) ?? nil) {
            artistID = track.catalogue?.artistId ?? ""
        }
        if artistID.isEmpty { artistID = await streaming.find("artist", named: name, on: source.id) ?? "" }
        guard !artistID.isEmpty else { more = nil; return }
        let ref = SourceRef(source, id: artistID)
        guard case .success(let p) = await streaming.artistPage(ref) else { return }
        let have = Set(albums.map { $0.album.lowercased() })
        let songs = p.songs.filter { $0.libraryId == nil && $0.playable }
        let missing = (p.albums + p.singles).filter { !have.contains($0.title.lowercased()) }
        more = songs.isEmpty && missing.isEmpty ? nil : More(source: source, ref: ref, songs: songs, albums: missing)
    }
}

/// The source's parts under an artist page's albums: Singles and EPs, Videos, Appears On (a
/// source's artist), or "More from <source>" (a library artist).
struct SourceArtistShelves: View {
    private var store: Store { .shared }
    let data: SourceArtistData
    let name: String

    var body: some View {
        let streaming = Streaming.shared
        if let page = data.page {
            if !page.singles.isEmpty { grid("Singles and EPs", page.singles.map(streaming.album), place: "singles") }
            if !page.videos.isEmpty, VideoShow.shared.offered {
                VStack(alignment: .leading, spacing: 12) {
                    Text("Videos").font(.needle(.title3).weight(.semibold))
                    PagedRow(tile: VideoTile.width, spacing: 18, middle: VideoTile.width * 9 / 32) {
                        HStack(alignment: .top, spacing: 18) {
                            ForEach(Array(page.videos.enumerated()), id: \.element.key) { i, _ in VideoTile(videos: page.videos, index: i) }
                        }
                        .padding(.horizontal, 2).padding(.bottom, 6)
                    }
                }
            }
            if !page.appearsOn.isEmpty { grid("Appears On", page.appearsOn.map(streaming.album), place: "appears") }
        } else if let failed = data.failed {
            VStack(alignment: .leading, spacing: 8) {
                Text(failed).foregroundStyle(store.colors.ink2)
            }
        }
        if let more = data.more {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .firstTextBaseline, spacing: 7) {
                    SourceMark(source: more.source, size: 13).foregroundStyle(store.colors.ink2)
                    Text("More from \(more.source.name)").font(.needle(.title3).weight(.semibold))
                    Spacer()
                    if !more.songs.isEmpty {
                        Button { streaming.add(more.songs) } label: { Label("Add to Library", systemImage: "plus") }
                            .glassButton()
                            .tint(store.isPaged ? store.colors.ink : store.colors.accent)
                    }
                }
                if !more.songs.isEmpty {
                    let rows = streaming.tracks(Array(more.songs.prefix(8)))
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 280), spacing: 18)], alignment: .leading, spacing: 2) {
                        ForEach(Array(rows.enumerated()), id: \.element.id) { i, track in
                            SearchSongRow(track: track, title: AttributedString(track.title), detail: track.album) {
                                streaming.play(Array(more.songs.prefix(8)), from: i)
                            }
                        }
                    }
                }
                if !more.albums.isEmpty {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22, alignment: .top)], spacing: 26) {
                        ForEach(more.albums.map(streaming.album)) { AlbumTile(album: $0, side: 172, place: "more") }
                    }
                }
            }
        }
    }

    private func grid(_ title: String, _ albums: [AlbumSummary], place: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(title).font(.needle(.title3).weight(.semibold))
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22, alignment: .top)], spacing: 26) {
                ForEach(albums) { AlbumTile(album: $0, side: 172, place: place) }
            }
        }
    }
}

extension Streaming {
    /// A source's song as the app's song record (as some pages list songs), under the core's id.
    func song(_ c: CatalogueSong) -> Song {
        let t = track(c)
        return Song(id: t.id, title: c.title, artist: c.artist, album: c.album, duration: c.duration, trackNumber: c.track,
                    format: c.format, artwork: c.cover.isEmpty ? nil : c.cover, rating: 0, quality: "", source: c.source,
                    abilities: nil, isVideo: false, webUrl: c.webUrl, shownTitle: "", sourceItemId: c.id,
                    sourceArtistId: c.artistId, sourceAlbumId: c.albumId)
    }

    /// A source item's songs (an album's, a playlist's, all of an artist's), asked of its source.
    func songs(of route: Route) async -> [CatalogueSong]? {
        guard let ref = route.sourceRef else { return nil }
        let store = Store.shared
        let (source, id) = (ref.source, ref.id)
        switch route {
        case .sourceArtist: return await artistSongs(ref)
        case .sourcePlaylist: return await store.ask { try $0.cataloguePlaylist(source: source, id: id, page: 0) }?.songs
        default: return await store.ask { try $0.catalogueAlbum(source: source, id: id) }?.songs
        }
    }

    /// Plays a source's album, playlist or artist from its first song (a tile's play button).
    func playGroup(_ route: Route, shuffled: Bool = false) {
        Task {
            guard let songs = await songs(of: route), !songs.isEmpty else { return }
            play(songs, from: 0, shuffled: shuffled)
        }
    }

    /// An album tile's second line for a source's single or EP: "Single · 2024", "EP".
    func tileLine(_ album: AlbumSummary) -> String? {
        guard let label = album.source.flatMap({ Self.releaseLabel($0.release) }) else { return nil }
        return album.year > 0 ? "\(label) · \(album.year)" : label
    }

    /// Artist radio from a source's artist (only a source with radio).
    func artistRadio(_ ref: SourceRef, name: String) {
        let store = Store.shared
        store.notify("Tuning in…")
        let (source, id) = (ref.source, ref.id)
        Task {
            if let songs = await store.ask({ try $0.catalogueRadio(source: source, seedKind: "artist", seedId: id) }), !songs.isEmpty {
                play(songs, from: 0)
                store.notify("\(name) radio: \(songs.count) songs.")
            }
        }
    }
}

// MARK: - A library album made whole (DESIGN part 10)

extension Streaming {
    /// A library album page's songs, whole: when its rows come from one catalogue source's
    /// album, that album's songs the library does not have yet stand in their places (each with
    /// "+"). The source is asked at most 1.5 s before the list is drawn (once, whole); a slower
    /// answer is kept for the next time. Nil: the library's rows as they are.
    func whole(_ result: Result<String, any Error>, _ route: Route, rule: String) async -> [Track]? {
        guard case .album = route, case .success(let json) = result, !sources.isEmpty,
              let rows = JSON.decode(TracksPage.self, json)?.tracks, !rows.isEmpty,
              let row = rows.first(where: { catalogueSource(of: $0) != nil && !($0.catalogue?.albumId ?? "").isEmpty }),
              let source = catalogueSource(of: row), source.canAlbum, mayAsk(source),
              let albumID = row.catalogue?.albumId else {
            wholeAlbums[rule] = nil
            return nil
        }
        let ref = SourceRef(source.source, id: albumID)
        var page = albumPages[ref.key]
        if page == nil {
            let (s, id, key) = (source.id, albumID, ref.key)
            let ask = Task { () -> CatalogueAlbumPage? in
                guard case .success(let p) = await Store.shared.read({ try $0.catalogueAlbum(source: s, id: id) }) else { return nil }
                Streaming.shared.albumPages[key] = p
                return p
            }
            page = await withTaskGroup(of: CatalogueAlbumPage?.self) { group in
                group.addTask { await ask.value }
                group.addTask { try? await Task.sleep(for: .seconds(1.5)); return nil }
                let first = await group.next() ?? nil
                group.cancelAll()
                return first
            }
        }
        guard let page, !page.songs.isEmpty else { wholeAlbums[rule] = nil; return nil }
        // The source's order; every library row must be one of its songs (else the library's
        // list stays as it is).
        var left = rows
        var out: [Track] = []
        var songs: [CatalogueSong] = []
        var missing = 0
        for c in page.songs {
            let id = c.libraryId ?? SourceIDs.trackID(source: c.source.id, id: c.id)
            if let i = left.firstIndex(where: { $0.id == id }) {
                out.append(left.remove(at: i))
            } else {
                out.append(track(c))
                missing += 1
            }
            songs.append(c)
        }
        guard left.isEmpty, missing > 0 else { wholeAlbums[rule] = nil; return nil }
        wholeAlbums[rule] = songs
        return out
    }
}

/// A row's signs after its title: its source's mark (with "Mark where songs are from" on), and
/// "+" for a source's song that is not in the library (a click adds it).
struct SourceRowSigns: View {
    private var store: Store { .shared }
    let track: Track
    let source: SongSource

    var body: some View {
        let streaming = Streaming.shared
        HStack(spacing: 6) {
            if store.settings.serverMark {
                SourceMark(source: source, size: 10).foregroundStyle(store.colors.ink3).help("From \(source.name)")
            }
            if streaming.isSourceOnly(track), !streaming.notOut(track), let song = streaming.sourceSong(track) {
                Button { streaming.add([song]) } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(store.colors.ink2)
                        .frame(width: 18, height: 18)
                        .background(store.colors.raised, in: Circle())
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .help("Add to Library")
                .accessibilityLabel("Add \(track.title) to Library")
            }
        }
    }
}

/// "Videos" under a source's album or playlist page, when its answer has them: the app's own
/// video tiles in a row.
struct SourcePageVideos: View {
    private var store: Store { .shared }
    let route: Route
    let model: SongsModel

    private var isPlaylistRoute: Bool { if case .sourcePlaylist = route { true } else { false } }

    var body: some View {
        // A source playlist lists its videos as rows (in its own order): no shelf of its own.
        if let ref = route.sourceRef, !ref.playlist, VideoShow.shared.offered, !model.tracks.isEmpty, !isPlaylistRoute {
            let streaming = Streaming.shared
            let videos = (ref.playlist ? streaming.playlistPages[ref.key]?.videos : streaming.albumPages[ref.key]?.videos) ?? []
            if !videos.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Videos").font(.needle(.title3).weight(.semibold))
                    PagedRow(tile: VideoTile.width, spacing: 18, middle: VideoTile.width * 9 / 32) {
                        HStack(alignment: .top, spacing: 18) {
                            ForEach(Array(videos.enumerated()), id: \.element.key) { i, _ in VideoTile(videos: videos, index: i) }
                        }
                        .padding(.horizontal, 2).padding(.bottom, 6)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.top, 10)
                .padding(.bottom, 8)
                .overlay(alignment: .top) { Divider() }
            }
        }
    }
}
