import SwiftUI

/// One row of the song table: its place in the list, and the song.
struct SongRow: Identifiable, Hashable {
    let index: Int
    let track: Track
    var id: Int { index }

    var title: String { track.title }
    var artist: String { track.artist }
    var album: String { track.album }
    var albumArtist: String { track.albumArtist }
    var genre: String { track.genre }
    var year: Int { track.year }
    var format: String { track.format }
    var bitrate: Int { track.bitrate }
    var sampleRate: Int { track.sampleRate }
    var bpm: Double { track.bpm ?? 0 }
    var plays: Int { track.playCount }
    var lastPlayed: Int { track.lastPlayed ?? 0 }
    var added: Int { track.addedAt }
    var rating: Int { track.rating }
    var duration: Double { track.duration }
    var number: Int { track.trackNumber }
}

/// The song table: choose its columns (right-click the header), drag them to reorder or
/// resize, click one to sort. Double-click or Return plays; songs drag to playlists, the queue,
/// and Favorites; a playlist's own songs drag into a new order.
struct SongTable: View {
    private var store: Store { .shared }
    let model: SongsModel
    let route: Route
    /// Told the height of all its rows (and the header), so its glass card ends after the last
    /// row and a list that fits does not scroll.
    var contentHeight: (CGFloat) -> Void = { _ in }
    @State private var selection: Set<Int> = []
    @State private var sortOrder: [KeyPathComparator<SongRow>] = []
    @AppStorage("song-columns") private var savedColumns = Data()
    @State private var columns = TableColumnCustomization<SongRow>()

    private var albumView: Bool { route.isAlbumPage }
    /// A playlist of picked songs in its own order: songs can be moved about and taken out.
    private var arrangeable: Bool {
        model.playlistID != nil && model.playlist?.mayReorder != false && store.sort == nil && store.search.isEmpty
    }
    /// Songs can be taken out (an account's "Liked music" too, which cannot be reordered).
    private var removable: Bool {
        model.playlistID != nil && model.playlist?.mayRemove != false && store.search.isEmpty
    }
    private var compact: Bool { store.compactRows }

    private var rows: [SongRow] {
        model.tracks.enumerated().map { SongRow(index: model.offset + $0.offset, track: $0.element) }
    }

    private static let fields: [PartialKeyPath<SongRow>: String] = [
        \SongRow.title: "title", \SongRow.artist: "artist", \SongRow.album: "album", \SongRow.albumArtist: "album_artist",
        \SongRow.genre: "genre", \SongRow.year: "year", \SongRow.format: "format", \SongRow.bitrate: "bitrate",
        \SongRow.sampleRate: "sample_rate", \SongRow.bpm: "bpm", \SongRow.plays: "play_count",
        \SongRow.lastPlayed: "last_played", \SongRow.added: "added_at", \SongRow.rating: "rating",
        \SongRow.duration: "duration", \SongRow.number: "track_number",
    ]

    private typealias Columns = TableColumnBuilder<SongRow, KeyPathComparator<SongRow>>

