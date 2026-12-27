import SwiftUI

/// What a song list shows, loaded away from the window: a page of up to 1,000 songs at a time.
@MainActor @Observable
final class SongsModel {
    var tracks: [Track] = []
    var total = 0
    var offset = 0
    var loading = true
    var error: String?
    /// What the search does, in words, when it is a rule.
    var explanation: String?
    /// The rule behind the list, and the playlist of picked songs it shows (if it is one).
    var rule = ""
    var playlistID: String?
    var playlist: PlaylistModel?
    /// A source playlist's rows: how many are songs and videos, and how many items are not
    /// available there.
    var sourceSongs = 0
    var sourceVideos = 0
    var unavailable = 0
    /// An account playlist that waits: its songs are being read now ("Loading songs…"), or the
    /// read's plain line when it could not be done.
    var readingSongs = false
    var readProblem: String?
    @ObservationIgnored private var generation = 0
    /// Counts each new set of tracks, so the table can find its chosen songs again.
    var version = 0
    @ObservationIgnored private var cachedRowsKey: (Int, Int)?
    @ObservationIgnored private var cachedRows: [SongRow] = []
    @ObservationIgnored private var cachedEmptyVersion: Int?
    @ObservationIgnored private var cachedEmpty: [String] = []
    @ObservationIgnored private var cachedWidthsKey: (Int, Bool, Bool)?
    @ObservationIgnored private var cachedWidths: (title: CGFloat, album: CGFloat) = (240, 160)

    /// Cached table rows for the current `version` and `offset`, avoiding O(N) rebuilds on every body evaluation.
    func tableRows() -> [SongRow] {
        let key = (version, offset)
        if let cached = cachedRowsKey, cached == key { return cachedRows }
        let built = tracks.enumerated().map { SongRow(index: offset + $0.offset, track: $0.element) }
        cachedRowsKey = key
        cachedRows = built
        return built
    }

    /// Cached empty column IDs computed in a single pass per `version` (with early exit once all are non-empty).
    func emptyColumnIDs() -> [String] {
        let v = version
        if cachedEmptyVersion == v { return cachedEmpty }
        guard !tracks.isEmpty else {
            cachedEmptyVersion = v
            cachedEmpty = []
            return []
        }
        var hasArtist = false, hasAlbum = false, hasAlbumArtist = false
        var hasGenre = false, hasYear = false, hasQuality = false
        var hasBitrate = false, hasSampleRate = false, hasBpm = false
        var hasPlays = false, hasLastPlayed = false, hasAdded = false, hasRating = false
        for t in tracks {
            if !hasArtist, !t.artist.isEmpty { hasArtist = true }
            if !hasAlbum, !t.album.isEmpty { hasAlbum = true }
            if !hasAlbumArtist, !t.albumArtist.isEmpty { hasAlbumArtist = true }
            if !hasGenre, !t.genre.isEmpty { hasGenre = true }
            if !hasYear, t.year > 0 { hasYear = true }
            if !hasQuality, !t.quality.isEmpty { hasQuality = true }
            if !hasBitrate, t.bitrate > 0 { hasBitrate = true }
            if !hasSampleRate, t.sampleRate > 0 { hasSampleRate = true }
            if !hasBpm, (t.bpm ?? 0) > 0 { hasBpm = true }
            if !hasPlays, t.playCount > 0 { hasPlays = true }
            if !hasLastPlayed, (t.lastPlayed ?? 0) > 0 { hasLastPlayed = true }
            if !hasAdded, t.addedAt > 0 { hasAdded = true }
            if !hasRating, t.rating > 0 { hasRating = true }
            if hasArtist && hasAlbum && hasAlbumArtist && hasGenre && hasYear && hasQuality
                && hasBitrate && hasSampleRate && hasBpm && hasPlays && hasLastPlayed && hasAdded && hasRating
            {
                break
            }
        }
        var empty: [String] = []
        if !hasArtist { empty.append("artist") }
        if !hasAlbum { empty.append("album") }
        if !hasAlbumArtist { empty.append("album_artist") }
        if !hasGenre { empty.append("genre") }
        if !hasYear { empty.append("year") }
        if !hasQuality { empty.append("quality") }
        if !hasBitrate { empty.append("bitrate") }
        if !hasSampleRate { empty.append("sample_rate") }
        if !hasBpm { empty.append("bpm") }
        if !hasPlays { empty.append("plays") }
        if !hasLastPlayed { empty.append("last_played") }
        if !hasAdded { empty.append("added") }
        if !hasRating { empty.append("rating") }
        cachedEmptyVersion = v
        cachedEmpty = empty
        return empty
    }

