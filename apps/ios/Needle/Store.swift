import ActivityKit
import AVFoundation
import CryptoKit
import MediaPlayer
import MetricKit
import Network
import Observation
import SwiftUI
import UIKit
import WidgetKit

/// Where the song is, apart from the rest of what plays: it changes four times a second, and
/// only what shows it (the seek bar, the clocks, the lyrics) reads it, so the rest of the
/// screen is not drawn again each time.
@MainActor @Observable
final class SongClock {
    /// Seconds into the song, at `at`.
    private(set) var position: Double = 0
    /// When `position` was read.
    @ObservationIgnored private(set) var at = Date()
    /// Seconds of song a second: the core's own rate while it plays (the speed; 1 on
    /// bit-perfect output or in Apple's player), 0 while paused.
    @ObservationIgnored private(set) var rate: Double = 0
    /// Real seconds the output still holds (Bluetooth's delay and the like).
    @ObservationIgnored private(set) var latency: Double = 0

    func set(_ position: Double, rate: Double, latency: Double = 0) {
        at = Date()
        self.rate = rate
        self.latency = latency
        if position != self.position { self.position = position }
    }

    /// The song as the ear hears it at the last report: less what the output still holds, which
    /// is `latency × rate` seconds of the song (at 2× twice as much).
    var heard: Double { max(0, position - latency * rate) }

    /// Where the song is heard at `date`, between the core's reports: for word-by-word lyrics,
    /// which are drawn each frame.
    func estimate(at date: Date) -> Double {
        heard + max(0, min(date.timeIntervalSince(at), 1)) * rate
    }

    /// How far ahead a lyric line lights so it lights as it is heard: 0.2 real seconds, which
    /// is twice as much of the song at 2×.
    var lineLead: Double { 0.2 * (rate > 0 ? rate : 1) }
}

/// Holds Needle's core for the whole app: the screens, the lock screen, Control Center, the
/// widgets, and Siri share it. What plays is read from the core a few times a second.
@MainActor @Observable
final class Store {
    let core: Needle
    /// Needle's folder in the Files app ("On My iPhone › Needle"): the music Needle reads.
    let musicFolder: URL
    /// Needle's own files (the library, covers, logs), out of the Files app's sight.
    let dataFolder: URL

    /// What plays: on this phone, or on the computer while the phone shows that. It changes
    /// with the song, playing or paused, the queue, and the like, not with the time: its
    /// `position` is where the song was at the last such change. The time is `clock`.
    private(set) var playback: Playback?
    /// Where the song is, now (see `SongClock`; the core has a `PlaybackClock` of its own).
    let clock = SongClock()
    /// Where the song is now, in seconds: what reads it is drawn again as the song goes on.
    var position: Double { clock.position }

    /// The time on the lyrics' clock now (DESIGN part 20): the place plus the core's newest
    /// `lyricsShift` (on a video it changes from state to state; never an old one). nil while the
    /// lyrics show with no lit line (`lyricsTimed` false: a video's place not found yet). Every
    /// place that lights a lyric line or word reads this.
    var lyricsPosition: Double? {
        guard playback?.lyricsTimed ?? true else { return nil }
        return clock.heard + (playback?.lyricsShift ?? 0)
    }

    /// The same between the core's reports, for word-by-word lyrics drawn each frame.
    func lyricsEstimate(at date: Date) -> Double? {
        guard playback?.lyricsTimed ?? true else { return nil }
        return clock.estimate(at: date) + (playback?.lyricsShift ?? 0)
    }
    /// What Needle on the computer plays, while connected to it.
    private(set) var pc: PcState?
    /// The player shows (and works) the computer's song: the phone plays nothing, and the
    /// computer does (or the phone has nothing of its own to show).
    private(set) var onComputer = false
    private(set) var scan = ScanStatus(running: false, scanned: 0, imported: 0, current: "", error: nil)
    /// Changes whenever the library may have changed (a scan finished), so lists load again.
    private(set) var libraryVersion = 0
    /// The app's own look and behaviour (Settings › Appearance).
    private(set) var app: AppSettings
    /// Needle 2.0's choices kept with the library's settings (the computer's names): the fonts,
    /// the player's buttons, the artists' order, artist pictures, and smart mixes.
    private(set) var choices: LibraryChoices
    /// Themes made in the app or added from files.
    private(set) var themes: [ThemeInfo] = []
    /// The playing cover's main colour.
    private(set) var coverColor: Color?
    /// The song playing (or shown, the computer's) and whether it plays: song rows follow
    /// these, which change only with the song, not four times a second as `playback` does.
    private(set) var playingID: String?
    private(set) var isPlaying = false
    /// What began the music that plays, when Home's "Start fast" knows it: "favorites",
    /// "station", "album:<key>" or "playlist:<id>" (its tile there is lit). Any other start
    /// forgets it.
    private(set) var startedFrom: String?
    /// What a start that is on its way comes from, until the music starts (`played`).
    @ObservationIgnored private var startingFrom: String?
    /// A queue occurrence is unique even when the same song plays several times.
    /// Its id is the offset in the published snapshot, its index follows local edits.
    struct QueueRow: Identifiable {
        let id: Int
        var index: Int
    }
    private(set) var queueRows: [QueueRow] = []
    private(set) var queueTotals: QueueTotals?
    @ObservationIgnored private var queueVersion: UInt64 = .max
    private(set) var upNext: [Int: Song] = [:]
    @ObservationIgnored private var queueReaders = 0
    private(set) var queueRequest = 0
    @ObservationIgnored private var requestedPages: Set<Int> = []
    private static let queuePageSize = 100
    /// The core's sleep timer, while it runs (its seconds left change once a second here).
    private(set) var sleep: SleepTimerState?
    /// The speed and pitch the music plays at.
    private(set) var tempo = SpeedPitch(speed: 1, semitones: 0, keepPitch: true, onlyThisSong: false, available: true)
    /// A short message to show at the top of the screen.
    var message: String? {
        // VoiceOver hears each message once (two toasts show it while the player is open), and
        // the same one given again is heard (and shown its full time) again.
        didSet {
            guard let message else { return }
            messageCount += 1
            UIAccessibility.post(notification: .announcement, argument: message)
        }
    }
    /// Goes up when stars change (a rating, a favourite): the player's star and Favourites follow.
    private(set) var ratingVersion = 0

    /// Goes up when a song's own lyrics are saved or taken off: the lyrics shown follow.
    private(set) var lyricsVersion = 0
    /// On mobile data (or another costly network): moving covers not yet here are not
    /// downloaded, unless Settings › Appearance › On mobile data is on.
    private(set) var onMobileData = false
    private let network = NWPathMonitor()

    func lyricsChanged() { lyricsVersion += 1 }

    /// A row of a list of songs with an id of its own: the song's, and which time it is in the
    /// list (a song can be in Up Next or a playlist twice). A row taken out or moved keeps it.
    struct Row: Identifiable {
        let id: String
        let song: Song
    }

    nonisolated static func rowIDs(_ songs: [Song]) -> [Row] {
        var seen: [String: Int] = [:]
        return songs.map { song in
            let n = seen[song.id, default: 0]
            seen[song.id] = n + 1
            return Row(id: n == 0 ? song.id : "\(song.id)#\(n)", song: song)
        }
    }

    // More than one iPad window may be showing the list.
    func showQueue(_ showing: Bool) {
        queueReaders = max(0, queueReaders + (showing ? 1 : -1))
        guard (showing ? queueReaders == 1 : queueReaders == 0), !onComputer, let playback else { return }
        readQueue(playback)
    }

    private func readQueue(_ next: Playback) {
        queueRequest &+= 1
        requestedPages.removeAll()
        queueVersion = next.queueVersion
        let (request, version, core) = (queueRequest, queueVersion, core)
        let count = Int(next.upNext)
        queueRows = (0..<(queueReaders > 0 || onComputer ? count : 0)).map { QueueRow(id: $0, index: $0) }
        queueTotals = nil
        upNext = [:]
        if onComputer {
            let songs = (pc?.upNext ?? []).map(Self.song(of:))
            upNext = Dictionary(uniqueKeysWithValues: songs.enumerated().map { ($0.offset, $0.element) })
            if !songs.isEmpty {
                queueTotals = QueueTotals(count: UInt32(songs.count), videos: UInt32(songs.filter(\.isVideo).count),
                                          seconds: songs.reduce(0) { $0 + $1.duration })
            }
        } else if count > 0, queueReaders == 0 {
            Task {
                let songs = await Task.detached { core.upNextFirst(count: 3) }.value
                guard request == self.queueRequest else { return }
                self.upNext = Dictionary(uniqueKeysWithValues: songs.enumerated().map { ($0.offset, $0.element) })
            }
        } else if count > 0 {
            Task {
                let totals = await Task.detached { core.upNextTotals(version: version) }.value
                if request == self.queueRequest, count == self.queueRows.count { self.queueTotals = totals }
            }
        }
    }

