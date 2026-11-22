#if DEBUG
import SwiftUI
import UIKit

/// Test builds only (the whole file is in `#if DEBUG`; a Release build holds none of it).
///
/// `-fake-apple`: Apple Music signed in with made-up answers (search, home, pages) and a
/// made-up outside player that makes no sound: it reports loading, paused, playing and its
/// time as MusicKit's does, so the core's outside-player road runs in the simulator, which
/// cannot play Apple Music. Nothing is asked of Apple: the real pass stays closed.
/// `-fake-apple-delay <ms>`: how long its answers take (900 by default).
/// `-fake-apple-library`: puts a few of its songs in the library (one album partly).
/// `-fake-apple-play <id>`: plays that made-up song (paused at once unless `-fake-apple-run`).
@MainActor
final class StreamingFake {
    unowned let streaming: Streaming
    private(set) var delay: Double
    func setDelay(_ seconds: Double) { delay = seconds }
    let source = SongSource(id: "apple-music", name: "Apple Music", mark: nil, kind: "built_in")
    private(set) var player: FakeOutsidePlayer?

    init(_ streaming: Streaming, delay: Double) {
        self.streaming = streaming
        self.delay = delay
    }

    static func fromLaunch(_ streaming: Streaming) -> StreamingFake? {
        let args = CommandLine.arguments
        guard args.contains("-fake-apple") else { return nil }
        let delay = UserDefaults.standard.object(forKey: "fake-apple-delay").map { _ in UserDefaults.standard.double(forKey: "fake-apple-delay") } ?? 900
        return StreamingFake(streaming, delay: delay / 1000)
    }

    func start(_ core: Needle) {
        // The real source with the real (closed) pass, so its songs play outside; the made-up
        // player in MusicKit's place.
        streaming.apple.start(core, register: false)
        let fake = FakeOutsidePlayer(core: core)
        player = fake
        core.registerOutsidePlayer(name: AppleMusicLink.player, player: fake)
        streaming.apple.testStatus = AppleMusicStatus(started: true, signedIn: true, storefront: "us", songs: 6,
                                                      lastSync: Int64(Date().timeIntervalSince1970) - 600, syncing: false,
                                                      error: nil, hasPlayer: true, mark: "apple-music")
        let args = CommandLine.arguments
        Task {
            if args.contains("-fake-apple-library") {
                // One song of "Salt and Satellites" and two of "Low Orchard": partly added
                // albums, and Juniper Hale a library artist with more on Apple Music.
                let picked = [albums[0].songs[0], albums[1].songs[0], albums[1].songs[1], albums[2].songs[0]]
                _ = await streaming.store.load { try $0.catalogueAddToLibrary(songs: picked) }
                streaming.store.libraryChanged()
                // Two of the made-up plugin's songs too, once it is on (-enable-plugin): rows of
                // three places (files, Apple Music, a plugin) for the marks.
                try? await Task.sleep(for: .seconds(5))
                let found = await streaming.store.load { $0.catalogueSearch(query: "harbour", page: 0) } ?? []
                if let group = found.first(where: { $0.source.id == "harbour-tunes" }), !group.songs.isEmpty {
                    let two = Array(group.songs.prefix(2))
                    _ = await streaming.store.load { try $0.catalogueAddToLibrary(songs: two) }
                    streaming.store.libraryChanged()
                }
            }
            if let id = UserDefaults.standard.string(forKey: "fake-apple-play"),
               let album = albums.first(where: { $0.songs.contains { $0.id == id } }),
               let at = album.songs.firstIndex(where: { $0.id == id }) {
                try? await Task.sleep(for: .seconds(2))
                fake.keepPaused = !args.contains("-fake-apple-run")
                streaming.play(album.songs, from: at)
            }
        }
    }

    func answers(_ id: String) -> Bool { id == "apple-music" }

    // MARK: Made-up answers

    /// As a real request: a page's task that starts again (the library changed) does not end
    /// the wait early, so the made-up answer comes when it would.
    private func wait() async {
        let delay = delay
        await Task { try? await Task.sleep(for: .seconds(delay)) }.value
    }