    /// Cached ideal title & album widths, avoiding 900+ CoreText measurements on every view update.
    func columnWidths(albumView: Bool, compact: Bool) -> (title: CGFloat, album: CGFloat) {
        let key = (version, albumView, compact)
        if let cached = cachedWidthsKey, cached == key { return cachedWidths }
        let sample = tracks.prefix(300)
        let font = NSFont.systemFont(ofSize: 13, weight: .medium)
        let attrs: [NSAttributedString.Key: Any] = [.font: font]
        func measure(_ text: String) -> CGFloat { (text as NSString).size(withAttributes: attrs).width }
        var title: CGFloat = 0
        var album: CGFloat = 0
        var hasAny = false
        for t in sample {
            hasAny = true
            let wTitle = max(measure(t.title), measure(t.displayArtist) * 0.92)
            if wTitle > title { title = wTitle }
            let wAlbum = measure(t.displayAlbum)
            if wAlbum > album { album = wAlbum }
        }
        if !hasAny { title = 240; album = 160 }
        let cover: CGFloat = albumView ? 0 : (compact ? 32 : 46)
        let computed = (min(560, max(240, title + cover + 24)), min(300, max(90, album + 20)))
        cachedWidthsKey = key
        cachedWidths = computed
        return computed
    }

    nonisolated static let pageSize = 1000

    func load(_ store: Store, _ route: Route) async {
        generation += 1
        let mine = generation
        // A source's album or playlist: its songs from the source, in this same list.
        if route.sourceRef != nil { await Streaming.shared.load(self, route); return }
        if case .playlist(let id) = route {
            playlist = store.playlistModel(id)
            playlistID = playlist?.smart == false ? id : nil
            // Removed meanwhile (a server's sync): nothing is listed, and the page leaves. An
            // empty rule here would list, and play, the whole library.
            guard let rule = store.expression(for: route, playlist: playlist) else {
                tracks = []
                total = 0
                rule = ""
                playlistID = nil
                error = nil
                loading = false
                version += 1
                store.playlistGone(id)
                return
            }
            self.rule = rule
            // An account playlist listed but not read yet: its songs are read now, on open
            // ("Loading songs…"), then it is listed again; a read that cannot be done says why.
            if store.playlists.first(where: { $0.id == id })?.songsWaiting == true, !readingSongs {
                readingSongs = true
                readProblem = nil
                let result = await store.read { try $0.readServerPlaylist(id: id) }
                readingSongs = false
                guard mine == generation else { return }
                switch result {
                case .success:
                    await store.reloadPlaylistsNow()
                    store.libraryChanged()
                case .failure(let failure):
                    readProblem = failure.message.isEmpty ? "Its songs could not be read now. Try again in a moment." : failure.message
                }
            }
        } else {
            playlist = nil
            playlistID = nil
            rule = store.expression(for: route) ?? ""
        }
        let check = store.core.checkQuery(query: rule)
        explanation = check.explanation
        if let problem = check.error, playlistID == nil {
            error = problem
            loading = false
            return
        }
        let (rule, playlist, filter, offset) = (rule, playlistID, store.search.trimmingCharacters(in: .whitespaces), offset)
        loading = true
        let result = await Task.detached { [core = store.core] in
            Result { try core.viewPage(query: rule, playlist: playlist, filter: filter, offset: UInt32(offset), size: UInt32(Self.pageSize)) }
        }.value
        guard mine == generation else { return }
        // A library album partly added from a source: its missing songs in place (DESIGN part 10).
        let whole = await Streaming.shared.whole(result, route, rule: rule)
        guard mine == generation else { return }
        loading = false
        switch result {
        case .success(let json):
            if let page = JSON.decode(TracksPage.self, json) {
                tracks = whole ?? page.tracks
                version += 1
                total = max(page.total, tracks.count)
                error = nil
            }
        case .failure(let failure):
            error = failure.message
        }
    }
}

/// A page of songs: Songs, Favorites, an album, a playlist, a folder, a music server.
struct SongsPage: View {
    private var store: Store { .shared }
    @Environment(\.panelInset) private var panelInset
    let route: Route
    @State private var model = SongsModel()
    /// The height of the table's rows and header, for its card.
    @State private var tableHeight: CGFloat = 0