    /// The list asks only for pages that become visible. Both sides check the snapshot.
    func readQueuePage(_ row: QueueRow) {
        let start = row.id / Self.queuePageSize * Self.queuePageSize
        guard queueReaders > 0, !onComputer, requestedPages.insert(start).inserted else { return }
        let (request, version, core, size) = (queueRequest, queueVersion, core, UInt32(Self.queuePageSize))
        Task {
            let songs = await Task.detached {
                core.upNextPage(version: version, offset: UInt32(start), size: size)
            }.value
            guard request == self.queueRequest, let songs else { return }
            for (offset, song) in songs.enumerated() { self.upNext[start + offset] = song }
        }
    }

    func removeUpNext(at rows: IndexSet) {
        guard let first = rows.first, let last = rows.last, last < queueRows.count else { return }
        for i in rows.sorted(by: >) {
            core.removeUpNext(index: UInt32(i))
            if let song = upNext.removeValue(forKey: queueRows[i].id), var totals = queueTotals {
                totals.count -= 1
                totals.seconds -= song.duration
                if song.isVideo { totals.videos -= 1 }
                queueTotals = totals.count > 0 ? totals : nil
            } else {
                // A placeholder can be swiped before its duration is known.
                queueTotals = nil
            }
        }
        queueRows.remove(atOffsets: rows)
        for i in first..<queueRows.count { queueRows[i].index = i }
    }

    func moveUpNext(from: IndexSet, to: Int) {
        guard let first = from.first, first < queueRows.count, to <= queueRows.count else { return }
        // SwiftUI reports the destination before removing the dragged row. The player
        // takes the index after removal. Keep its original occurrence id until publication.
        let target = to > first ? to - 1 : to
        core.moveUpNext(from: UInt32(first), to: UInt32(target))
        queueRows.move(fromOffsets: IndexSet(integer: first), toOffset: to)
        for i in min(first, target)...max(first, target) { queueRows[i].index = i }
    }

    /// Stars or a favourite were changed.
    func ratingsChanged() { ratingVersion += 1 }

    /// Rates a song, then lets what shows its stars know.
    func rate(_ id: String, stars: Int) {
        Task {
            if await ask({ try $0.rate(id: id, stars: UInt8(stars)) }) != nil { ratingsChanged() }
        }
    }

    /// Goes up with each message.
    private(set) var messageCount = 0
    /// A plugin's question, answered with text.
    var question: Question?
    /// The windows open (an iPad can show two). What is open in each (the player, sheets,
    /// pages) is its own `WindowState`.
    @ObservationIgnored let windows = Windows()
    /// Plugin commands that act on chosen songs, for the songs' menus.
    private(set) var songCommands: [SongCommand] = []
    /// Catalogue sources (Apple Music, plugins): their search, shelves, pages, and marks.
    @ObservationIgnored private(set) lazy var streaming = Streaming(store: self)
    /// MusicKit's player has the system's Now Playing (an Apple Music song plays): Needle's own
    /// stands aside, and comes back when a file or a link stream plays again.
    @ObservationIgnored private var musicKitOwns = false
    /// The playing song was an outside one at the last look.
    @ObservationIgnored private var wasOutside = false

    enum Sheet: Identifiable {
        case addToPlaylist([Song])
        /// A whole folder (and its own folders) into a playlist, or a new playlist from it.
        case folderToPlaylist(String)
        case playlistFromFolder(String)
        case tags([String])
        case identify(String)
        case timing(Song)
        case speakers
        case sleep
        case speed
        case whatsNew

        var id: String {
            switch self {
            case .addToPlaylist(let songs): "add" + songs.map(\.id).joined()
            case .folderToPlaylist(let path): "folder-add" + path
            case .playlistFromFolder(let path): "folder-new" + path
            case .tags(let ids): "tags" + ids.joined()
            case .identify(let id): "identify" + id
            case .timing(let song): "timing" + song.id
            case .speakers: "speakers"
            case .sleep: "sleep"
            case .speed: "speed"
            case .whatsNew: "whats-new"
            }
        }
    }

    struct SongCommand: Identifiable {
        let plugin: String
        let pluginName: String
        let command: PluginCommand
        var id: String { plugin + "/" + command.id }
    }

    struct Question: Identifiable {
        let id: UInt64
        let title: String
        let prompt: String
        var answer: String
    }

    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var scansSeen: UInt64 = 0
    @ObservationIgnored private var shownError: String?
    @ObservationIgnored private var askComputerNow = false
    /// Music played at the last look (the audio was taken for it).
    @ObservationIgnored private var audioTaken = false

    /// Asks the computer for its state at once (a link was just made or dropped).
    func askComputer() { askComputerNow = true }
    @ObservationIgnored private var shownSong: String?
    @ObservationIgnored private var shownArtwork: MPMediaItemArtwork?
    @ObservationIgnored private var ticks = 0
    @ObservationIgnored private var resumeAfterInterruption = false
    @ObservationIgnored private var local: Playback?
    @ObservationIgnored private var colorFor: String?
    @ObservationIgnored private var sleepActivity: Activity<NeedleActivity>?
    @ObservationIgnored private var syncActivity: Activity<NeedleActivity>?
    @ObservationIgnored private var widgetSong: (String?, Bool) = (nil, false)

    /// The one store, shared by the app's window and CarPlay, so there is one library; none
    /// while the library cannot be opened (see `Launch`).
    static var shared: Store?

