import AppKit
import Observation
import Network
import SwiftUI
import UniformTypeIdentifiers

/// Holds Needle's core for the whole app: every window, the menu bar icon, and the media keys
/// share it. What plays is read from the core several times a second.
@MainActor @Observable
final class Store {
    /// The one store. Views read it here, not from the environment: SwiftUI draws some views
    /// (drag images, menus) without the environment, and a missing store there stops the app.
    static let shared = Store()

    let core: Needle
    let version: String

    // MARK: What the core says

    private(set) var settings: NeedleSettings { didSet { refreshLook() } }
    /// What the views draw with, kept apart from `settings` and changed only when it changes:
    /// a view that reads `settings` redraws at every change to any setting (folding the
    /// sidebar redrew every row of the song table).
    private(set) var colors = Palette.build(Palette.base("dark"), tint: nil, ambient: false)
    private(set) var motion = true
    /// Reduce motion is on in System Settings (Settings › Appearance says so).
    private(set) var systemStill = false
    private(set) var displayFont = "system"
    /// The text font's setting (Settings › Appearance › Text); the window is drawn anew for it.
    private(set) var textFont = "system"
    /// Song rows in the compact height.
    private(set) var compactRows = false
    /// What plays and how. It changes only when something other than the place in the song
    /// does (the song, play or pause, repeat, the volume, the loop, the queue): its `position`
    /// is where the song was then. The moving place is `playhead.position`, which only the seek
    /// bars, the clocks, and the line being sung read, so the rest of the window does not
    /// redraw ten times a second.
    private(set) var playback: MacPlayback?
    /// Where the song is now, ten times a second while it plays.
    @ObservationIgnored let playhead = Playhead()
    /// The song playing, by id: song rows read this, which changes only with the song.
    private(set) var playingID: String?
    /// The main window shows on screen (not minimised, hidden, or covered): moving things rest
    /// while it does not.
    private(set) var mainVisible = true
    /// The song playing, with every field.
    private(set) var current: Track?
    /// The songs up next (the first few hundred), read again whenever the queue changes.
    private(set) var queue: [QueueEntry] = []
    /// Until when a queue change slides its rows (see `editQueue`).
    @ObservationIgnored private var queueSlidesUntil = Date.distantPast

    /// A change made by a click in the queue panel: its rows slide into their new places.
    func editQueue(_ change: () -> Void) {
        queueSlidesUntil = Date().addingTimeInterval(1)
        change()
    }

    /// A row dragged to a new place in the queue panel: it stays where it was dropped (no
    /// animation), and the core is told after.
    func moveQueueRow(from: IndexSet, to: Int) {
        guard let first = from.first else { return }
        withTransaction(Transaction(animation: nil)) { queue.move(fromOffsets: from, toOffset: to) }
        core.moveUpNext(from: UInt32(first), to: UInt32(to > first ? to - 1 : to))
    }
    private(set) var queueSeconds: Double = 0
    /// The playing song's lyrics, once looked up.
    private(set) var lyrics: Lyrics?
    private(set) var lyricsFor: String?
    private(set) var lyricsLooking = false
    /// The last lyrics found were timed: while the next song's are looked up, the strip under
    /// the player keeps its room (see `LyricStrip.shows`).
    private(set) var lyricsTimed = false
    /// The timed lyric line being sung; it changes only when the line does.
    private(set) var lyricLine: Int?
    private(set) var scan = ScanStatus(running: false, scanned: 0, imported: 0, current: "", error: nil)
    /// Changes whenever the library may have changed, so pages load again.
    private(set) var libraryVersion = 0
    private(set) var playlists: [Playlist] = []
    private(set) var plugins: [PluginItem] = []
    private(set) var themes: [ThemeFile] = [] { didSet { refreshLook() } }
    /// The playing cover's colour, for tinting the app.
    private(set) var coverTint: NSColor? { didSet { refreshLook() } }
    /// The open album's or artist's colour, from its picture: while one of those pages is
    /// open, the whole window takes it, as Apple Music's pages do (see `Palette.paged`).
    private(set) var pageTint: NSColor? { didSet { refreshLook() } }
    /// The window is in an open page's colours (see `Palette.paged`).
    var isPaged: Bool { settings.coverColors && pageTint != nil && !big }
    /// The accent without an open page's colours: for the always-dark mini player and the
    /// sidebar (whose highlight AppKit keeps from when it was made).
    private(set) var playerAccent: Color = .accentColor
    /// The faint cover colour under the player's, the panels', the palette's, and the messages'
    /// glass (see `pane`), or none.
    private(set) var paneTint: Color?
    /// Whether music plays: menus and the palette follow this, which changes only when it does
    /// (`playback` changes ten times a second).
    private(set) var isPlaying = false
    @ObservationIgnored private var scansSeen: UInt64 = 0
    @ObservationIgnored private var changesSeen: UInt64 = 0
    /// The theme's colours without an open page's, for Settings.
    private(set) var plainColors = Palette.build(Palette.base("dark"), tint: nil, ambient: false)
    private(set) var stemsJob: StemJob?
    private(set) var importProgress: String?
    private(set) var update: MacUpdate?
    /// An update downloading and installing now (Settings shows its progress).
    private(set) var updating = false
    /// The core's sleep timer, while it runs (its seconds left change once a second here).
    private(set) var sleep: SleepTimerState?
    /// The speed and pitch the music plays at.
    private(set) var tempo = SpeedPitch(speed: 1, semitones: 0, keepPitch: true, onlyThisSong: false, available: true)
    /// How many times the sleep timer had stopped the music when last looked.
    @ObservationIgnored private var sleepEndedSeen: UInt64?

    // MARK: What the window shows

    var route: Route = .home
    /// The player's tool pane open: "sleep" or "speed".
    var tool: String?
    private(set) var back: [Route] = []
    private(set) var forward: [Route] = []
    var search = "" {
        didSet { searchChanged(from: oldValue) }
    }
    /// An album's, artist's, or playlist's page has scrolled its big title away: the title bar
    /// shows the name instead.
    var headerFolded = false
    /// The album tile just chosen ("<place>|<album's rule>"), whose cover grows into the album
    /// page's, and back into the tile on Back. Kept while its album's page shows, and let go of
    /// once the way back has been flown (or another page opens).
    var travelingTile: String?
    @ObservationIgnored private var landing: Task<Void, Never>?
    /// The namespace the traveling cover moves in (the main window's).
    @ObservationIgnored var coverSpace: Namespace.ID?
    /// The song the details panel describes: the last one clicked.
    var focused: Track?
    var panel: Panel = .details
    /// The big player is open: the window is the player's, not a page's colours.
    var big = false {
        didSet {
            if big != oldValue, pageTint != nil { refreshLook() }
            // A video's picture plays only while the big player shows it.
            if big != oldValue { VideoShow.shared.playerShown(big) }
        }
    }
    /// The big player's side pane: the tab it shows, or none (closed). Kept for the next time,
    /// as the phone keeps it.
    var bigPane: BigSide? = BigSide(rawValue: UserDefaults.standard.string(forKey: "big-pane") ?? "") {
        didSet { UserDefaults.standard.set(bigPane?.rawValue ?? "", forKey: "big-pane") }
    }
    /// The big player's More is open: from its round button at the top, or from the pill.
    var bigMore: BigMoreFrom?
    var immersive = false
    var palette = false
    var toast: Toast?
    var question: Question?
    var editor: PlaylistModel?
    /// The folder the open new-playlist dialog makes its playlist from (`FolderWork`), if any.
    var editorFolder: String?
    /// The playlist whose "Add songs" window is open.
    var addingTo: PlaylistModel?
    /// Songs whose tags are being edited.
    var tagging: [String]?
    var welcome = false
    var whatsNew: Notes?
    /// The A point of an A–B loop being set.
    var loopStart: Double?
    /// The volume before muting.
    var mutedVolume: Float?
    /// A request to focus the search field.
    var focusSearch = 0
    /// Out of the search field (a click away, or Esc): see `Keys`.
    var leaveSearch = 0

    enum Panel: String, CaseIterable { case details = "Details", queue = "Queue", lyrics = "Lyrics" }
    enum BigSide: String, CaseIterable { case lyrics = "Lyrics", queue = "Up next", stems = "Stems" }
    enum BigMoreFrom { case top, pill }

    /// The big player's pane on this tab, or closed when it shows this tab already. From a click
    /// it opens and closes in 0.25 s (at once with Reduce motion); from a key at once.
    func toggleBigPane(_ side: BigSide, animated: Bool) {
        withAnimation(animated && motion ? .smooth(duration: 0.25) : nil) {
            bigPane = bigPane == side ? nil : side
        }
    }