    var body: some View {
        VStack(spacing: 0) {
            SongsHeader(route: route, model: model)
            // An album's cover runs on under the side panel; its songs stop beside it.
            VStack(spacing: 0) {
                if case .folder(let path) = route { FolderStrip(path: path) }
                if let error = model.error, !model.tracks.isEmpty {
                    Label("\(error) · showing the last results", systemImage: "exclamationmark.triangle")
                        .font(.needle(.callout)).foregroundStyle(store.colors.danger)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 24).padding(.bottom, 6)
                }
                if !store.search.isEmpty { ServerSongs() }
                content
                // A source's album or playlist that has music videos: their row under the songs.
                SourcePageVideos(route: route, model: model)
                if model.total > SongsModel.pageSize { pager }
            }
            .padding(.trailing, panelInset)
        }
        .background(alignment: .top) { collectionBackdrop }
        .task(id: Key(route: route, search: store.search, sort: store.sortField, ascending: store.sortAscending,
                      offset: model.offset, version: store.libraryVersion,
                      // A source's page reads again at once when its account changes.
                      account: route.sourceRef.map { Streaming.shared.accountKey($0.source) } ?? "")) {
            try? await Task.sleep(for: .milliseconds(store.search.isEmpty ? 0 : 150))
            if Task.isCancelled { return }
            await model.load(store, route)
        }
        .onChange(of: store.search) { _, _ in model.offset = 0 }
        // The songs this page shows now get their covers first (an account's songs get theirs
        // a few at a time).
        .onChange(of: model.version) { _, _ in
            let ids = model.tracks.prefix(100).map(\.id)
            guard !ids.isEmpty else { return }
            let core = store.core
            Task.detached { core.wantCovers(ids: Array(ids)) }
        }
    }

    // The tint belongs to the whole page, including the space under the
    // inspector. Its fade stays continuous while the album header folds.
    @ViewBuilder
    private var collectionBackdrop: some View {
        if route.isAlbumPage, let album = model.tracks.first {
            HeaderBackdrop(path: album.artwork, seed: album.album + album.displayAlbumArtist, height: 520)
        } else if let playlist = store.pagePlaylist, case .playlist = route {
            HeaderBackdrop(path: playlist.artwork ?? firstCover, seed: playlist.name, height: 465)
        } else if (route == .favorites || route == .recent), store.search.isEmpty, let path = firstCover {
            HeaderBackdrop(path: path, seed: route.title, height: 410).opacity(0.78)
        }
    }

    private var firstCover: String? {
        model.tracks.prefix(32).lazy.compactMap(\.artwork).first
    }

    private struct Key: Hashable {
        let route: Route
        let search: String
        let sort: String?
        let ascending: Bool
        let offset: Int
        let version: Int
        let account: String
    }

    @ViewBuilder
    private var content: some View {
        if route.sourceRef != nil, model.tracks.isEmpty, !model.loading {
            // A source's page that gave no songs, or failed: its own words, never the library's.
            SourcePageEmpty(route: route, model: model)
        } else if let error = model.error, model.tracks.isEmpty {
            Problem(title: "That rule needs a fix", detail: error, steps: [.clearSearch])
        } else if model.loading && model.tracks.isEmpty {
            Skeleton()
        } else if model.tracks.isEmpty {
            empty
        } else {
            // The songs as ONE card of glass that ends after its last row: a list that fits
            // does not scroll, and no room is made up under it.
            VStack(spacing: 18) {
                SongTable(model: model, route: route) { height in
                    if abs(height - tableHeight) > 0.5 { tableHeight = height }
                }
                .frame(maxHeight: tableHeight > 0 ? tableHeight : .infinity)
                .clipShape(RoundedRectangle(cornerRadius: Radius.large, style: .continuous))
                .pane(RoundedRectangle(cornerRadius: Radius.large, style: .continuous))
                .padding(.horizontal, 16)
                if short { ShortListShelf(route: route, tracks: model.tracks).padding(.horizontal, 24) }
            }
            .padding(.bottom, 12)
            .frame(maxHeight: .infinity, alignment: .top)
        }
    }

    /// A short list (all of it here, a few rows): a shelf may follow it.
    private var short: Bool {
        model.total == model.tracks.count && model.tracks.count <= 12 && store.search.isEmpty
    }

    @ViewBuilder
    private var empty: some View {
        let search = store.search.trimmingCharacters(in: .whitespaces)
        if !search.isEmpty {
            Problem(title: "Nothing matches “\(search)”", detail: "Try fewer words, or a rule such as  artist contains \"Nick\".", steps: [.clearSearch, .palette])
        } else {
            switch route {
            case .favorites: Problem(title: "No favorites yet", detail: "Press the heart on any track, or drag songs onto Favorites.", steps: [.songs])
            case .folder: Problem(title: "No songs in this folder", detail: "Needle lists music it has scanned. Check for changes in Settings › Library if you added files here.", steps: [.songs])
            case .recent: Problem(title: "Nothing added in the last 30 days", detail: "New files in your music folders appear here automatically.", steps: [.addFolder])
            case .source(_, let name): Problem(title: "No songs from \(name) yet", detail: "Needle is getting the list of songs, or the server has none. Check Settings › Library › Music servers.", steps: [.songs])
            case .playlist: Problem(title: "This playlist is empty", detail: "Drag songs onto the playlist in the sidebar, or right-click them and choose Add to Playlist.", steps: [.songs])
            case .songs: Problem(title: "Your library is empty", detail: "Add a folder with music, or bring your library over from iTunes, Spotify, or Last.fm.", steps: [.addFolder, .importing])
            default: Problem(title: "Nothing to show yet", detail: "Your songs are one click away.", steps: [.songs])
            }
        }
    }

    private var pager: some View {
        HStack {
            Text("\((model.offset + 1).formatted())–\((model.offset + model.tracks.count).formatted()) of \(model.total.formatted()) tracks")
                .font(.needle(.callout)).foregroundStyle(store.colors.ink2)
            Spacer()
            Button { model.offset = max(0, model.offset - SongsModel.pageSize) } label: { Image(systemName: "chevron.left") }
                .disabled(model.offset == 0).help("Previous 1,000").accessibilityLabel("Previous 1,000")
            Button { model.offset += SongsModel.pageSize } label: { Image(systemName: "chevron.right") }
                .disabled(model.offset + model.tracks.count >= model.total).help("Next 1,000").accessibilityLabel("Next 1,000")
        }
        .buttonStyle(.borderless)
        .padding(.horizontal, 24)
        .padding(.vertical, 8)
        .overlay(alignment: .top) { Divider() }
    }
}