    /// Needle's own files: the library, covers, logs.
    nonisolated static var dataFolderURL: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Needle", isDirectory: true)
    }

    #if DEBUG
    private static var brokenShown = false
    #endif

    /// Opens the library; throws when it cannot be opened (the app then shows `RecoveryView`).
    init() throws {
        let files = FileManager.default
        let support = Self.dataFolderURL
        try? files.createDirectory(at: support, withIntermediateDirectories: true)
        dataFolder = support
        musicFolder = files.urls(for: .documentDirectory, in: .userDomainMask)[0]
        // The app's folder can move when it is updated: the library's paths move with it.
        let home = NSHomeDirectory()
        let defaults = UserDefaults.standard
        if let earlier = defaults.string(forKey: "home"), earlier != home {
            // Kept as moved only when the library moved with it; else tried again next time.
            if (try? relocate(dataDir: support.path, old: earlier, new: home)) != nil { defaults.set(home, forKey: "home") }
        } else {
            defaults.set(home, forKey: "home")
        }
        #if DEBUG
        // Test builds: -broken-library shows the recovery screen, as if the library could not
        // be opened (nothing is changed).
        if CommandLine.arguments.contains("-broken-library"), !Self.brokenShown {
            Self.brokenShown = true
            throw NeedleError.Failed(message: "database disk image is malformed (a test)")
        }
        #endif
        core = try Needle(dataDir: support.path)
        app = core.appSettings()
        let chosen = (try? core.libraryChoices())
            ?? LibraryChoices(displayFont: "system", textFont: "system", playerButtons: PlayerButtons.all, artistOrder: "name",
                              albumArtistsOnly: false, artistPictures: true, smartMix: true, playerTools: PlayerButtons.defaultTools)
        choices = chosen
        NeedleFonts.apply(title: chosen.displayFont, text: chosen.textFont)
        themes = core.themes()
        startAudio()
        startRemoteCommands()
        Actions.handler = { [weak self] action in self?.perform(action) }
        Actions.takeWaiting().forEach(perform)
        let core = core
        let welcomed = app.welcomed
        // What's new, once after an update (as on the Mac): the version shown is kept on this
        // iPhone. A first start shows the welcome instead.
        let version = core.version()
        if welcomed, UserDefaults.standard.string(forKey: "whats-new-seen") != version {
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(1))
                self.inFront { if $0.sheet == nil { $0.sheet = .whatsNew } }
            }
        }
        UserDefaults.standard.set(version, forKey: "whats-new-seen")
        Task.detached {
            // Only once the welcome screen has let the person choose.
            if welcomed { _ = core.sendCrashReports() }
            // The app's own crashes (not only the core's): the system tells of them after.
            await MainActor.run { CrashWatcher.shared.start(core) }
            _ = core.reconnectPc()
            // Discord's status, when this build has Discord's library (it waits, unlinked).
            core.startDiscord()
            #if DEBUG
            // For testing in the simulator from a shell: plays the whole library at start.
            if CommandLine.arguments.contains("-play-test") {
                try? await Task.sleep(for: .seconds(3))
                if let songs = try? core.songs(), !songs.isEmpty {
                    // -play-title <title>: from that song.
                    let args = CommandLine.arguments
                    let title = args.firstIndex(of: "-play-title").flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil }
                    let start = title.flatMap { t in songs.firstIndex { $0.title == t } } ?? 0
                    try? core.play(ids: songs.map(\.id), start: UInt32(start))
                }
            }
            #endif
        }
        network.pathUpdateHandler = { [weak self] path in
            // DESIGN part 18: the picture reader hears a change here. `set_metered` below is said
            // at every path change, also when a path comes back: it is the core's "the network
            // changed" too, and the core tries the sound again at once.
            NetworkWatch.shared.seen(path)
            let costly = path.isExpensive || path.usesInterfaceType(.cellular)
            // Low Data Mode counts too, for the core's own background lookups.
            let metered = costly || path.isConstrained
            Task { @MainActor in
                self?.core.setMetered(on: metered)
                if self?.onMobileData != costly {
                    self?.onMobileData = costly
                    self?.allowPictures()
                }
            }
        }
        network.start(queue: DispatchQueue(label: "needle.network"))
        startTicking(every: 0.25)
        followComputer()

        core.logInfo(message: "Streaming: starting")
        streaming.start()
        core.logInfo(message: "Streaming: started")
        // Music videos: the picture apart from the sound, in time with the core's clock.
        VideoShow.shared.start(self)
        refreshPlugins()
        #if DEBUG
        // Test builds: -demo-library makes the core's three short demo songs in Needle's folder
        // (never played by the tests); -offline-test turns online lookups off (no lyrics,
        // pictures or names asked of any service).
        if CommandLine.arguments.contains("-offline-test"), var settings = try? core.playbackSettings(), settings.onlineMedia {
            settings.onlineMedia = false
            try? core.setPlaybackSettings(value: settings)
        }
        if CommandLine.arguments.contains("-demo-library") {
            let folder = musicFolder.appendingPathComponent("Demo", isDirectory: true).path
            Task.detached { try? core.addDemoLibrary(folder: folder) }
        }
        // For testing from a shell: opens Discord's sign-in page.
        if CommandLine.arguments.contains("-discord-link") {
            Task {
                try? await Task.sleep(for: .seconds(3))
                core.discordLink()
            }
        }
        // For testing from a shell, with -play-test: opens the player (on its lyrics or queue).
        if ["-show-player", "-show-lyrics", "-show-queue"].contains(where: CommandLine.arguments.contains) {
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(5))
                self?.inFront { $0.showPlayer = true }
            }
        }
        #endif
        Task { await updateWidgets(library: true) }
        core.logInfo(message: "The app is ready")
    }

    // MARK: - Following the core

    /// Reads the core every `seconds`, also while a finger scrolls a list (the timer's own mode
    /// waits for it to stop).
    private func startTicking(every seconds: TimeInterval) {
        timer?.invalidate()
        let timer = Timer(timeInterval: seconds, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        timer.tolerance = seconds * 0.1
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// Needle is on the screen, or not: four times a second while it shows, once a second
    /// while away (the lock screen, the watch, and the sleep timer still follow).
    func onScreen(_ shown: Bool) {
        var seconds: TimeInterval = shown ? 0.25 : 1
        #if DEBUG
        // A UI test waits for the app to be still between its steps: no quick ticks then.
        if Self.stubbed { seconds = 2 }
        #endif
        guard timer?.timeInterval != seconds else { return }
        startTicking(every: seconds)
    }

    /// Reads the core now (a change of the clock, a switch on its way), at most every 40 ms.
    func tickSoon() {
        guard CACurrentMediaTime() - lastTick > 0.04 else { return }
        tick()
    }

    @ObservationIgnored private var lastTick: CFTimeInterval = 0

    /// One read of the core is on its way (never two at once).
    @ObservationIgnored private var reading = false

    /// Reads the core away from the main thread (a read can wait on the core's own work: on a
    /// busy device it took up to 0.7 s, which stopped the screen in the player's motion and in a
    /// switch; DESIGN part 17), then shows what it found here.
    private func tick() {
        guard !reading else { return }
        reading = true
        lastTick = CACurrentMediaTime()
        ticks += 1
        // The rest changes slowly: twice a second is enough.
        let slow = ticks % 2 == 0
        let core = core
        Task.detached(priority: .userInitiated) {
            let began = CACurrentMediaTime()
            let now = core.playback()
            let timer = core.sleepTimer()
            let rest = slow ? (core.speedAndPitch(), core.scanStatus(), core.takeNotices()) : nil
            let took = CACurrentMediaTime() - began
            await MainActor.run {
                self.reading = false
                self.apply(now, timer: timer, rest, read: took)
            }
        }
    }

    private func apply(_ now: Playback, timer: SleepTimerState?, _ rest: (SpeedPitch, ScanStatus, [Notice])?, read: CFTimeInterval) {
        #if DEBUG
        let began = CACurrentMediaTime()
        defer {
            let took = (CACurrentMediaTime() - began) * 1000
            if took > 30 || read > 0.2, CommandLine.arguments.contains("-video-test") {
                core.logInfo(message: String(format: "Video test: a read of the core took %.0f ms (away from the main thread), showing it %.0f ms on the main thread", read * 1000, took))
            }
        }
        #endif
        local = now
        let shown = showComputer(now)
        let switchedPlayer = shown != onComputer
        if switchedPlayer { onComputer = shown }
        let next = shown ? pc.map(Self.playback(of:)) ?? now : now
        // Only a change other than the time redraws what reads `playback`; the time is the clock's.
        if !Self.same(next, playback) { playback = next }
        // The picture follows what plays (only this phone's: the computer's has none here).
        VideoShow.shared.follow(shown ? nil : now)
        // The core's own rate (the speed it plays at now), and the output's delay, for the lyrics.
        clock.set(next.position, rate: next.playing ? (shown ? 1 : next.rate) : 0, latency: shown ? 0 : next.outputLatency)
        WatchLink.shared.update(next, speed: shown ? 1 : Double(tempo.speed))
        if next.current?.id != playingID { playingID = next.current?.id }
        // An outside song (Apple Music) plays in MusicKit's player, not Needle's engine: Needle's
        // own audio is not taken for it; it is taken again when a file or a link stream plays.
        let outside = now.outside != nil
        if outside != wasOutside {
            wasOutside = outside
            audioTaken = false
        }
        if now.playing, !audioTaken, !outside { activateAudio() }
        audioTaken = now.playing && !outside
        if next.playing != isPlaying { isPlaying = next.playing }
        if switchedPlayer || next.queueVersion != queueVersion { readQueue(next) }
        // A song that could not play says so (without any address, which may hold a key).
        if now.error != shownError {
            shownError = now.error
            if let error = now.error { message = Self.withoutAddresses(error) }
        }
        updateNowPlaying(now)
        followSleep(onComputer ? nil : timer)
        if next.current?.cover != colorFor { colorFor = next.current?.cover; findCoverColor(next.current?.cover) }
        if (now.current?.id, now.playing) != widgetSong {
            widgetSong = (now.current?.id, now.playing)
            Task { await updateWidgets(library: false) }
        }
        guard let (pace, status, notices) = rest else { return }
        if pace != tempo { tempo = pace }
        if status != scan {
            let changed = status.running != scan.running
            scan = status
            if changed { allowPictures() }
        }
        if status.changes != scansSeen {
            scansSeen = status.changes
            libraryChanged()
        }
        for notice in notices {
            switch notice {
            case .message(let text): message = text
            case .question(let id, _, let title, let prompt, let value, let file, _):
                // Plugins that ask for a file are desktop plugins: a phone has nothing to give.
                if file { core.answer(id: id, text: nil, file: nil) }
                else { question = Question(id: id, title: title, prompt: prompt, answer: value) }
            case .libraryChanged: libraryChanged()
            }
        }
        if ticks % 8 == 0 { followSync() }
    }

    /// The same but for the time.
    private static func same(_ a: Playback, _ b: Playback?) -> Bool {
        guard var b else { return false }
        b.position = a.position
        return a == b
    }

    func libraryChanged() {
        libraryVersion += 1
        refreshPlugins()
        streaming.refresh()
        Task { await updateWidgets(library: true) }
    }

    /// Takes the phone's audio for a source's song, unless it plays in an outside player
    /// (Apple Music's MusicKit, which needs none of Needle's).
    func activateAudioUnlessOutside(_ first: CatalogueSong) {
        if !(first.source.kind == "built_in" && first.source.id == AppleMusicLink.player) { activateAudio() }
    }

    /// MusicKit's player took the system's Now Playing (true), or let it go (false): Needle's
    /// own lock-screen info stands aside, then is written again at once.
    func musicKitNowPlaying(_ on: Bool) {
        musicKitOwns = on
        if !on {
            shownSong = nil
            if let local { updateNowPlaying(local, force: true) }
        }
    }

    func refreshPlugins() {
        Task {
            let all = await load { $0.plugins() } ?? []
            songCommands = all.filter(\.enabled).flatMap { p in
                p.commands.filter(\.forSongs).map { SongCommand(plugin: p.id, pluginName: p.name, command: $0) }
            }
        }
    }

    func runCommand(_ command: SongCommand, on songs: [Song]) {
        core.runPluginCommand(plugin: command.plugin, command: command.command.id, songs: songs.map(\.id))
    }

    /// Downloads songs from a music server to play without a connection, or lets them go.
    func keepOffline(_ songs: [Song], keep: Bool) {
        let ids = songs.map(\.id)
        Task {
            if let changed = await ask({ try $0.keepOffline(ids: ids, keep: keep) }) {
                message = keep ? "Keeping \(count(Int(changed), "song")) offline" : "Let go of \(count(Int(changed), "song"))"
            }
        }
    }

    /// Saves songs from a music server as files in Needle's folder, as the phone's own.
    func saveToPhone(_ songs: [Song]) {
        let (ids, folder) = (songs.map(\.id), musicFolder.path)
        message = "Saving to this \(Device.name)…"
        Task {
            if let saved = await ask({ try $0.saveToMusic(ids: ids, folder: folder) }) {
                message = "Saved \(count(Int(saved), "song")) to this \(Device.name)"
                rescan()
            }
        }
    }

    func answer(_ question: Question, with text: String?) {
        core.answer(id: question.id, text: text, file: nil)
        self.question = nil
    }

    /// Runs `work` away from the screen, then shows its error, if any.
    func run(_ work: @escaping @Sendable (Needle) throws -> Void) {
        let core = core
        Task.detached {
            do { try work(core) } catch {
                await MainActor.run { self.message = Self.words(error) }
            }
        }
    }

    /// An error's own words (Needle's errors carry a message; the generated description is the
    /// error's type and fields).
    nonisolated static func words(_ error: Error) -> String {
        if let error = error as? NeedleError, case .Failed(let message) = error { return withoutAddresses(message) }
        return error.localizedDescription
    }

    /// Runs `work` away from the screen and gives back its result, or shows its error.
    func ask<T: Sendable>(_ work: @escaping @Sendable (Needle) throws -> T) async -> T? {
        let core = core
        let result = await Task.detached { Result { try work(core) } }.value
        switch result {
        case .success(let value): return value
        case .failure(let error): message = Self.words(error); return nil
        }
    }

    /// Reads a value away from the screen.
    nonisolated func load<T: Sendable>(_ work: @escaping @Sendable (Needle) throws -> T) async -> T? {
        let core = core
        return await Task.detached { try? work(core) }.value
    }

    /// Reads a value away from the screen, or the words of what went wrong, for a page that
    /// shows its own error (never an empty page).
    nonisolated func attempt<T: Sendable>(_ work: @escaping @Sendable (Needle) throws -> T) async -> Result<T, Problem> {
        let core = core
        return await Task.detached { Result { try work(core) }.mapError { Problem(words: Self.words($0)) } }.value
    }

    /// What went wrong, in Needle's words.
    struct Problem: Error, Sendable {
        let words: String
    }

    /// Tells the person where a playlist change went: `done` when it went as asked, the
    /// core's note when it did not, and the copy's name when it went to a copy (then never
    /// `done`, which names the playlist asked for).
    func told(_ saved: PlaylistSaved, done: String?) {
        if let copy = saved.copyName {
            message = (saved.note.map { $0 + ". " } ?? "") + "Saved in “\(copy)” instead."
        } else if let note = saved.note {
            message = note
        } else if let done {
            message = done
        }
    }

    // MARK: - Settings

    /// A title font saved in the app's own settings (test builds before 2.0's core) moves once
    /// to the core's display_font, where every system keeps it; "flex", Android's first one,
    /// never meant anything on the iPhone and stays Plain.
    func moveOldTitleFont() {
        let old = app.titleFont
        guard old != "flex", NeedleFonts.titles.contains(where: { $0.key == old }) || old.hasPrefix("own:") else { return }
        updateChoices { if $0.displayFont == "system" { $0.displayFont = old } }
        updateApp { $0.titleFont = "flex" }
    }

    func updateChoices(_ change: (inout LibraryChoices) -> Void) {
        var next = choices
        change(&next)
        if next.displayFont != choices.displayFont || next.textFont != choices.textFont {
            NeedleFonts.apply(title: next.displayFont, text: next.textFont)
        }
        let picturesChanged = next.artistPictures != choices.artistPictures
        choices = next
        let saved = next
        inOrder { try $0.setLibraryChoices(value: saved) }
        if picturesChanged { allowPictures() }
    }

    /// A new album rule (Settings › Library › Albums): the core gives every song its album
    /// again, away from the screen, then the pages show the new albums.
    func setAlbumRule(_ change: (inout LibraryChoices) -> Void) {
        var next = choices
        change(&next)
        choices = next
        let saved = next
        Task {
            if await ask({ try $0.setLibraryChoices(value: saved) }) != nil { libraryChanged() }
        }
    }

    /// The slow search for artists' pictures looks only with online lookups and Artist
    /// pictures on, on Wi-Fi, and while no scan runs.
    func allowPictures() {
        // On mobile data too, when Fewer lookups on mobile data is turned off.
        let (wifi, scanning, pictures) = (!onMobileData || !choices.fewerLookupsOnMetered, scan.running, choices.artistPictures)
        run { core in
            let online = (try? core.playbackSettings().onlineMedia) ?? false
            core.allowPictureSweep(allowed: online && pictures && wifi && !scanning)
        }
    }

    func updateApp(_ change: (inout AppSettings) -> Void) {
        var next = app
        change(&next)
        app = next
        let saved = next
        inOrder { try $0.setAppSettings(value: saved) }
    }

    @ObservationIgnored private var saving: Task<Void, Never>?

    /// Runs `work` away from the screen after the work given before it: settings saved in the
    /// order they were changed (a slider sends many), so the last one is the one kept.
    func inOrder(_ work: @escaping @Sendable (Needle) throws -> Void) {
        let (core, before) = (core, saving)
        saving = Task.detached {
            await before?.value
            do { try work(core) } catch {
                await MainActor.run { self.message = Self.words(error) }
            }
        }
    }

    func reloadThemes() {
        themes = core.themes()
    }

    // MARK: - Playback

    func play(_ songs: [Song], from start: Int = 0) {
        guard !songs.isEmpty else { message = "These songs are not on this \(Device.name)"; return }
        activateAudio()
        let ids = songs.map(\.id)
        run { try $0.play(ids: ids, start: UInt32(start)) }
        played()
    }

    func shufflePlay(_ songs: [Song]) {
        guard !songs.isEmpty else { return }
        let ids = songs.map(\.id).shuffled()
        run { try $0.play(ids: ids, start: 0) }
        played()
    }

    func playAlbum(_ album: Album, shuffled: Bool = false) {
        playAlbum(key: album.key, shuffled: shuffled)
    }

    func playAlbum(key: String, shuffled: Bool = false) {
        // A source's album: its songs from the source.
        if key.hasPrefix(Streaming.albumPrefix), let album = streaming.albums(key) {
            Task {
                if case .success(let page) = await streaming.albumPage(album.source.id, album.id) {
                    streaming.play(page.songs, from: 0, shuffled: shuffled)
                }
            }
            return
        }
        starting("album:" + key)
        playIDs({ try $0.albumSongs(key: key).map(\.id) }, shuffled: shuffled)
    }

    /// Plays the songs `find` gives, from `start`; with none, says so, and the player stays shut.
    func playIDs(_ find: @escaping @Sendable (Needle) throws -> [String], shuffled: Bool = false, from start: Int = 0) {
        Task {
            guard var ids = await ask(find) else { return }
            guard !ids.isEmpty else { message = "These songs are not on this \(Device.name)"; return }
            activateAudio()
            if shuffled { ids.shuffle() }
            let (chosen, at) = (ids, UInt32(min(start, ids.count - 1)))
            if await ask({ try $0.play(ids: chosen, start: at) }) != nil { played() }
        }
    }

    /// The phone's audio, taken when music is asked for (not at launch, which stopped other
    /// apps' sound when Needle only opened).
    func activateAudio() {
        try? AVAudioSession.sharedInstance().setActive(true)
    }

    /// Opens the player (if that is on) once a song plays: a radio station takes a moment to
    /// make, and an empty player showed until then.
    /// Plays songs from both artists that flow from one to the other (a blend), as on the Mac.
    func blend(_ first: String, _ second: String) {
        message = "Tuning in…"
        playedWhenReady()
        Task {
            if let n = await ask({ try $0.startBlend(first: first, second: second) }) { message = "\(first) × \(second): \(n) songs." }
        }
    }

    func playedWhenReady() {
        took()
        guard app.openPlayerOnPlay else { return }
        let before = local?.queueVersion
        Task {
            for _ in 0..<40 {
                try? await Task.sleep(for: .milliseconds(250))
                if local?.current != nil, local?.queueVersion != before { inFront { $0.showPlayer = true }; return }
            }
        }
    }

    /// All of an artist's songs, the most played first.
    func playArtist(_ name: String, shuffled: Bool = false) {
        playIDs({ try $0.artistAllSongs(name: name).map(\.id) }, shuffled: shuffled)
    }

    /// Every song a search finds (all, with an empty one), from the song at `start`.
    func playSearch(_ query: String, shuffled: Bool = false, from start: Int = 0) {
        playIDs({ try $0.searchSongIds(query: query) }, shuffled: shuffled, from: start)
    }

    /// A folder's real path (links followed: the phone's /var is /private/var), as the library
    /// keeps its folders.
    nonisolated static func realPath(_ path: String) -> String {
        guard let real = realpath(path, nil) else { return path }
        defer { free(real) }
        return String(cString: real)
    }

    /// Text with any web address taken out.
    nonisolated static func withoutAddresses(_ text: String) -> String {
        text.replacingOccurrences(of: #"https?://\S+"#, with: "the server", options: .regularExpression)
    }

    /// The next start comes from `source` (see `startedFrom`): call it just before the start.
    func starting(_ source: String) {
        startingFrom = source
    }

    /// The music started: from what `starting` named, or from something else.
    private func took() {
        let source = startingFrom
        startingFrom = nil
        if source != startedFrom { startedFrom = source }
    }

    /// Opens the player when a song is chosen, if that is on.
    func played() {
        took()
        if app.openPlayerOnPlay { inFront { $0.showPlayer = true } }
    }

    func playNext(_ songs: [Song]) {
        let ids = songs.map(\.id)
        run { try $0.playNext(ids: ids) }
        message = songs.count == 1 ? "Playing next" : "\(songs.count) songs play next"
    }

    func enqueue(_ songs: [Song]) {
        let ids = songs.map(\.id)
        run { try $0.enqueue(ids: ids) }
        message = "Added to the queue"
    }

    #if DEBUG
    /// Test builds: -stub-player keeps Play/Pause, Next, Previous, and seeking from the core, so
    /// a UI test can never make a sound (a simulator plays at full volume); each press is
    /// noted here instead, for the test to read.
    static let stubbed = CommandLine.arguments.contains("-stub-player")
    var stubPresses: [String] = []
    #endif

    func toggle() {
        #if DEBUG
        if Self.stubbed { stubPresses.append("toggle"); return }
        #endif
        if onComputer {
            computer { try $0.pcDo(action: "toggle") }
        } else {
            // Only when there is a song to play: else another app's sound stopped for nothing.
            if local?.current != nil, local?.playing != true { activateAudio() }
            core.toggle()
        }
    }
    /// The Record look's arm (DJ mode): put on the record the song plays, spinning up; lifted,
    /// the record and its sound slow to a stop, then it pauses. Plain play and pause where the
    /// record cannot be scratched (the computer's song, Apple Music, a video).
    func setArm(_ down: Bool) {
        guard !onComputer, local?.canScratch == true else {
            if down != isPlaying { toggle() }
            return
        }
        if down { activateAudio() }
        core.setArm(down: down)
    }

    /// The hand on the Record look's record (DJ mode): the sound follows it.
    func scratch(_ phase: ScratchPhase) {
        guard !onComputer else { return }
        switch phase {
        case .began:
            activateAudio()
            core.scratchBegin()
        case .moved(let seconds): core.scratchTo(seconds: seconds)
        case .ended: core.scratchEnd()
        }
    }

    func next() {
        #if DEBUG
        if Self.stubbed { stubPresses.append("next"); return }
        #endif
        onComputer ? computer { try $0.pcDo(action: "next") } : core.next()
    }

    func previous() {
        #if DEBUG
        if Self.stubbed { stubPresses.append("previous"); return }
        #endif
        onComputer ? computer { try $0.pcDo(action: "previous") } : core.previous()
    }

    func seek(_ seconds: Double) {
        #if DEBUG
        if Self.stubbed { stubPresses.append("seek"); return }
        #endif
        onComputer ? computer { try $0.pcSeek(seconds: seconds) } : core.seek(seconds: seconds)
    }

    /// Goes to this time of the lyrics' clock (a tap on a lyric line, DESIGN part 20): on a video,
    /// the line's place in the video.
    func seekLyrics(_ seconds: Double) {
        #if DEBUG
        if Self.stubbed { stubPresses.append("seek"); return }
        #endif
        if onComputer {
            // The computer's state has no lyrics' clock yet: its shift is 0.
            let shift = playback?.lyricsShift ?? 0
            computer { try $0.pcSeek(seconds: max(0, seconds - shift)) }
        } else {
            core.seekLyrics(seconds: seconds)
        }
    }

    /// A Needle playlist from `start` (`play_playlist`): an account playlist whose songs wait is
    /// read first (up to a minute, off the main thread); an error is the core's plain line.
    /// `done` runs once it plays or failed (a button's busy sign).
    func playPlaylist(_ id: String, from start: Int = 0, shuffled: Bool = false, done: (@MainActor () -> Void)? = nil) {
        activateAudio()
        Task {
            if await ask({ try $0.playPlaylist(id: id, start: UInt32(max(0, start)), shuffle: shuffled) }) != nil { played() }
            done?()
        }
    }

    /// "Play next" or "Add to queue" for a whole Needle playlist (`queue_playlist`).
    func queuePlaylist(_ id: String, next: Bool) {
        Task {
            if let n = await ask({ try $0.queuePlaylist(id: id, next: next) }) {
                message = n == 0 ? "Nothing to add" : (next ? "Plays next" : "Added to the queue")
            }
        }
    }

    /// A source playlist's rows (songs and music videos) from the row at `start`, in their order:
    /// a video plays as a video item (`play_catalogue_rows`).
    func playRows(_ rows: [CataloguePlaylistRow], from start: Int) {
        guard rows.indices.contains(start) else { return }
        activateAudio()
        let at = UInt32(start)
        run { $0.playCatalogueRows(rows: rows, start: at) }
        played()
    }

    /// "Play next" or "Add to queue" for a source playlist's rows (`queue_catalogue_rows`).
    func queueRows(_ rows: [CataloguePlaylistRow], next: Bool) {
        let core = core
        Task {
            let n = await Task.detached { core.queueCatalogueRows(rows: rows, next: next) }.value
            message = n == 0 ? "Nothing to add" : (next ? "Plays next" : "Added to the queue")
        }
    }

    /// Goes back or on by `seconds` in the song.
    func jumpBy(_ seconds: Double) {
        guard let p = playback else { return }
        seek(min(max(0, clock.position + seconds), max(0, (p.current?.duration ?? 0) - 1)))
    }

    func jump(_ index: Int) {
        let song = upNext[queueRows.indices.contains(index) ? queueRows[index].id : index]
        if onComputer {
            guard let song else { return }
            let id = String(song.id.dropFirst(Self.pcPrefix.count))
            computer { try $0.pcJump(index: UInt32(index), id: id) }
        } else if let song {
            // "That song is no longer up next." comes as the player's error (a message).
            core.jumpTo(id: song.id, index: UInt32(index))
        } else {
            core.jump(index: UInt32(index))
        }
    }

    func shuffle() {
        onComputer ? computer { try $0.pcDo(action: "shuffle") } : core.shuffle()
        message = "Up next shuffled"
    }

    /// The shuffle button: with Shuffle stays on (this iPhone's own music), turns shuffle on or
    /// off, and the song playing goes on; else shuffles what plays next at once.
    func shuffleButton() {
        if choices.shuffleStays && !onComputer {
            core.setShuffle(on: !(playback?.shuffle ?? false))
        } else {
            shuffle()
        }
    }

    /// Shuffle stays on, or not; turned off, shuffle stops now, since it no longer stays.
    func setShuffleStays(_ on: Bool) {
        updateChoices { $0.shuffleStays = on }
        if !on, playback?.shuffle == true { core.setShuffle(on: false) }
    }

    /// Shuffle stays on, and it is on: the shuffle button is lit.
    var shuffleOn: Bool { choices.shuffleStays && !onComputer && playback?.shuffle == true }

    func cycleRepeat() {
        let next: RepeatMode = switch playback?.repeat ?? .off {
        case .off: .all
        case .all: .one
        case .one: .off
        }
        if onComputer {
            let mode = switch next { case .off: "off"; case .all: "all"; case .one: "one" }
            computer { try $0.pcRepeat(mode: mode) }
        } else {
            core.setRepeat(mode: next)
        }
    }

    /// The computer's volume, 0 to 1.
    func setComputerVolume(_ value: Float) {
        computer { try $0.pcVolume(value: value) }
    }

    private func perform(_ action: Action) {
        // A widget's or Siri's favorites or station is none of Home's quick starts.
        switch action {
        case .favourites, .radio: startingFrom = nil; startedFrom = nil
        default: break
        }
        switch action {
        case .toggle: toggle()
        case .next: next()
        case .previous: previous()
        case .playAlbum(let key): playAlbum(key: key)
        case .playPlaylist(let id):
            playPlaylist(id)
        case .favourites:
            run { core in
                let ids = try core.favorites().map(\.id).shuffled()
                guard !ids.isEmpty else { throw NeedleError.Failed(message: "No favorites yet") }
                try core.play(ids: ids, start: 0)
            }
        case .radio:
            run { core in
                // From the song played most, or any song when nothing has played yet.
                try core.startRankedStation()
            }
        }
    }

    /// Opens a link from a widget, Siri, or another app: `needle://album?id=…` and so on, or a
    /// music file, in the window it came to.
    func open(_ url: URL, in window: WindowState) {
        let opening = { (route: Route) in window.opening = route }
        if url.scheme?.hasPrefix("discord-") == true { return }
        guard url.scheme == "needle" else { return openFile(url) }
        let id = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "id" }?.value ?? ""
        #if DEBUG
        // Test builds: needle://test-new-window asks for a second window, as File › New Window.
        if url.host == "test-new-window" {
            UIApplication.shared.requestSceneSessionActivation(nil, userActivity: nil, options: nil)
            return
        }
        // Test builds: needle://test?<what>=<value> opens a page or a state in a running app, so a
        // UI test takes many pictures with one start (a busy Mac takes minutes for each start).
        if url.host == "test" {
            testLink(url, in: window)
            return
        }
        #endif
        switch url.host {
        case "player": if playback?.current != nil { window.showPlayer = true }
        case "stats": opening(.stats)
        case "album":
            Task {
                if let album = await load({ try $0.albums().first { $0.key == id } }) ?? nil { opening(.album(album)) }
            }
        case "playlist":
            Task {
                if let playlist = await load({ try $0.playlistById(id: id) }) ?? nil { opening(.playlist(playlist)) }
            }
        default: break
        }
    }

    // MARK: - Needle on the computer

    nonisolated static let pcPrefix = "pc:"

    static func song(of pc: PcSong) -> Song {
        Song(id: pcPrefix + pc.id, title: pc.title, artist: pc.artist, album: pc.album, duration: pc.duration,
             trackNumber: 0, format: pc.format, artwork: pc.cover, rating: 0)
    }

    static func playback(of pc: PcState) -> Playback {
        var hasher = Hasher()
        hasher.combine(pc.current?.id)
        pc.upNext.forEach { hasher.combine($0.id) }
        let repeatMode: RepeatMode = switch pc.repeat { case "all": .all; case "one": .one; default: .off }
        return Playback(current: pc.current.map(song(of:)), playing: pc.playing, position: pc.position, volume: pc.volume,
                        repeat: repeatMode, shuffle: false, upNext: UInt32(pc.upNext.count),
                        queueVersion: UInt64(bitPattern: Int64(hasher.finalize())), loading: false, error: nil,
                        lyricsShift: pc.lyricsShift, lyricsTimed: pc.lyricsTimed,
                        soundLoading: pc.soundLoading)
    }

    private func showComputer(_ local: Playback) -> Bool {
        guard let pc, pc.current != nil, !local.playing else { return false }
        // Once shown, the computer's player stays while nothing plays here, so pausing the
        // computer does not swap it for the phone's paused song.
        return pc.playing || local.current == nil || onComputer
    }

    private func followComputer() {
        let core = core
        Task { [weak self] in
            var failures = 0
            while true {
                let (connected, heard) = await Task.detached { () -> (Bool, PcState?) in
                    let connected = core.pcConnected()
                    return (connected, connected ? try? core.pcState() : nil)
                }.value
                guard let self else { return }
                // Not answering (another network, the computer off): wait longer each time.
                failures = connected && heard == nil ? min(failures + 1, 5) : 0
                // One missed answer keeps what the computer last said: Wi-Fi drops one now and then.
                if (heard != nil || failures > 2 || !connected), heard != self.pc { self.pc = heard }
                let away = UIApplication.shared.applicationState == .background && !self.onComputer
                let seconds = self.onComputer ? 0.7 : failures > 2 ? min(30, 1.5 * pow(2, Double(failures - 2))) : away ? 15 : 1.5
                // Woken at once when a link is made or dropped.
                var waited = 0.0
                while waited < seconds, !self.askComputerNow {
                    try? await Task.sleep(for: .milliseconds(250))
                    waited += 0.25
                }
                self.askComputerNow = false
            }
        }
    }

    private func computer(_ work: @escaping @Sendable (Needle) throws -> Void) {
        let core = core
        Task.detached {
            do { try work(core) } catch {
                await MainActor.run { self.message = "Your computer did not answer" }
            }
        }
    }

    // MARK: - Sleep timer and speed (the core's)

    /// Start the sleep timer again from now: `kind` "minutes" (with `minutes`), "end_of_song",
    /// or "end_of_album", with the Fade out switch as it stands.
    func startSleep(_ kind: String, minutes: UInt32 = 0) {
        let fade = sleep?.fade ?? core.sleepFade()
        do {
            try core.startSleepTimer(kind: kind, minutes: minutes, fade: fade)
        } catch {
            message = error.localizedDescription
            return
        }
        message = kind == "end_of_song" ? "Music pauses after this song"
            : kind == "end_of_album" ? "Music pauses after this album" : "Music pauses in \(minutes) minutes"
        followSleep()
    }

    func cancelSleep() {
        core.cancelSleepTimer()
        message = "Sleep timer off"
        followSleep()
    }

    func setSleepFade(_ on: Bool) {
        core.setSleepFade(fade: on)
        if var running = sleep { running.fade = on; sleep = running }
    }

    /// A new speed and pitch, shown at once, before the player says so.
    func setTempo(_ value: SpeedPitch) {
        var next = value
        next.speed = min(max(next.speed, 0.5), 2)
        next.semitones = min(max(next.semitones, -12), 12)
        next.available = tempo.available
        core.setSpeedAndPitch(value: next)
        tempo = next
    }

    /// The sleep timer's time left, whole seconds only, and its Live Activity (on the Lock
    /// Screen while it runs).
    private func followSleep() {
        followSleep(onComputer ? nil : core.sleepTimer())
    }

    private func followSleep(_ fetched: SleepTimerState?) {
        var running = fetched
        if let r = running { running?.remaining = r.remaining.rounded(.up) }
        guard running != sleep else { return }
        let before = sleep
        sleep = running
        guard let running else {
            if let activity = sleepActivity { Task { await activity.end(nil, dismissalPolicy: .immediate) } }
            sleepActivity = nil
            return
        }
        let byClock = running.kind == "minutes"
        let ends = Date(timeIntervalSince1970: TimeInterval(running.endsAt))
        let state = NeedleActivity.ContentState(
            title: "Sleep timer",
            detail: running.kind == "end_of_song" ? "Pauses after this song" : running.kind == "end_of_album" ? "Pauses after this album" : "The music pauses then",
            ends: byClock ? ends : nil, progress: nil)
        if let activity = sleepActivity {
            // Again only when the end moved (more minutes, another choice), not every second.
            let moved = before.map { $0.kind != running.kind || abs($0.endsAt - running.endsAt) > 2 } ?? true
            if moved { Task { await activity.update(.init(state: state, staleDate: byClock ? ends : nil)) } }
        } else if ActivityAuthorizationInfo().areActivitiesEnabled {
            sleepActivity = try? Activity.request(attributes: NeedleActivity(kind: "sleep"), content: .init(state: state, staleDate: byClock ? ends : nil))
        }
    }

    /// The year Your year in music opens first: last year during January, else this one.
    var reviewYear: Int32 {
        (try? core.reviewYear()) ?? Int32(Calendar.current.component(.year, from: Date()))
    }

    // MARK: - A server's songs coming in, as a Live Activity

    private func followSync() {
        let syncing = core.plugins().compactMap { item -> (String, MusicSource)? in
            guard let source = item.source, source.syncing else { return nil }
            return (item.name, source)
        }.first
        if let (name, source) = syncing {
            let state = NeedleActivity.ContentState(
                title: "Bringing in songs from \(name)",
                detail: source.received > 0 ? "\(source.received.formatted()) songs so far" : "Asking the server…",
                ends: nil, progress: nil)
            if let activity = syncActivity {
                Task { await activity.update(.init(state: state, staleDate: nil)) }
            } else if ActivityAuthorizationInfo().areActivitiesEnabled {
                syncActivity = try? Activity.request(attributes: NeedleActivity(kind: "sync"), content: .init(state: state, staleDate: nil))
            }
        } else if let activity = syncActivity {
            syncActivity = nil
            Task {
                await activity.end(.init(state: .init(title: "Songs brought in", detail: "", ends: nil, progress: 1), staleDate: nil),
                                   dismissalPolicy: .after(.now + 5))
            }
        }
    }

    // MARK: - Music files

    /// Copies music chosen in the Files app into Needle's folder, then reads it.
    func importFiles(_ urls: [URL]) {
        let target = musicFolder
        let core = core
        Task.detached {
            let files = FileManager.default
            var copied = 0
            for url in urls {
                let scoped = url.startAccessingSecurityScopedResource()
                defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                let destination = Self.freeName(for: url.lastPathComponent, in: target)
                do {
                    try files.copyItem(at: url, to: destination)
                    copied += 1
                } catch {
                    await MainActor.run { self.message = "Could not copy \(url.lastPathComponent)" }
                }
            }
            core.rescan()
            let count = copied
            await MainActor.run {
                self.message = count == 1 ? "Adding 1 item to your library" : "Adding \(count) items to your library"
            }
        }
    }

    /// A copy of a file chosen in the Files app, in a temporary folder, for the core to read.
    nonisolated func copyIn(_ url: URL) -> String? {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let target = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + "-" + url.lastPathComponent)
        guard (try? FileManager.default.copyItem(at: url, to: target)) != nil else { return nil }
        return target.path
    }

    /// Plays a music file opened from another app (Files, Mail, a browser).
    private func openFile(_ url: URL) {
        let target = musicFolder.appendingPathComponent("Inbox", isDirectory: true)
        let core = core
        Task.detached {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            var path = url.path
            if !Self.realPath(path).hasPrefix(Self.realPath(target.deletingLastPathComponent().path)) {
                try? FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
                let destination = Self.freeName(for: url.lastPathComponent, in: target)
                if (try? FileManager.default.copyItem(at: url, to: destination)) != nil {
                    path = destination.path
                }
            }
            let song = try? core.openFile(path: path)
            await MainActor.run {
                if song == nil { self.message = "Needle cannot play this file" }
                self.libraryChanged()
            }
        }
    }

    nonisolated static func freeName(for name: String, in folder: URL) -> URL {
        var url = folder.appendingPathComponent(name)
        let base = url.deletingPathExtension().lastPathComponent
        let ext = url.pathExtension
        var n = 2
        while FileManager.default.fileExists(atPath: url.path) {
            url = folder.appendingPathComponent(ext.isEmpty ? "\(base) \(n)" : "\(base) \(n).\(ext)")
            n += 1
        }
        return url
    }

    func rescan() { core.rescan() }

    /// Needle is on no screen (and has not been, at a start): reads the music when it is back.
    @ObservationIgnored private var away = true

    func wentAway() { away = true }

    /// The listener opened Needle or came back to it: reads the songs added in the Files app or
    /// from a computer meanwhile, and Needle's own folder the first time. Not after Control
    /// Center or an alert, when Needle never left; nothing while a scan runs.
    func cameToFront() {
        guard away else { return }
        away = false
        let (core, folder) = (core, Self.realPath(musicFolder.path))
        Task.detached {
            #if DEBUG
            // For testing from a shell: a line in needle-scan-check.log for each time here.
            let log = NSTemporaryDirectory() + "needle-scan-check.log"
            let line = core.scanStatus().running ? "scan running, nothing asked" : "read asked"
            try? (((try? String(contentsOfFile: log, encoding: .utf8)) ?? "") + line + "\n").write(toFile: log, atomically: true, encoding: .utf8)
            #endif
            guard !core.scanStatus().running else { return }
            if (try? core.folders())?.contains(folder) == true {
                core.rescan()
            } else {
                try? core.addFolder(path: folder)
            }
        }
    }

    // MARK: - The cover's colour

    private func findCoverColor(_ path: String?) {
        guard let path else { coverColor = nil; return }
        Task {
            let image = await Covers.load(path, size: 40)
            let color = await Task.detached { image.flatMap(Self.mainColor(of:)) }.value
            if colorFor == path { withFade(.easeInOut(duration: 0.5)) { coverColor = color } }
        }
    }

    /// The average colour of a picture, made bright enough to read as a colour on a dark page.
    nonisolated private static func mainColor(of image: UIImage) -> Color? {
        guard let cg = image.cgImage else { return nil }
        var pixel = [UInt8](repeating: 0, count: 4)
        guard let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                      space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        context.interpolationQuality = .medium
        context.draw(cg, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        let ui = UIColor(red: CGFloat(pixel[0]) / 255, green: CGFloat(pixel[1]) / 255, blue: CGFloat(pixel[2]) / 255, alpha: 1)
        var h: CGFloat = 0, s: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
        ui.getHue(&h, saturation: &s, brightness: &b, alpha: &a)
        return Color(hue: h, saturation: min(1, s * 1.25), brightness: max(0.55, min(0.9, b * 1.2)))
    }

    // MARK: - Widgets

    @ObservationIgnored private var widgetWork: Task<Void, Never>?

    /// One update of the widgets at a time: a slow one (the library's) never writes an older
    /// song over a newer one.
    private func updateWidgets(library: Bool) async {
        let before = widgetWork
        let work = Task { await before?.value; await writeWidgets(library: library) }
        widgetWork = work
        await work.value
    }

    private func writeWidgets(library: Bool) async {
        guard let folder = Snapshot.folder else { return }
        var snapshot = Snapshot.load()
        let now = local
        snapshot.title = (now?.current).map { $0.shownTitle.isEmpty ? $0.title : $0.shownTitle }
        snapshot.artist = now?.current?.artist
        snapshot.album = now?.current?.album
        snapshot.playing = now?.playing ?? false
        snapshot.cover = await Self.shareCover(now?.current?.cover, in: folder)
        if library {
            let home = await load { try $0.home() }
            let playlists = await load { try $0.playlists() } ?? []
            let week = await load { try $0.stats(days: 7) }
            var recent: [Snapshot.Item] = []
            for album in (home?.recent ?? home?.added ?? []).prefix(4) {
                recent.append(.init(id: album.key, title: album.shownTitle, detail: album.shownArtist,
                                    cover: await Self.shareCover(album.artwork, in: folder)))
            }
            snapshot.recent = recent
            var lists: [Snapshot.Item] = []
            for playlist in playlists.prefix(4) {
                lists.append(.init(id: playlist.id, title: playlist.name, detail: count(Int(playlist.songs), "song"),
                                   cover: await Self.shareCover(playlist.artwork, in: folder)))
            }
            snapshot.playlists = lists
            snapshot.weekSeconds = week?.seconds ?? 0
            snapshot.weekSongs = Int(week?.songs ?? 0)
            snapshot.topArtist = week?.topArtists.first.map(\.artist).flatMap { $0.isEmpty ? nil : $0 }
        }
        // The song as it is now: it may have changed while the library was read.
        if let current = local?.current?.id, current != now?.current?.id {
            snapshot.title = (local?.current).map { $0.shownTitle.isEmpty ? $0.title : $0.shownTitle }
            snapshot.artist = local?.current?.artist
            snapshot.album = local?.current?.album
            snapshot.playing = local?.playing ?? false
            snapshot.cover = await Self.shareCover(local?.current?.cover, in: folder)
        }
        snapshot.save()
        Self.pruneCovers(in: folder, keeping: snapshot)
        WidgetCenter.shared.reloadAllTimelines()
    }

    /// Takes away the widgets' covers that no widget shows now.
    private static func pruneCovers(in folder: URL, keeping snapshot: Snapshot) {
        let used = Set([snapshot.cover] + snapshot.recent.map(\.cover) + snapshot.playlists.map(\.cover)).compactMap { $0 }
        let files = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        for file in files where file.hasPrefix("cover-") && file.hasSuffix(".jpg") && !used.contains(file) {
            try? FileManager.default.removeItem(at: folder.appendingPathComponent(file))
        }
    }

    /// A small copy of a cover in the folder the widgets can read; its file name, the same
    /// for the same cover from one start of the app to the next.
    private static func shareCover(_ path: String?, in folder: URL) async -> String? {
        guard let path else { return nil }
        let digest = SHA256.hash(data: Data(path.utf8)).prefix(12).map { String(format: "%02x", $0) }.joined()
        let name = "cover-\(digest).jpg"
        let url = folder.appendingPathComponent(name)
        if FileManager.default.fileExists(atPath: url.path) { return name }
        guard let image = await Covers.load(path, size: 300), let data = image.jpegData(compressionQuality: 0.8) else { return nil }
        try? data.write(to: url)
        return name
    }

    // MARK: - The phone's audio, lock screen, and Control Center

    /// The phone's audio: long music, played in the background.
    private static func setUpAudio() {
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default, policy: .longFormAudio)
    }

    private func startAudio() {
        Self.setUpAudio()
        // Made active when music is asked for (see `activateAudio`), not here.
        let center = NotificationCenter.default
        // The system's sound server restarted (after a Bluetooth or CarPlay crash, say): every
        // app's audio session is gone. Needle's is made again, and taken again if music was
        // playing; then the core opens its output again.
        center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                Self.setUpAudio()
                guard let self else { return }
                if self.local?.playing == true { self.activateAudio() }
                // The core opens its sound output again on the new session: playing, it plays
                // on from the same place; paused, Play opens it.
                self.core.reopenOutput()
            }
        }
        // A call or an alarm pauses the music; it goes on afterwards when the phone says so.
        center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
            let info = note.userInfo ?? [:]
            let kind = (info[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
            let options = (info[AVAudioSessionInterruptionOptionKey] as? UInt).map(AVAudioSession.InterruptionOptions.init)
            MainActor.assumeIsolated {
                guard let self else { return }
                // An Apple Music song: MusicKit's player pauses and goes on by itself, and tells
                // the core so.
                if self.local?.outside != nil { return }
                switch kind {
                case .began:
                    if self.local?.playing == true { self.resumeAfterInterruption = true; self.core.toggle() }
                case .ended:
                    // The audio is taken again only to play on: taking it after a call that
                    // was not resumed stopped other apps' sound for nothing.
                    if self.resumeAfterInterruption, options?.contains(.shouldResume) == true, self.local?.playing == false {
                        self.activateAudio()
                        self.core.toggle()
                    }
                    self.resumeAfterInterruption = false
                default: break
                }
            }
        }
        // Headphones taken out: pause, as every music app does.
        center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
            let reason = (note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt).flatMap(AVAudioSession.RouteChangeReason.init)
            MainActor.assumeIsolated {
                // MusicKit pauses an Apple Music song itself when headphones go.
                guard let self, reason == .oldDeviceUnavailable, self.local?.playing == true, self.local?.outside == nil else { return }
                self.core.toggle()
            }
        }
    }

    private func startRemoteCommands() {
        let commands = MPRemoteCommandCenter.shared()
        let core = core
        commands.playCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.local?.current != nil, self.local?.playing != true else { return }
                self.activateAudio()
                core.toggle()
            }
            return .success
        }
        commands.pauseCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated { if self?.local?.playing == true { core.toggle() } }
            return .success
        }
        commands.togglePlayPauseCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated {
                if self?.local?.current != nil, self?.local?.playing != true { self?.activateAudio() }
            }
            core.toggle()
            return .success
        }
        commands.nextTrackCommand.addTarget { _ in core.next(); return .success }
        commands.previousTrackCommand.addTarget { _ in core.previous(); return .success }
        commands.changePlaybackPositionCommand.addTarget { event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent else { return .commandFailed }
            core.seek(seconds: event.positionTime)
            return .success
        }
    }

    @ObservationIgnored private var nowPlayingSent = Date()

    private func updateNowPlaying(_ now: Playback, force: Bool = false) {
        // MusicKit's player shows an Apple Music song on the lock screen, in Control Center and
        // in the car itself, and takes the remote commands: Needle's own info stands aside
        // until it lets go (`musicKitNowPlaying(false)`).
        if musicKitOwns { return }
        let center = MPNowPlayingInfoCenter.default()
        let speed = Double(tempo.speed)
        guard let song = now.current else {
            if shownSong != nil { center.nowPlayingInfo = nil; shownSong = nil }
            return
        }
        if song.id != shownSong {
            shownSong = song.id
            shownArtwork = nil
            if let path = song.cover, !path.hasPrefix("http"), let image = UIImage(contentsOfFile: path) {
                shownArtwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            } else if let path = song.cover ?? streaming.catalogueSong(song.id)?.cover, path.hasPrefix("http") {
                // A source's cover comes as a link: fetched, then shown.
                let id = song.id
                Task {
                    guard let image = await Covers.load(path, size: 600), self.shownSong == id else { return }
                    self.shownArtwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
                }
            }
        }
        // A song whose length is not known shows no time.
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: song.shownTitle.isEmpty ? song.title : song.shownTitle,
            MPMediaItemPropertyArtist: song.artist,
            MPMediaItemPropertyAlbumTitle: song.album,
            MPMediaItemPropertyPlaybackDuration: song.duration,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: now.position,
            // The speed the song plays at (Speed and pitch): the lock screen's bar moves on by
            // itself at this rate, in the song's own seconds.
            MPNowPlayingInfoPropertyPlaybackRate: now.playing ? speed : 0.0,
            MPNowPlayingInfoPropertyDefaultPlaybackRate: 1.0,
        ]
        if let art = shownArtwork { info[MPMediaItemPropertyArtwork] = art }
        if song.duration <= 0 { info.removeValue(forKey: MPMediaItemPropertyPlaybackDuration) }
        // Only when something the lock screen shows has changed, or the time has drifted from
        // where the lock screen's own clock has it.
        let old = center.nowPlayingInfo
        let rate = old?[MPNowPlayingInfoPropertyPlaybackRate] as? Double
        let expected = (old?[MPNowPlayingInfoPropertyElapsedPlaybackTime] as? Double).map { $0 + nowPlayingSent.distance(to: Date()) * (rate ?? 0) } ?? -10
        let drift = abs(expected - now.position)
        if force || old?[MPMediaItemPropertyTitle] as? String != info[MPMediaItemPropertyTitle] as? String || rate != (now.playing ? speed : 0.0) || drift > 1.5 || (old?[MPMediaItemPropertyArtwork] == nil && shownArtwork != nil) {
            nowPlayingSent = Date()
            center.nowPlayingInfo = info
            center.playbackState = now.playing ? .playing : .paused
        }
    }

    func shutdown() { core.shutdown() }
}