    struct Toast: Identifiable, Equatable {
        let id = UUID()
        let text: String
        let error: Bool
    }

    struct Question: Identifiable {
        let id: UInt64
        let plugin: String
        let title: String
        let prompt: String
        var answer: String
    }

    @ObservationIgnored private var timer: Timer?
    @ObservationIgnored private var ticks = 0
    @ObservationIgnored private var queueVersion: UInt64 = .max
    @ObservationIgnored private var changes: UInt64 = 0
    @ObservationIgnored private var wasScanning = false
    @ObservationIgnored private var lastError: String?
    @ObservationIgnored private var lastNotice: String?
    @ObservationIgnored private var tintFor: String?
    @ObservationIgnored private var coverFetched: Set<String> = []
    @ObservationIgnored private var toastTask: Task<Void, Never>?
    @ObservationIgnored let nowPlaying = NowPlaying()
    @ObservationIgnored private let metered = NWPathMonitor()

    /// A test copy of the app (its bundle id ends in ".test", e.g. "Needle Test.app"): a library
    /// folder of its own beside the real one's, named by the bundle id, so it shares no library,
    /// settings or sign-ins with the real Needle. On its first start the folder gets an empty
    /// `secrets.json`, so its secrets stay in that file and the Keychain (the real app's sign-ins)
    /// is never read. Nil for the real app.
    private static func testCopyFolder() -> String? {
        guard let id = Bundle.main.bundleIdentifier, id.hasSuffix(".test") else { return nil }
        let real = URL(fileURLWithPath: defaultDataDirectory())
        let own = real.deletingLastPathComponent().appendingPathComponent(id)
        let secrets = own.appendingPathComponent("secrets.json")
        try? FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
        if !FileManager.default.fileExists(atPath: secrets.path) {
            try? Data("{}".utf8).write(to: secrets)
        }
        return own.path
    }