/// The top of a song list: its cover and name, what it holds, and what to do with it.
struct SongsHeader: View {
    private var store: Store { .shared }
    @Environment(\.panelInset) private var panelInset
    let route: Route
    let model: SongsModel
    @State private var confirmDelete = false
    @State private var blendWith: [String]?

    var body: some View {
        if route.isAlbumPage {
            // Its room kept while the songs load, so the page does not jump.
            if let album = albumTrack { albumHeader(album) } else if model.loading { Color.clear.frame(height: 284) } else { plainHeader }
        } else {
            plainHeader
        }
    }

    /// An album, after Apple Music's: its cover large beside its name, over the cover blurred
    /// across the page, and the page (the whole window) in the colour of the cover's foot.
    private func albumHeader(_ album: Track) -> some View {
        let colors = store.colors
        let seed = album.album + album.displayAlbumArtist
        return HStack(alignment: .bottom, spacing: 28) {
            Cover(path: album.artwork, seed: seed, side: store.headerFolded ? 64 : 232, corner: store.headerFolded ? 6 : 8)
                .modifier(TravelingCover(id: albumQuery, on: store.travelingTile?.hasSuffix("|" + albumQuery) == true))
                // The album's moving cover (beside its songs or on the server), as in the big player.
                .overlay {
                    MovingCoverLayer(songID: album.id, on: store.settings.animatedCovers && store.motion)
                        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                }
                .shadow(color: .black.opacity(colors.dark ? 0.45 : 0.25), radius: 30, y: 16)
            VStack(alignment: .leading, spacing: 5) {
                if !store.headerFolded {
                    Text("Album").font(.needle(.callout).weight(.semibold)).foregroundStyle(colors.ink2)
                }
                Text(title).font(store.display(store.headerFolded ? 22 : 44)).tracking(store.displayTracking(store.headerFolded ? 22 : 44)).lineLimit(store.headerFolded ? 1 : 2).minimumScaleFactor(0.78).padding(.bottom, 3).foregroundStyle(colors.ink)
                Button(album.displayAlbumArtist) { store.navigate(Streaming.shared.albumArtistRoute(album)) }
                    .buttonStyle(.plain)
                    .font(.needle(.title2).weight(.medium))
                    .foregroundStyle(colors.ink2)
                if !store.headerFolded {
                    HStack(spacing: 8) {
                        Text(summary(album, quality: false)).font(.needle(.callout)).foregroundStyle(colors.ink3)
                        QualityBadge(level: album.qualityLevel, format: album.formatName, detail: album.quality)
                    }
                    buttons.padding(.top, 12)
                }
            }
            Spacer(minLength: 0)
            if store.headerFolded { buttons }
        }
        .padding(.horizontal, 28)
        .padding(.top, store.headerFolded ? 14 : 30)
        .padding(.bottom, store.headerFolded ? 12 : 22)
        // Folds at once, never in an animation: the header sits over the table, and a header
        // that shrank over 300 ms pulled the songs away from the pointer mid-scroll.
        .padding(.trailing, panelInset)
        .task(id: album.artwork ?? seed) {
            let color = await Covers.pageColor(album.artwork, seed: seed)
            store.setPageTint(color, for: route)
        }
    }

