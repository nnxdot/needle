import AppKit
import SwiftUI

/// The menu of a source's songs that are not in the library (Apple Music, a plugin): what can be
/// done with them before they are added, as on Windows. No heart, stars, playlists, Keep, Save,
/// tags, stems or plugin commands: those need the song in the library.
struct SourceSongMenu: View {
    private var store: Store { .shared }
    let tracks: [Track]
    var route: Route? = nil
    var playing = false

    var body: some View {
        let streaming = Streaming.shared
        let songs = tracks.compactMap(streaming.sourceSong)
        let many = tracks.count > 1
        if !playing {
            Button(many ? "Play \(tracks.count) Tracks" : "Play") { store.play(tracks) }
            Button(many ? "Play \(tracks.count) Next" : "Play Next") { streaming.queue(songs, next: true) }
            Button(many ? "Add \(tracks.count) to Queue" : "Add to Queue") { streaming.queue(songs, next: false) }
            Divider()
        }
        Button(many ? "Add \(tracks.count) to Library" : "Add to Library") { streaming.add(songs) }
        if let first = tracks.first, let song = songs.first, !many {
            OpenInSourceButton(track: first)
            Divider()
            if streaming.hasRadio(song.source.id), !song.id.hasPrefix("video:") {
                Button("Start Radio") { startRadio(song) }
            }
            if !song.albumId.isEmpty, route?.sourceRef?.id != song.albumId {
                Button("Go to Album") { store.navigate(.sourceAlbum(SourceRef(song.source, id: song.albumId), title: song.album, artist: song.artist)) }
            }
            if song.artists.count > 1 {
                // Several artists on one song are separate artists (A10): each its own page.
                Menu("Go to Artist") {
                    ForEach(song.artists, id: \.name) { a in
                        Button(a.name) {
                            if a.id.isEmpty { find("artist", song, named: a.name) }
                            else { store.navigate(.sourceArtist(SourceRef(song.source, id: a.id), name: a.name)) }
                        }
                    }
                }
            } else if !song.artistId.isEmpty {
                Button("Go to Artist") { store.navigate(.sourceArtist(SourceRef(song.source, id: song.artistId), name: song.artist)) }
            }
            if song.albumId.isEmpty || song.artistId.isEmpty {
                // Not known on this row: found by name on the source at the click.
                if song.albumId.isEmpty, !song.album.isEmpty { Button("Go to Album") { find("album", song) } }
                if song.artistId.isEmpty, song.artists.count < 2, !song.artist.isEmpty { Button("Go to Artist") { find("artist", song) } }
            }
        }
    }

    private func startRadio(_ song: CatalogueSong) {
        store.notify("Tuning in…")
        let (source, id) = (song.source.id, song.id)
        Task {
            if let songs = await store.ask({ try $0.catalogueRadio(source: source, seedKind: "song", seedId: id) }), !songs.isEmpty {
                Streaming.shared.play(songs, from: 0)
                store.notify("Radio from “\(song.title)”: \(songs.count) songs.")
            }
        }
    }

    private func find(_ kind: String, _ song: CatalogueSong, named: String? = nil) {
        Task {
            let name = named ?? (kind == "artist" ? song.artist : song.album)
            guard let id = await Streaming.shared.find(kind, named: name, on: song.source.id) else {
                store.notify("\(song.source.name) did not find “\(name)”.")
                return
            }
            let ref = SourceRef(song.source, id: id)
            store.navigate(kind == "artist" ? .sourceArtist(ref, name: name) : .sourceAlbum(ref, title: name, artist: song.artist))
        }
    }
}

/// The menu of a source's album, artist or playlist tile: play it, queue it, add it, open it.
struct SourceGroupMenu: View {
    private var store: Store { .shared }
    let route: Route