    func search(_ words: String, source info: CatalogueSource) async -> CatalogueGroup {
        await wait()
        let w = words.lowercased()
        let all = albums.flatMap(\.songs)
        let songs = all.filter { $0.title.lowercased().contains(w) || $0.artist.lowercased().contains(w) || $0.album.lowercased().contains(w) }
        return CatalogueGroup(source: info, songs: songs.isEmpty ? Array(all.prefix(3)) : songs,
                              albums: albums.map(\.album), artists: artists, playlists: [playlist.playlist], more: false, error: nil)
    }

    func home(_ id: String) async -> [CatalogueShelf] {
        await wait()
        return [CatalogueShelf(title: "Recently played", songs: Array(albums.flatMap(\.songs).prefix(6)), albums: [], artists: [], playlists: []),
                CatalogueShelf(title: "Made for you", songs: [], albums: albums.map(\.album), artists: [], playlists: [playlist.playlist])]
    }

    func album(_ id: String) async -> Result<CatalogueAlbumPage, Store.Problem> {
        await wait()
        if id == "l.broken" { return .failure(Store.Problem(words: "Apple Music cannot be reached. Check the network.")) }
        if id == "l.empty" {
            return .success(CatalogueAlbumPage(album: Self.album("l.empty", "Quiet Rooms", "Ostra Wilde", "r.ow", 2021, "single", count: 0), songs: []))
        }
        guard let found = albums.first(where: { $0.album.id == id }) else {
            return .failure(Store.Problem(words: "This song is not in the Apple Music catalogue for this country."))
        }
        return .success(CatalogueAlbumPage(album: found.album, songs: found.songs))
    }

    func artist(_ id: String) async -> Result<CatalogueArtistPage, Store.Problem> {
        await wait()
        guard let artist = artists.first(where: { $0.id == id }) else {
            return .failure(Store.Problem(words: "Apple Music cannot be reached. Check the network."))
        }
        let own = albums.filter { $0.album.artistId == id }
        let top = own.flatMap(\.songs)
        return .success(CatalogueArtistPage(artist: artist, songs: top, albums: own.filter { $0.album.release != "single" && $0.album.release != "ep" }.map(\.album),
                                            singles: own.filter { $0.album.release == "single" || $0.album.release == "ep" }.map(\.album),
                                            related: [], appearsOn: albums.filter { $0.album.artistId != id }.prefix(1).map(\.album)))
    }

    func artistSongs(_ id: String) async -> Result<[CatalogueSong], Store.Problem> {
        await wait()
        return .success(albums.filter { $0.album.artistId == id }.flatMap(\.songs))
    }

    func playlist(_ id: String) async -> Result<CataloguePlaylistPage, Store.Problem> {
        await wait()
        return .success(CataloguePlaylistPage(playlist: playlist.playlist, songs: playlist.songs, more: false))
    }

    // MARK: The made-up catalogue (names made up; covers drawn here)

    struct FakeAlbum {
        let album: CatalogueAlbum
        let songs: [CatalogueSong]
    }

    private lazy var albums: [FakeAlbum] = [
        make("l.sas", "Salt and Satellites", "Juniper Hale", "r.jh", 2024, "album",
             [("1001", "Harbour Signal", 170), ("1002", "Orchard Gate", 218), ("1003", "Comet Tail", 176), ("1004", "Lantern Weather", 0)]),
        make("l.lo", "Low Orchard", "Ostra Wilde", "r.ow", 2022, "album",
             [("2001", "Cinder Avenue", 216), ("2002", "Paper Boats", 189), ("2003", "Grey Harbour", 241)]),
        make("l.gw", "Glasshouse Weather", "Kestrel & Moth", "r.km", 2025, "single", [("3001", "Glasshouse Weather", 203)]),
        make("l.nf", "Night Ferry", "Juniper Hale", "r.jh", 2023, "ep",
             [("4001", "Night Ferry", 199), ("4002", "Slow Lights", 224), ("4003", "Not Out Yet", 0)]),
    ]

    private lazy var artists: [CatalogueArtist] = [("r.jh", "Juniper Hale"), ("r.ow", "Ostra Wilde"), ("r.km", "Kestrel & Moth")].map { id, name in
        CatalogueArtist(key: "apple-music:" + id, source: source, id: id, name: name, cover: Self.cover(name, round: true), webUrl: "https://music.example.com/artist/" + id)
    }