    @ViewBuilder
    private var plainHeader: some View {
        let colors = store.colors
        let album = albumTrack
        let playlist = store.pagePlaylist
        let big = album != nil || playlist != nil
        HStack(alignment: .bottom, spacing: 22) {
            if let playlist {
                PlaylistArt(playlist: playlist, side: 180).shadow(color: .black.opacity(0.25), radius: 18, y: 8)
            } else if let album {
                Cover(path: album.artwork, seed: album.album + album.displayAlbumArtist, side: 180, corner: 10)
                    .shadow(color: colors.glow.opacity(0.35), radius: 26, y: 10)
            } else if collection, !model.tracks.isEmpty {
                // Songs, Favorites, Recently added: a small square of four of its covers.
                CoverSquare(tracks: model.tracks, side: 64)
            }
            VStack(alignment: .leading, spacing: 4) {
                if case .folder(let path) = route { Breadcrumbs(path: path) }
                Text(title)
                    .font(big ? store.display(40) : store.display(28))
                    .tracking(store.displayTracking(big ? 40 : 28))
                    .lineLimit(2)
                    .minimumScaleFactor(0.8)
                    .padding(.bottom, 3)
                    .foregroundStyle(colors.ink)
                if let album {
                    Button(album.displayAlbumArtist) { store.navigate(Streaming.shared.albumArtistRoute(album)) }
                        .buttonStyle(.link)
                        .font(.needle(.title3).weight(.medium))
                }
                Text(summary(album)).font(.needle(.callout)).foregroundStyle(waitingPlaylist != nil ? colors.ink3 : colors.ink2)
                if model.unavailable > 0 {
                    // Items the service lists but cannot play here.
                    Text(model.unavailable == 1 ? "1 item is not available" : "\(model.unavailable) items are not available")
                        .font(.needle(.callout)).foregroundStyle(colors.ink3)
                }
                if let problem = model.readProblem {
                    Text(problem).font(.needle(.callout)).foregroundStyle(colors.danger).lineLimit(2)
                }
                if model.playlist?.readOnly == true {
                    // The server mark, and why nothing here can change.
                    Label("Read-only on the server", systemImage: "server.rack")
                        .font(.needle(.callout)).foregroundStyle(colors.ink2)
                        .help("Its name and songs come from your music server, which lets you only read it.")
                }
                if let description = playlist?.description, !description.isEmpty {
                    Text(description).font(.needle(.callout)).foregroundStyle(colors.ink2).lineLimit(2)
                }
                if let rule = ruleLine {
                    Text(rule).font(.needle(.callout)).foregroundStyle(colors.accent).lineLimit(1).truncationMode(.middle)
                }
                if big { buttons.padding(.top, 10) }
            }
            Spacer(minLength: 0)
            if !big { buttons }
        }
        .padding(.horizontal, 24)
        .padding(.top, big ? 26 : 18)
        .padding(.bottom, big ? 20 : 12)
        .confirmationDialog("Delete this playlist?", isPresented: $confirmDelete) {
            Button("Delete Playlist", role: .destructive) { deletePlaylist() }
        } message: {
            Text(model.playlist?.server != nil ? "It is deleted on your music server too. Your music files are untouched." : "Your music files are untouched.")
        }
    }

    /// Songs, Favorites, or Recently added (not search results): the header's cover square and
    /// its artists count.
    private var collection: Bool {
        (route == .songs || route == .favorites || route == .recent) && store.search.isEmpty
    }

    /// The page's account playlist while its songs are not read yet.
    private var waitingPlaylist: Playlist? {
        guard case .playlist(let id) = route, !model.readingSongs else { return nil }
        return store.playlists.first { $0.id == id && $0.songsWaiting }
    }

    private var title: String {
        if case .playlist = route { return store.pagePlaylist?.name ?? "Playlist" }
        if route == .songs && !store.search.isEmpty { return "Results" }
        return route.title
    }

    /// The album's own rule, which names it (see `Store.travelingTile`).
    private var albumQuery: String {
        if case .album(_, _, let query) = route { return query }
        return ""
    }

    /// An album page shows its first song's cover and details.
    private var albumTrack: Track? {
        if route.isAlbumPage { return model.tracks.first }
        return nil
    }

