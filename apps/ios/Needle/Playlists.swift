import PhotosUI
import SwiftUI

/// A playlist: its songs to play, take out, and move; its name, words, rule, and picture.
/// A server's read-only playlist (another person's, or a server's smart one) only plays: its
/// name and songs stay as the server has them. A change that went to a copy (the playlist
/// changed on the server meanwhile, or left Needle) moves the page to the copy.
struct PlaylistView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.wide) private var wide
    @State private var pageWidth: CGFloat = 0
    let playlist: Playlist
    @State private var detail: PlaylistDetail?
    @State private var editing = false
    @State private var picture: PhotosPickerItem?
    @State private var picking = false
    @State private var exported: URL?
    @State private var moving = false
    @State private var deleting = false
    @State private var selecting = false
    @State private var selected = Set<String>()
    /// The playlist as it is now (its picture, after a change).
    @State private var current: Playlist?
    /// Scrolled past the picture and name: the bar shows the name.
    @State private var pastHeader = false
    /// The playlist shown, when a change moved the page to a copy (else `playlist`'s).
    @State private var shownID: String?
    /// It left the library while its page was open (a sync took it away).
    @State private var gone = false
    /// Deleted from this page: the page goes, without saying it was removed.
    @State private var deleted = false
    /// Why it could not be read, when it could not.
    @State private var problem: String?
    @State private var tries = 0

    private var id: String { shownID ?? playlist.id }
    private var name: String { detail?.name ?? current?.name ?? playlist.name }
    private var readOnly: Bool { detail?.readOnly ?? current?.readOnly ?? playlist.readOnly }
    /// A source's playlist (Search, Home): its songs from its source, read-only here.
    private var sourceList: CataloguePlaylist? { store.streaming.cataloguePlaylist(playlist) }
    /// Its songs as the source gave them (they play through the source).
    @State private var sourceSongs: [CatalogueSong]?
    /// A source's playlist as ONE list in its own order: songs and music videos (rows).
    @State private var sourceRows: [CataloguePlaylistRow]?
    /// Items of a source's playlist that are not available.
    @State private var unavailable: UInt32 = 0
    /// An account playlist whose songs wait: being read now, or why they could not be.
    @State private var readingSongs = false
    @State private var readProblem: String?
    @State private var late = false
    /// What can be done to it here (a playlist on Apple Music takes only new songs).
    private var canRename: Bool { detail?.canRename ?? current?.canRename ?? playlist.canRename }
    private var canReorder: Bool { detail?.canReorder ?? current?.canReorder ?? playlist.canReorder }
    private var canRemove: Bool { detail?.canRemoveSongs ?? current?.canRemoveSongs ?? playlist.canRemoveSongs }
    private var canDelete: Bool { detail?.canDelete ?? current?.canDelete ?? playlist.canDelete }

    var body: some View {
        Group {
            if gone {
                ContentUnavailableView("This playlist was removed.", systemImage: "music.note.list")
            } else if detail == nil, let problem {
                LoadProblem(title: "Could not open “\(name)”", words: problem) { tries += 1 }
            } else {
                list
            }
        }
        .navigationTitle(pastHeader && !gone ? name : "")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
        // Stars too: a smart playlist's rule can be by them.
        .task(id: "\(id)|\(store.libraryVersion)|\(store.ratingVersion)|\(tries)") { await reload() }
    }

    private var list: some View {
        let songs = detail?.songs ?? []
        // Songs picked by a rule, or kept as the server has them: none taken out or moved here.
        let fixed = detail?.rule != nil || readOnly
        let noRemove = fixed || !canRemove, noMove = fixed || !canReorder
        let beside = wide && pageWidth >= 600
        return List(selection: selecting ? $selected : nil) {
            Group {
                if beside { besideHeader(songs) } else { header(songs) }
            }
            .frame(maxWidth: .infinity)
            .listRowSeparator(.hidden)
            .listRowBackground(Color.clear)
            .selectionDisabled()
            // Each row keeps its own id (a song can be in a playlist twice), so the row taken
            // out or moved is that one.
            ForEach(Array(Store.rowIDs(songs).enumerated()), id: \.element.id) { i, row in
                SongRow(song: row.song) { play(songs, from: i) }
                    .tag(row.song.id)
                    // Beside the picture, the rows lie on the page and its glow.
                    .listRowBackground(beside ? Color.clear : nil)
            }
            .onDelete(perform: noRemove ? nil : { rows in
                guard let detail else { return }
                // From the end, so the places before stay right.
                let taken = rows.sorted(by: >).map { (detail.positions[$0], detail.songs[$0].id) }
                let id = detail.id
                // Gone from the screen at once; the playlist is read again once the core is done.
                withMotion(.snappy) {
                    self.detail?.songs.remove(atOffsets: rows)
                    self.detail?.positions = Self.positions(detail.positions, without: rows)
                }
                Task {
                    let saves = await store.ask { core in
                        // A save that went to a copy: the rest go to the copy too.
                        var target = id
                        var saves: [PlaylistSaved] = []
                        for (at, song) in taken {
                            let saved = try core.removeFromPlaylist(id: target, index: at, song: song)
                            target = saved.copyId ?? saved.id
                            saves.append(saved)
                        }
                        return saves
                    }
                    if let saves { follow(saves) } else { await reload() }
                }
            })
            .onMove(perform: noMove ? nil : { from, to in
                guard let detail, let first = from.first else { return }
                let target = to > first ? to - 1 : to
                let (a, b) = (detail.positions[first], detail.positions[min(target, detail.positions.count - 1)])
                let (id, song) = (detail.id, detail.songs[first].id)
                self.detail?.songs.move(fromOffsets: from, toOffset: to)
                Task {
                    if let saved = await store.ask({ try $0.moveInPlaylist(id: id, from: a, to: b, song: song) }) {
                        follow([saved])
                    } else {
                        await reload()
                    }
                }
            })
            if sourceList != nil, detail == nil, late {
                PlaceholderRows(count: 6).listRowSeparator(.hidden).listRowBackground(Color.clear).selectionDisabled()
            }
        }
        .listStyle(.plain)
        .readableWidth(1180)
        .background(alignment: .top) {
            if beside, let shown = current ?? Optional(playlist) {
                HeaderGlow(path: shown.picture ?? shown.artwork, seed: shown.name, look: .plain(store.colors))
            }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { pageWidth = $0 }
        .onScrollGeometryChange(for: Bool.self) { [beside] in $0.contentOffset.y > (beside ? 220 : 300) } action: { _, past in
            withFade(.easeOut(duration: 0.2)) { pastHeader = past }
        }
        .toolbar {
            if selecting {
                ToolbarItem(placement: .topBarLeading) { Button("Done") { selecting = false; selected = [] } }
                if !selected.isEmpty { SelectionActions(songs: songs.filter { selected.contains($0.id) }) }
            } else {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        if sourceList == nil { Button("Select", systemImage: "checkmark.circle") { selecting = true } }
                        if !readOnly, canRename {
                            Button("Edit", systemImage: "pencil") { editing = true }
                        }
                        if let source = sourceList {
                            // The page's rows, songs and videos in their order.
                            if let rows = sourceRows, !rows.isEmpty {
                                Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { store.queueRows(rows, next: true) }
                                Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") { store.queueRows(rows, next: false) }
                            }
                            if let list = sourceSongs, !list.isEmpty {
                                Button("Add to Library", systemImage: "plus.circle") { store.streaming.add(list) }
                            }
                            OpenInButton(source: source.source.name, url: source.webUrl)
                        } else if detail?.rule == nil {
                            Button("Choose a picture", systemImage: "photo") { picking = true }
                            if detail?.artwork != nil {
                                Button("Use the songs' covers", systemImage: "square.grid.2x2") {
                                    let id = self.id
                                    Task {
                                        if await store.ask({ try $0.setPlaylistPicture(id: id, path: nil) }) != nil { store.libraryChanged() }
                                    }
                                }
                            }
                        }
                        if sourceList == nil {
                            Button("Export as a playlist file", systemImage: "square.and.arrow.up") { export() }
                        }
                        if !readOnly, canDelete {
                            Divider()
                            Button("Delete Playlist", systemImage: "trash", role: .destructive) { deleting = true }
                        }
                    } label: { Image(systemName: "ellipsis") }
                }
            }
        }
        .environment(\.editMode, .constant(selecting ? .active : .inactive))
        .sheet(isPresented: $editing) {
            NavigationStack {
                PlaylistEditor(detail: detail, done: { Task { await reload() } }, saved: { follow([$0]) })
            }
        }
        .photosPicker(isPresented: $picking, selection: $picture, matching: .images)
        .onChange(of: picture) { _, item in
            guard let item else { return }
            Task {
                guard let data = try? await item.loadTransferable(type: Data.self) else { return }
                let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".jpg")
                try? data.write(to: url)
                let (id, path) = (self.id, url.path)
                if await store.ask({ try $0.setPlaylistPicture(id: id, path: path) }) != nil { store.libraryChanged() }
                picture = nil
            }
        }
        .fileMover(isPresented: $moving, file: exported) { _ in }
        .confirmationDialog("Delete “\(name)”?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete Playlist", role: .destructive) {
                let id = self.id
                Task {
                    deleted = true
                    if await store.ask({ try $0.deletePlaylist(id: id) }) != nil {
                        store.libraryChanged()
                        dismiss()
                    } else {
                        deleted = false
                    }
                }
            }
        } message: {
            Text(detail?.server ?? playlist.server ? "It is deleted on your music server too. The songs stay." : "The songs stay in your library.")
        }
    }

    /// The playlist's places of the rows left when `rows` are taken out: those after a row taken
    /// out move up one.
    /// The picture, the name, its words and rule, and Play and Shuffle, one under another.
    private func header(_ songs: [Song]) -> some View {
        VStack(spacing: 6) {
            PlaylistCover(playlist: current ?? playlist)
                .frame(width: 230, height: 230)
                .clipShape(.soft(Corner.cover))
                .shadow(color: .black.opacity(0.4), radius: 20, y: 12)
                .padding(.bottom, 10)
            Text(name).font(.needle(.title2).bold()).multilineTextAlignment(.center)
            about(songs, center: true)
            if !songs.isEmpty { PlayButtons(songs: songs, catalogue: sourceSongs, rows: sourceRows).padding(.top, 8) }
        }
    }

    /// A wide window's header, as the Mac's: the picture at the left, the rest beside it.
    private func besideHeader(_ songs: [Song]) -> some View {
        HStack(alignment: .bottom, spacing: 28) {
            PlaylistCover(playlist: current ?? playlist)
                .frame(width: 220, height: 220)
                .clipShape(.soft(Corner.cover))
                .shadow(color: .black.opacity(0.35), radius: 24, y: 12)
            VStack(alignment: .leading, spacing: 5) {
                Text(detail?.rule != nil ? "Smart playlist" : "Playlist").font(.needle(.subheadline).weight(.semibold)).foregroundStyle(.secondary)
                Text(name).font(.needleTitle(size: 38, relativeTo: .largeTitle)).lineLimit(2).minimumScaleFactor(0.7)
                about(songs, center: false)
                if !songs.isEmpty { PlayButtons(songs: songs, catalogue: sourceSongs, rows: sourceRows).padding(.top, 10) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 12)
        .padding(.top, 20)
        .padding(.bottom, 14)
    }

    /// Its words, its rule, the server's mark when it is read-only, and what it holds.
    @ViewBuilder
    private func about(_ songs: [Song], center: Bool) -> some View {
        if let words = detail?.description, !words.isEmpty {
            Text(words).font(.needle(.subheadline)).foregroundStyle(.secondary).multilineTextAlignment(center ? .center : .leading)
        }
        if let rule = detail?.rule {
            Label(rule, systemImage: "gearshape.2").font(.needle(.caption)).foregroundStyle(.secondary)
        }
        if let source = sourceList?.source ?? (playlist.server ? playlist.source : nil), SourceMark.isCatalogue(source) {
            // A source's playlist, or one that lives on Apple Music: its mark and name.
            SourceLine(source: source)
        } else if readOnly {
            Label("Read-only on the server", systemImage: "server.rack").font(.needle(.caption)).foregroundStyle(.secondary)
        }
        let waiting = current?.songsWaiting ?? playlist.songsWaiting
        if sourceList != nil, detail == nil {
            // Still coming: nothing is counted yet (never "0 songs").
            EmptyView()
        } else if sourceList != nil, songs.isEmpty {
            Text("\(sourceList?.source.name ?? "The source") gave no songs for this playlist.")
                .font(.needle(.footnote)).foregroundStyle(.secondary)
        } else if waiting || readingSongs {
            // An account playlist listed but not read yet: its listed count, then its songs.
            let listed = Int((current ?? playlist).listedCount)
            Text((listed > 0 ? count(listed, "song") + " · " : "") + (readProblem ?? "Loading songs…"))
                .font(.needle(.footnote)).foregroundStyle(.secondary)
        } else {
            // Every item counted: songs and videos ("3 songs · 9 videos").
            let videos = songs.filter(\.isVideo).count, tunes = songs.count - videos
            let seconds = songs.reduce(0) { $0 + $1.duration }
            let counted = videos == 0 ? count(tunes, "song") : tunes == 0 ? count(videos, "video") : count(tunes, "song") + " · " + count(videos, "video")
            Text(counted + (seconds > 0 ? " · " + clock(seconds) : "")).font(.needle(.footnote)).foregroundStyle(.secondary)
            if unavailable > 0 {
                Text(unavailable == 1 ? "1 item is not available" : "\(unavailable) items are not available")
                    .font(.needle(.footnote)).foregroundStyle(.secondary)
            }
        }
    }

    private static func positions(_ positions: [UInt32], without rows: IndexSet) -> [UInt32] {
        let removed = rows.map { positions[$0] }
        return positions.enumerated().filter { !rows.contains($0.offset) }.map { _, at in
            at - UInt32(removed.filter { $0 < at }.count)
        }
    }

    /// After changes were saved: tells the person where they went, and moves the page to the
    /// copy (or the playlist's new id) when they went there.
    private func follow(_ saves: [PlaylistSaved]) {
        guard let last = saves.last else { return }
        // The save that went elsewhere says so (later ones went to the same place).
        store.told(saves.first { $0.copyName != nil || $0.note != nil } ?? last, done: nil)
        let target = last.copyId ?? last.id
        if target != id {
            current = nil
            detail = nil
            withFade { shownID = target }
        }
        // Lists elsewhere show the copy too; this page reads it again with the new version.
        store.libraryChanged()
    }

    private func reload() async {
        guard !deleted, !gone else { return }
        if let source = sourceList { return await reloadSource(source) }
        let id = self.id
        switch await store.attempt({ try $0.playlistDetail(id: id) }) {
        case .success(let read):
            detail = read
            problem = nil
            // The covers of the songs on screen come first (an account's arrive a few at a time).
            let shown = Array(read.songs.prefix(60).map(\.id))
            if !shown.isEmpty { store.run { $0.wantCovers(ids: shown) } }
        case .failure(let error):
            // Gone from the library (a server sync took it away): say so, and go back.
            if await store.load({ try $0.playlists().contains { $0.id == id } }) == false {
                guard !deleted else { return }
                withFade { gone = true }
                store.message = "This playlist was removed."
                try? await Task.sleep(for: .seconds(1.2))
                dismiss()
            } else {
                problem = error.words
            }
            return
        }
        // The whole list only when the picture changed (or the first time): it is costly.
        if current == nil || current?.picture != detail?.artwork || Int(current?.songs ?? 0) != detail?.songs.count
            || current?.artwork != (detail?.artwork ?? detail?.songs.first(where: { $0.artwork != nil })?.artwork) {
            current = await store.load { try $0.playlists().first { $0.id == id } } ?? nil
        }
        // An account playlist listed but not read yet: its songs are read now (up to a minute,
        // off the main thread), then the playlist is read again; an error is its plain line.
        if (current ?? playlist).songsWaiting, !readingSongs {
            readingSongs = true
            readProblem = nil
            let answer = await store.attempt { try $0.readServerPlaylist(id: id) }
            readingSongs = false
            switch answer {
            case .success:
                current = await store.load { try $0.playlists().first { $0.id == id } } ?? nil
                if let read = await store.load({ try $0.playlistDetail(id: id) }) { detail = read }
            case .failure(let error):
                readProblem = error.words
            }
        }
    }

    /// A source's playlist, asked of its source when the page opens (a page opened again fills
    /// at once with the last answer, then asks again). Loading is its own state: placeholder
    /// rows after 300 ms, never "0 songs".
    private func reloadSource(_ source: CataloguePlaylist) async {
        let streaming = store.streaming
        if let kept = streaming.playlistPages[playlist.id] { show(kept) }
        let wait = Task { try? await Task.sleep(for: .milliseconds(300)); if !Task.isCancelled { late = true } }
        let answer = await streaming.playlistPage(source.source.id, source.id)
        wait.cancel()
        switch answer {
        case .success(let page):
            streaming.playlistPages[playlist.id] = page
            problem = nil
            show(page)
        case .failure(let error):
            if detail == nil { problem = error.words }
        }
    }

    private func show(_ page: CataloguePlaylistPage) {
        sourceSongs = page.songs
        // ONE list in the playlist's own order: songs and music videos (older answers: songs).
        let rows = page.rows.isEmpty ? page.songs.map { CataloguePlaylistRow.song(song: $0) } : page.rows
        sourceRows = rows
        unavailable = page.unavailable
        let streaming = store.streaming
        let shown: [Song] = rows.map { row in
            switch row {
            case .song(let song): streaming.song(song)
            case .video(let video): streaming.videoSong(video)
            }
        }
        let videos = rows.compactMap { row -> CatalogueVideo? in
            if case .video(let video) = row { return video }
            return nil
        }
        if !videos.isEmpty { VideoShow.shared.remember(videos) }
        // Its owner, unless that is the source itself (the mark line says it once).
        let owner = page.playlist.owner == page.playlist.source.name ? "" : page.playlist.owner
        detail = PlaylistDetail(id: playlist.id, name: page.playlist.title, description: owner, rule: nil,
                                songs: shown, positions: [], artwork: nil, server: true, readOnly: true,
                                source: page.playlist.source, canRename: false, canReorder: false, canRemoveSongs: false,
                                canDelete: false, canAddSongs: false)
    }

    /// Plays from the row pressed: a source's playlist through its source, its rows in their
    /// order from that row (songs as songs, videos as video items: play_catalogue_rows).
    private func play(_ songs: [Song], from i: Int) {
        if let rows = sourceRows, rows.indices.contains(i) {
            store.playRows(rows, from: i)
        } else if let sourceSongs {
            store.streaming.play(sourceSongs, from: i)
        } else {
            store.play(songs, from: i)
        }
    }

    private func export() {
        let name = self.name.replacingOccurrences(of: "/", with: "-")
        let path = FileManager.default.temporaryDirectory.appendingPathComponent(name + ".m3u8").path
        let id = self.id
        Task {
            if await store.ask({ try $0.exportPlaylist(id: id, path: path) }) != nil {
                exported = URL(fileURLWithPath: path)
                moving = true
            }
        }
    }
}

/// Makes a playlist or changes one: its name, its words, and, for a smart one, its rule.
struct PlaylistEditor: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    var detail: PlaylistDetail?
    /// Songs to put in a new playlist.
    var songs: [Song] = []
    /// A new playlist from this folder (and its own folders): its name filled in, and "Keep it
    /// up to date" (a smart playlist that takes the folder's new songs by itself).
    var folder: String? = nil
    let done: () -> Void
    /// Where a change to a playlist went (a copy, when it did not go to the playlist itself).
    var saved: (PlaylistSaved) -> Void = { _ in }
    @State private var name = ""
    @State private var words = ""
    /// What the editor showed at first (name, words): only what the person changes is saved.
    @State private var before = ("", "")
    @State private var smart = false
    @State private var rule = ""
    @State private var problem: String?
    @State private var hints: [Suggestion] = []
    /// Where a new playlist lives: "" in Needle, else a signed-in source's id (on its account).
    @State private var place = ""
    /// A folder's playlist takes the folder's new songs by itself.
    @State private var follow = false

    /// The sources a new playlist may live on: signed in, with playlists the account can edit.
    private var accounts: [CatalogueSource] { store.streaming.sources.filter { $0.signedIn && $0.canEditPlaylists } }

    var body: some View {
        Form {
            Section {
                TextField("Name", text: $name)
                TextField("Description", text: $words, axis: .vertical)
            }
            if folder != nil {
                Section {
                    Toggle(isOn: $follow) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Keep it up to date")
                            Text("New songs in this folder join by themselves").font(.needle(.footnote)).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            if detail == nil, folder == nil, !accounts.isEmpty {
                Section {
                    Picker("Where", selection: $place) {
                        Text("In Needle").tag("")
                        ForEach(accounts, id: \.id) { Text("On \($0.name)").tag($0.id) }
                    }
                }
            }
            if place.isEmpty && folder == nil && (detail == nil && songs.isEmpty || detail?.rule != nil) {
                Section {
                    if detail == nil { Toggle("Smart playlist", isOn: $smart) }
                    if smart || detail?.rule != nil {
                        TextField("rating is at least 4", text: $rule, axis: .vertical)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .font(.needle(.body).monospaced())
                        if !hints.isEmpty {
                            ScrollView(.horizontal) {
                                HStack {
                                    ForEach(Array(hints.prefix(8).enumerated()), id: \.offset) { _, hint in
                                        Button(hint.label) { rule = apply(hint, to: rule) }
                                            .buttonStyle(.glass).controlSize(.small)
                                    }
                                }
                            }
                            .scrollIndicators(.hidden)
                        }
                        if let problem { Text(problem).font(.needle(.caption)).foregroundStyle(.red) }
                    }
                } footer: {
                    if smart || detail?.rule != nil {
                        Text("A smart playlist follows a rule, as a search does: “genre = Jazz and year >= 1960”, “rating is at least 4”, “played in the last 30 days”.")
                    }
                }
            }
        }
        .navigationTitle(detail == nil ? "New playlist" : "Edit playlist")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            ToolbarItem(placement: .confirmationAction) {
                Button(detail == nil ? "Make" : "Save") { save() }
                    .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty || (smart && (rule.isEmpty || problem != nil)))
            }
        }
        .onAppear {
            if let folder, name.isEmpty { name = (folder as NSString).lastPathComponent }
            guard let detail else { return }
            name = detail.name
            words = detail.description
            before = (detail.name, detail.description)
            rule = detail.rule ?? ""
            smart = detail.rule != nil
        }
        .task(id: rule) {
            guard smart || detail?.rule != nil else { return }
            try? await Task.sleep(for: .milliseconds(200))
            let r = rule
            problem = r.isEmpty ? nil : await store.load { $0.checkRule(rule: r) } ?? nil
            hints = await store.load { $0.suggest(input: r, cursor: UInt32(r.utf16.count)) } ?? []
        }
    }

    private func save() {
        let (n, w, r) = (name, words, smart ? rule : nil)
        let ids = songs.map(\.id)
        Task {
            if let detail {
                let id = detail.id
                let (bn, bw) = before
                guard let result = await store.ask({ try $0.editPlaylist(id: id, name: n, description: w, rule: r, beforeName: bn, beforeDescription: bw) }) else { return }
                saved(result)
            } else {
                if let folder {
                    // Every library song of the folder, off the main thread (the core's order).
                    let keep = follow
                    guard await store.ask({ try $0.newPlaylistFromFolder(path: folder, name: n, follow: keep) }) != nil else { return }
                    store.message = "Made “\(n)”"
                } else if !place.isEmpty {
                    // On the account: one request; a failed one says so (and nothing is made).
                    let (source, sourceName) = (place, accounts.first { $0.id == place }?.name ?? "")
                    guard await store.ask({ try $0.catalogueCreatePlaylist(source: source, name: n, songs: ids) }) != nil else { return }
                    store.message = "Made “\(n)” on \(sourceName)"
                } else {
                    guard await store.ask({ try $0.createPlaylist(name: n, description: w, songs: ids, rule: r) }) != nil else { return }
                    store.message = "Made “\(n)”"
                }
            }
            store.libraryChanged()
            done()
            dismiss()
        }
    }
}