    private lazy var playlist: (playlist: CataloguePlaylist, songs: [CatalogueSong]) = (
        CataloguePlaylist(key: "apple-music:pl.hl", source: source, id: "pl.hl", title: "Harbour Lights", owner: "Apple Music",
                          cover: Self.cover("Harbour Lights"), count: 6, webUrl: "https://music.example.com/playlist/pl.hl"),
        Array(albums.flatMap(\.songs).filter(\.playable).prefix(6))
    )

    private static func album(_ id: String, _ title: String, _ artist: String, _ artistID: String, _ year: Int64, _ release: String, count: Int64) -> CatalogueAlbum {
        CatalogueAlbum(key: "apple-music:" + id, source: SongSource(id: "apple-music", name: "Apple Music", mark: nil, kind: "built_in"),
                       id: id, title: title, artist: artist, artistId: artistID, cover: cover(title), year: year, count: count,
                       webUrl: "https://music.example.com/album/" + id, release: release)
    }

    private func make(_ id: String, _ title: String, _ artist: String, _ artistID: String, _ year: Int64, _ release: String,
                      _ songs: [(String, String, Double)]) -> FakeAlbum {
        let album = Self.album(id, title, artist, artistID, year, release, count: Int64(songs.count))
        let list = songs.enumerated().map { i, s in
            CatalogueSong(key: "apple-music:" + s.0, source: source, id: s.0, title: s.1, artist: artist, artistId: artistID,
                          album: title, albumId: id, duration: s.2, cover: album.cover, year: year, track: Int64(i + 1), disc: 1,
                          format: "AAC", explicit: false, libraryId: nil, webUrl: "https://music.example.com/song/" + s.0,
                          playable: s.1 != "Not Out Yet")
        }
        return FakeAlbum(album: album, songs: list)
    }

    /// A made-up cover: two colours from the name, a sun, a few lines (as the Windows test
    /// covers). Drawn once into the app's temporary folder.
    static func cover(_ name: String, round: Bool = false) -> String {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("fake-covers", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent(name.replacingOccurrences(of: "/", with: "-") + ".png")
        if FileManager.default.fileExists(atPath: file.path) { return file.path }
        let seed = name.unicodeScalars.reduce(UInt32(7)) { $0 &* 31 &+ $1.value }
        let hue = CGFloat(seed % 360) / 360
        let size = CGSize(width: 600, height: 600)
        let image = UIGraphicsImageRenderer(size: size).image { ctx in
            let g = ctx.cgContext
            let top = UIColor(hue: hue, saturation: 0.45, brightness: 0.42, alpha: 1)
            let bottom = UIColor(hue: (hue + 0.08).truncatingRemainder(dividingBy: 1), saturation: 0.35, brightness: 0.62, alpha: 1)
            let gradient = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [top.cgColor, bottom.cgColor] as CFArray, locations: [0, 1])!
            g.drawLinearGradient(gradient, start: .zero, end: CGPoint(x: 0, y: size.height), options: [])
            let sun = UIColor(hue: (hue + 0.5).truncatingRemainder(dividingBy: 1), saturation: 0.45, brightness: 0.95, alpha: 1)
            g.setFillColor(sun.cgColor)
            let r = CGFloat(120 + seed % 60)
            g.fillEllipse(in: CGRect(x: 300 - r + CGFloat(seed % 80) - 40, y: 230 - r, width: 2 * r, height: 2 * r))
            g.setStrokeColor(UIColor.white.withAlphaComponent(0.28).cgColor)
            g.setLineWidth(3)
            for i in 0..<4 {
                let y = CGFloat(90 + i * 120 + Int(seed % 40))
                g.move(to: CGPoint(x: 0, y: y)); g.addLine(to: CGPoint(x: 600, y: y + CGFloat(i * 14) - 20))
            }
            g.strokePath()
        }
        try? image.pngData()?.write(to: file)
        _ = round
        return file.path
    }
}

/// A made-up outside player in MusicKit's place (test builds): no sound at all. It answers the
/// core as MusicKit's player does: `loading`, then `paused` (ready), `playing` with its time
/// four times a second, `paused`, `ended`.
final class FakeOutsidePlayer: OutsidePlayerHost, @unchecked Sendable {
    private let core: Needle
    private let lock = NSLock()
    private var id: String?
    private var duration: Double = 0
    private var position: Double = 0
    private var playing = false
    private var timer: DispatchSourceTimer?
    /// Tests: stay paused at the first play (a still picture of the player).
    var keepPaused = false
    /// What the core asked, in order (for the checks).
    private(set) var calls: [String] = []

