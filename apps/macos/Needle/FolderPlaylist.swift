import SwiftUI

// A whole folder into a playlist (SIGNIN-APPS.md, the addition of 2026-12-01; the core's
// `folder_playlist`): every library song in the folder and its folders, at the playlist's end,
// in one save; or a new playlist from the folder, which can keep itself up to date. The core
// does the work off the main thread; the folder shows a small progress sign meanwhile.

/// The folders being put into a playlist now (their small progress sign).
@MainActor @Observable
final class FolderWork {
    static let shared = FolderWork()
    private(set) var busy: Set<String> = []

    /// "Add to Playlist" › a playlist: the folder's songs at its end; one plain line after.
    func add(_ path: String, to list: Playlist) {
        guard !busy.contains(path) else { return }
        busy.insert(path)
        let store = Store.shared
        let (id, name) = (list.id, list.name)
        Task {
            let result = await store.read { try $0.addFolderToPlaylist(id: id, path: path) }
            busy.remove(path)
            switch result {
            case .success(let done):
                var line = "Added \(count(Int(done.added), "song")) to \(name)"
                if done.already > 0 { line += ", \(done.already) \(done.already == 1 ? "was" : "were") already in it" }
                if done.missing > 0 { line += ", \(count(Int(done.missing), "file")) \(done.missing == 1 ? "is" : "are") missing" }
                store.playlistSaved(done.saved, from: id, follow: false, done: line + ".")
            case .failure(let failure):
                // A smart playlist, or one on a service or a music server: the core's sentence.
                store.notify(failure.message)
            }
        }
    }

    /// "New Playlist from This Folder…": the new-playlist dialog with the folder's name.
    func newPlaylist(from path: String) {
        let store = Store.shared
        var playlist = PlaylistModel.new()
        playlist.name = (path as NSString).lastPathComponent
        store.editorFolder = path
        store.editor = playlist
    }

    /// The dialog's Make playlist for a folder: the core makes it (a smart one that follows the
    /// folder with Keep it up to date).
    func make(from path: String, name: String, follow: Bool) async -> String? {
        busy.insert(path)
        defer { busy.remove(path) }
        return await Store.shared.ask { try $0.newPlaylistFromFolder(path: path, name: name, follow: follow) }
    }
}

/// The folder's own menu items: "Add to Playlist" (the playlists that take songs, and a new one)
/// and "New Playlist from This Folder…". For a context menu or a ⋯ menu.
struct FolderPlaylistItems: View {
    private var store: Store { .shared }
    let path: String

    var body: some View {
        Menu("Add to Playlist") {
            Button("New Playlist…") { FolderWork.shared.newPlaylist(from: path) }
            let lists = store.playlists.filter { !$0.smart && !$0.readOnly && $0.canAddSongs }
            if !lists.isEmpty { Divider() }
            ForEach(lists, id: \.id) { list in
                Button(list.name) { FolderWork.shared.add(path, to: list) }
            }
        }
        .disabled(FolderWork.shared.busy.contains(path))
        Button("New Playlist from This Folder…") { FolderWork.shared.newPlaylist(from: path) }
            .disabled(FolderWork.shared.busy.contains(path))
    }
}

/// The small progress sign on a folder while its songs go into a playlist.
struct FolderBusySign: View {
    let path: String

    var body: some View {
        if FolderWork.shared.busy.contains(path) {
            ProgressView().controlSize(.small)
                .accessibilityLabel("Adding the folder to the playlist")
        }
    }
}