    var body: some View {
        if case .sourcePlaylist = route {
            // A source playlist: its rows (songs and videos) in its own order, as its page plays them.
            Button("Play") { rows { list in store.run { $0.playCatalogueRows(rows: list, start: 0) } } }
            Button("Shuffle") { rows { list in let mixed = list.shuffled(); store.run { $0.playCatalogueRows(rows: mixed, start: 0) } } }
            Button("Play Next") { rows { list in queue(list, next: true) } }
            Button("Add to Queue") { rows { list in queue(list, next: false) } }
        } else {
            Button("Play") { songs { Streaming.shared.play($0, from: 0) } }
            Button("Shuffle") { songs { Streaming.shared.play($0, from: 0, shuffled: true) } }
            Button("Play Next") { songs { Streaming.shared.queue($0, next: true) } }
            Button("Add to Queue") { songs { Streaming.shared.queue($0, next: false) } }
        }
        Button("Add to Library") { songs { Streaming.shared.add($0) } }
        Divider()
        switch route {
        case .sourceAlbum(let ref, _, let artist):
            Button("Open Album") { store.navigate(route) }
            if !ref.artistID.isEmpty {
                Button("Go to Artist") { store.navigate(.sourceArtist(SourceRef(ref.songSource, id: ref.artistID), name: artist)) }
            }
            openIn(ref)
        case .sourceArtist(let ref, _):
            Button("Open Artist") { store.navigate(route) }
            openIn(ref)
        case .sourcePlaylist(let ref, _):
            Button("Open Playlist") { store.navigate(route) }
            openIn(ref)
        default:
            EmptyView()
        }
    }

    @ViewBuilder
    private func openIn(_ ref: SourceRef) -> some View {
        if let (words, link) = Streaming.openIn(ref.name, ref.web) {
            Button(words) { NSWorkspace.shared.open(link) }
        }
    }

    /// A source playlist's rows (its first page), asked of its source, then `then` with them.
    private func rows(_ then: @escaping @MainActor ([CataloguePlaylistRow]) -> Void) {
        guard let ref = route.sourceRef else { return }
        Task {
            let (source, id) = (ref.source, ref.id)
            guard let page = await store.ask({ try $0.cataloguePlaylist(source: source, id: id, page: 0) }) else { return }
            let list = Streaming.rows(page)
            guard !list.isEmpty else { return }
            then(list)
        }
    }

    /// "Play Next" or "Add to Queue" for a source playlist's rows (`queue_catalogue_rows`).
    private func queue(_ list: [CataloguePlaylistRow], next: Bool) {
        Task {
            guard let n = await store.ask({ $0.queueCatalogueRows(rows: list, next: next) }) else { return }
            store.notify(n == 1 ? (next ? "Playing next." : "Added to the queue.")
                         : next ? "\(n) items play next." : "Added \(n) items to the queue.")
        }
    }

    /// The item's songs, asked of its source, then `then` with them.
    private func songs(_ then: @escaping @MainActor ([CatalogueSong]) -> Void) {
        guard let ref = route.sourceRef else { return }
        let streaming = Streaming.shared
        Task {
            let (source, id) = (ref.source, ref.id)
            var found: [CatalogueSong]?
            switch route {
            case .sourceArtist: found = await streaming.artistSongs(ref)
            case .sourcePlaylist: found = await store.ask { try $0.cataloguePlaylist(source: source, id: id, page: 0) }?.songs
            default: found = await store.ask { try $0.catalogueAlbum(source: source, id: id) }?.songs
            }
            guard let found, !found.isEmpty else { return }
            then(found)
        }
    }
}

/// "Open in <source>": one row on a source's song, when it has its own page on the service.
struct OpenInSourceButton: View {
    let track: Track

    var body: some View {
        let streaming = Streaming.shared
        if let source = streaming.mark(of: track),
           let (words, link) = Streaming.openIn(source.name, streaming.catalogueSong(track.id)?.webUrl ?? track.catalogue?.webUrl ?? "") {
            Button(words) { NSWorkspace.shared.open(link) }
        }
    }
}

/// A source's album or playlist page that gave no songs, or failed: the source's own words, and
/// Try Again after a failure. Never the library's empty page, never "0 tracks".
struct SourcePageEmpty: View {
    private var store: Store { .shared }
    let route: Route
    let model: SongsModel