    init() {
        // `--data-dir <folder>` opens another library, as on the desktop (for tests).
        let arguments = CommandLine.arguments
        let folder = arguments.firstIndex(of: "--data-dir").flatMap { arguments.indices.contains($0 + 1) ? arguments[$0 + 1] : nil }
            ?? Self.testCopyFolder()
            ?? defaultDataDirectory()
        do {
            core = try Needle(dataDir: folder)
        } catch {
            let alert = NSAlert()
            alert.messageText = "Needle could not open its library"
            alert.informativeText = error.message
            alert.runModal()
            exit(1)
        }
        // The music folders picked earlier, before anything reads the library (the sandbox).
        Bookmarks.start(in: folder)
        version = core.version()
        settings = JSON.decode(NeedleSettings.self, try? core.settingsJson()) ?? NeedleSettings()
        // The side panel opens when asked for (Lyrics, Queue, Details), as in Apple Music, not
        // at every start.
        if settings.showInspector { set(["show_inspector": false]) }
        refreshLook()
        core.startDesktop()
        // The slow search for artists' pictures may look (it waits while the library is read).
        core.artistPicturesAllow(may: true)
        // A hotspot, a phone's connection, or Low Data Mode: the core's background lookups wait.
        metered.pathUpdateHandler = { [core] path in core.setMetered(on: path.isExpensive || path.isConstrained) }
        metered.start(queue: .global(qos: .utility))
        reloadPlaylists()
        reloadPlugins()
        reloadThemes()
        if let sound = try? core.soundSettings() { soundOn = Self.soundLit(sound) }
        nowPlaying.start(self)
        if settings.welcomed { sendCrashReports() }
        schedule(Self.fast)
        // A window shown, hidden, or covered: the pace of the timer, and whether moving
        // things move, follow at once.
        NotificationCenter.default.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.windowsChanged() }
        }
        NotificationCenter.default.addObserver(forName: NSApplication.didUnhideNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.windowsChanged() }
        }
        maybeWelcome()
        #if DEBUG
        Stress.startIfAsked()
        FocusTest.startIfAsked()
        #endif
        if settings.welcomed {
            checkForUpdate(force: false)
            // Folders changed while Needle was closed: the watcher sees only what comes after.
            core.rescan()
        }
        // Reduce motion turned on or off in System Settings: followed at once, not at the next
        // change of the look.
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.refreshLook() }
        }
        // A drive plugged in: its folders are read and watched again.
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didMountNotification, object: nil, queue: .main) { [weak self] note in
            let volume = (note.userInfo?[NSWorkspace.volumeURLUserInfoKey] as? URL)?.path
            MainActor.assumeIsolated {
                guard let self, self.settings.welcomed, let volume else { return }
                // In the sandbox: what was picked on the drive (music folders, songs opened from
                // Finder) may be opened only now, as it was away at the start.
                Bookmarks.reopen()
                // Only a drive that holds one of the music folders (not a disk image, a camera).
                let roots = (try? self.core.folders()) ?? []
                guard roots.contains(where: { $0 == volume || $0.hasPrefix(volume.hasSuffix("/") ? volume : volume + "/") }) else { return }
                self.core.rescan()
                self.core.rewatch()
            }
        }
    }

    // MARK: - Following the core

    /// Ten times a second while music plays or a window shows; once a second while nothing
    /// plays and no window of Needle's can be seen (closed, minimised, hidden, or covered).
    private static let fast: TimeInterval = 0.1
    private static let slow: TimeInterval = 1

    private func schedule(_ interval: TimeInterval) {
        timer?.invalidate()
        timerInterval = interval
        let next = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        next.tolerance = interval * 0.2
        RunLoop.main.add(next, forMode: .common)
        timer = next
    }

    @ObservationIgnored private var timerInterval: TimeInterval = 0

    /// The timer's pace for what plays and what shows now.
    private func pace() {
        let seen = NSApp?.windows.contains { $0.isVisible && $0.occlusionState.contains(.visible) && !($0 is NSPanel) } ?? true
        let wanted = isPlaying || seen ? Self.fast : Self.slow
        if wanted != timerInterval { schedule(wanted) }
    }

    private func windowsChanged() {
        let main = NSApp?.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true }
        let visible = main.map { $0.isVisible && !$0.isMiniaturized && $0.occlusionState.contains(.visible) } ?? false
        if visible != mainVisible { mainVisible = visible }
        pace()
    }

    @ObservationIgnored private var reading = false

    private struct TickExtra: Sendable {
        let speed: SpeedPitch
        let status: ScanStatus
        let seen: UInt64
        let notices: [Notice]
        let job: StemJob?
        let done: StemsDone?
        let progress: String?
    }

    private func tick() {
        guard !reading else { return }
        reading = true
        ticks += 1
        // Slower while nothing plays: four times a second is plenty.
        let slow = timerInterval >= Self.slow
        let full = slow || ticks % 5 == 0
        let core = core
        Task.detached(priority: .userInitiated) {
            let now = core.macPlayback()
            let running = core.sleepTimer()
            let ended = core.sleepTimerEnded()
            let extra: TickExtra? = full ? TickExtra(
                speed: core.speedAndPitch(),
                status: core.scanStatus(),
                seen: core.libraryChanges(),
                notices: core.takeNotices(),
                job: core.stemsJob(),
                done: core.takeStemsDone(),
                progress: core.importProgress()) : nil
            await MainActor.run {
                self.reading = false
                self.applyTick(now, running: running, ended: ended, extra: extra, slow: slow)
            }
        }
    }

    private func applyTick(_ now: MacPlayback, running: SleepTimerState?, ended: UInt64, extra: TickExtra?, slow: Bool) {
        if now.playing || slow || ticks % 3 == 0 || now != playback { follow(now) }
        followSleep(running, ended: ended)
        // Music started while slow (a media key): fast at once. Otherwise once a second (a
        // window closed sends no notice).
        if (now.playing && slow) || ticks % 10 == 0 { pace() }
        guard let extra else { return }
        if extra.speed != tempo { tempo = extra.speed }
        let status = extra.status
        if status != scan {
            // The slow search for artists' pictures waits while the library is read.
            if status.running != scan.running {
                let allow = !status.running
                let core = core
                Task.detached { core.artistPicturesAllow(may: allow) }
            }
            scan = status
        }
        if status.finished != scansSeen {
            scansSeen = status.finished
            let changed = status.changes != changesSeen
            changesSeen = status.changes
            if let error = status.error { fail(error) } else if status.imported > 0 {
                notify("\(count(Int(status.imported), "track")) added or updated")
            }
            let core = core
            Task.detached { core.rewatch() }
            if changed { libraryChanged() }
        }
        wasScanning = status.running
        if extra.seen != changes { changes = extra.seen; libraryChanged() }
        for notice in extra.notices {
            switch notice {
            case .message(let text): notify(text)
            case .question(let id, let plugin, let title, let prompt, let value, let file, let extensions):
                if file { askForFile(id: id, title: title, extensions: extensions) }
                else { question = Question(id: id, plugin: plugin, title: title, prompt: prompt, answer: value) }
            case .libraryChanged: libraryChanged()
            }
        }
        if extra.job != stemsJob { stemsJob = extra.job }
        if let done = extra.done {
            switch done.error {
            case nil: notify("“\(done.title)” is split into stems. Turn on Play from stems to mix it.")
            case let error? where !error.isEmpty: fail(error)
            default: break
            }
        }
        if extra.progress != importProgress { importProgress = extra.progress }
    }

    /// The sleep timer's time left, whole seconds only; when it has just stopped the music, the
    /// Mac sleeps too if asked (Then sleep the Mac).
    private func followSleep() {
        followSleep(core.sleepTimer(), ended: core.sleepTimerEnded())
    }

    private func followSleep(_ running: SleepTimerState?, ended: UInt64) {
        var next = running
        if let r = next { next?.remaining = r.remaining.rounded(.up) }
        if next != sleep { sleep = next }
        if let seen = sleepEndedSeen, ended > seen, settings.sleepComputer, !Store.fromAppStore { sleepMac() }
        sleepEndedSeen = ended
    }

    /// Put the Mac to sleep, as the Apple menu’s Sleep does.
    private func sleepMac() {
        let task = Process()
        task.executableURL = URL(fileURLWithPath: "/usr/bin/pmset")
        task.arguments = ["sleepnow"]
        try? task.run()
    }

    /// Start the sleep timer again from now: `kind` "minutes" (with `minutes`), "end_of_song",
    /// or "end_of_album", with the Fade out switch as it stands.
    func startSleep(_ kind: String, minutes: UInt32 = 0) {
        let fade = sleep?.fade ?? core.sleepFade()
        run { try $0.startSleepTimer(kind: kind, minutes: minutes, fade: fade) }
        followSleep()
    }

    /// The year Your year in music opens first: last year during January, else this one.
    var reviewYear: Int {
        Int((try? core.reviewYear()) ?? Int32(Calendar.current.component(.year, from: Date())))
    }

    /// A new album rule (Settings › Library › Albums): the core gives every song its album
    /// again, away from the window, then the pages show the new albums.
    func setAlbumRule(grouping: String? = nil, compilations: Bool? = nil) {
        Task {
            let done: Void? = await ask { core in
                var choices = try core.libraryChoices()
                if let grouping { choices.albumGrouping = grouping }
                if let compilations { choices.compilationsVarious = compilations }
                try core.setLibraryChoices(value: choices)
            }
            if done != nil {
                reloadSettings()
                libraryChanged()
            }
        }
    }

    func cancelSleep() {
        core.cancelSleepTimer()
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

    private func follow(_ now: MacPlayback) {
        // A switch between a song and its video: the core keeps an item all through it (7c9d6678);
        // should a read still have none while a switch runs, the last song is held (the big
        // player never flashes "Nothing playing").
        if now.current == nil, playback?.current != nil, VideoShow.shared.switching { VideoShow.shared.follow(now); return }
        // A source's song with no cover file: its cover link, everywhere a cover shows.
        var now = now
        if now.artwork == nil, !now.coverUrl.isEmpty { now.artwork = Covers.largest(now.coverUrl) }
        // A music video of a song shows (and gives the system) its song's title.
        if !now.shownTitle.isEmpty { now.title = now.shownTitle }
        VideoShow.shared.follow(now)
        let before = playback
        playhead.rate = now.playing ? max(0.25, now.rate) : 1
        playhead.latency = now.playing ? now.outputLatency : 0
        if now.position != playhead.position { playhead.position = now.position }
        // The lyrics' clock (DESIGN part 20): its shift can change at every state (in a scene the
        // song does not have), so it moves with the place, not with `playback`.
        if now.lyricsShift != playhead.lyricsShift { playhead.lyricsShift = now.lyricsShift }
        if now.lyricsTimed != playhead.lyricsTimed { playhead.lyricsTimed = now.lyricsTimed }
        // Only a change other than the place in the song tells the views reading `playback`.
        let moved = before.map { var same = $0; same.position = now.position; same.lyricsShift = now.lyricsShift; return same != now } ?? true
        if moved { playback = now }
        if now.current != playingID { playingID = now.current }
        if now.playing != isPlaying { isPlaying = now.playing }
        // A point A set on the last song is not this one's.
        if now.current != before?.current, loopStart != nil { loopStart = nil }
        if now.error != lastError {
            lastError = now.error
            if let error = now.error { fail(error) }
        }
        if now.outputNotice != lastNotice {
            lastNotice = now.outputNotice
            if let notice = now.outputNotice { notify(notice) }
        }
        // DESIGN part 18: while the sound waits for the network, one quiet line that stays.
        if now.waitingForNetwork != waitingNetwork {
            waitingNetwork = now.waitingForNetwork
            networkLine(waitingNetwork)
        }
        if now.current != before?.current || now.artwork != before?.artwork || now.rating != before?.rating {
            reloadCurrent(started: now.current != before?.current)
        }
        if now.queueVersion != queueVersion {
            let first = queueVersion == .max
            let version = now.queueVersion
            queueVersion = version
            let core = core
            Task {
                let (next, secs) = await Task.detached(priority: .userInitiated) {
                    let entries = core.queueEntries(offset: 0, limit: 400).map { entry in
                        var e = entry
                        if e.artwork == nil, !e.coverUrl.isEmpty { e.artwork = Covers.largest(e.coverUrl) }
                        if !e.shownTitle.isEmpty { e.title = e.shownTitle }
                        return e
                    }
                    return (entries, core.queueSeconds())
                }.value
                guard self.queueVersion == version else { return }
                // Rows slide into place only after a click in the queue panel (Remove, Move Up,
                // Clear); a skipped song, ⌘→, or songs added elsewhere change the list at once. Never
                // with Reduce motion, nor the first time.
                let slide = motion && !first && Date() < queueSlidesUntil
                withAnimation(slide ? .smooth(duration: 0.3) : nil) { queue = next }
                queueSeconds = secs
            }
        }
        if now.artwork != tintFor {
            tintFor = now.artwork
            findTint(now.artwork)
        }
        followLyrics(now)
        nowPlaying.update(now, speed: tempo.available ? Double(tempo.speed) : 1)
    }

    /// The lyric line being sung, on the lyrics' clock (`position + lyrics_shift`, the newest
    /// shift each time); none while the place on that clock is not known (`lyrics_timed` false:
    /// a video's start until its song's place is found), so no line is lit then. Every view that
    /// lights a line reads this (the Lyrics panel, the big player's lyrics and its line, the
    /// strip under the player).
    private func followLyrics(_ now: MacPlayback) {
        guard let lyrics else {
            if lyricLine != nil { lyricLine = nil }
            return
        }
        let clock = playhead.heard + now.lyricsShift
        let lead = playhead.lineLead
        let line = now.lyricsTimed ? lyrics.lines.lastIndex { $0.time <= clock + lead } : nil
        if line != lyricLine { lyricLine = line }
    }

    /// A click on a lyric line: to that time of the lyrics' clock (on a video, the line's place
    /// in the video, DESIGN part 20).
    func seekLyrics(_ seconds: Double) {
        core.seekLyrics(seconds: max(0, seconds))
    }

    private func reloadCurrent(started: Bool) {
        guard let id = playback?.current else { current = nil; return }
        if started {
            lyrics = nil
            lyricsFor = nil
            lyricLine = nil
        }
        let core = core
        Task {
            let json = await Task.detached(priority: .userInitiated) { (try? core.trackJson(id: id)) ?? nil }.value
            guard self.playback?.current == id else { return }
            self.current = JSON.decode(Track.self, json)
            if started { self.lookUpMedia(id) }
        }
    }

    /// Lyrics for a newly playing song, and its cover when it has none (when online lookups
    /// are on).
    private func lookUpMedia(_ id: String) {
        lyrics = nil
        lyricsFor = nil
        lyricsLooking = true
        let core = core
        let online = settings.onlineMedia
        // A library row only (a source's song has its source's cover).
        let needsCover = online && current != nil && current?.artwork == nil && !coverFetched.contains(id)
        Task {
            let found = await Task.detached { try? core.lyrics(id: id) }.value
            guard playback?.current == id else { return }
            lyrics = found ?? nil
            lyricsFor = id
            lyricsLooking = false
            let timed = lyrics.map { !$0.instrumental && !$0.lines.isEmpty } ?? false
            if timed != lyricsTimed { lyricsTimed = timed }
            if needsCover {
                coverFetched.insert(id)
                let got = await Task.detached { (try? core.fetchCover(id: id)) ?? 0 }.value
                if got > 0, playback?.current == id { reloadCurrent(started: false); libraryChanged() }
            }
        }
    }

    /// Looks the lyrics up again (after turning on a lyrics plugin, or timing them).
    func reloadLyrics() {
        if let id = playback?.current { lookUpMedia(id) }
    }

    /// Something in the library changed: the pages, the playlists, and the songs shown load
    /// again, once for changes that come together (an import sends many).
    func libraryChanged() {
        core.refreshPlaying()
        Streaming.shared.libraryChanged()
        libraryTask?.cancel()
        libraryTask = Task {
            try? await Task.sleep(for: .milliseconds(200))
            guard !Task.isCancelled else { return }
            // A cover may have been saved again at its path (a cover fetched, one chosen).
            Covers.forgetStamps()
            libraryVersion += 1
            reloadPlaylists()
            if let id = playback?.current { current = JSON.decode(Track.self, (try? core.trackJson(id: id)) ?? nil) }
            if let id = focused?.id { focused = JSON.decode(Track.self, (try? core.trackJson(id: id)) ?? nil) }
        }
    }

    @ObservationIgnored private var libraryTask: Task<Void, Never>?

    /// Loads the playlists away from the window (a smart playlist's count runs its search).
    func reloadPlaylists() {
        Task { await reloadPlaylistsNow() }
    }

    /// The playlists again, waited for (an account playlist that was just read).
    func reloadPlaylistsNow() async {
        if let next = await load({ try $0.playlists() }) { playlists = next }
    }

    func reloadPlugins() {
        let next = core.plugins()
        // A plugin added, turned on or off, or updated: the catalogue sources again.
        if Self.pluginsKey(next) != Self.pluginsKey(plugins) { Streaming.shared.refresh() }
        if next != plugins { plugins = next }
    }

    private static func pluginsKey(_ list: [PluginItem]) -> [String] {
        list.map { "\($0.id)|\($0.enabled)|\($0.version)|\($0.error ?? "")" }
    }

    /// After a change sent to the plugins (add, on or off, update): the core's plugin thread
    /// publishes the new list when it is done, which may take long (big scripts, a link's
    /// check). The list is read until it changed, for at most 10 s, and the sources are then
    /// watched again (`Streaming.watch`): no fixed wait decides what the app knows.
    func reloadPluginsUntilChanged() async {
        let before = Self.pluginsKey(plugins)
        for _ in 0..<40 {
            try? await Task.sleep(for: .milliseconds(250))
            reloadPlugins()
            if Self.pluginsKey(plugins) != before { break }
        }
        Streaming.shared.refresh()
    }

    func reloadThemes() {
        themes = JSON.decode([ThemeFile].self, core.themesJson(), plain: true) ?? []
    }

    /// Music servers signed in, for searching them: plugin id and name.
    var servers: [(plugin: String, name: String)] {
        plugins.compactMap { p in
            guard p.enabled || p.builtIn, let source = p.source, source.signedIn else { return nil }
            return (p.id, source.name)
        }
    }

    // MARK: - Messages

    func notify(_ text: String) { show(Toast(text: text, error: false)) }

    func fail(_ text: String) {
        // Libraries that wrap an error often repeat it: "X.: X."
        var parts: [String] = []
        for part in text.components(separatedBy: ": ") {
            let same = { (a: String, b: String) in a.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: ".")) == b.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: ".")) }
            if parts.last.map({ !same($0, part) }) ?? true { parts.append(part) }
        }
        show(Toast(text: parts.joined(separator: ": "), error: true))
    }

    private func show(_ next: Toast) {
        // A message already showing takes the new text in place; a first one comes in.
        withAnimation(toast != nil ? nil : motion ? .smooth(duration: 0.3) : .easeInOut(duration: 0.2)) { toast = next }
        NSAccessibility.post(element: NSApp!, notification: .announcementRequested,
                             userInfo: [.announcement: next.text, .priority: NSAccessibilityPriorityLevel.high.rawValue])
        toastTask?.cancel()
        toastTask = Task {
            try? await Task.sleep(for: .seconds(next.error ? 14 : 6))
            if !Task.isCancelled, toast?.id == next.id { closeToast() }
        }
    }

    @ObservationIgnored private var waitingNetwork = false
    static let noConnection = "No connection. Needle tries again when it is back."

    /// The sound waits for the network (on), or plays again (off): the quiet line (not an
    /// error's colour) stays while it waits, and goes when it plays.
    private func networkLine(_ on: Bool) {
        if on {
            let next = Toast(text: Self.noConnection, error: false)
            withAnimation(toast != nil ? nil : motion ? .smooth(duration: 0.3) : .easeInOut(duration: 0.2)) { toast = next }
            // No time limit: it stays until the sound plays again.
            toastTask?.cancel()
        } else if toast?.text == Self.noConnection {
            closeToast()
        }
    }

    /// The message leaves, faster than it came.
    func closeToast() {
        toastTask?.cancel()
        withAnimation(.easeOut(duration: 0.18)) { toast = nil }
    }

    /// Runs `work` away from the window, then shows its error, if any.
    /// Sends sound settings to the player one at a time, in order; while one is on its way,
    /// only the newest waiting goes next (a slider being dragged sends many).
    func setSound(_ value: SoundSettings) {
        let lit = Self.soundLit(value)
        if lit != soundOn { soundOn = lit }
        soundNext.put(value)
        let (core, next) = (core, soundNext)
        soundQueue.async {
            guard let value = next.take() else { return }
            do {
                try core.setSoundSettings(value: value)
            } catch {
                let text = error.message
                Task { @MainActor in Store.shared.fail(text) }
            }
        }
    }

    /// A sound tool is on (the equalizer, mono, crossfeed, or a balance off the middle): the
    /// player's sound button is lit. Read at the start, and kept with each change sent.
    private(set) var soundOn = false

    static func soundLit(_ s: SoundSettings) -> Bool {
        s.eq || s.mono || s.crossfeed || abs(s.balance) > 0.001
    }

    /// The film grain while its slider is dragged: shown at once, saved when let go.
    var grainPreview: Float?

    @ObservationIgnored private let soundQueue = DispatchQueue(label: "fyi.nnx.Needle.sound")
    @ObservationIgnored private let soundNext = Latest<SoundSettings>()

    func run(_ work: @escaping @Sendable (Needle) throws -> Void) {
        let core = core
        Task.detached {
            do { try work(core) } catch {
                await MainActor.run { self.fail(error.message) }
            }
        }
    }

    /// Runs `work` away from the window and gives back its result, or shows its error.
    func ask<T: Sendable>(_ work: @escaping @Sendable (Needle) throws -> T) async -> T? {
        let core = core
        let result = await Task.detached { Result { try work(core) } }.value
        switch result {
        case .success(let value): return value
        case .failure(let error): fail(error.message); return nil
        }
    }

    /// Runs `work` away from the window and shows the message it gives back.
    func job(_ work: @escaping @Sendable (Needle) throws -> String) {
        Task {
            if let text = await ask(work), !text.isEmpty { notify(text) }
            libraryChanged()
        }
    }

    /// Reads a value away from the window.
    nonisolated func load<T: Sendable>(_ work: @escaping @Sendable (Needle) throws -> T) async -> T? {
        let core = core
        return await Task.detached { try? work(core) }.value
    }

    /// Reads a value away from the window, or what went wrong, in words: for a page that shows
    /// a failure in its own place (never as an empty page).
    nonisolated func read<T: Sendable>(_ work: @escaping @Sendable (Needle) throws -> T) async -> Result<T, Failure> {
        let core = core
        return await Task.detached {
            do { return .success(try work(core)) } catch { return .failure(Failure(message: error.message)) }
        }.value
    }

    // MARK: - Settings

    /// Changes the settings named in `patch` (the desktop's names; objects merge), saves them,
    /// and tells the player.
    func set(_ patch: [String: Any]) {
        do {
            try core.updateSettings(patch: JSON.text(patch))
        } catch {
            fail(error.message)
        }
        reloadSettings()
    }

    func setLayout(_ patch: [String: Any]) { set(["layout": patch]) }

    /// Chooses a look. A theme with its own grain or font brings them, and the person's own are
    /// kept to put back when a theme without them is chosen (as the desktop does).
    func chooseTheme(_ mode: String, extras theme: ThemeFile?) {
        var patch: [String: Any] = ["theme": mode]
        if let theme, theme.grain != nil || theme.font != nil {
            // The person's own, kept from before the first theme with extras.
            let own = settings.themeExtrasBefore.map { ($0.grain, $0.font) } ?? (settings.grain, settings.displayFont)
            if settings.themeExtrasBefore == nil { patch["theme_extras_before"] = [own.0, own.1] as [Any] }
            // What this theme does not name is the person's own, not the last theme's.
            patch["grain"] = theme.grain.map { min(max($0, 0), 1) } ?? Double(own.0)
            patch["display_font"] = theme.font ?? own.1
        } else if let before = settings.themeExtrasBefore {
            patch["grain"] = before.grain
            patch["display_font"] = before.font
            patch["theme_extras_before"] = NSNull()
        }
        set(patch)
    }

    /// Brings `colors` and the others kept beside `settings` up to date.
    func refreshLook() {
        let look = lookNow()
        if look != colors { colors = look }
        // The mini player is always dark: its lit signs keep the theme's accent, not a page's.
        let plain = pageTint == nil ? look : lookNow(paged: false)
        if plain != plainColors { plainColors = plain }
        if plain.accent != playerAccent { playerAccent = plain.accent }
        // The player's and the panels' glass take the playing cover's colour, faintly, when the
        // colours come from the music (less on the light look, which washes out sooner).
        let fromMusic = settings.musicColors && (customTheme?.musicColors ?? true) && coverTint != nil
        let wash = fromMusic ? plain.glow.opacity(plain.dark ? 0.18 : 0.1) : nil
        if wash != paneTint { paneTint = wash }
        let system = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if system != systemStill { systemStill = system }
        let still = settings.reduceMotion || system
        if motion == still { motion = !still }
        if displayFont != settings.displayFont { displayFont = settings.displayFont }
        if textFont != settings.textFont {
            NeedleFonts.text = NeedleFonts.family(settings.textFont, in: NeedleFonts.texts)
            textFont = settings.textFont
        }
        let compact = settings.layout.rowHeight < 50
        if compactRows != compact { compactRows = compact }
    }

    func reloadSettings() {
        guard let next = JSON.decode(NeedleSettings.self, try? core.settingsJson()), next != settings else { return }
        let need = Self.leastWidth(next)
        let (was, now) = (settings.layout, next.layout)
        if was.sidebarHidden != now.sidebarHidden || was.compactSidebar != now.compactSidebar {
            // A column of the split view: room before it opens (see `makeRoom`).
            Self.makeRoom(need)
        } else {
            // The side panel floats over the page: room after the click that opened it, not
            // inside it (a button in the title bar asks).
            DispatchQueue.main.async { Self.makeRoom(need) }
        }
        settings = next
    }

    /// Opens the big player once the click that asks has ended: it hides the title bar, and
    /// the button clicked is in it.
    func openBig() {
        Task { @MainActor in
            await Task.yield()
            showBig(true)
        }
    }

    /// Opens a side panel, or closes it when it is the one open. From a click (`animated`) the
    /// panel slides in over 220 ms and out over 180 ms; from a key it shows and goes at once.
    func togglePanel(_ panel: Panel, animated: Bool) {
        let close = settings.showInspector && self.panel == panel
        let animation: Animation? = animated && motion ? .easeOut(duration: close ? 0.18 : 0.22) : nil
        withAnimation(animation) {
            if close {
                set(["show_inspector": false])
            } else {
                self.panel = panel
                set(["show_inspector": true])
            }
        }
    }

    /// The big player opened or closed by a click: it slides in from its side, and leaves
    /// faster than it came. Keys set `big` and `immersive` directly, with no animation.
    func showBig(_ on: Bool) {
        if on {
            withAnimation(motion ? .smooth(duration: 0.28) : nil) { big = true }
        } else {
            withAnimation(motion ? .smooth(duration: 0.2) : nil) {
                big = false
                setImmersive(false)
            }
        }
    }

    /// The narrowest the main window may be with the columns these settings open: the page
    /// needs about 560 points beside the sidebar (or its strip of icons) and the side panel.
    /// (Narrower, SwiftUI's split view kept moving the columns and never settled, and AppKit
    /// stopped the app.)
    static func leastWidth(_ settings: NeedleSettings) -> CGFloat {
        let layout = settings.layout
        let sidebar: CGFloat = layout.sidebarHidden ? (layout.compactSidebar ? Rail.width : 0) : 220
        // The player in the title bar needs its width beside the sidebar button, Back, Forward,
        // and the command button, and the window's buttons when the sidebar is folded away.
        let beside: CGFloat = 170 + (layout.sidebarHidden ? 80 : 0)
            // The line being sung beside it, at its narrowest.
            + (settings.playerLyrics ? 150 : 0)
        let page: CGFloat = layout.playerOnTop ? max(560, TopPlayer.width + beside) : 560
        let wanted = max(760, page + sidebar + (settings.showInspector ? 310 : 0))
        // Never wider than the screen: on a small one the window could not fit.
        let screen = NSScreen.main?.visibleFrame.width ?? wanted
        return min(wanted, max(760, screen))
    }

    /// Widens the main window, at once, when a column is about to open and there is no room
    /// for it. It runs before the column opens: widened while the column slid open, the split
    /// view never settled, and AppKit stopped the app.
    static func makeRoom(_ width: CGFloat) {
        guard let window = NSApp?.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }),
              !window.styleMask.contains(.fullScreen), window.frame.width < width else { return }
        var frame = window.frame
        frame.size.width = width
        if let screen = window.screen?.visibleFrame {
            frame.size.width = min(width, screen.width)
            frame.origin.x = max(screen.minX, min(frame.origin.x, screen.maxX - frame.width))
        }
        window.setFrame(frame, display: true, animate: false)
    }

    // MARK: - Pages

    func navigate(_ to: Route) {
        // The artist or album of a source's song that plays and is not in the library: the
        // source's page.
        let to = Streaming.shared.redirect(to)
        if to == route {
            if !search.isEmpty { search = "" }
            return
        }
        back.append(route)
        if back.count > 50 { back.removeFirst() }
        forward.removeAll()
        open(to)
    }

    func goBack() {
        if immersive { setImmersive(false); return }
        if big { big = false; return }
        guard let to = back.popLast() else { return }
        forward.append(route)
        open(to)
    }

    func goForward() {
        guard let to = forward.popLast() else { return }
        back.append(route)
        open(to)
    }

    private func open(_ to: Route) {
        searchQuiet = true
        search = ""
        searchQuiet = false
        sort = nil
        selectedTracks = []
        let from = route
        route = to
        big = false
        headerFolded = false
        followTravel(from: from, to: to)
        // A page without a colour of its own goes back to the theme's. From one album or
        // artist to another, the colour stays until the next one's is found: no flash between.
        // Never in an animation (see `setPageTint`).
        if pageTint != nil, !to.isPaged { pageTint = nil }
    }

    /// The traveling cover (see `travelingTile`): kept on the way to its album's page and while
    /// it shows; leaving it, kept for the flight back (the tile it came from may show again),
    /// then let go of once the page's change is done. Any other page: let go of at once.
    private func followTravel(from: Route, to: Route) {
        landing?.cancel()
        guard let tile = travelingTile else { return }
        let album = { (route: Route) -> Bool in
            if case .album(_, _, let query) = route { return tile.hasSuffix("|" + query) }
            return false
        }
        if album(to) { return }
        guard album(from) else { travelingTile = nil; return }
        landing = Task {
            try? await Task.sleep(for: .milliseconds(700))
            if !Task.isCancelled, !album(route) { travelingTile = nil }
        }
    }

    /// An album or artist page's colour, once found; only while that page is still open.
    /// The colours change at once, never in an animation: a page left while its song table's
    /// colours were still animating crashed Needle (SwiftUI's AGGraphGetAttributeSubgraph, in
    /// the table's rows). Only the window's background fades (`WindowBackground`).
    func setPageTint(_ color: NSColor?, for page: Route) {
        guard route == page, color != pageTint else { return }
        pageTint = color
    }

    @ObservationIgnored private var searchQuiet = false

    private func searchChanged(from old: String) {
        guard !searchQuiet, old != search else { return }
        // Typing on a page that is not a list opens Search.
        if !search.isEmpty, !route.searchesInside {
            back.append(route)
            forward.removeAll()
            // As `open` does, but the search stays.
            sort = nil
            selectedTracks = []
            route = .search
            big = false
            if pageTint != nil { pageTint = nil }
        }
    }

    /// The songs selected in the song list.
    var selectedTracks: [Track] = []
    var selectedIDs: Set<String> { Set(selectedTracks.map(\.id)) }
    /// The song list's order, when a column was clicked: the field and the direction.
    var sort: (field: String, ascending: Bool)? {
        get { sortField.map { ($0, sortAscending) } }
        set { sortField = newValue?.field; sortAscending = newValue?.ascending ?? true }
    }
    private(set) var sortField: String?
    private(set) var sortAscending = true

    /// The playlist a page shows, when it shows one.
    var pagePlaylist: Playlist? {
        if case .sourcePlaylist(let ref, let title) = route { return Streaming.shared.playlistRecord(ref, title: title) }
        guard case .playlist(let id) = route else { return nil }
        return playlists.first { $0.id == id }
    }

    /// The playlist model of a page, with its rule.
    func playlistModel(_ id: String) -> PlaylistModel? {
        JSON.decode(PlaylistModel.self, (try? core.playlistJson(id: id)) ?? nil)
    }

    /// The full rule for what `route` shows, with the search and the chosen order. A playlist's
    /// page needs its playlist (`playlist`): without one (it was removed, say by a server's
    /// sync) there is no rule, never an empty one, which would be the whole library.
    func expression(for route: Route, playlist: PlaylistModel? = nil) -> String? {
        let text = search.trimmingCharacters(in: .whitespaces)
        if route == .albums || route == .artists { return text }
        var base = route.base
        if case .source(let plugin, _) = route { base = core.sourceRule(plugin: plugin) }
        if case .playlist(let id) = route {
            guard let playlist, playlist.id == id else { return nil }
            // A playlist of picked songs has no rule: the core lists its songs by its id.
            base = playlist.query ?? ""
        }
        var rule: String
        if base.isEmpty {
            rule = text
        } else if text.isEmpty {
            rule = base
        } else {
            let q = Rule.quote(text)
            let plain = base.components(separatedBy: " order by ").first ?? base
            rule = "(\(plain)) and (title contains \(q) or artist contains \(q) or album contains \(q))"
        }
        // Words of the rule, not names in it: an album called "Harlem Shuffle" can be sorted.
        let words = rule.replacingOccurrences(of: #""(?:[^"\\]|\\.)*""#, with: "\"\"", options: .regularExpression)
        if let (field, ascending) = sort, !words.contains("shuffle"), !words.contains(" limit ") {
            if let range = rule.range(of: " order by ") { rule = String(rule[..<range.lowerBound]) }
            let direction = ascending ? "asc" : "desc"
            if rule.trimmingCharacters(in: .whitespaces).isEmpty {
                rule = "order by \(field) \(direction)"
            } else if core.checkQuery(query: rule).explanation?.hasPrefix("Title, artist") == true {
                let q = Rule.quote(rule)
                rule = "(title contains \(q) or artist contains \(q) or album contains \(q) or genre contains \(q)) order by \(field) \(direction)"
            } else {
                rule += " order by \(field) \(direction)"
            }
        }
        return rule
    }

    /// Why songs from the page playing are playing.
    var reason: String {
        route.reason(search: search.trimmingCharacters(in: .whitespaces), playlistName: pagePlaylist?.name)
    }

    // MARK: - Playing

    /// Plays everything the page shows, from its song `start`, or all of it shuffled.
    func playPage(rule: String, playlist: String?, start: Int = 0, shuffle: Bool = false) {
        // A source's album or playlist page: its songs through the source.
        if Streaming.shared.playPage(rule: rule, start: start, shuffle: shuffle) { return }
        let filter = playlist == nil ? "" : search.trimmingCharacters(in: .whitespaces)
        // A playlist of picked songs, not narrowed by a search: the core's own play (it reads
        // an account playlist that waits first).
        if let id = playlist, filter.isEmpty {
            playPlaylist(id, start: start, shuffle: shuffle)
            return
        }
        let reason = reason
        Task {
            guard let n = await ask({ try $0.playView(query: rule, playlist: playlist, filter: filter, start: UInt32(start), shuffle: shuffle, reason: reason) }) else { return }
            if n == 0 { notify("Nothing here can be played. The files may be unavailable.") }
            else if n >= 50_000 { notify("Playing the first 50,000 matching tracks.") }
        }
    }

    /// Plays a Needle playlist of picked songs from anywhere (its page, the side bar, Home,
    /// Shortcuts): `play_playlist`, which reads an account playlist that waits first (up to a
    /// minute, off the main thread; "Loading songs…" meanwhile). An error: the core's line.
    func playPlaylist(_ id: String, start: Int = 0, shuffle: Bool = false) {
        let waiting = playlists.first(where: { $0.id == id })?.songsWaiting == true
        if waiting { notify("Loading songs…") }
        Task {
            switch await read({ try $0.playPlaylist(id: id, start: UInt32(max(0, start)), shuffle: shuffle) }) {
            case .success(let n):
                if n == 0 { notify("Nothing here can be played. The files may be unavailable.") }
                if waiting { await reloadPlaylistsNow(); libraryChanged() }
            case .failure(let failure):
                notify(failure.message.isEmpty ? "Its songs could not be read now. Try again in a moment." : failure.message)
            }
        }
    }

    /// "Play Next" (`next`) or "Add to Queue" for a whole Needle playlist (`queue_playlist`: a
    /// waiting account playlist is read first).
    func queuePlaylist(_ id: String, next: Bool) {
        let waiting = playlists.first(where: { $0.id == id })?.songsWaiting == true
        if waiting { notify("Loading songs…") }
        Task {
            switch await read({ try $0.queuePlaylist(id: id, next: next) }) {
            case .success(let n):
                notify(n == 0 ? "Nothing here can be played." : next ? "\(count(Int(n), "track")) play next." : "Added \(count(Int(n), "track")) to the queue.")
                if waiting { await reloadPlaylistsNow(); libraryChanged() }
            case .failure(let failure):
                notify(failure.message.isEmpty ? "Its songs could not be read now. Try again in a moment." : failure.message)
            }
        }
    }

    /// Plays everything the page shows, shuffled (the shuffle button beside the controls).
    /// The shuffle button: with Shuffle stays on, turns shuffle on or off (the song playing
    /// goes on); else shuffles the view, or what plays next, at once.
    func shuffleButton() {
        if settings.shuffleStays {
            core.setShuffle(on: !(playback?.shuffle ?? false))
        } else {
            shuffleView()
        }
    }

    /// Shuffle stays on, or not; turned off, shuffle stops now, since it no longer stays.
    func setShuffleStays(_ on: Bool) {
        set(["shuffle_stays": on])
        if !on, playback?.shuffle == true { core.setShuffle(on: false) }
    }

    /// Shuffle stays on, and it is on: the shuffle button is lit.
    var shuffleOn: Bool { settings.shuffleStays && playback?.shuffle == true }

    /// What the shuffle button says it does.
    var shuffleHelp: String {
        if settings.shuffleStays { return shuffleOn ? "Shuffle is on" : "Shuffle is off" }
        return route.isSongs ? "Shuffle this view" : "Shuffle up next"
    }

    func shuffleView() {
        guard route.isSongs else {
            core.shuffle()
            notify("Up next shuffled.")
            return
        }
        if case .playlist(let id) = route {
            guard let model = playlistModel(id), let rule = expression(for: route, playlist: model) else {
                playlistGone(id)
                return
            }
            playPage(rule: rule, playlist: model.smart ? nil : id, shuffle: true)
        } else if let rule = expression(for: route) {
            playPage(rule: rule, playlist: nil, shuffle: true)
        }
    }

    /// A playlist that is no longer there (deleted here, or on its music server and then
    /// synced): its page says so and goes back, never showing the whole library in its place.
    func playlistGone(_ id: String) {
        let gone = Route.playlist(id)
        back.removeAll { $0 == gone }
        forward.removeAll { $0 == gone }
        if addingTo?.id == id { addingTo = nil }
        reloadPlaylists()
        notify("This playlist was removed.")
        guard route == gone else { return }
        if let to = back.popLast() {
            open(to)
        } else {
            open(.home)
        }
    }

    /// A playlist saved under a new id (a copy of one that left): its page, and the way back to
    /// it, go to the new one. With `follow`, the window goes there from any page.
    func playlistMoved(from old: String, to new: String, follow: Bool = true) {
        let (before, after) = (Route.playlist(old), Route.playlist(new))
        back = back.map { $0 == before ? after : $0 }
        forward = forward.map { $0 == before ? after : $0 }
        if route == before {
            route = after
            headerFolded = false
        } else if follow {
            navigate(after)
        }
        reloadPlaylists()
    }

    /// Tells the person where a change to a playlist went, and where their version now lives.
    /// `done` is what to say when it went just as asked. When it did not (the playlist is
    /// read-only on its server, changed there meanwhile, or left), the core's note says so and
    /// names the copy; never "Added …" for songs that went to a copy. With `follow` (the
    /// person was editing that playlist), the window goes to the copy.
    func playlistSaved(_ saved: PlaylistSaved, from old: String, follow: Bool, done: String?) {
        if let note = saved.note {
            notify(note.hasSuffix(".") ? note : note + ".")
        } else if let name = saved.copyName {
            notify("Saved as a copy, “\(name)”.")
        } else if let done {
            notify(done)
        }
        let mine = saved.copyId ?? saved.id
        if !old.isEmpty, mine != old {
            if saved.copyId == nil {
                // The playlist itself left Needle and lives on under a new id.
                playlistMoved(from: old, to: mine, follow: follow)
            } else if follow || route == .playlist(old) {
                navigate(.playlist(mine))
            }
        }
        libraryChanged()
    }

    /// Deletes a playlist; only once the core has done so does Needle say it is deleted (offline,
    /// a server playlist's delete can fail).
    func deletePlaylist(_ id: String) {
        Task {
            guard await ask({ try $0.deletePlaylist(id: id) }) != nil else { return }
            if route == .playlist(id) { navigate(.songs) }
            back.removeAll { $0 == .playlist(id) }
            forward.removeAll { $0 == .playlist(id) }
            notify("Playlist deleted. Your music files are untouched.")
            reloadPlaylists()
        }
    }

    func play(_ tracks: [Track], from start: Int = 0, reason: String? = nil) {
        // A source's songs not in the library play through the source.
        if Streaming.shared.play(tracks, from: start) { return }
        let ids = tracks.map(\.id)
        let reason = reason ?? self.reason
        run { _ = try $0.playSongs(ids: ids, start: UInt32(start), reason: reason) }
    }

    func playNext(_ ids: [String]) {
        if Streaming.shared.queue(ids, next: true) { return }
        run { _ = try $0.playNextSongs(ids: ids, reason: "Chosen to play next by you") }
        notify(ids.count == 1 ? "Playing next." : "\(ids.count) tracks play next.")
    }

    func enqueue(_ ids: [String]) {
        if Streaming.shared.queue(ids, next: false) { return }
        run { _ = try $0.enqueueSongs(ids: ids, reason: "Added to the queue by you") }
        notify(ids.count == 1 ? "Added to the queue." : "Added \(ids.count) tracks to the queue.")
    }

    func toggle() { core.toggle() }

    /// The Record look's arm (DJ mode): put on the record the song plays, spinning up; lifted,
    /// the record and its sound slow to a stop, then it pauses. Plain play and pause where the
    /// record cannot be scratched (Apple Music, a video, bit-perfect output).
    func setArm(_ down: Bool) { core.setArm(down: down) }

    /// The mouse on the Record look's record (DJ mode): the sound follows it.
    func scratch(_ phase: ScratchPhase) {
        switch phase {
        case .began: core.scratchBegin()
        case .moved(let seconds): core.scratchTo(seconds: seconds)
        case .ended: core.scratchEnd()
        }
    }
    func next() { core.next() }
    func previous() { core.previous() }

    func seek(_ seconds: Double) {
        core.seek(seconds: max(0, seconds))
    }

    func seekBy(_ seconds: Double) {
        guard let p = playback, p.current != nil else { return }
        seek(min(max(0, playhead.position + seconds), max(0, p.duration - 1)))
    }

    func setVolume(_ value: Float, fromMute: Bool = false) {
        // Set by hand (the slider, the wheel, the keys): not muted any more.
        if !fromMute { mutedVolume = nil }
        core.setVolume(value: value)
        if let p = playback { var next = p; next.volume = value; playback = next }
    }

    func nudgeVolume(_ delta: Float) {
        setVolume(min(1, max(0, (playback?.volume ?? 0.65) + delta)))
    }

    func toggleMute() {
        let volume = playback?.volume ?? 0.65
        if let restore = mutedVolume {
            mutedVolume = nil
            setVolume(restore, fromMute: true)
        } else if volume <= 0.001 {
            // Already silent (the slider at its foot): a sound to hear again.
            setVolume(0.65, fromMute: true)
        } else {
            mutedVolume = volume
            setVolume(0, fromMute: true)
        }
    }

    func cycleRepeat() {
        let next: RepeatMode = switch playback?.repeat ?? "off" {
        case "off": .all
        case "all": .one
        default: .off
        }
        core.setRepeat(mode: next)
    }

    /// The A–B loop: set A, then B, and that part repeats; again to clear it.
    func loopButton() {
        guard let p = playback, p.current != nil else { return }
        if p.loopStart != nil {
            loopStart = nil
            core.setLoop(start: nil, end: nil)
        } else if let a = loopStart {
            loopStart = nil
            let b = playhead.position
            if b > a + 0.5 {
                core.setLoop(start: a, end: b)
                notify("Looping \(clock(a)) – \(clock(b))")
            } else {
                fail("Point B must come after point A.")
            }
        } else {
            loopStart = playhead.position
            notify("Point A set at \(clock(loopStart ?? 0)). Click the loop button again at point B.")
        }
    }

    /// Stars, 0 to 5; 4 and 5 make a favorite.
    func rate(_ ids: [String], _ stars: Int) {
        if let f = focused, ids.contains(f.id) { focused?.rating = stars }
        if let c = current, ids.contains(c.id) { current?.rating = stars }
        let (core, before) = (core, rating)
        rating = Task {
            await before?.value
            do {
                try await Task.detached { try core.rateBatch(ids: ids, stars: UInt8(stars)) }.value
            } catch {
                fail(error.localizedDescription)
            }
            libraryVersion += 1
        }
    }

    /// The last rating on its way: the next waits for it, so the last one given is kept.
    @ObservationIgnored private var rating: Task<Void, Never>?

    /// Songs dropped on Favorites: the ones in the library that are not favourites yet.
    func addToFavorites(_ ids: [String]) {
        let tracks = JSON.decode([Track].self, (try? core.tracksJson(ids: ids)) ?? "[]") ?? []
        let new = tracks.filter { !$0.favorite }.map(\.id)
        guard !new.isEmpty else {
            notify(tracks.isEmpty ? "Only songs can be added to favorites." : "Already in favorites.")
            return
        }
        rate(new, 5)
        notify(new.count == 1 ? "Added to favorites." : "Added \(new.count) songs to favorites.")
    }

    func toggleFavorite(_ tracks: [Track]) {
        let all = tracks.allSatisfy(\.favorite)
        rate(tracks.map(\.id), all ? 0 : 5)
    }

    func startRadio(_ track: Track) {
        notify("Tuning in…")
        let id = track.id
        Task {
            if let n = await ask({ try $0.radioFrom(id: id) }) { notify("Radio from “\(track.title)”: \(n) songs.") }
        }
    }

    func artistRadio(_ name: String) {
        notify("Tuning in…")
        Task {
            if let n = await ask({ try $0.artistRadio(artist: name) }) { notify("\(name) radio: \(n) songs.") }
        }
    }

    func blend(_ first: String, _ second: String) {
        notify("Tuning in…")
        Task {
            if let n = await ask({ try $0.startBlend(first: first, second: second) }) { notify("\(first) × \(second): \(n) songs.") }
        }
    }

    func addToPlaylist(_ playlist: Playlist, _ ids: [String]) {
        let id = playlist.id
        guard !playlist.readOnly else {
            notify("“\(playlist.name)” is read-only on the server.")
            return
        }
        Task {
            // Songs from another source (an Apple Music playlist takes only Apple Music's):
            // the core's sentence, and nothing is sent.
            if let line = await load({ $0.playlistRefuses(playlistId: id, songIds: ids) }) ?? nil {
                notify(line)
                return
            }
            guard let saved = await ask({ try $0.addSongsToPlaylist(id: id, ids: ids) }) else { return }
            let added = Int(saved.changed)
            playlistSaved(saved, from: id, follow: false,
                          done: added == 0 ? "Already in “\(playlist.name)”." : "Added \(count(added, "track")) to “\(playlist.name)”.")
        }
    }

    // MARK: - The big player and full screen

    func setImmersive(_ on: Bool) {
        immersive = on
        guard let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) ?? NSApp.mainWindow else { return }
        watchFullScreen(window)
        let full = window.styleMask.contains(.fullScreen)
        if on, !full {
            ownFullScreen = true
            window.toggleFullScreen(nil)
        } else if !on, full, ownFullScreen {
            // Only the full screen Needle made: one the person chose (the green button) stays.
            ownFullScreen = false
            window.toggleFullScreen(nil)
        }
    }

    @ObservationIgnored private var ownFullScreen = false
    @ObservationIgnored private var fullScreenWatch: NSObjectProtocol?

    /// Leaving full screen by hand (the green button, ⌃⌘F) ends Needle's full screen player.
    private func watchFullScreen(_ window: NSWindow) {
        guard fullScreenWatch == nil else { return }
        // Any window, checked inside: the main window can be made anew after it is closed.
        fullScreenWatch = NotificationCenter.default.addObserver(forName: NSWindow.didExitFullScreenNotification, object: nil, queue: .main) { [weak self] note in
            let main = (note.object as? NSWindow)?.identifier?.rawValue.hasPrefix("main") == true
            MainActor.assumeIsolated {
                guard let self, main else { return }
                self.ownFullScreen = false
                if self.immersive { self.immersive = false }
            }
        }
    }

    // MARK: - Folders and files

    /// Adds a music folder the listener picks, and reads it.
    func addFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = true
        panel.prompt = "Add"
        panel.message = "Add a music folder to Needle"
        guard panel.runModal() == .OK else { return }
        Bookmarks.remember(panel.urls)
        let paths = panel.urls.map(\.path)
        Task {
            _ = await ask { core in for path in paths { try core.addFolder(path: path) } }
            libraryChanged()
        }
        notify("Adding the folder…")
    }

    func rescan() {
        core.rescan()
    }

    func demo() {
        let folder = (core.dataDirectory() as NSString).appendingPathComponent("demo")
        run { try $0.addDemoLibrary(folder: folder) }
        notify("Preparing three original demo recordings…")
    }

    /// Files opened with Needle (Finder, a drop on the window): themes are added, other files
    /// a plugin opens go to it, and music plays.
    func open(_ urls: [URL]) {
        var music: [String] = []
        for url in urls {
            let ext = url.pathExtension.lowercased()
            if ext == "toml" {
                importTheme(url)
            } else if ["m3u", "m3u8"].contains(ext) {
                let path = url.path
                job { try $0.importPlaylistFile(path: path) }
            } else if let given = try? core.dropToPlugin(path: url.path) {
                notify(given)
            } else {
                music.append(url.path)
            }
        }
        guard !music.isEmpty else { return }
        // Opened songs join the library: keep the way back to them for the next start.
        Bookmarks.remember(urls.filter { music.contains($0.path) })
        Task { [music] in
            guard let n = await ask({ try $0.openFiles(paths: music) }) else { return }
            if n == 0 { notify("Needle could not open that. It may not be a music file Needle can play.") }
            else if n > 1 { notify("Playing \(n) songs.") }
            libraryChanged()
        }
    }

    func importTheme(_ url: URL) {
        Task {
            if let name = await ask({ try $0.importTheme(path: url.path) }) {
                reloadThemes()
                notify("Added the theme \(name).")
            }
        }
    }

    /// Shows a file in Finder.
    func reveal(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    // MARK: - Plugins asking

    func answer(_ question: Question, with text: String?) {
        core.answer(id: question.id, text: text, file: nil)
        self.question = nil
    }

    private func askForFile(id: UInt64, title: String, extensions: [String]) {
        let panel = NSOpenPanel()
        panel.message = title
        panel.canChooseFiles = true
        panel.canChooseDirectories = extensions.isEmpty
        if !extensions.isEmpty {
            panel.allowedContentTypes = extensions.compactMap { UTType(filenameExtension: $0.trimmingCharacters(in: CharacterSet(charactersIn: "."))) }
        }
        let chosen = panel.runModal() == .OK ? panel.url?.path : nil
        core.answer(id: id, text: nil, file: chosen)
    }

    // MARK: - The cover's colour

    private func findTint(_ path: String?) {
        // At once, as the page's colour (see `setPageTint`).
        guard let path else { coverTint = nil; return }
        Task {
            let color = await Task.detached { Covers.vivid(path) }.value
            if tintFor == path { coverTint = color }
        }
    }

    // MARK: - Welcome, What's new, and updates

    private func maybeWelcome() {
        if !settings.welcomed {
            welcome = true
            set(["whats_new_seen": version])
        } else if settings.whatsNewSeen != version {
            whatsNew = core.desktopWhatsNew().first { $0.version == version }
            set(["whats_new_seen": version])
        }
    }

    /// Sends crash reports kept from earlier runs, when that is on.
    func sendCrashReports() {
        let core = core
        Task.detached {
            // The app's own crashes too (macOS writes those): the core's reporter sees only its own.
            _ = core.collectSystemCrashes()
            _ = core.sendCrashReports()
        }
    }

    /// The App Store build: the only one in Apple's sandbox. The App Store updates it, so it
    /// has no update check of its own.
    static let fromAppStore = ProcessInfo.processInfo.environment["APP_SANDBOX_CONTAINER_ID"] != nil

    /// Once a day at most (or now, when asked), asks needle.nnx.fyi whether a newer Needle is out.
    func checkForUpdate(force: Bool) {
        guard !Store.fromAppStore else { return }
        let day = Int(Date().timeIntervalSince1970) - 86_400
        guard force || (settings.checkUpdates && settings.lastUpdateCheck < day) else { return }
        Task {
            // Asked by the person: its error shows. By itself (offline at login, say): quiet.
            let found = force ? await ask { try $0.checkMacUpdate() } : await load { try $0.checkMacUpdate() }
            reloadSettings()
            // nil: the check failed (its error, if asked, is shown); .some(nil): none newer.
            guard let found else { return }
            update = found
            if let found {
                notify(force ? "Needle \(found.version) is out. You have \(version)." : "Needle \(found.version) is out. Update it in Settings › Online services.")
            } else if force {
                notify("Needle \(version) is the latest version.")
            }
        }
    }

    func installUpdate() {
        guard let update, !Store.fromAppStore else { return }
        notify("Downloading Needle \(update.version) and checking it…")
        updating = true
        Task {
            defer { updating = false }
            if await ask({ try $0.installMacUpdate() }) != nil {
                core.shutdownDesktop()
                NSApp.terminate(nil)
            }
        }
    }

    func quit() {
        core.shutdownDesktop()
    }
}