/// A completion for a rule or search, put in at its place.
func apply(_ hint: Suggestion, to text: String) -> String {
    let units = Array(text.utf16)
    let start = min(Int(hint.start), units.count), end = min(max(Int(hint.end), start), units.count)
    let before = String(utf16CodeUnits: Array(units[..<start]), count: start)
    let after = String(utf16CodeUnits: Array(units[end...]), count: units.count - end)
    return before + hint.insert + after
}

/// Adds songs to a playlist, or to a new one.
struct AddToPlaylistView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let songs: [Song]
    /// A whole folder (and its own folders) instead of songs: every library song in it, at the
    /// playlist's end, in one save (the core's `add_folder_to_playlist`).
    var folder: String? = nil
    @State private var playlists: [Playlist] = []
    @State private var making = false
    /// The playlist a folder is being put into (a big folder takes a moment): its row's sign.
    @State private var working: String?

    var body: some View {
        List {
            Button { making = true } label: { Label("New playlist", systemImage: "plus") }
            // Only playlists that take songs: not smart ones, nor those read-only on the server.
            ForEach(playlists.filter { !$0.smart && !$0.readOnly && $0.canAddSongs }) { playlist in
                Button {
                    if let folder { add(folder, to: playlist); return }
                    let (id, ids) = (playlist.id, songs.map(\.id))
                    Task {
                        // A playlist that lives on a service (Apple Music, a server) holds only
                        // that service's songs: the core says so, in its words.
                        if let line = await store.load({ $0.playlistRefuses(playlistId: id, songIds: ids) }) ?? nil {
                            store.message = line
                            return
                        }
                        if let saved = await store.ask({ try $0.addToPlaylist(id: id, songs: ids) }) {
                            // Never "Added to" a playlist the songs did not go to.
                            store.told(saved, done: "Added to “\(playlist.name)”")
                            store.libraryChanged()
                            dismiss()
                        }
                    }
                } label: {
                    HStack(spacing: 12) {
                        PlaylistCover(playlist: playlist).frame(width: 44, height: 44).clipShape(.soft(Corner.smallCover))
                        Text(playlist.name).foregroundStyle(.primary)
                        if working == playlist.id {
                            Spacer()
                            ProgressView().controlSize(.small)
                        }
                    }
                }
                .disabled(working != nil)
            }
        }
        .navigationTitle(folder != nil ? "Add Folder to Playlist" : songs.count == 1 ? "Add to Playlist" : "Add \(songs.count) songs")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        .navigationDestination(isPresented: $making) {
            if let folder { PlaylistEditor(folder: folder) { dismiss() } } else { PlaylistEditor(songs: songs) { dismiss() } }
        }
        .task { playlists = await store.load { try $0.playlists() } ?? [] }
    }

    /// The folder's songs into `playlist` (off the main thread), then one plain line: how many
    /// went in, and how many were there already or are missing when not 0. A refusal (a smart
    /// playlist, one on a service or a music server) is the core's sentence.
    private func add(_ folder: String, to playlist: Playlist) {
        let id = playlist.id
        working = id
        Task {
            let result = await store.ask { try $0.addFolderToPlaylist(id: id, path: folder) }
            working = nil
            guard let result else { return }
            var line = "Added \(count(Int(result.added), "song")) to \(playlist.name)"
            if result.already > 0 { line += ", \(result.already) \(result.already == 1 ? "was" : "were") already in it" }
            if result.missing > 0 { line += ", \(result.missing) \(result.missing == 1 ? "file is" : "files are") missing" }
            store.told(result.saved, done: line + ".")
            store.libraryChanged()
            dismiss()
        }
    }
}

