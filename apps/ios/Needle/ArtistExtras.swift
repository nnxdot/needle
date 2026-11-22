import PhotosUI
import SwiftUI

/// An artist's three pictures, as the core names them.
enum PictureKind: String, CaseIterable, Identifiable {
    case photo, banner, logo
    var id: String { rawValue }
    var title: String {
        switch self {
        case .photo: "Photo"
        case .banner: "Wide picture"
        case .logo: "Logo"
        }
    }
}

/// The artist page's picture menu: for the photo, the wide picture, and the logo, Choose
/// Picture… (from Photos), Pick from fanart.tv…, and Reset (back to the one Needle found).
struct ArtistPicturesMenu: View {
    @Environment(Store.self) private var store
    let name: String
    let changed: () -> Void
    @State private var own: [String] = []
    @State private var choosing: PictureKind?
    @State private var item: PhotosPickerItem?
    @State private var picking: PictureKind?
    @State private var online = true

    var body: some View {
        Menu {
            ForEach(PictureKind.allCases) { kind in
                Section(kind.title) {
                    Button("Choose Picture…", systemImage: "photo") { choosing = kind }
                    Button("Pick from fanart.tv…", systemImage: "sparkles.rectangle.stack") { picking = kind }
                        .disabled(!online)
                    if own.contains(kind.rawValue) {
                        Button("Reset", systemImage: "arrow.uturn.backward") { reset(kind) }
                    }
                }
            }
        } label: {
            Image(systemName: "photo.on.rectangle")
        }
        .accessibilityLabel("The artist's pictures")
        .photosPicker(isPresented: Binding(get: { choosing != nil }, set: { if !$0 { choosing = nil } }),
                      selection: $item, matching: .images)
        .onChange(of: item) { _, chosen in
            guard let chosen, let kind = choosing else { return }
            item = nil
            Task { await use(chosen, as: kind) }
        }
        .sheet(item: $picking) { kind in
            NavigationStack {
                FanartPickerView(name: name, kind: kind) {
                    Task { await readOwn() }
                    picturesChanged()
                }
            }
        }
        .task(id: "swap-\(name)") {
            // For tests: `-swap-artist-pictures <first> <second>` sets the photo, wide picture,
            // and logo to the first file, then 10 seconds later to the second, as choosing does.
            let args = CommandLine.arguments
            guard let i = args.firstIndex(of: "-swap-artist-pictures"), args.indices.contains(i + 2) else { return }
            for file in [args[i + 1], args[i + 2]] {
                try? await Task.sleep(for: .seconds(10))
                let name = name
                for kind in PictureKind.allCases {
                    _ = await store.ask { try $0.setArtistPicture(name: name, kind: kind.rawValue, path: file) }
                }
                await readOwn()
                picturesChanged()
            }
        }
        .task(id: name) {
            await readOwn()
            online = await store.load { try $0.playbackSettings().onlineMedia } ?? true
        }
    }

    private func readOwn() async {
        let name = name
        own = await store.load { core in
            PictureKind.allCases.filter { (try? core.ownArtistPicture(name: name, kind: $0.rawValue)) ?? nil != nil }.map(\.rawValue)
        } ?? []
    }

    /// The chosen photo, through a file the core copies.
    private func use(_ chosen: PhotosPickerItem, as kind: PictureKind) async {
        defer { choosing = nil }
        guard let data = try? await chosen.loadTransferable(type: Data.self) else {
            store.message = "That picture could not be read"
            return
        }
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("artist-picture-\(UUID().uuidString)")
        do { try data.write(to: file) } catch { return }
        let (name, path) = (name, file.path)
        let done = await store.ask { try $0.setArtistPicture(name: name, kind: kind.rawValue, path: path) } != nil
        try? FileManager.default.removeItem(at: file)
        if done {
            await readOwn()
            picturesChanged()
        }
    }

    private func reset(_ kind: PictureKind) {
        let name = name
        Task {
            if await store.ask({ try $0.resetArtistPicture(name: name, kind: kind.rawValue) }) != nil {
                await readOwn()
                picturesChanged()
            }
        }
    }

    /// A picture changed: the picture views read their files again, and the page its pictures.
    private func picturesChanged() {
        PictureChanges.shared.count += 1
        changed()
    }
}