    var body: some View {
        let rows = rows
        Table(of: SongRow.self, selection: $selection, sortOrder: $sortOrder, columnCustomization: shownColumns(rows)) {
            mainColumns
            moreColumns
        } rows: {
            ForEach(rows) { row in
                TableRow(row)
                    .draggable(row.track.id)
            }
            .dropDestination(for: String.self) { index, ids in
                guard arrangeable, let playlist = model.playlistID else { return }
                let before = index < rows.count ? rows[index].track.id : nil
                Task {
                    guard let saved = await store.ask({ try $0.placeInPlaylist(id: playlist, ids: ids, before: before) }) else { return }
                    store.playlistSaved(saved, from: playlist, follow: true, done: nil)
                }
            }
        }
        .tableStyle(.inset(alternatesRowBackgrounds: false))
        // Scrolled down, the page's header folds into the title bar: past 48 points it folds,
        // and it opens again only back near the top (under 8), so it never flickers between
        // the two at one place.
        .onScrollGeometryChange(for: Bool.self) { geometry in
            store.headerFolded ? geometry.contentOffset.y >= 8 : geometry.contentOffset.y > 48
        } action: { _, folded in
            if store.headerFolded != folded { store.headerFolded = folded }
        }
        .onScrollGeometryChange(for: CGFloat.self) { geometry in
            geometry.contentSize.height + geometry.contentInsets.top + geometry.contentInsets.bottom
        } action: { _, height in
            contentHeight(height)
        }
        .scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, compact ? 26 : 44)
        .contextMenu(forSelectionType: Int.self) { ids in
            SongMenu(tracks: tracks(ids), route: route, arrangeable: removable, playlistID: model.playlistID)
        } primaryAction: { ids in
            play(ids)
        }
        .onKeyPress(.return, phases: .down) { press in
            let ids = selection
            guard !ids.isEmpty else { return .ignored }
            if press.modifiers.contains(.shift) { store.playNext(tracks(ids).map(\.id)); return .handled }
            if press.modifiers.contains(.command) { store.enqueue(tracks(ids).map(\.id)); return .handled }
            play(ids)
            return .handled
        }
        .onDeleteCommand {
            guard removable, let playlist = model.playlistID else { return }
            removeFromPlaylist(playlist, tracks(selection).map(\.id))
        }
        .onChange(of: selection) { _, ids in
            let chosen = tracks(ids)
            store.selectedTracks = chosen
            if chosen.count == 1 { store.focused = chosen[0] }
        }
        // A new list (sorted, filtered, changed): the same songs stay chosen, wherever they
        // are now, so the menus act on them and not on whatever took their places.
        .onChange(of: model.version) { _, _ in
            let chosen = Set(store.selectedTracks.map(\.id))
            let next = Set(rows.filter { chosen.contains($0.track.id) }.map(\.id))
            if next != selection { selection = next } else { store.selectedTracks = tracks(next) }
        }
        .onChange(of: sortOrder) { _, order in
            guard let first = order.first, let field = Self.fields[first.keyPath] else { store.sort = nil; return }
            store.sort = (field, first.order == .forward)
        }
        .onChange(of: columns) { _, value in savedColumns = (try? JSONEncoder().encode(value)) ?? Data() }
        .onAppear {
            if let saved = try? JSONDecoder().decode(TableColumnCustomization<SongRow>.self, from: savedColumns) { columns = saved }
            if let (field, ascending) = store.sort, let path = Self.fields.first(where: { $0.value == field })?.key {
                sortOrder = Self.comparator(path, ascending).map { [$0] } ?? []
            }
        }
    }

    /// The columns as chosen, with any column that has no value in any row left out (only for
    /// showing: the choice kept stays the listener's own).
    private func shownColumns(_ rows: [SongRow]) -> Binding<TableColumnCustomization<SongRow>> {
        let empty = Self.emptyColumns(rows)
        return Binding(get: {
            var shown = columns
            for id in empty { shown[visibility: id] = .hidden }
            return shown
        }, set: { new in
            var kept = new
            for id in empty { kept[visibility: id] = columns[visibility: id] }
            columns = kept
        })
    }

    /// The columns with no value in any row.
    private static func emptyColumns(_ rows: [SongRow]) -> [String] {
        guard !rows.isEmpty else { return [] }
        let checks: [(String, (SongRow) -> Bool)] = [
            ("artist", { !$0.artist.isEmpty }), ("album", { !$0.album.isEmpty }), ("album_artist", { !$0.albumArtist.isEmpty }),
            ("genre", { !$0.genre.isEmpty }), ("year", { $0.year > 0 }), ("quality", { !$0.track.quality.isEmpty }),
            ("bitrate", { $0.bitrate > 0 }), ("sample_rate", { $0.sampleRate > 0 }), ("bpm", { $0.bpm > 0 }),
            ("plays", { $0.plays > 0 }), ("last_played", { $0.lastPlayed > 0 }), ("added", { $0.added > 0 }),
            ("rating", { $0.rating > 0 }),
        ]
        return checks.filter { _, has in !rows.contains(where: has) }.map(\.0)
    }


    /// The title's and the album's ideal widths, from the longest texts of the first rows (the
    /// cover and the gaps added to the title's).
    private var widths: (title: CGFloat, album: CGFloat) {
        let rows = model.tracks.prefix(300)
        let font = NSFont.systemFont(ofSize: 13, weight: .medium)
        func width(_ text: String) -> CGFloat { (text as NSString).size(withAttributes: [.font: font]).width }
        let title = rows.map { max(width($0.title), width($0.displayArtist) * 0.92) }.max() ?? 240
        let album = rows.map { width($0.displayAlbum) }.max() ?? 160
        let cover: CGFloat = albumView ? 0 : (compact ? 32 : 46)
        return (min(560, max(240, title + cover + 24)), min(300, max(90, album + 20)))
    }
    private var playing: String? { store.playingID }

    private var colors: Palette { store.colors }

    @Columns private var mainColumns: some TableColumnContent<SongRow, KeyPathComparator<SongRow>> {
        TableColumn("#", value: \.number) { row in
            NumberCell(row: row, playing: row.track.id == playing, trackNumbers: albumView && store.sort == nil)
        }
        .width(min: 28, ideal: 36, max: 60)
        .customizationID("number")

        TableColumn("Title", value: \.title) { row in
            TitleCell(track: row.track, playing: row.track.id == playing, cover: !albumView, compact: compact,
                      showArtist: !albumView || (row.artist != row.albumArtist && !row.albumArtist.isEmpty))
        }
        // The title gets its room first: its ideal from its longest text (and a minimum), the
        // album only as wide as its longest name needs (at most 300).
        .width(min: 200, ideal: widths.title)
        .customizationID("title")
        .disabledCustomizationBehavior(.visibility)

        TableColumn("Artist", value: \.artist) { row in Text(row.track.displayArtist).foregroundStyle(colors.ink2) }
            .width(min: 80, ideal: 160)
            .customizationID("artist")
            .defaultVisibility(.hidden)
        TableColumn("Album", value: \.album) { row in
            // A music video has no album: nothing, never "Unknown album".
            Text(row.track.isVideo ? "" : row.track.displayAlbum).foregroundStyle(colors.ink2)
        }
        // A most width, so the title gets its room first.
        .width(min: 80, ideal: widths.album, max: 300)
        .customizationID("album")
        .defaultVisibility(albumView ? .hidden : .automatic)
        TableColumn("Album artist", value: \.albumArtist) { row in Text(row.albumArtist).foregroundStyle(colors.ink2) }
            .width(min: 80, ideal: 160)
            .customizationID("album_artist")
            .defaultVisibility(.hidden)
        TableColumn("Genre", value: \.genre) { row in Text(row.genre).foregroundStyle(colors.ink2) }
            .width(min: 60, ideal: 120)
            .customizationID("genre")
            .defaultVisibility(.hidden)
        TableColumn("Year", value: \.year) { row in Text(row.year > 0 ? String(row.year) : "").monospacedDigit().foregroundStyle(colors.ink2) }
            .width(min: 40, ideal: 56)
            .customizationID("year")
            .defaultVisibility(.hidden)
        TableColumn("Quality", value: \.format) { row in
            // The quality badge, the exact format under the pointer.
            QualityBadge(level: row.track.qualityLevel, format: row.track.formatName, detail: row.track.quality, small: true)
        }
            .width(min: 60, ideal: 108, max: 130)
            .customizationID("quality")
    }

    @Columns private var moreColumns: some TableColumnContent<SongRow, KeyPathComparator<SongRow>> {
        TableColumn("Bitrate", value: \.bitrate) { row in Text(row.bitrate > 0 ? "\(row.bitrate) kbps" : "").monospacedDigit().foregroundStyle(colors.ink3) }
            .width(min: 50, ideal: 76)
            .customizationID("bitrate")
            .defaultVisibility(.hidden)
        TableColumn("Sample rate", value: \.sampleRate) { row in Text(khz(row.sampleRate)).monospacedDigit().foregroundStyle(colors.ink3) }
            .width(min: 60, ideal: 88)
            .customizationID("sample_rate")
            .defaultVisibility(.hidden)
        TableColumn("BPM", value: \.bpm) { row in Text(row.bpm > 0 ? String(format: "%.0f", row.bpm) : "").monospacedDigit().foregroundStyle(colors.ink3) }
            .width(min: 36, ideal: 52)
            .customizationID("bpm")
            .defaultVisibility(.hidden)
        TableColumn("Plays", value: \.plays) { row in Text(row.plays > 0 ? String(row.plays) : "").monospacedDigit().foregroundStyle(colors.ink3) }
            .width(min: 36, ideal: 52)
            .customizationID("plays")
            .defaultVisibility(.hidden)
        TableColumn("Last played", value: \.lastPlayed) { row in Text(day(row.track.lastPlayed)).foregroundStyle(colors.ink3) }
            .width(min: 70, ideal: 104)
            .customizationID("last_played")
            .defaultVisibility(.hidden)
        TableColumn("Added", value: \.added) { row in Text(day(row.added)).foregroundStyle(colors.ink3) }
            .width(min: 70, ideal: 96)
            .customizationID("added")
            .defaultVisibility(.hidden)
        TableColumn("Rating", value: \.rating) { row in
            Stars(rating: row.rating, size: 10) { store.rate([row.track.id], $0) }
        }
        .width(min: 70, ideal: 84)
        .customizationID("rating")
        .defaultVisibility(.hidden)
        TableColumn("") { row in
            Heart(on: row.track.favorite) { store.rate([row.track.id], row.track.favorite ? 0 : 5) }
        }
        .width(24)
        .customizationID("heart")
        TableColumn("Time", value: \.duration) { row in
            // No length known (a source's song with none): an empty cell, never "0:00".
            Text(row.duration > 0 ? clock(row.duration) : "").monospacedDigit().foregroundStyle(colors.ink3)
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .width(min: 44, ideal: 52, max: 80)
        .customizationID("time")
    }

    private static func comparator(_ path: PartialKeyPath<SongRow>, _ ascending: Bool) -> KeyPathComparator<SongRow>? {
        let order: SortOrder = ascending ? .forward : .reverse
        switch path {
        case let p as KeyPath<SongRow, String>: return KeyPathComparator(p, order: order)
        case let p as KeyPath<SongRow, Int>: return KeyPathComparator(p, order: order)
        case let p as KeyPath<SongRow, Double>: return KeyPathComparator(p, order: order)
        default: return nil
        }
    }

    private func tracks(_ ids: Set<Int>) -> [Track] {
        model.tracks.enumerated().filter { ids.contains(model.offset + $0.offset) }.map(\.element)
    }

    /// Plays from the song double-clicked (all the page holds, so Repeat comes round), or the
    /// songs chosen when there are several.
    private func play(_ ids: Set<Int>) {
        let chosen = tracks(ids)
        if chosen.count > 1 {
            store.play(chosen)
        } else if let index = ids.first {
            if model.rule.range(of: #"\b(shuffle|random)\b"#, options: .regularExpression) != nil {
                // Its rule shuffles: run again, it would put another song at this place.
                store.play(model.tracks, from: max(0, index - model.offset))
            } else {
                store.playPage(rule: model.rule, playlist: model.playlistID, start: index)
            }
        }
    }

    private func removeFromPlaylist(_ playlist: String, _ ids: [String]) {
        Task {
            guard let saved = await store.ask({ try $0.removeSongsFromPlaylist(id: playlist, ids: ids) }) else { return }
            selection = []
            store.playlistSaved(saved, from: playlist, follow: true,
                                done: "Took \(count(Int(saved.changed), "song")) out of “\(model.playlist?.name ?? "the playlist")”.")
        }
    }

    private func khz(_ rate: Int) -> String {
        guard rate > 0 else { return "" }
        let k = Double(rate) / 1000
        return k.rounded() == k ? "\(Int(k)) kHz" : String(format: "%.1f kHz", k)
    }
}