    private func summary(_ album: Track?, quality: Bool = true) -> String {
        // An account playlist that waits: "Loading songs…" while they are read; else the count
        // its list gave (the header shows it greyed), nothing when it gave none.
        if model.readingSongs { return "Loading songs…" }
        if let waiting = waitingPlaylist {
            return waiting.listedCount > 0 ? count(Int(waiting.listedCount), "song") : ""
        }
        if model.loading && model.tracks.isEmpty { return "Loading…" }
        // A source playlist with music videos among its rows: both counted.
        if model.sourceVideos > 0 {
            let parts = [model.sourceSongs > 0 ? count(model.sourceSongs, "song") : nil, count(model.sourceVideos, "video")]
            var text = parts.compactMap { $0 }.joined(separator: " · ")
            let length = model.tracks.reduce(0) { $0 + $1.duration }
            if length > 0 { text += " · " + longTime(length) }
            return text
        }
        var text = model.total == 1 ? "1 track" : "\(model.total.formatted()) tracks"
        if model.total > 0 && model.total <= model.tracks.count {
            text += " · " + longTime(model.tracks.reduce(0) { $0 + $1.duration })
            if collection {
                let artists = Set(model.tracks.map(\.displayArtist)).count
                text += " · " + (artists == 1 ? "1 artist" : "\(artists.formatted()) artists")
            }
        }
        guard let album else { return text }
        return [album.year > 0 ? String(album.year) : nil, text, quality ? album.quality : nil].compactMap { $0 }.joined(separator: " · ")
    }

    private var ruleLine: String? {
        if let rule = model.playlist?.query { return "Smart playlist · \(rule)" }
        guard !store.search.isEmpty, let e = model.explanation, e.hasPrefix("Matches rule") else { return nil }
        return e.replacingOccurrences(of: "Matches rule: ", with: "Rule · ")
    }

    private var canPlay: Bool { !model.tracks.isEmpty && model.error == nil }

    private var buttons: some View {
        HStack(spacing: 8) {
            Button { store.playPage(rule: model.rule, playlist: model.playlistID) } label: { Label("Play", systemImage: "play.fill") }
                .glassButton(prominent: true)
                .disabled(!canPlay)
            Button { store.playPage(rule: model.rule, playlist: model.playlistID, shuffle: true) } label: { Label("Shuffle", systemImage: "shuffle") }
                .glassButton()
                .disabled(!canPlay)
            SourcePageButtons(route: route, model: model)
            if case .album = route, !model.tracks.isEmpty, model.tracks.allSatisfy(\.streamed), model.tracks.allSatisfy(Streaming.shared.mayKeep) {
                let ids = model.tracks.map(\.id)
                let kept = model.tracks.allSatisfy { store.core.keptState(id: $0.id).first == true }
                Button { keep(ids, !kept) } label: { Image(systemName: kept ? "pin.fill" : "pin") }
                    .glassButton()
                    .help(kept ? "Stop keeping this album on this computer" : "Keep this album on this computer, to play without the network")
                    .accessibilityLabel(kept ? "Stop keeping on this computer" : "Keep on this computer")
            }
            if let playlist = model.playlist {
                // A read-only server playlist: no adding, renaming, or deleting here.
                // An account's playlist: what its rights allow, nothing more.
                if playlist.mayAdd {
                    Button { store.addingTo = playlist } label: { Label("Add songs", systemImage: "plus") }.glassButton()
                }
                if playlist.mayRename {
                    Button { store.editor = playlist } label: { Label("Edit", systemImage: "pencil") }.glassButton()
                }
                Menu {
                    Button("Export as M3U8…") { exportPlaylist(playlist) }
                    if playlist.mayDelete {
                        Divider()
                        Button("Delete Playlist…", role: .destructive) { confirmDelete = true }
                    }
                } label: { Image(systemName: "ellipsis") }
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .glassButton()
            } else if route.sourceRef == nil {
                Button { saveAsPlaylist() } label: { Image(systemName: "text.badge.plus") }
                    .glassButton()
                    .help("Save as a playlist")
                    .accessibilityLabel("Save as a playlist")
                // A folder's page: the whole folder (and its folders) into a playlist.
                if case .folder(let path) = route {
                    Menu { FolderPlaylistItems(path: path) } label: { Image(systemName: "ellipsis") }
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .glassButton()
                        .help("This folder")
                        .accessibilityLabel("More for this folder")
                    FolderBusySign(path: path)
                }
            }
        }
        // On a page in its cover's colours, glass in the page's ink: the glass then picks words
        // that read on it (an accent of the page's hue, lighter than a dark page, did not).
        .tint(store.isPaged ? store.colors.ink : store.colors.accent)
        .controlSize(.large)
    }

    private func keep(_ ids: [String], _ on: Bool) {
        Task {
            if let n = await store.ask({ try $0.keepOffline(ids: ids, keep: on) }) {
                store.notify(on ? "Downloading \(count(Int(n), "song")) to keep on this computer…" : "Stopped keeping \(count(Int(n), "song")).")
                store.libraryChanged()
            }
        }
    }

    /// Save what the page shows: a smart playlist of its rule, or the songs shown (or selected).
    private func saveAsPlaylist() {
        var playlist = PlaylistModel.new()
        let rule = model.rule.trimmingCharacters(in: .whitespaces)
        playlist.query = rule.isEmpty ? nil : rule
        let selected = model.tracks.filter { store.selectedIDs.contains($0.id) }
        playlist.trackIds = (selected.count > 1 ? selected : model.tracks).map(\.id)
        playlist.name = store.search.trimmingCharacters(in: .whitespaces)
        store.editor = playlist
    }

