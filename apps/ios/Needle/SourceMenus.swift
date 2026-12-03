import SwiftUI

/// "Open in <source name>": one menu row on a source's song, album, artist and playlist, when
/// the item has its own page there (https). The system's browser opens it.
struct OpenInButton: View {
    let source: String
    let url: String

    var body: some View {
        if let open = Streaming.openIn(source, url) {
            Button(open.0, systemImage: "arrow.up.forward.app") { UIApplication.shared.open(open.1) }
        }
    }
}

/// A source's playlist tile's menu: Play, Shuffle, Open in its source.
struct SourcePlaylistMenu: View {
    @Environment(Store.self) private var store
    let playlist: Playlist

    var body: some View {
        if let p = store.streaming.cataloguePlaylist(playlist) {
            Button("Play", systemImage: "play.fill") { play(p, shuffled: false) }
            Button("Shuffle", systemImage: "shuffle") { play(p, shuffled: true) }
            OpenInButton(source: p.source.name, url: p.webUrl)
        }
    }

    private func play(_ p: CataloguePlaylist, shuffled: Bool) {
        Task {
            if case .success(let page) = await store.streaming.playlistPage(p.source.id, p.id), !page.songs.isEmpty {
                store.streaming.play(page.songs, from: 0, shuffled: shuffled)
            }
        }
    }
}

/// A tool that rests for the playing song (DESIGN part 8): the core says what the song can do
/// (`abilities`); a tool it cannot use is greyed while that song plays, with one quiet line,
/// and works again by itself with the next song that can use it. No setting is ever written
/// here, and nothing is said at a song change.
enum Resting {
    enum Tool {
        case eq, crossfade, speed, stems, realVisualizer, abLoop, speakers, timingEditor, volume
    }

    /// The one line every resting tool shows: `from` is where the song is from.
    static func line(_ from: String) -> String {
        "Not for \(from) songs. It comes back with the next song that can use it."
    }

    /// The line for a tool page the listener is working in (the lyrics' timing): it waits, and
    /// never closes by itself.
    static func waiting(_ from: String) -> String {
        "The song playing now is from \(from), so this waits. Your work stays, and it goes on with the next song that can use it."
    }
}

extension Store {
    /// What the playing song can do (the core's word); nil with nothing playing, or on the
    /// computer's player.
    var playingAbilities: SongAbilities? {
        onComputer ? nil : playback?.current?.abilities
    }

    /// Whether `tool` rests for the playing song. Nothing playing: nothing rests.
    func resting(_ tool: Resting.Tool) -> Bool {
        guard let a = playingAbilities else { return false }
        let can: Bool = switch tool {
        case .eq: a.eqAndEffects
        case .crossfade: a.crossfade
        case .speed: a.speed && a.pitch
        case .stems: a.stems
        case .realVisualizer: a.realVisualizer
        case .abLoop: a.abLoop
        case .speakers: a.needleSpeakers
        case .timingEditor: a.lyricsTimingEditor
        case .volume: a.needleVolume
        }
        return !can
    }

    /// Where the playing song is from, for the line.
    var playingFrom: String {
        if let outside = playback?.outside { return outside.name }
        return playback?.current?.source?.name ?? "these"
    }

    /// The quiet line under a resting tool, or nil when it works.
    func restLine(_ tool: Resting.Tool) -> String? {
        resting(tool) ? Resting.line(playingFrom) : nil
    }
}

/// A tool's row greyed while it rests, with the one quiet line under it.
struct RestingRow<Content: View>: View {
    @Environment(Store.self) private var store
    let tool: Resting.Tool
    @ViewBuilder let content: () -> Content

    var body: some View {
        if let line = store.restLine(tool) {
            VStack(alignment: .leading, spacing: 4) {
                content().opacity(0.5).disabled(true)
                Text(line).font(.needle(.footnote)).foregroundStyle(.secondary)
            }
        } else {
            content()
        }
    }
}