/// All of fanart.tv's choices for one of an artist's pictures; a tap uses that one.
struct FanartPickerView: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    let name: String
    let kind: PictureKind
    let picked: () -> Void
    @State private var choices: [FanartPick]?
    @State private var busy: String?

    var body: some View {
        ScrollView {
            if let choices, choices.isEmpty {
                ContentUnavailableView("Nothing on fanart.tv", systemImage: "photo", description: Text("fanart.tv has no \(kind.title.lowercased()) of \(name)."))
            } else if let choices {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: kind == .photo ? 100 : 160), spacing: 10)], spacing: 10) {
                    ForEach(choices, id: \.url) { choice in
                        Button { pick(choice) } label: {
                            AsyncImage(url: URL(string: choice.preview)) { image in
                                image.resizable().scaledToFit()
                            } placeholder: {
                                Color.secondary.opacity(0.15)
                            }
                            .frame(height: kind == .photo ? 110 : 80)
                            .frame(maxWidth: .infinity)
                            // Grey behind logos: fanart.tv has white ones and black ones.
                            .background(kind == .logo ? Color(white: 0.42) : .clear)
                            .clipShape(.soft(Corner.small))
                            .overlay { if busy == choice.url { ProgressView() } }
                        }
                        .buttonStyle(Pressable())
                        .disabled(busy != nil)
                        .accessibilityLabel("A \(kind.title.lowercased()) from fanart.tv")
                    }
                }
                .padding()
                if choices.count == 1 {
                    Text("This is the only one fanart.tv has of this artist. Choose Picture… to use another.")
                        .font(.needle(.subheadline)).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal)
                }
            } else {
                ProgressView().padding(.top, 80)
            }
        }
        .navigationTitle(kind.title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        .task {
            let (name, kind) = (name, kind.rawValue)
            choices = await store.load { try $0.fanartChoices(name: name, kind: kind) } ?? []
        }
    }

    private func pick(_ choice: FanartPick) {
        busy = choice.url
        let (name, kind, url) = (name, kind.rawValue, choice.url)
        Task {
            let done = await store.ask { try $0.pickFanart(name: name, kind: kind, url: url) } != nil
            busy = nil
            if done {
                picked()
                dismiss()
            }
        }
    }
}