    private func exportPlaylist(_ playlist: PlaylistModel) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "\(playlist.name).m3u8"
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        let id = playlist.id
        store.job { try $0.exportPlaylist(id: id, path: path); return "Playlist exported." }
    }

    private func deletePlaylist() {
        guard let id = model.playlist?.id else { return }
        store.deletePlaylist(id)
    }
}

/// Folders › Music › Albums: each part opens that folder.
struct Breadcrumbs: View {
    private var store: Store { .shared }
    let path: String
    @State private var roots: [String] = []

    var body: some View {
        HStack(spacing: 4) {
            Button("Folders") { store.navigate(.folders) }.buttonStyle(.link)
            ForEach(parts, id: \.self) { part in
                Image(systemName: "chevron.right").font(.needle(.caption2)).foregroundStyle(.secondary)
                Button((part as NSString).lastPathComponent) { store.navigate(.folder(part)) }
                    .buttonStyle(.link)
                    .disabled(part == path)
            }
        }
        .font(.needle(.callout))
        .task { roots = (try? store.core.folders()) ?? [] }
    }

    /// The folders from the music folder this one is in, down to it.
    private var parts: [String] {
        guard let root = roots.filter({ path.hasPrefix($0) }).max(by: { $0.count < $1.count }) else { return [path] }
        var list = [root]
        var at = root
        for piece in path.dropFirst(root.count).split(separator: "/") {
            at = (at as NSString).appendingPathComponent(String(piece))
            list.append(at)
        }
        return list
    }
}

/// A folder's own folders, above its songs.
struct FolderStrip: View {
    private var store: Store { .shared }
    let path: String
    @State private var folders: [Folder] = []

    var body: some View {
        if !folders.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    ForEach(folders, id: \.path) { folder in
                        Button { store.navigate(.folder(folder.path)) } label: {
                            HStack(spacing: 8) {
                                if let art = folder.artwork {
                                    Cover(path: art, seed: folder.name, side: 28)
                                } else {
                                    Image(systemName: "folder.fill").foregroundStyle(store.colors.accent).frame(width: 28)
                                }
                                VStack(alignment: .leading, spacing: 0) {
                                    Text(folder.name).lineLimit(1)
                                    Text(count(Int(folder.songs), "song")).font(.needle(.caption)).foregroundStyle(.secondary)
                                }
                                FolderBusySign(path: folder.path)
                            }
                            .padding(.vertical, 6).padding(.horizontal, 10)
                            .background(store.colors.raised, in: RoundedRectangle(cornerRadius: Radius.small, style: .continuous))
                        }
                        .buttonStyle(.plain)
                        .contextMenu { FolderPlaylistItems(path: folder.path) }
                    }
                }
                .padding(.horizontal, 24)
            }
            .padding(.bottom, 10)
        }
        Color.clear.frame(height: 0)
            .task(id: path) { folders = await store.load { try $0.subfolders(path: path) } ?? [] }
    }
}

/// Songs a music server found for the search that are not in the library.
struct ServerSongs: View {
    private var store: Store { .shared }
    @State private var found: [Song] = []
    @State private var generation: UInt64 = 0

    var body: some View {
        Group {
            if !found.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("On your server").font(.needle(.headline))
                        Text("Not in your library yet. Playing one fetches it.").font(.needle(.caption)).foregroundStyle(.secondary)
                    }
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 10) {
                            ForEach(Array(found.enumerated()), id: \.element.id) { index, song in
                                HStack(spacing: 8) {
                                    Cover(path: song.artwork, seed: song.album, side: 36)
                                    VStack(alignment: .leading) {
                                        Text(song.title).lineLimit(1)
                                        Text(song.artist).font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(1)
                                    }
                                    .frame(maxWidth: 180, alignment: .leading)
                                    Button { store.core.playServerSongs(generation: generation, start: UInt32(index)) } label: { Image(systemName: "play.fill") }
                                        .buttonStyle(.borderless)
                                        .accessibilityLabel("Play")
                                }
                                .padding(6)
                                .background(store.colors.raised, in: RoundedRectangle(cornerRadius: Radius.small, style: .continuous))
                            }
                        }
                    }
                }
                .padding(.horizontal, 24)
                .padding(.bottom, 8)
            }
        }
        .task(id: store.search) {
            found = []
            let text = store.search.trimmingCharacters(in: .whitespaces)
            guard text.count >= 2, !store.servers.isEmpty else { return }
            try? await Task.sleep(for: .milliseconds(400))
            if Task.isCancelled { return }
            let core = store.core
            generation = core.searchServers(query: text)
            for _ in 0..<6 {
                try? await Task.sleep(for: .milliseconds(600))
                if Task.isCancelled { return }
                let songs = core.serverResults(generation: generation)
                if !songs.isEmpty { found = songs; break }
            }
        }
    }
}

