import SwiftUI

/// Settings › Plugins: "Add from a link…" and "Update now" for plugins added from a link, and the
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
                Button("Add from a link…") { adding = true }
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

/// "Add from a link…": a field for the link, then what the link offers (its name and version,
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

    private var update: Bool { waiting != nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(update ? "Update a plugin" : "Add a plugin from a link").font(.needle(.title3).weight(.semibold))
            if !update {
                HStack {
                    TextField("https://…", text: $link)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(look)
                        .accessibilityLabel("The plugin's link")
                    Button(busy && offer == nil ? "Looking…" : "Look", action: look)
                        .disabled(busy || link.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                Text("Needle shows what the plugin is and what it may do. Nothing is added or run until you say yes.")
                    .font(.needle(.caption)).foregroundStyle(.secondary)
            }
            if let error {
                Text(error).font(.needle(.callout)).foregroundStyle(store.plainColors.danger)
            }
            if let offer = offer ?? waiting {
                offerPart(offer)
                // Not from Needle's own site: the core's calm warning, above Add (Add still works).
                if !offer.verified { UnverifiedWarning() }
            }
            HStack {
                Spacer()
                Button(update ? "Not Now" : "Cancel") { forget(); dismiss() }
                    .keyboardShortcut(.cancelAction)
                if let offer = offer ?? waiting {
                    Button(update ? "Update" : "Add") { install(offer) }
                        .keyboardShortcut(.defaultAction)
                        .disabled(busy)
                }
            }
        }
        .padding(20)
        .frame(width: 480)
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
            if !update { Text("It comes turned off. Turn it on in the list.").font(.needle(.caption)).foregroundStyle(.secondary) }
        }
    }

    private func title(_ offer: PluginOffer) -> String {
        if update, let old = offer.installedVersion { return "\(offer.name) \(offer.version) (you have \(old))" }
        return "\(offer.name)  \(offer.version)"
    }

    private func look() {
        let text = link.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, !busy else { return }
        forget()
        busy = true
        error = nil
        Task {
            let result = await store.read { try $0.lookAtPluginLink(link: text) }
            busy = false
            switch result {
            case .success(let found): offer = found
            case .failure(let problem): error = problem.message
            }
        }
    }

    private func install(_ offer: PluginOffer) {
        busy = true
        let token = offer.token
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