    var body: some View {
        let name = route.sourceRef?.name ?? "The source"
        VStack(spacing: 10) {
            if let error = model.error {
                Text(error).foregroundStyle(store.colors.ink2).multilineTextAlignment(.center).frame(maxWidth: 460)
                Button { Task { await model.load(store, route) } } label: { Label("Try Again", systemImage: "arrow.clockwise") }
                    .glassButton(prominent: true)
                    .padding(.top, 6)
            } else {
                let what = { if case .sourcePlaylist = route { "playlist" } else { "album" } }()
                Text("\(name) gave no songs for this \(what).").foregroundStyle(store.colors.ink2)
            }
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// A source page's own buttons beside Play and Shuffle: Add to Library, and its menu with "Open
/// in <source>".
struct SourcePageButtons: View {
    private var store: Store { .shared }
    let route: Route
    let model: SongsModel

    var body: some View {
        if let ref = route.sourceRef {
            let streaming = Streaming.shared
            let missing = model.tracks.filter { streaming.isSourceOnly($0) && !streaming.notOut($0) }
            if !missing.isEmpty {
                Button { streaming.add(missing.compactMap(streaming.sourceSong)) } label: {
                    Label(missing.count == model.tracks.count ? "Add to Library" : "Add the Rest to Library", systemImage: "plus")
                }
                .glassButton()
            }
            if let (words, link) = Streaming.openIn(ref.name, webLink(ref)) {
                Menu {
                    Button(words) { NSWorkspace.shared.open(link) }
                } label: { Image(systemName: "ellipsis") }
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .glassButton()
            }
        } else if route.isAlbumPage {
            // A library album partly added from a source: the rest of it (DESIGN part 10).
            let streaming = Streaming.shared
            let missing = model.tracks.filter { streaming.isSourceOnly($0) && !streaming.notOut($0) }
            if !missing.isEmpty, missing.count < model.tracks.count {
                Button { streaming.add(missing.compactMap(streaming.sourceSong)) } label: { Label("Add the Rest to Library", systemImage: "plus") }
                    .glassButton()
            }
        }
    }

    private func webLink(_ ref: SourceRef) -> String {
        if !ref.web.isEmpty { return ref.web }
        let streaming = Streaming.shared
        return (ref.playlist ? streaming.playlistPages[ref.key]?.playlist.webUrl : streaming.albumPages[ref.key]?.album.webUrl) ?? ""
    }
}

extension Streaming {
    /// The artist an album page's artist name opens: the source's for a source's song not in the
    /// library, else the library's album artist.
    func albumArtistRoute(_ album: Track) -> Route {
        isSourceOnly(album) ? artistRoute(album) : .artist(album.displayAlbumArtist)
    }
}

/// What a song can do now (DESIGN part 8): a tool the song cannot use rests (greyed, with one
/// quiet line) and comes back by itself with the next song that can. No setting is written.
@MainActor
enum Resting {
    static func line(_ sourceName: String) -> String {
        "Not for \(sourceName) songs. It comes back with the next song that can use it."
    }

    /// What the song playing can do (the core's `abilities`, read with the video state away
    /// from the window); nil when not known (every tool works).
    static var now: SongAbilities? { VideoShow.shared.playback?.current?.abilities }
    static var sourceName: String { VideoShow.shared.playback?.current?.source?.name ?? "these" }
}

extension View {
    /// The one way a tool rests (DESIGN part 8): greyed, not clickable, its one quiet line on
    /// hover. It comes back by itself with the next song that can use it.
    @MainActor
    func rests(_ resting: Bool) -> some View { modifier(RestingTool(resting: resting)) }
}

private struct RestingTool: ViewModifier {
    let resting: Bool

    func body(content: Content) -> some View {
        if resting {
            content.disabled(true).opacity(0.4).help(Resting.line(Resting.sourceName))
        } else {
            content
        }
    }
}