/// Crashes the system reports (through MetricKit, at the next start): the app's own, which the
/// core's reporter does not see. Each is kept and sent as the core's are, when crash reports
/// are on: what went wrong, and where in the crashed thread (no names, no files).
final class CrashWatcher: NSObject, MXMetricManagerSubscriber {
    static let shared = CrashWatcher()
    nonisolated(unsafe) private var core: Needle?

    func start(_ core: Needle) {
        guard self.core == nil else { return }
        self.core = core
        MXMetricManager.shared.add(self)
    }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        guard let core else { return }
        var kept = false
        for payload in payloads {
            for crash in payload.crashDiagnostics ?? [] where core.keepCrashReport(text: Self.text(crash)) {
                kept = true
            }
        }
        if kept { _ = core.sendCrashReports() }
    }

    /// The crash as Needle sends it.
    static func text(_ crash: MXCrashDiagnostic) -> String {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        let meta = crash.metaData
        var out = "Needle \(version) on ios \(meta.platformArchitecture) (the system's report, build \(meta.applicationBuildVersion))\n"
        out += "iOS \(meta.osVersion)\n"
        out += "Exception: \(crash.exceptionType?.stringValue ?? "?") code \(crash.exceptionCode?.stringValue ?? "?") signal \(crash.signal?.stringValue ?? "?")\n"
        if let reason = crash.terminationReason { out += "Termination: \(reason)\n" }
        if #available(iOS 17, *), let reason = crash.exceptionReason {
            out += "Message: \(reason.className): \(reason.composedMessage)\n"
        }
        guard let tree = try? JSONSerialization.jsonObject(with: crash.callStackTree.jsonRepresentation()) as? [String: Any],
              let stacks = tree["callStacks"] as? [[String: Any]] else { return out }
        let crashed = stacks.first { ($0["threadAttributed"] as? Bool) == true } ?? stacks.first
        var lines: [String] = []
        var builds: [String: String] = [:]
        func walk(_ frames: [[String: Any]]) {
            for frame in frames where lines.count < 60 {
                let binary = frame["binaryName"] as? String ?? "?"
                let offset = (frame["offsetIntoBinaryTextSegment"] as? NSNumber)?.uint64Value ?? 0
                lines.append(String(format: "%3d  %@  + 0x%llx", lines.count, binary, offset))
                if let uuid = frame["binaryUUID"] as? String { builds[binary] = uuid }
                if let sub = frame["subFrames"] as? [[String: Any]] { walk(sub) }
            }
        }
        walk(crashed?["callStackRootFrames"] as? [[String: Any]] ?? [])
        out += "\nCrashed thread:\n" + lines.joined(separator: "\n") + "\n"
        // Which build of each part, to find the names of the places later.
        if let needle = builds["Needle"] { out += "\nNeedle build \(needle)\n" }
        return out
    }
}

extension Store {
    /// A song's moving cover: on mobile data with "On mobile data" off, only one already
    /// here (nothing is downloaded); otherwise the core may fetch it from the server.
    func movingCover(_ id: String) async -> URL? {
        let keptOnly = onMobileData && !app.movingCoversOnMobileData
        let path = await load { keptOnly ? $0.animatedCoverKept(id: id) : $0.animatedCover(id: id) } ?? nil
        return path.map(URL.init(fileURLWithPath:))
    }
}