/// Settings › Library › Artist pictures: the slow search for every artist's photo, logo, and
/// wide picture (on Wi-Fi only), with how far it is and Check all now.
struct ArtistPicturesRow: View {
    @Environment(Store.self) private var store
    @State private var progress: PictureSweepProgress?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Toggle(isOn: Binding(get: { store.choices.artistPictures }, set: { on in store.updateChoices { $0.artistPictures = on } })) {
                SettingLabel(title: "Artist pictures", detail: detail, icon: "person.crop.square.fill", tint: .pink)
            }
            if store.choices.artistPictures, let progress, progress.total > 0, progress.done < progress.total {
                Button("Check all now") { store.core.checkAllArtistPictures() }
                    .disabled(progress.hurry)
                    .font(.needle(.subheadline))
            }
            if store.choices.artistPictures {
                Toggle(isOn: Binding(get: { store.choices.fewerLookupsOnMetered }, set: { on in store.updateChoices { $0.fewerLookupsOnMetered = on }; store.allowPictures() })) {
                    SettingLabel(title: "Fewer lookups on mobile data", detail: "The search waits for Wi-Fi on mobile data, a hotspot, or Low Data Mode.", icon: "antenna.radiowaves.left.and.right", tint: .green)
                }
            }
        }
        .task {
            while !Task.isCancelled {
                progress = await store.load { $0.pictureSweepProgress() }
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    private var detail: String {
        guard store.choices.artistPictures else { return "Photos, logos, and wide pictures for every artist, found slowly." }
        guard let progress, progress.total > 0 else { return "Finds every artist's photo, logo, and wide picture, one at a time." }
        if progress.done >= progress.total { return "All \(Int(progress.total).formatted()) artists looked for." }
        // On a phone it looks only on Wi-Fi.
        return "\(Int(progress.done).formatted()) of \(Int(progress.total).formatted()) artists looked for." + (progress.allowed ? "" : " Waits for Wi-Fi.")
    }
}

/// Every artist, in the order chosen (by name with an A–Z index at the side, most played,
/// most songs, or recently added), and only album artists when asked.
struct ArtistsView: View {
    @Environment(Store.self) private var store
    @State private var artists: [Artist]?
    @State private var filter = ""

    var body: some View {
        let byName = store.choices.artistOrder == "name" && filter.isEmpty
        List {
            if byName {
                ForEach(sections, id: \.0) { letter, group in
                    Section {
                        ForEach(group, id: \.name) { row($0).pageRow() }
                    } header: {
                        Text(letter)
                    }
                    .sectionIndexLabel(letter)
                }
            } else {
                ForEach(shown, id: \.name) { row($0).pageRow() }
            }
        }
        .listStyle(.plain)
        .listSectionIndexVisibility(byName ? .visible : .hidden)
        .readableWidth()
        .overlay { if artists == nil { ProgressView() } else if artists?.isEmpty == true { ContentUnavailableView("No artists", systemImage: "music.microphone") } }
        .navigationTitle("Artists")
        .themed()
        .searchable(text: $filter, placement: .navigationBarDrawer, prompt: "Find in Artists")
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Picker("Sort by", selection: Binding(get: { store.choices.artistOrder }, set: { order in store.updateChoices { $0.artistOrder = order } })) {
                        Text("A–Z").tag("name")
                        Text("Most played").tag("most_played")
                        Text("Most songs").tag("most_songs")
                        Text("Newest").tag("recently_added")
                    }
                    Toggle("Only album artists", isOn: Binding(get: { store.choices.albumArtistsOnly }, set: { on in store.updateChoices { $0.albumArtistsOnly = on } }))
                    Toggle("Hide Various Artists-only", isOn: Binding(get: { store.choices.hideCompilationArtists }, set: { on in store.updateChoices { $0.hideCompilationArtists = on } }))
                } label: {
                    Image(systemName: "arrow.up.arrow.down")
                }
                .accessibilityLabel("Sort artists")
            }
        }
        .task(id: "\(store.libraryVersion)|\(store.choices.artistOrder)|\(store.choices.albumArtistsOnly)|\(store.choices.hideCompilationArtists)") {
            let (order, albumArtists) = (store.choices.artistOrder, store.choices.albumArtistsOnly)
            artists = await store.load { try $0.artistsBy(query: "", order: order, albumArtistsOnly: albumArtists) } ?? []
        }
    }

    private func row(_ artist: Artist) -> some View {
        let row = HStack(spacing: 14) {
            Artwork(path: artist.artwork, seed: artist.name, size: 160)
                .frame(width: 52, height: 52).clipShape(.circle)
            VStack(alignment: .leading, spacing: 2) {
                Text(isPlaceholderArtist(artist.name) ? unknownArtist : artist.name).lineLimit(1)
                HStack(spacing: 4) {
                    // Where all their songs are from, when that is one source (Apple Music, a
                    // plugin): the mark, as on a song's row.
                    if store.app.serverMark, let source = store.streaming.index.of(artist: artist) {
                        SourceMark(source: source, size: 11)
                    }
                    Text(count(Int(artist.albums), "album") + " · " + count(Int(artist.songs), "song"))
                }
                .font(.needle(.subheadline)).foregroundStyle(.secondary)
            }
        }
        return Group {
            if isPlaceholderArtist(artist.name) {
                row
            } else {
                NavigationLink(value: Route.artist(artist.name)) { row }
            }
        }
    }

    private var shown: [Artist] {
        let all = artists ?? []
        return filter.isEmpty ? all : all.filter { $0.name.localizedCaseInsensitiveContains(filter) }
    }

    /// The artists under each letter, in the order the core gives.
    private var sections: [(String, [Artist])] {
        var order: [String] = []
        var groups: [String: [Artist]] = [:]
        for artist in shown {
            let letter = artist.letter.isEmpty ? "#" : artist.letter
            if groups[letter] == nil { order.append(letter) }
            groups[letter, default: []].append(artist)
        }
        return order.map { ($0, groups[$0] ?? []) }
    }
}