/// The title cell: the cover, the title (marked when the file is missing), and the artist.
struct TitleCell: View {
    private var store: Store { .shared }
    let track: Track
    let playing: Bool
    let cover: Bool
    let compact: Bool
    let showArtist: Bool

    var body: some View {
        let colors = store.colors
        HStack(spacing: 10) {
            if cover, track.isVideo {
                // A music video in a playlist: its wide picture (16:9), as a video shows elsewhere.
                let side: CGFloat = compact ? 22 : 36
                Artwork(path: track.catalogue?.picture.flatMap { $0.isEmpty ? nil : $0 } ?? track.artwork,
                        seed: track.title + track.displayArtist, size: Int(side * 4))
                    .frame(width: side * 16 / 9, height: side)
                    .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
            } else if cover {
                Cover(path: track.artwork, seed: track.album + track.displayAlbumArtist, side: compact ? 22 : 36, corner: 4)
            }
            let title = HStack(spacing: 6) {
                Text(track.title)
                    .fontWeight(.medium)
                    .foregroundStyle(playing ? colors.accent : track.missing || Streaming.shared.notOut(track) ? colors.ink3 : colors.ink)
                    .lineLimit(1)
                if track.isVideo { VideoSign() }
                // A song from Apple Music or a plugin: its source's mark (DESIGN part 7).
                if let source = Streaming.shared.mark(of: track), store.settings.serverMark || Streaming.shared.isSourceOnly(track) {
                    SourceRowSigns(track: track, source: source)
                } else if track.streamed && store.settings.serverMark {
                    Image(systemName: "server.rack")
                        .font(.needle(.caption2))
                        .foregroundStyle(colors.ink3)
                        .help("From your music server")
                        .accessibilityLabel("From your music server")
                }
                if track.missing {
                    // Never squeezed: the title is what gets cut.
                    Text("Missing file").font(.needle(.caption2)).padding(.horizontal, 5).padding(.vertical, 1)
                        .background(colors.danger.opacity(0.14), in: RoundedRectangle(cornerRadius: Radius.small, style: .continuous))
                        .foregroundStyle(colors.danger)
                        .fixedSize()
                }
            }
            if compact {
                HStack(spacing: 8) {
                    title
                    if showArtist { Text(track.displayArtist).foregroundStyle(colors.ink2).lineLimit(1) }
                }
            } else {
                VStack(alignment: .leading, spacing: 2) {
                    title
                    if showArtist { Text(track.displayArtist).font(.needle(.callout)).foregroundStyle(colors.ink2).lineLimit(1) }
                }
            }
        }
        .padding(.vertical, compact ? 1 : 3)
    }
}

