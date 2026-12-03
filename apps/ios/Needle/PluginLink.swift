import SwiftUI

/// Settings › Plugins › "Add from a link…": a field for the link, then what the link offers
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

    private var update: Bool { waiting != nil }

    var body: some View {
        Form {
            if !update {
                Section {
                    TextField("https://…", text: $link)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.go)
                        .onSubmit(look)
                        .accessibilityLabel("The plugin's link")
                    Button(busy && offer == nil ? "Looking…" : "Look", action: look)
                        .disabled(busy || link.trimmingCharacters(in: .whitespaces).isEmpty)
                        .foregroundStyle(store.colors.accent)
                } footer: {
                    Text("Needle shows what the plugin is and what it may do. Nothing is added or run until you say yes.")
                }
            }
            if let error {
                Section { Text(error).foregroundStyle(.red) }
            }
            if let offer = offer ?? waiting {
                offerPart(offer)
            }
        }
        .navigationTitle(update ? "Update a plugin" : "Add a plugin from a link")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button(update ? "Not Now" : "Cancel") { forget(); dismiss() }
            }
            // Add stays in view however long the offer is (with a warning too).
            if let offer = offer ?? waiting {
                ToolbarItem(placement: .confirmationAction) {
                    Button(update ? "Update" : "Add") { install(offer) }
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
            if !update { Text("It comes turned off. Turn it on in the list below.") }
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
            let result = await store.attempt { try $0.lookAtPluginLink(link: text) }
            busy = false
            switch result {
            case .success(let found): withFade { offer = found }
            case .failure(let problem): error = problem.words
            }
        }
    }

    private func install(_ offer: PluginOffer) {
        busy = true
        let token = offer.token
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
