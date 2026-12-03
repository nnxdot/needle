import SwiftUI
import UniformTypeIdentifiers

/// Makes or changes a playlist: songs you pick, or a smart one whose songs match rules (built
/// with menus, or typed in the search's rule language).
struct PlaylistEditor: View {
    private var store: Store { .shared }
    @Environment(\.dismiss) private var dismiss
    let playlist: PlaylistModel
    /// A new playlist from this folder (its songs, and its folders' songs).
    var folder: String? = nil
    /// The folder's playlist keeps itself up to date (a smart one that follows the folder).
    @State private var follow = false
    @State private var name = ""
    @State private var description = ""
    @State private var smart = false
    @State private var typed = false
    @State private var rule = ""
    @State private var builder = RuleSet(any: false, rules: [], order: "Library order", limit: nil)
    @State private var kinds: RuleKinds?
    @State private var matching: Int?
    @State private var problem: String?
    @State private var picture: String?
    @State private var clearPicture = false

    /// Saving now: a second click waits.
    @State private var saving = false
    /// A new playlist on a signed-in source's account (its id), not in Needle.
    @State private var onAccount: String?

    /// The signed-in sources that keep playlists on the account (a new playlist only).
    private var accounts: [CatalogueSource] {
        playlist.id.isEmpty ? Streaming.shared.sources.filter { $0.signedIn && $0.canEditPlaylists } : []
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(playlist.id.isEmpty ? "New playlist" : "Edit playlist").font(.needle(.title2).weight(.semibold))
            HStack(alignment: .top, spacing: 16) {
                VStack(spacing: 6) {
                    Group {
                        if let picture {
                            Artwork(path: picture, seed: name, size: 240)
                        } else if !clearPicture, let cover = playlist.cover {
                            Artwork(path: cover, seed: name, size: 240)
                        } else {
                            Placeholder(seed: name.isEmpty ? "playlist" : name)
                        }
                    }
                    .frame(width: 120, height: 120)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                    NeedlePill(title: "Choose picture…") { choosePicture() }
                    if picture != nil || (playlist.cover != nil && !clearPicture) {
                        Button("Use song covers") { picture = nil; clearPicture = true }.controlSize(.small).buttonStyle(.link)
                    }
                }
                VStack(alignment: .leading, spacing: 8) {
                    TextField("Name your playlist", text: $name).font(.needle(.title3)).needleField()
                    if onAccount == nil, folder == nil {
                        TextField("Add a description (optional)", text: $description, axis: .vertical)
                            .lineLimit(2...3).needleField()
                    }
                    // Where it lives: in Needle, or on a signed-in source's account.
                    if !accounts.isEmpty, folder == nil {
                        ChoiceRow(choices: [("", "In Needle", "A playlist of Needle's own")]
                                    + accounts.map { ($0.id, "On \($0.name)", "A playlist on your \($0.name) account") },
                                  chosen: onAccount ?? "", fill: true, onPage: true) { id in
                            onAccount = id.isEmpty ? nil : id
                            if onAccount != nil { smart = false }
                        }
                        .accessibilityLabel("Where the playlist lives")
                    }
                    // Needle's own sliding choice (not the system's segmented control).
                    if let folder {
                        // From a folder: one switch, its line under it (SETTINGS-STYLE).
                        HStack(alignment: .top) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Keep it up to date")
                                Text("New songs in this folder join by themselves")
                                    .font(.needle(.caption)).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Toggle("Keep it up to date", isOn: $follow).toggleStyle(.switch).labelsHidden()
                        }
                        .padding(.top, 4)
                        .help(folder)
                    } else if onAccount == nil {
                        ChoiceRow(choices: [(false, "Songs I pick", "Songs you pick, in your order"),
                                            (true, "Songs that match", "Songs that match rules, kept up to date")],
                                  chosen: smart, fill: true, onPage: true) { smart = $0 }
                            .accessibilityLabel("Kind of playlist")
                            .disabled(!playlist.id.isEmpty)
                    }
                }
            }
            if playlist.readOnly {
                Label("Read-only on the server: your changes are saved as a playlist of your own.", systemImage: "server.rack")
                    .font(.needle(.callout)).foregroundStyle(.secondary)
            }
            if let folder {
                Text("Every song in “\((folder as NSString).lastPathComponent)” and its folders.")
                    .font(.needle(.callout)).foregroundStyle(.secondary)
            } else if smart { rules } else {
                Text(playlist.trackIds.isEmpty
                     ? "An empty playlist. Add songs from any song's menu (Add to Playlist), or drag them onto it in the sidebar."
                     : "\(count(playlist.trackIds.count, "song")) to start with.")
                    .font(.needle(.callout)).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            HStack {
                if let problem { Text(problem).font(.needle(.caption)).foregroundStyle(store.colors.danger).lineLimit(2) }
                Spacer()
                // A flat pill for Cancel, an accent pill for the main button.
                NeedlePill(title: "Cancel", shortcut: .cancelAction) { dismiss() }
                NeedlePill(title: playlist.id.isEmpty ? "Make playlist" : playlist.readOnly ? "Save as a copy" : "Save",
                           prominent: true, shortcut: .defaultAction) { save() }
                    .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty || saving)
            }
        }
        .padding(22)
        .frame(width: 640, height: smart ? 620 : 380)
        .task {
            name = playlist.name
            description = playlist.description
            smart = playlist.query != nil
            if let rules = playlist.rules { builder = rules } else if let q = playlist.query { rule = q; typed = true }
            kinds = JSON.decode(RuleKinds.self, store.core.ruleKindsJson(), plain: true)
            if builder.rules.isEmpty && !typed { builder.rules = [Rule(field: "Artist", op: "contains", value: "")] }
        }
        .task(id: "\(smart)\(typed)\(rule)\(builder.hashValue)") {
            try? await Task.sleep(for: .milliseconds(250))
            preview()
        }
    }

    @ViewBuilder
    private var rules: some View {
        VStack(alignment: .leading, spacing: 10) {
            if typed {
                Text("A rule typed by hand, in the same language as the search box.").font(.needle(.callout)).foregroundStyle(.secondary)
                TextField("Type a rule, such as  rating >= 4", text: $rule).font(.needle(.body).monospaced()).needleField()
                Button("Build it with menus instead") { typed = false; if builder.rules.isEmpty { builder.rules = [Rule(field: "Artist", op: "contains", value: "")] } }
                    .buttonStyle(.link)
            } else if let kinds {
                HStack {
                    Text("Songs that match")
                    NeedleMenu(choices: [(false, "all of these"), (true, "any of these")], selection: $builder.any)
                }
                ScrollView {
                    VStack(spacing: 6) {
                        ForEach($builder.rules) { $r in
                            RuleRow(rule: $r, kinds: kinds.kinds) { builder.rules.removeAll { $0.id == r.id } }
                        }
                    }
                }
                .frame(maxHeight: 200)
                NeedlePill(title: "Add a rule", systemImage: "plus") { builder.rules.append(Rule(field: "Artist", op: "contains", value: "")) }
                HStack {
                    Text("Order").foregroundStyle(.secondary)
                    NeedleMenu(choices: kinds.orders.map { ($0, $0) }, selection: $builder.order)
                    Text("At most").foregroundStyle(.secondary).padding(.leading, 8)
                    NeedleMenu(choices: [(0, "No limit")] + [10, 25, 50, 100, 250, 500].map { ($0, "\($0) songs") },
                               selection: Binding(get: { builder.limit.map(Int.init) ?? 0 }, set: { builder.limit = $0 == 0 ? nil : UInt32($0) }))
                }
                Button("Type the rule instead") {
                    rule = (try? store.core.rulesQuery(json: rulesJSON)) ?? ""
                    typed = true
                }
                .buttonStyle(.link)
            }
            Text(matching.map { $0 == 0 ? "No songs match." : "\(count($0, "song")) match now." } ?? "Counting…")
                .font(.needle(.callout)).foregroundStyle(.secondary)
        }
    }

    private var rulesJSON: String {
        String(decoding: (try? JSONEncoder().encode(builder)) ?? Data(), as: UTF8.self)
    }

    private func currentRule() throws -> String {
        typed ? rule.trimmingCharacters(in: .whitespaces) : try store.core.rulesQuery(json: rulesJSON)
    }

    private func preview() {
        guard smart else { return }
        do {
            let q = try currentRule()
            if let error = store.core.checkQuery(query: q).error {
                problem = error
                matching = nil
                return
            }
            problem = nil
            matching = Int((try? store.core.countMatching(query: q)) ?? 0)
        } catch {
            problem = error.message
            matching = nil
        }
    }

    private func choosePicture() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.message = "Choose a picture for the playlist"
        guard panel.runModal() == .OK, let path = panel.url?.path else { return }
        picture = path
        clearPicture = false
    }

    private func save() {
        guard !saving else { return }
        saving = true
        // From a folder: the core makes it, off the main thread (a big folder takes a moment).
        if let folder {
            let title = name
            Task {
                guard let id = await FolderWork.shared.make(from: folder, name: title, follow: follow) else { saving = false; return }
                store.reloadPlaylists()
                store.notify(follow ? "Made “\(title)”. New songs in the folder join it." : "Made “\(title)”.")
                store.navigate(.playlist(id))
                dismiss()
            }
            return
        }
        // On the account: that source's songs only (the core says so when one is not), one
        // request; the playlist shows in Needle's playlists once the source's are read.
        if let source = onAccount, let account = accounts.first(where: { $0.id == source }) {
            let (title, songs) = (name, playlist.trackIds)
            Task {
                guard let id = await store.ask({ try $0.catalogueCreatePlaylist(source: source, name: title, songs: songs) }) else {
                    saving = false
                    return
                }
                store.reloadPlaylists()
                store.notify("Made “\(title)” on \(account.name).")
                store.navigate(.playlist(id))
                dismiss()
            }
            return
        }
        var next = playlist
        next.name = name
        next.description = description
        if smart {
            if typed {
                next.query = rule.trimmingCharacters(in: .whitespaces)
                next.rules = nil
            } else {
                next.rules = builder
                next.query = (try? store.core.rulesQuery(json: rulesJSON)) ?? ""
            }
            next.trackIds = []
        } else {
            next.query = nil
            next.rules = nil
        }
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        guard let data = try? encoder.encode(next) else { saving = false; return }
        let json = String(decoding: data, as: UTF8.self)
        // As the editor opened it: only what was changed here is saved.
        let before = playlist.id.isEmpty ? nil : (try? encoder.encode(playlist)).map { String(decoding: $0, as: UTF8.self) }
        let (picture, clear, isNew, title, old) = (picture, clearPicture, playlist.id.isEmpty, name, playlist.id)
        Task {
            guard let saved = await store.ask({ try $0.savePlaylistJson(json: json, beforeJson: before) }) else { saving = false; return }
            // The person's version: the playlist, or the copy it went to (read-only on the
            // server, or changed there meanwhile). The picture is part of their version.
            let mine = saved.copyId ?? saved.id
            if picture != nil || clear {
                _ = await store.ask { try $0.setPlaylistPicture(id: mine, path: picture) }
            }
            // The core's note says where it went when that was not as asked: a copy (named),
            // or a new id when the playlist left meanwhile; the window follows it there.
            store.playlistSaved(saved, from: isNew ? "" : old, follow: true, done: isNew ? "Made “\(title)”." : "Saved “\(title)”.")
            if isNew { store.navigate(.playlist(mine)) }
            dismiss()
        }
    }
}