    init(core: Needle) { self.core = core }

    private func say(_ state: String) {
        core.outsidePlayerState(name: AppleMusicLink.player, id: id, state: state, reason: nil, plain: nil)
    }

    func load(id: String, kind: String, startAt: Double) {
        lock.withLock {
            calls.append("load \(kind) \(id)")
            self.id = id
            position = startAt
            playing = false
            duration = Double(200 + (id.hashValue & 63))
        }
        say("loading")
        DispatchQueue.global().asyncAfter(deadline: .now() + 0.3) { [self] in
            say("paused")
            core.outsidePlayerTime(name: AppleMusicLink.player, position: position, duration: duration)
        }
    }

    func play() {
        let still = lock.withLock { () -> Bool in
            calls.append("play")
            return keepPaused
        }
        if still {
            // Shown as playing for a moment (the player's look), then held paused.
            say("playing")
            core.outsidePlayerTime(name: AppleMusicLink.player, position: position + 42, duration: duration)
            return
        }
        lock.withLock { playing = true }
        say("playing")
        let t = DispatchSource.makeTimerSource(queue: .global())
        t.schedule(deadline: .now() + 0.25, repeating: 0.25)
        t.setEventHandler { [weak self] in self?.tick() }
        lock.withLock { timer?.cancel(); timer = t }
        t.resume()
    }

    private func tick() {
        let (pos, dur, ended) = lock.withLock { () -> (Double, Double, Bool) in
            guard playing else { return (position, duration, false) }
            position += 0.25
            return (position, duration, position >= duration)
        }
        core.outsidePlayerTime(name: AppleMusicLink.player, position: pos, duration: dur)
        if ended {
            lock.withLock { playing = false; timer?.cancel(); timer = nil }
            say("ended")
        }
    }

    func pause() {
        lock.withLock { calls.append("pause"); playing = false; timer?.cancel(); timer = nil }
        say("paused")
    }

    func seek(seconds: Double) { lock.withLock { calls.append("seek"); position = seconds } }
    func setVolume(volume: Float) { lock.withLock { calls.append("volume") } }
    func setRate(rate: Float) { lock.withLock { calls.append("rate") } }
    func stop() { lock.withLock { calls.append("stop"); playing = false; id = nil; timer?.cancel(); timer = nil } }
    func can() -> OutsideCan { OutsideCan(seek: true, exactTime: true, rate: true, pitch: false, volume: false) }
}

/// `-streaming-checks`: checks of the streaming parts in the running app, through the same
/// calls the screens use. The lines show in a hidden text ("streaming-checks") that a UI test
/// reads, and in needle-streaming-checks.log in the app's temporary folder.
@MainActor @Observable
final class StreamingChecks {
    static let shared = StreamingChecks()
    private(set) var text = "checks: running"
    private var lines: [String] = []
    private var failed = 0

    private func check(_ ok: Bool, _ what: String) {
        lines.append((ok ? "ok: " : "FAIL: ") + what)
        if !ok { failed += 1 }
    }

