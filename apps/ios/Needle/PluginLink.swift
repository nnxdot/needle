import SwiftUI

/// Settings › Plugins › "Plugins and repositories…": a field for the link, then what the link offers
/// (its name and version, where it is from, what it may do), with Add and Cancel. Nothing is
/// added or run before the yes; the plugin comes turned off. As the Windows app's
/// (`plugin_link_ui.rs`), in the iPhone's own sheet.
struct PluginLinkSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.dismiss) private var dismiss
    /// An update waiting for a yes (it may do more), shown at once; nil for a new link.
    var waiting: PluginOffer?
    let done: () -> Void
    @State private var link = ""
    @State private var offer: PluginOffer?
    @State private var busy = false
    @State private var error: String?

    @State private var repositories: [PluginRepository] = []
    @State private var removing: RepositoryPlugin?

    private var update: Bool { waiting != nil }

    var body: some View {
        Form {
            if !update && offer == nil {
                Section {
                    TextField("https://…", text: $link)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.go)
                        .onSubmit(look)
                        .accessibilityLabel("Plugin or repository URL")
                    Button(busy && offer == nil ? "Looking…" : "Look", action: look)
                        .disabled(busy || link.trimmingCharacters(in: .whitespaces).isEmpty)
                        .foregroundStyle(store.colors.accent)
                } footer: {
                    Text("Paste a plugin or repository URL. Repositories are saved here. Review each plugin before installing it.")
                }
            }
            if let error {
                Section { Text(error).foregroundStyle(.red) }
            }
            if let offer = offer ?? waiting {
                offerPart(offer)
            } else {
                repositoryList
            }
        }
        .navigationTitle(update ? "Update a plugin" : "Plugins and repositories")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
        .task { if !update { await reloadRepositories() } }
        .interactiveDismissDisabled(busy)
        .confirmationDialog("Uninstall \(removing?.name ?? "plugin") and its local files?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible, presenting: removing) { item in
            Button("Uninstall", role: .destructive) { removeSource(item.url, id: item.id) }
        }

        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button(update ? "Not Now" : (offer == nil ? "Done" : "Back")) {
                    let close = update || offer == nil
                    forget()
                    if close { dismiss() }
                }.disabled(busy)
            }
            // Add stays in view however long the offer is (with a warning too).
            if let offer = offer ?? waiting {
                ToolbarItem(placement: .confirmationAction) {
                    Button(installLabel(offer)) { install(offer) }
                        .disabled(busy)
                        .bold()
                        .tint(store.colors.accent)
                }
            }
        }
        #if DEBUG
        // Test builds: -plugin-link <url> fills the field and looks.
        .task {
            if let url = UserDefaults.standard.string(forKey: "plugin-link"), link.isEmpty, !update {
                link = url
                look()
            }
        }
        #endif
    }

    @ViewBuilder
    private func offerPart(_ offer: PluginOffer) -> some View {
        Section {
            HStack(spacing: 8) {
                SourceMark(source: SongSource(id: offer.id, name: offer.name, mark: offer.mark, kind: "catalogue"), size: 15)
                    .foregroundStyle(.secondary)
                Text(title(offer)).font(.needle(.headline))
                    .fixedSize(horizontal: false, vertical: true)
            }
            Text(offer.secure ? "From \(offer.from)" : "From \(offer.from) · not over https")
                .font(.needle(.subheadline)).foregroundStyle(offer.secure ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
            if !offer.author.isEmpty {
                Text("By \(offer.author)").font(.needle(.footnote)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !offer.description.isEmpty {
                Text(offer.description).font(.needle(.subheadline))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        // Not from Needle's team (not inside Needle, not from needle.nnx.fyi): the core's words,
        // in a calm warning block; nothing is blocked.
        if !offer.verified {
            let warning = pluginWarning()
            Section {
                HStack(alignment: .top, spacing: 12) {
                    Image(systemName: "exclamationmark.shield")
                        .font(.system(size: 20, weight: .medium))
                        .foregroundStyle(.orange)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(warning.title).font(.needle(.subheadline).weight(.semibold))
                        Text(warning.text).font(.needle(.footnote)).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(.vertical, 2)
                .accessibilityElement(children: .combine)
                .listRowBackground(Color.orange.opacity(0.1))
            }
        }
        Section {
            let texts = update && !offer.newPermissions.isEmpty ? offer.newPermissions : offer.permissions
            if texts.isEmpty {
                Text("Needs no permissions.").foregroundStyle(.secondary)
            }
            ForEach(texts, id: \.self) { Text($0).fixedSize(horizontal: false, vertical: true) }
            if offer.heavy {
                Text(offer.heavyText).font(.needle(.footnote)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        } header: {
            Text(update && !offer.newPermissions.isEmpty ? "This version asks for more:" : "It may")
        }
        Section {
        } footer: {
            if offer.installedVersion == nil { Text("It comes turned off. Turn it on in the list below.") }
        }
    }

    private func installLabel(_ offer: PluginOffer) -> String {
        guard let version = offer.installedVersion else { return "Add" }
        return version == offer.version ? "Reinstall" : "Update"
    }

    private func title(_ offer: PluginOffer) -> String {
        if let old = offer.installedVersion { return "\(offer.name) \(offer.version) (you have \(old))" }
        return "\(offer.name)  \(offer.version)"
    }

    @ViewBuilder
    private var repositoryList: some View {
        ForEach(repositories, id: \.link) { repo in
            Section {
                if !repo.link.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: repo.link).font(.caption).foregroundStyle(.secondary)
                        HStack {
                            Button("Refresh") { inspect(repo.link, refresh: true) }
                            Spacer()
                            Button("Remove repository") { removeSource(repo.link) }
                        }.buttonStyle(.borderless).disabled(busy)
                    }
                    if repo.plugins.isEmpty { Text("No plugins listed.") }
                }
                ForEach(repo.plugins, id: \.id) { item in
                    HStack(alignment: .top, spacing: 10) {
                        SourceMark(source: SongSource(id: item.id, name: item.name, mark: item.mark, kind: "catalogue"), size: 18)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(verbatim: "\(item.name)  \(item.version)").bold()
                            if !item.author.isEmpty { Text(verbatim: item.author).foregroundStyle(.secondary).font(.caption) }
                            if !item.description.isEmpty { Text(verbatim: item.description).font(.callout) }
                            if let version = item.installed, !repo.link.isEmpty {
                                Text("Installed \(version)").font(.caption).foregroundStyle(.secondary)
                            }
                            HStack {
                                Button(item.installed == nil ? "Review" : "Check version") {
                                    inspect(item.url, expected: item.id)
                                }
                                if repo.link.isEmpty {
                                    Button("Uninstall", role: .destructive) { removing = item }
                                }
                            }.buttonStyle(.borderless).disabled(busy)
                        }
                        Spacer(minLength: 0)
                    }.padding(.vertical, 4)
                }
            } header: { Text(verbatim: repo.name).font(.headline) }
        }
    }

    private func reloadRepositories() async {
        repositories = await store.load { $0.pluginRepositories() } ?? []
    }

    private func removeSource(_ url: String, id: String? = nil) {
        busy = true
        error = nil
        Task {
            let result = await store.attempt { core in
                if let id { try core.uninstallLinkedPlugin(id: id, link: url) }
                else { try core.removePluginRepository(link: url) }
            }
            switch result {
            case .success:
                await reloadRepositories()
                if id != nil { done() }
            case .failure(let problem): error = problem.words
            }
            busy = false
        }
    }

    private func look() { inspect(link.trimmingCharacters(in: .whitespaces)) }

    private func inspect(_ text: String, expected: String? = nil, refresh: Bool = false) {
        guard !text.isEmpty, !busy else { return }
        forget()
        busy = true
        error = nil
        Task {
            let result = await store.attempt { try $0.openPluginSource(link: text, expected: expected, refresh: refresh) }
            busy = false
            switch result {
            case .success(let found):
                offer = found
                if found == nil {
                    if !refresh { link = "" }
                    await reloadRepositories()
                }
            case .failure(let problem): error = problem.words
            }
        }
    }

    private func install(_ offer: PluginOffer) {
        busy = true
        let token = offer.token
        let update = offer.installedVersion != nil
        Task {
            let result = await store.attempt { try $0.installPluginOffer(token: token) }
            busy = false
            switch result {
            case .success:
                store.message = update ? "\(offer.name) is updated." : "Added \(offer.name). It is off until you turn it on."
                self.offer = nil
                done()
                store.libraryChanged()
                // Added or updated: the core loads it on its plugin thread a moment later.
                store.streaming.settleLater()
                dismiss()
            case .failure(let problem):
                error = problem.words
            }
        }
    }

    /// The listener said no (or closed the sheet): what was looked at is forgotten.
    private func forget() {
        if let token = offer?.token ?? (update ? waiting?.token : nil) {
            store.core.forgetPluginOffer(token: token)
        }
        offer = nil
    }
}