/// One rule: what it looks at, how it compares, and the value.
private struct RuleRow: View {
    @Binding var rule: Rule
    let kinds: [RuleKinds.Kind]
    let remove: () -> Void

    var body: some View {
        let kind = kinds.first { $0.label == rule.field } ?? kinds.first
        HStack {
            NeedleMenu(choices: kinds.map { ($0.label, $0.label) }, selection: Binding(get: { rule.field }, set: { field in
                rule.field = field
                if let k = kinds.first(where: { $0.label == field }), !k.ops.contains(rule.op) { rule.op = k.ops.first ?? "" }
            }), width: 150)
            NeedleMenu(choices: (kind?.ops ?? []).map { ($0, $0) }, selection: $rule.op, width: 140)
            if kind?.value != "none" {
                TextField(kind?.placeholder ?? "", text: $rule.value).needleField()
            } else {
                Spacer()
            }
            Button(action: remove) { Image(systemName: "minus.circle") }.buttonStyle(.borderless).help("Remove this rule").accessibilityLabel("Remove this rule")
        }
    }
}

/// Adds songs to a playlist of picked songs: search, and add what matches.
struct AddSongs: View {
    private var store: Store { .shared }
    @Environment(\.dismiss) private var dismiss
    let playlist: PlaylistModel
    @State private var text = ""
    @State private var found: [Track] = []
    @State private var added: Set<String> = []
    /// Where songs go: the playlist, or the copy the first add went to (it changed on the
    /// server meanwhile), so the next adds do not make another copy each.
    @State private var target: (id: String, name: String)?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add songs to “\(target?.name ?? playlist.name)”").font(.needle(.title2).weight(.semibold))
            TextField("Search your songs, or type a rule", text: $text).textFieldStyle(.roundedBorder)
            List(found) { track in
                HStack(spacing: 10) {
                    Cover(path: track.artwork, seed: track.album + track.displayAlbumArtist, side: 32, corner: 4)
                    VStack(alignment: .leading) {
                        Text(track.title).lineLimit(1)
                        Text("\(track.displayArtist) · \(track.displayAlbum)").font(.needle(.caption)).foregroundStyle(.secondary).lineLimit(1)
                    }
                    Spacer()
                    if added.contains(track.id) || playlist.trackIds.contains(track.id) {
                        Image(systemName: "checkmark").foregroundStyle(store.colors.accent)
                    } else {
                        Button("Add to this playlist") { add([track.id]) }.controlSize(.small)
                    }
                }
            }
            .listStyle(.inset)
            HStack {
                Text(found.isEmpty ? (text.isEmpty ? "" : "No songs match.") : "\(count(found.count, "song")) shown").font(.needle(.caption)).foregroundStyle(.secondary)
                Spacer()
                Button("Add all \(found.count)") { add(found.map(\.id)) }.disabled(found.isEmpty)
                Button("Done") { dismiss() }.buttonStyle(.borderedProminent).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 620, height: 560)
        .task(id: text) {
            try? await Task.sleep(for: .milliseconds(200))
            guard !Task.isCancelled else { return }
            let q = text.trimmingCharacters(in: .whitespaces)
            guard !q.isEmpty else { found = []; return }
            let json = await store.load { try $0.viewPage(query: q, playlist: nil, filter: "", offset: 0, size: 300) }
            guard !Task.isCancelled else { return }
            found = JSON.decode(TracksPage.self, json)?.tracks ?? []
        }
    }

    private func add(_ ids: [String]) {
        let (id, name) = target ?? (playlist.id, playlist.name)
        Task {
            guard let saved = await store.ask({ try $0.addSongsToPlaylist(id: id, ids: ids) }) else { return }
            added.formUnion(ids)
            let n = Int(saved.changed)
            store.playlistSaved(saved, from: id, follow: true,
                                done: n == 0 ? "Already in “\(name)”." : "Added \(count(n, "track")) to “\(name)”.")
            if let copy = saved.copyId {
                target = (copy, saved.copyName ?? name)
            } else if saved.id != id {
                target = (saved.id, name)
            }
        }
    }
}