/// What can be done with songs chosen in a list.
struct SelectionActions: ToolbarContent {
    @Environment(Store.self) private var store
    @Environment(WindowState.self) private var window
    let songs: [Song]

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .bottomBar) {
            Button("Play", systemImage: "play.fill") { store.play(songs) }
            Button("Play Next", systemImage: "text.line.first.and.arrowtriangle.forward") { store.playNext(songs) }
            Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") { store.enqueue(songs) }
            Menu {
                Button("Add to Playlist", systemImage: "music.note.list") { window.sheet = .addToPlaylist(songs) }
                Button("Add to Favorites", systemImage: "heart") {
                    let ids = songs.map(\.id)
                    Task {
                        _ = await store.ask { core in for id in ids where !core.isFavorite(id: id) { _ = try core.toggleFavorite(id: id) } }
                        store.ratingsChanged()
                    }
                    store.message = "Added to Favorites"
                }
                // Songs of a source that only streams (the core's word) are left out.
                let keepable = songs.filter { $0.fromServer && store.streaming.mayKeep($0) }
                if !keepable.isEmpty {
                    Button("Keep offline", systemImage: "arrow.down.circle") { store.keepOffline(keepable, keep: true) }
                    Button("Save to this \(Device.name)", systemImage: "square.and.arrow.down") { store.saveToPhone(keepable) }
                }
                if !songs.contains(where: \.fromServer) {
                    Button("Edit Tags", systemImage: "tag") { window.sheet = .tags(songs.map(\.id)) }
                }
            } label: { Image(systemName: "ellipsis.circle") }
        }
    }
}
