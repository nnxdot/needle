import SwiftUI

/// Waits for a task at most so long.
enum Race {
    /// The task's value when it is done within `seconds`, else nil (it goes on).
    static func first<T: Sendable>(_ task: Task<T, Never>, within seconds: Double) async -> T? {
        await withCheckedContinuation { (done: CheckedContinuation<T?, Never>) in
            let once = Once(done)
            Task { once.resume(.some(await task.value)) }
            Task { try? await Task.sleep(for: .seconds(seconds)); once.resume(nil) }
        }
    }

    private final class Once<T>: @unchecked Sendable {
        private var continuation: CheckedContinuation<T, Never>?
        private let lock = NSLock()
        init(_ continuation: CheckedContinuation<T, Never>) { self.continuation = continuation }
        func resume(_ value: T) {
            let taken = lock.withLock { () -> CheckedContinuation<T, Never>? in
                defer { continuation = nil }
                return continuation
            }
            taken?.resume(returning: value)
        }
    }
}

/// A source page's own line where its songs would be: what its source gave (nothing), or the
/// sentence of a failed request with Try again.
struct SourcePageLine: View {
    enum State: Equatable {
        case empty(String)
        case failed(String)
    }

    let state: State
    let retry: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            switch state {
            case .empty(let line):
                Text(line).font(.needle(.subheadline)).foregroundStyle(.secondary)
            case .failed(let line):
                Text(line).font(.needle(.subheadline)).foregroundStyle(.secondary)
                Button("Try Again", action: retry)
                    .buttonStyle(.bordered)
                    .buttonBorderShape(.capsule)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 14)
    }
}

/// Plain rows where a source's songs will be, while they come (after 300 ms). No spinner, no
/// motion.
struct PlaceholderRows: View {
    @Environment(Store.self) private var store
    let count: Int

    var body: some View {
        let fill = store.colors.card
        VStack(spacing: 14) {
            ForEach(0..<count, id: \.self) { i in
                HStack(spacing: 12) {
                    Capsule().fill(fill).frame(width: 18, height: 10)
                    Capsule().fill(fill).frame(width: CGFloat([170, 130, 190, 150][i % 4]), height: 12)
                    Spacer()
                }
                .frame(height: 30)
            }
        }
        .padding(.vertical, 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Loading")
    }
}

/// "Add to Library", or "Add the Rest to Library" on an album partly added: a pill under Play
/// and Shuffle on a source's page.
struct AddToLibraryPill: View {
    @Environment(Store.self) private var store
    let songs: [CatalogueSong]
    var rest = false

    var body: some View {
        Button { store.streaming.add(songs) } label: {
            Label(rest ? "Add the Rest to Library" : "Add to Library", systemImage: "plus")
                .font(.needle(.subheadline).weight(.semibold))
                .padding(.horizontal, 6).padding(.vertical, 2)
        }
        .buttonStyle(.glass)
        .accessibilityLabel(rest ? "Add the rest of the album to your library" : "Add to your library")
    }
}

/// A source's mark and name, under a source page's title.
struct SourceLine: View {
    let source: SongSource
    var color: Color = .secondary

    var body: some View {
        HStack(spacing: 5) {
            SourceMark(source: source, size: 12)
            Text(source.name)
        }
        .font(.needle(.footnote).weight(.medium))
        .foregroundStyle(color)
        .accessibilityElement(children: .combine)
    }
}

/// "More from <source>" under a library artist's own parts (DESIGN part 10): the source's songs
/// and albums of the artist that are not in the library yet, in the page's own rows and tiles,
/// with the source's mark, and "Add These Songs to Library".
struct MoreFromSource: View {
    @Environment(Store.self) private var store
    @Environment(\.wide) private var wide
    let page: CatalogueArtistPage

    var body: some View {
        let streaming = store.streaming
        let source = page.artist.source
        let songs = Array(page.songs.prefix(10))
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                SourceMark(source: source, size: 15).foregroundStyle(.secondary)
                Text("More from \(source.name)").font(.needleTitle(size: 22)).lineLimit(1)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
            }
            .modifier(SectionInsets())
            if !page.songs.isEmpty {
                VStack(spacing: wide ? 2 : 10) {
                    ForEach(Array(streaming.songs(songs).enumerated()), id: \.element.id) { i, song in
                        SongRow(song: song) { streaming.play(songs, from: i) }
                    }
                }
                .padding(.horizontal, Tiles.margin(wide))
                .padding(.top, 8)
                AddToLibraryPill(songs: page.songs)
                    .padding(.horizontal, Tiles.margin(wide))
                    .padding(.top, 10)
            }
            let albums = (page.albums + page.singles).map(streaming.album)
            if !albums.isEmpty {
                AlbumGrid(albums: albums, shelf: "more-" + source.id).padding(.top, 14)
            }
        }
    }
}