extension MacPlayback {
    var hasSong: Bool { current != nil }
    var fraction: Double { duration > 0 ? min(1, max(0, position / duration)) : 0 }
}

/// A value handed from one thread to another, where only the newest counts.
final class Latest<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Value?

    func put(_ next: Value) {
        lock.lock()
        value = next
        lock.unlock()
    }

    /// The newest value, once.
    func take() -> Value? {
        lock.lock()
        defer { value = nil; lock.unlock() }
        return value
    }
}

/// Where the song playing is, in its own seconds: the one value that changes ten times a
/// second, kept apart from `Store` so only the views that show it (seek bars, clocks, the line
/// being sung) redraw with it.
@MainActor @Observable
final class Playhead {
    var position: Double = 0
    /// Seconds to add to `position` for the time on the lyrics' clock, and whether that time is
    /// known (DESIGN part 20).
    var lyricsShift: Double = 0
    var lyricsTimed = true
    /// Seconds of the song a second while it plays (the core's own rate: the speed), and the
    /// real seconds the output still holds (Bluetooth's delay and the like).
    @ObservationIgnored var rate: Double = 1
    @ObservationIgnored var latency: Double = 0
    /// The song as the ear hears it: less what the output still holds, which is
    /// `latency × rate` seconds of the song (at 2× twice as much).
    var heard: Double { max(0, position - latency * rate) }
    /// The time on the lyrics' clock now (the word being sung is picked with it).
    var lyricsClock: Double { heard + lyricsShift }
    /// How far ahead a line lights so it lights as it is heard: 0.15 real seconds, twice as
    /// much of the song at 2×.
    var lineLead: Double { 0.15 * rate }
}