    func run(_ store: Store) async {
        guard CommandLine.arguments.contains("-streaming-checks") else { return }
        try? await Task.sleep(for: .seconds(6))
        let core = store.core
        let streaming = store.streaming

        // The core's ids, made here.
        let hex = { (b: [UInt8]?) in (b ?? []).map { String(format: "%02x", $0) }.joined() }
        check(hex(Blake3.hash([])) == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262", "BLAKE3 of nothing")
        check(hex(Blake3.hash(Array("abc".utf8))) == "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85", "BLAKE3 of abc")
        check(SourceIDs.path(source: "p", id: "a/b?c") == "source://p/a%2Fb%3Fc", "a source song's path")

        // No sign-in: Apple Music is asked nothing, and its pass is never asked for.
        if streaming.fake == nil {
            let pass = streaming.apple.pass
            let before = pass.asks
            check(!streaming.apple.signedIn, "not signed in to Apple Music")
            check(!pass.isOpen, "the pass is closed without a sign-in")
            check(!streaming.searching.contains { $0.id == "apple-music" }, "Search does not ask Apple Music")
            _ = await store.load { $0.catalogueSearch(query: "harbour", page: 0) }
            _ = await store.load { try? $0.catalogueHome(source: "apple-music") }
            await streaming.loadHome()
            check(!streaming.home.contains { $0.source.id == "apple-music" }, "Home has no Apple Music shelf")
            check(pass.asks == before && pass.asks == 0, "the token service was never asked (\(pass.asks) asks)")
            // A closed pass gives the core none, and its own ask is never made.
            final class Count: @unchecked Sendable { var n = 0 }
            let count = Count()
            let closed = AppleMusicPass(ask: { count.n += 1; return .token("x", Int64(Date().timeIntervalSince1970) + 7200) })
            check(closed.developerToken(refused: false) == nil && count.n == 0, "a closed pass asks nothing")
            closed.setOpen(true)
            check(closed.developerToken(refused: false) == "x" && count.n == 1, "an open pass asks once")
            check(closed.developerToken(refused: false) == "x" && count.n == 1, "and keeps it")
            closed.setOpen(false)
            check(closed.developerToken(refused: false) == nil && count.n == 1, "signed out: none, nothing asked")
        }

        // A late answer for an older text is dropped; a group comes in once.
        do {
            let source = CatalogueSource(id: "s", name: "S", streamOnly: true, signIn: "none", canSearch: true, canAlbum: true,
                                         canArtist: true, canPlaylist: true, canHome: false, canRadio: false, canSong: true,
                                         canLibrary: false, builtIn: false, source: SongSource(id: "s", name: "S", mark: nil, kind: "catalogue"))
            let group = CatalogueGroup(source: source, songs: [], albums: [], artists: [], playlists: [], more: false, error: nil)
            var a = SearchArrivals()
            let start = Date()
            a.begin("harb", asking: [source], at: start)
            a.begin("harbour", asking: [source], at: start)
            check(a.arrive(group, for: "harb").shown == false, "an answer for an older text is dropped")
            check(a.groups.isEmpty, "and nothing is shown for it")
            check(a.late(at: start.addingTimeInterval(0.2)).isEmpty, "no placeholders before 300 ms")
            check(a.late(at: start.addingTimeInterval(0.35)).count == 1, "placeholders after 300 ms")
            let first = a.arrive(group, for: "harbour")
            check(first.shown && first.fresh, "the answer for the text shows, with its one fade")
            a.begin("harbour s", asking: [source], at: start)
            check(a.arrive(group, for: "harbour s").fresh == false, "a later answer changes the group in place")
        }

        // Stream-only refusals come from the core.
        if streaming.fake != nil {
            let rows = await store.load { try $0.searchSongsPage(query: "path starts with \"source://apple-music/\"", offset: 0, size: 10) } ?? []
            if let row = rows.first {
                check(row.source?.kind == "built_in" && row.source?.id == "apple-music", "an Apple Music row carries its source")
                check(row.id == SourceIDs.trackID(source: "apple-music", id: "1001") || rows.contains { $0.id == SourceIDs.trackID(source: "apple-music", id: "1001") },
                      "the app makes the core's id for a source's song")
                let id = row.id
                let refused = await store.attempt { try $0.keepOffline(ids: [id], keep: true) }
                if case .failure(let problem) = refused {
                    check(problem.words.contains("can only be streamed"), "Keep is refused by the core: \(problem.words)")
                } else {
                    check(false, "Keep of an Apple Music song was not refused")
                }
                let abilities = await store.load { $0.songAbilities(ids: [id]) }?.first
                check(abilities?.keep == false && abilities?.save == false, "the core says it cannot be kept or saved")
                check(!streaming.mayKeep(row), "so the menus offer no Keep and no Save")
                let rename = core.catalogueRefusal(source: "apple-music", change: "rename_playlist") ?? ""
                check(rename.hasSuffix("Do this in Apple Music."), "renaming an Apple Music playlist is refused: \(rename)")
            } else {
                check(false, "no Apple Music rows (run with -fake-apple-library)")
            }
        }

        check(Resting.line("Apple Music") == "Not for Apple Music songs. It comes back with the next song that can use it.", "the resting line")
        check(MarkPath("M2 2h12v12H2z") != nil && MarkPath("M8 1a7 7 0 1 0 0.01 0z") != nil && MarkPath("<svg>") == nil, "plugin marks are read")

        text = "checks: \(lines.count - failed) ok, \(failed) failed\n" + lines.joined(separator: "\n")
        try? text.write(toFile: NSTemporaryDirectory() + "needle-streaming-checks.log", atomically: true, encoding: .utf8)
    }
}
#endif

#if DEBUG
extension StreamingFake {
    /// A made-up album by its id (test routes open its page).
    func albumRecord(_ id: String) -> CatalogueAlbum? { albums.first { $0.album.id == id }?.album }
    func playlistRecord() -> CataloguePlaylist { playlist.playlist }
}
#endif

#if DEBUG
extension Store {
    /// needle://test?route=songs|albums|artists|settings|applemusic|plugins, artist=<name>,
    /// album=<title>, source-artist=<source>|<id>|<name>, source-album=<id>, source-playlist=1,
    /// player=open|close, more=1, sheet=speed|none, theme=night|day, delay=<ms> (made-up Apple
    /// Music's answers).
    func testLink(_ url: URL, in window: WindowState) {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        for item in items {
            let value = item.value ?? ""
            switch item.name {
            case "route":
                let routes: [String: Route] = ["songs": .songs, "albums": .albums, "artists": .artists, "settings": .settings,
                                               "applemusic": .appleMusic, "plugins": .plugins, "playlists": .playlists]
                if let route = routes[value] { window.opening = route }
            case "artist": window.opening = .artist(value)
            case "album":
                Task { if let album = await load({ try $0.albums().first { $0.title == value } }) ?? nil { window.opening = .album(album) } }
            case "source-artist":
                let parts = value.split(separator: "|", omittingEmptySubsequences: false).map(String.init)
                if parts.count == 3 { window.opening = .sourceArtist(parts[0], parts[1], parts[2]) }
            case "source-album":
                let made = streaming.fake?.albumRecord(value)
                    ?? CatalogueAlbum(key: "apple-music:" + value, source: SongSource(id: "apple-music", name: "Apple Music", mark: nil, kind: "built_in"),
                                      id: value, title: value == "l.broken" ? "Tide Tables" : "Quiet Rooms", artist: "Ostra Wilde", artistId: "r.ow",
                                      cover: StreamingFake.cover(value), year: 2021, count: 0)
                window.opening = .album(streaming.album(made))
            case "source-playlist":
                if let fake = streaming.fake { window.opening = .playlist(streaming.playlist(fake.playlistRecord())) }
            case "player":
                // The app may have just started (a link starts it again): wait for the song.
                let more = items.contains { $0.name == "more" }
                let speed = items.contains { $0.name == "sheet" && $0.value == "speed" }
                Task {
                    for _ in 0..<40 where playback?.current == nil { try? await Task.sleep(for: .milliseconds(500)) }
                    if speed { window.sheet = .speed; return }
                    window.showPlayer = value == "open" && playback?.current != nil
                    if more {
                        try? await Task.sleep(for: .seconds(5))
                        NotificationCenter.default.post(name: .testShowMore, object: nil)
                    }
                }
            case "more":
                break
            case "tab":
                NotificationCenter.default.post(name: .testTab, object: value)
            case "search":
                // Search's field, filled (as typing would), on the Search tab.
                NotificationCenter.default.post(name: .testTab, object: "search")
                Task {
                    try? await Task.sleep(for: .seconds(2))
                    NotificationCenter.default.post(name: .testSearch, object: value)
                }
            case "play-source":
                // A plugin's song through Needle's own engine (the test server's audio is silence).
                let id = value
                Task {
                    try? await Task.sleep(for: .seconds(5))
                    if let group = await load({ try $0.catalogueSearchSource(source: id, query: "harbour", page: 0) }), !group.songs.isEmpty {
                        streaming.play(group.songs, from: 0)
                    }
                }
            case "link-sheet":
                UserDefaults.standard.set(value, forKey: "plugin-link")
                window.opening = .plugins
            case "sheet":
                if !items.contains(where: { $0.name == "player" }) { window.sheet = value == "speed" ? .speed : nil }
            case "theme":
                updateApp { $0.theme = value }
            case "close":
                NotificationCenter.default.post(name: .testClose, object: nil)
                window.sheet = nil
                window.showPlayer = false
                window.showSettings = false
            case "install-link":
                // The plugin from its link without the sheet (the iPad run): look, then yes.
                Task {
                    guard let offer = await load({ try $0.lookAtPluginLink(link: value) }) else { return }
                    _ = await load { try $0.installPluginOffer(token: offer.token) }
                    libraryChanged()
                }
            case "root":
                NotificationCenter.default.post(name: .testRoot, object: nil)
            case "delay":
                streaming.fake?.setDelay((Double(value) ?? 900) / 1000)
            case "enable":
                // A plugin on, as its switch does; then two of its songs into the library
                // (`add=1`), for rows of three places.
                core.setPluginEnabled(id: value, on: true)
                let streaming = streaming
                Task {
                    for wait in [1.0, 3.0] { try? await Task.sleep(for: .seconds(wait)); streaming.refresh() }
                }
            case "add-plugin-songs":
                let id = value
                Task {
                    let found = await load { try $0.catalogueSearchSource(source: id, query: "harbour", page: 0) }
                    if let songs = found?.songs, !songs.isEmpty {
                        _ = await load { try $0.catalogueAddToLibrary(songs: Array(songs.prefix(2))) }
                        libraryChanged()
                    }
                }
            default: break
            }
        }
    }
}

extension Notification.Name {
    /// Test builds: the player opens More.
    static let testShowMore = Notification.Name("needle-test-show-more")
}
#endif

#if DEBUG
extension Notification.Name {
    /// Test builds: sheets close (needle://test?close=1).
    static let testClose = Notification.Name("needle-test-close")
    /// Test builds: each tab goes back to its first page (needle://test?root=1).
    static let testRoot = Notification.Name("needle-test-root")
    /// Test builds: a tab (needle://test?tab=home), and Search's words (search=…).
    static let testTab = Notification.Name("needle-test-tab")
    static let testSearch = Notification.Name("needle-test-search")
}
#endif

#if DEBUG
/// Test builds: frame times while the full player opens and closes (DESIGN part 17). From the
/// screen's own frame clock (CADisplayLink): for one second after the change, the longest frame
/// and how many frames took more than two frame times. A UI test reads "frame-watch".
@MainActor @Observable
final class FrameWatch {
    static let shared = FrameWatch()
    private(set) var text = "frames:"
    @ObservationIgnored private var link: CADisplayLink?
    @ObservationIgnored private var last: CFTimeInterval = 0
    @ObservationIgnored private var start: CFTimeInterval = 0
    @ObservationIgnored private var worst: CFTimeInterval = 0
    @ObservationIgnored private var long = 0
    @ObservationIgnored private var frames = 0
    @ObservationIgnored private var what = ""
    @ObservationIgnored private var target: Target?

