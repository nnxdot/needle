import SwiftUI

/// Settings › Plugins: "Plugins and repositories…" and "Update now" for plugins added from a link, and the
/// updates that wait for a yes (they ask for more). As the Windows app's (`plugin_link_ui.rs`).
struct PluginLinkRow: View {
    private var store: Store { .shared }
    @State private var adding = false
    @State private var waiting: [PluginOffer] = []
    @State private var reviewing: PluginOffer?
    @State private var checking = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Button("Plugins and repositories…") { adding = true }
                Button(checking ? "Looking for updates…" : "Update now") { update() }
                    .disabled(checking)
                    .help("Look for new versions of the plugins added from a link")
            }
            ForEach(waiting, id: \.token) { offer in
                HStack {
                    Text("\(offer.name) \(offer.version) asks for more than before.").font(.needle(.caption))
                    Button("Look…") { reviewing = offer }.controlSize(.small)
                }
            }
        }
        .sheet(isPresented: $adding) { PluginLinkSheet(waiting: nil) { reload() } }
        .sheet(item: Binding(get: { reviewing.map(OfferBox.init) }, set: { reviewing = $0?.offer })) { box in
            PluginLinkSheet(waiting: box.offer) { reload() }
        }
        .task { reload() }
    }

    private struct OfferBox: Identifiable {
        let offer: PluginOffer
        var id: String { offer.token }
    }

    private func reload() {
        Task {
            waiting = await store.load { $0.waitingPluginUpdates() } ?? []
            // An added or updated plugin is in the list once the core has published it.
            await store.reloadPluginsUntilChanged()
        }
    }

    private func update() {
        checking = true
        Task {
            let done = await store.load { $0.updateLinkedPlugins() }
            checking = false
            if let done {
                if !done.applied.isEmpty { store.notify("Updated \(done.applied.joined(separator: ", ")).") }
                else if done.waiting.isEmpty && done.failed.isEmpty { store.notify("The plugins from links are up to date.") }
                for line in done.failed { store.fail(line) }
            }
            reload()
        }
    }
}

/// "Plugins and repositories…": a field for the link, then what the link offers (its name and version,
/// where it is from, what it may do), with Add and Cancel. Nothing is added or run before the
/// yes; the plugin comes turned off.
struct PluginLinkSheet: View {
    private var store: Store { .shared }
    @Environment(\.dismiss) private var dismiss
    /// An update waiting for a yes, shown at once; nil for a new link.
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
        VStack(alignment: .leading, spacing: 14) {
            Text(update ? "Update a plugin" : "Plugins and repositories").font(.needle(.title3).weight(.semibold))
            if !update && offer == nil {
                HStack {
                    TextField("https://…", text: $link)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(look)
                        .accessibilityLabel("Plugin or repository URL")
                    Button(busy && offer == nil ? "Looking…" : "Look", action: look)
                        .disabled(busy || link.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                Text("Paste a plugin or repository URL. Repositories are saved here. Review each plugin before installing it.")
                    .font(.needle(.caption)).foregroundStyle(.secondary)
            }
            if let error {
                Text(error).font(.needle(.callout)).foregroundStyle(store.plainColors.danger)
            }
            if let offer = offer ?? waiting {
                offerPart(offer)
                // Not from Needle's own site: the core's calm warning, above Add (Add still works).
                if !offer.verified { UnverifiedWarning() }
            } else if !repositories.isEmpty {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 14) { repositoryList }
                }.frame(height: 300)
            }
            HStack {
                Spacer()
                Button(update ? "Not Now" : (offer == nil ? "Done" : "Back")) {
                    let close = update || offer == nil
                    forget()
                    if close { dismiss() }
                }.disabled(busy)
                    .keyboardShortcut(.cancelAction)
                if let offer = offer ?? waiting {
                    Button(installLabel(offer)) { install(offer) }
                        .keyboardShortcut(.defaultAction)
                        .disabled(busy)
                }
            }
        }
        .padding(20)
        .frame(width: 480)
        .task { if !update { await reloadRepositories() } }
        .interactiveDismissDisabled(busy)
        .confirmationDialog("Uninstall \(removing?.name ?? "plugin") and its local files?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible, presenting: removing) { item in
            Button("Uninstall", role: .destructive) { removeSource(item.url, id: item.id) }
        }

    }

    @ViewBuilder
    private func offerPart(_ offer: PluginOffer) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                SourceMark(source: SongSource(id: offer.id, name: offer.name, mark: offer.mark, kind: "catalogue"), size: 14)
                    .foregroundStyle(.secondary)
                Text(title(offer)).font(.needle(.headline))
            }
            Text(offer.secure ? "From \(offer.from)" : "From \(offer.from) · not over https")
                .font(.needle(.callout)).foregroundStyle(offer.secure ? AnyShapeStyle(.secondary) : AnyShapeStyle(store.plainColors.danger))
            if !offer.author.isEmpty { Text("By \(offer.author)").font(.needle(.caption)).foregroundStyle(.secondary) }
            if !offer.description.isEmpty { Text(offer.description).font(.needle(.callout)) }
            let texts = update && !offer.newPermissions.isEmpty ? offer.newPermissions : offer.permissions
            Text(update && !offer.newPermissions.isEmpty ? "This version asks for more:" : "It may")
                .font(.needle(.callout).weight(.semibold)).padding(.top, 6)
            if texts.isEmpty { Text("Needs no permissions.").foregroundStyle(.secondary) }
            ForEach(texts, id: \.self) { Text("· " + $0).font(.needle(.callout)) }
            if offer.heavy { Text(offer.heavyText).font(.needle(.caption)).foregroundStyle(.secondary) }
            if offer.installedVersion == nil { Text("It comes turned off. Turn it on in the list.").font(.needle(.caption)).foregroundStyle(.secondary) }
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
            let result = await store.read { core in
                if let id { try core.uninstallLinkedPlugin(id: id, link: url) }
                else { try core.removePluginRepository(link: url) }
            }
            switch result {
            case .success:
                await reloadRepositories()
                if id != nil { done() }
            case .failure(let problem): error = problem.message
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
            let result = await store.read { try $0.openPluginSource(link: text, expected: expected, refresh: refresh) }
            busy = false
            switch result {
            case .success(let found):
                offer = found
                if found == nil {
                    if !refresh { link = "" }
                    await reloadRepositories()
                }
            case .failure(let problem): error = problem.message
            }
        }
    }

    private func install(_ offer: PluginOffer) {
        busy = true
        let token = offer.token
        let update = offer.installedVersion != nil
        Task {
            let result = await store.read { try $0.installPluginOffer(token: token) }
            busy = false
            switch result {
            case .success:
                store.notify(update ? "\(offer.name) is updated." : "Added \(offer.name). It is off until you turn it on.")
                self.offer = nil
                done()
                dismiss()
            case .failure(let problem):
                error = problem.message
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

/// The calm warning for a plugin that is not verified (not inside Needle as Needle has it, not
/// from https://needle.nnx.fyi): the core's title and text, in a quiet raised box. Nothing is
/// blocked.
struct UnverifiedWarning: View {
    private var store: Store { .shared }

    var body: some View {
        let words = pluginWarning()
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.shield")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(store.plainColors.ink2)
            VStack(alignment: .leading, spacing: 3) {
                Text(words.title).font(.needle(.callout).weight(.semibold))
                Text(words.text).font(.needle(.caption)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(12)
        .background(store.plainColors.raised, in: RoundedRectangle(cornerRadius: Radius.medium, style: .continuous))
        .accessibilityElement(children: .combine)
    }
}