/// The "#" cell: the song's place (or track number on an album page), or bars for the one
/// playing.
struct NumberCell: View {
    private var store: Store { .shared }
    let row: SongRow
    let playing: Bool
    let trackNumbers: Bool

    var body: some View {
        let label = trackNumbers && row.number > 0 ? String(row.number) : (row.index + 1).formatted()
        ZStack(alignment: .trailing) {
            if playing {
                Equalizer(color: store.colors.accent, playing: store.isPlaying).frame(width: 14, height: 12)
            } else {
                Text(label).foregroundStyle(store.colors.ink3).monospacedDigit()
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

/// The heart: a favorite or not.
struct Heart: View {
    private var store: Store { .shared }
    let on: Bool
    var size: CGFloat = 12
    /// Over the big player's dark colours: white when off.
    var light = false
    let action: () -> Void
    /// Clicks, for the heart's bounce (at the click, not when the library says so).
    @State private var clicks = 0

    var body: some View {
        Button {
            clicks += 1
            action()
        } label: {
            Image(systemName: on ? "heart.fill" : "heart")
                .font(.system(size: size))
                .foregroundStyle(on ? store.colors.accent : light ? Color.white.opacity(0.6) : store.colors.ink3)
                .bounce(on: clicks)
        }
        .buttonStyle(.borderless)
        .help(on ? "Remove from favorites" : "Add to favorites")
        .accessibilityLabel(on ? "Remove from favorites" : "Add to favorites")
    }
}

/// Five stars to rate with; clicking the stars a song has takes them away.
struct Stars: View {
    private var store: Store { .shared }
    let rating: Int
    var size: CGFloat = 14
    /// Over the big player's dark colours: white when off.
    var light = false
    let set: (Int) -> Void

    var body: some View {
        HStack(spacing: light ? 4 : 1) {
            ForEach(1...5, id: \.self) { star in
                Button { set(rating == star ? 0 : star) } label: {
                    Image(systemName: rating >= star ? "star.fill" : "star")
                        .font(.system(size: size))
                        .foregroundStyle(rating >= star ? store.colors.accent : light ? Color.white.opacity(0.3) : store.colors.ink3)
                }
                .buttonStyle(.borderless)
                .help("Rate \(star) of 5")
                .accessibilityLabel("Rate \(star) of 5")
                .accessibilityAddTraits(rating >= star ? .isSelected : [])
            }
        }
    }
}

/// Bouncing bars for the song playing: still bars while paused, with Reduce motion, and while
/// the window cannot be seen.
struct Equalizer: View {
    let color: Color
    let playing: Bool

    var body: some View {
        let store = Store.shared
        let moving = playing && store.motion && store.mainVisible
        TimelineView(.animation(minimumInterval: 1 / 12, paused: !moving)) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            HStack(alignment: .bottom, spacing: 2) {
                ForEach(0..<3, id: \.self) { i in
                    let level = moving ? 0.35 + 0.65 * abs(sin(t * (3.1 + Double(i) * 1.7) + Double(i))) : playing ? [0.55, 0.9, 0.7][i] : 0.3
                    Capsule().fill(color).frame(width: 3).frame(height: 12 * level)
                }
            }
            .frame(height: 12, alignment: .bottom)
        }
    }
}