    private final class Target: NSObject {
        weak var watch: FrameWatch?
        @objc func tick(_ link: CADisplayLink) { MainActor.assumeIsolated { watch?.tick(link) } }
    }

    @ObservationIgnored private var length: CFTimeInterval = 1

    func begin(_ name: String, seconds: CFTimeInterval = 1) {
        guard CommandLine.arguments.contains("-frame-watch") else { return }
        length = seconds
        link?.invalidate()
        let t = Target()
        t.watch = self
        target = t
        let l = CADisplayLink(target: t, selector: #selector(Target.tick(_:)))
        l.add(to: .main, forMode: .common)
        link = l
        what = name
        last = 0
        start = CACurrentMediaTime()
        worst = 0
        long = 0
        frames = 0
    }

    fileprivate func tick(_ link: CADisplayLink) {
        let now = link.timestamp
        let budget = link.targetTimestamp - link.timestamp
        if last > 0 {
            let gap = now - last
            frames += 1
            worst = max(worst, gap)
            if gap > 2 * max(budget, 1.0 / 120) { long += 1 }
        }
        last = now
        if now - start >= length {
            link.invalidate()
            self.link = nil
            let line = String(format: "%@: worst %.0f ms, %d of %d frames over two frame times (frame %.1f ms)",
                              what, worst * 1000, long, frames, budget * 1000)
            text += "\n" + line
            core?.logInfo(message: "Frame watch: " + line)
        }
    }

    /// The core, for the log line.
    @ObservationIgnored var core: Needle?
}
#endif