/// A way out of an empty page.
enum Step {
    case clearSearch, palette, songs, addFolder, importing

    var label: (String, String) {
        switch self {
        case .clearSearch: ("Clear search", "xmark")
        case .palette: ("Search everything", "command")
        case .songs: ("Browse songs", "music.note")
        case .addFolder: ("Add music folder", "folder.badge.plus")
        case .importing: ("Import a library", "square.and.arrow.down")
        }
    }
}

struct Problem: View {
    private var store: Store { .shared }
    let title: String
    let detail: String
    let steps: [Step]

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: "magnifyingglass").font(.system(size: 28)).foregroundStyle(store.colors.ink3)
            Text(title).font(.needle(.title3).weight(.medium)).multilineTextAlignment(.center)
            Text(detail).foregroundStyle(store.colors.ink2).multilineTextAlignment(.center).frame(maxWidth: 460)
            HStack {
                ForEach(Array(steps.enumerated()), id: \.offset) { i, step in
                    let (label, icon) = step.label
                    Button { run(step) } label: { Label(label, systemImage: icon) }
                        .glassButton(prominent: i == 0)
                }
            }
            .padding(.top, 6)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func run(_ step: Step) {
        switch step {
        case .clearSearch: store.search = ""
        case .palette: store.palette = true
        case .songs: store.navigate(.songs)
        case .addFolder: store.addFolder()
        case .importing: store.navigate(.importing)
        }
    }
}

/// Rows that breathe while a long list loads.
struct Skeleton: View {
    private var store: Store { .shared }
    @State private var on = false
    /// Shown only once the load has taken 300 ms: a quick local load shows nothing new, not a
    /// grey flicker.
    @State private var late = false

    var body: some View {
        if late {
            bars
        } else {
            Color.clear.task {
                try? await Task.sleep(for: .milliseconds(300))
                if !Task.isCancelled { late = true }
            }
        }
    }

    private var bars: some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(0..<9, id: \.self) { i in
                HStack(spacing: 12) {
                    RoundedRectangle(cornerRadius: 6, style: .continuous).fill(store.colors.raised).frame(width: 36, height: 36)
                    VStack(alignment: .leading, spacing: 7) {
                        RoundedRectangle(cornerRadius: Radius.small, style: .continuous).fill(store.colors.raised).frame(width: 160 + CGFloat(i % 3) * 50, height: 10)
                        RoundedRectangle(cornerRadius: Radius.small, style: .continuous).fill(store.colors.raised.opacity(0.7)).frame(width: 110 + CGFloat(i % 4) * 30, height: 8)
                    }
                }
            }
            Spacer()
        }
        .padding(24)
        .frame(maxWidth: .infinity, alignment: .leading)
        // Still, half way, with Reduce motion (turned on while it breathes too).
        .opacity(store.motion ? (on ? 1 : 0.45) : 0.7)
        .onAppear {
            guard store.motion else { return }
            withAnimation(.easeInOut(duration: 0.7).repeatForever()) { on = true }
        }
    }
}

/// The shelf under a SHORT list only: "Recently played" on Songs, Favorites and Recently
/// added; "More by <artist>" on an album's page; none elsewhere (a playlist has none).
struct ShortListShelf: View {
    private var store: Store { .shared }
    let route: Route
    let tracks: [Track]
    @State private var albums: [AlbumSummary] = []

    var body: some View {
        Group {
            if !albums.isEmpty {
                Shelf(title: title, detail: "", albums: albums)
            }
        }
        .task(id: "\(route)|\(tracks.first?.id ?? "")|\(store.libraryVersion)") { albums = await load() }
    }

    private var title: String {
        if case .album = route, let first = tracks.first { return "More by \(first.displayAlbumArtist)" }
        return "Recently played"
    }

    private func load() async -> [AlbumSummary] {
        switch route {
        case .songs, .favorites, .recent:
            let home = JSON.decode(HomeData.self, await store.load { try $0.homeJson() })
            return Array((home?.recent ?? []).prefix(12))
        case .album:
            guard let first = tracks.first else { return [] }
            let artist = first.displayAlbumArtist, album = first.album
            let all = JSON.decode([AlbumSummary].self, await store.load { try $0.albumsJson(query: "") }) ?? []
            return Array(all.filter { $0.artist == artist && $0.album != album }.prefix(12))
        default:
            return []
        }
    }
}
