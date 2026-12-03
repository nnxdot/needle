import AVFoundation
import AppKit
import CoreAudio
import Network
import SwiftUI

/// Which music video's picture shows on the Mac, and its one engine (main thread). As the iPhone
/// app's (`VideoShow`): the picture plays only while the big player shows it in its Video look;
/// with the window hidden, minimised or covered, or with the big player closed, the engine stops
/// (no decoding, no request) and the sound goes on. Back in view, the picture comes back at the
/// clock's place, with its exact last frame until then (DESIGN part 13, the final rule A3).
///
/// The core is read here away from the main thread (`playback()`, the phones' record, which has
/// the picture, the other version and the switch's state): when the item changes, twice a second
/// while the big player shows an item with a video, and quickly while a switch runs. Never four
/// times a second on the main thread (the iPhone's lesson).
@MainActor @Observable
final class VideoShow {
    static let shared = VideoShow()

    struct Shown: Equatable {
        var url: String?
        var frame = false
        var width = 16
        var height = 9
        var failure: String?
        var placed = true
    }

    struct Pressed: Equatable {
        var toVideo: Bool
        var at: CFTimeInterval
        var seen: Bool
        /// The core's error sentence when it was pressed (a new one is the switch's answer).
        var errorBefore: String? = nil
    }

    private(set) var shown = Shown()
    /// This build shows pictures on this Mac ("apart" told to the core).
    private(set) var offered = false
    private(set) var pressed: Pressed?
    /// The pair (a song and its video) had the lyric line, in either version.
    private(set) var pairLine = false
    /// The pair's song had its heart (a library row): its video shows the same heart.
    private(set) var songHadHeart = false
    /// The core's playing item, as last read (away from the main thread).
    private(set) var playback: Playback?
    /// The last frame shown, kept while the picture is away (by the video's key).
    private(set) var kept: (key: String, image: NSImage)?

    @ObservationIgnored private var core: Needle?
    @ObservationIgnored private var engine: PictureEngine?
    @ObservationIgnored private var engineKey: String?
    @ObservationIgnored private var views: [PictureView] = []
    @ObservationIgnored private var foreground = true
    @ObservationIgnored private var failedURL: String?
    @ObservationIgnored private var told: String?
    @ObservationIgnored private var unheldSince: CFTimeInterval?
    @ObservationIgnored private var readied: String?
    @ObservationIgnored private(set) var playerOpen = false
    @ObservationIgnored private var openedAt: CFTimeInterval = 0
    @ObservationIgnored private var later: Task<Void, Never>?
    @ObservationIgnored private var leaving: Task<Void, Never>?
    @ObservationIgnored private var quick: Task<Void, Never>?
    @ObservationIgnored private var stills: [String: String] = [:]
    @ObservationIgnored private var stillRead: String?
    @ObservationIgnored private var largeStillRead: String?
    @ObservationIgnored private var making: String?
    @ObservationIgnored private var reading = false
    @ObservationIgnored private var lastRead: CFTimeInterval = 0
    @ObservationIgnored private var lastItem: String?
    @ObservationIgnored private var playbackSummary = ""
    /// The newest read when nothing the screens show changed (playing, loading, the place).
    @ObservationIgnored private var playbackQuiet: Playback?
    /// What the core is told for Auto (Video quality): the drawn lines, full screen, the speed.
    @ObservationIgnored private var viewLines: UInt32 = 0
    @ObservationIgnored private var viewFull = false
    @ObservationIgnored private var bytesPerSecond: UInt64 = 0

    /// The big player's opening and closing motion.
    static let motion: Double = 0.3

    // MARK: Start

    /// At start: this app shows pictures apart from the sound ("apart"), the sound of a video
    /// waits for its first frame at its start (1.5 s at most), the clock comes here, and the
    /// output's delay is told, again when the output changes.
    func start(_ store: Store) {
        let core = store.core
        self.core = core
        VideoLog.core = core
        offered = true
        Task.detached {
            core.setVideoShape(shape: "apart")
            core.setPictureHold(on: true)
            core.setClockListener(listener: VideoClock.shared)
            OutputDelay.tell(core)
            // AVFoundation's player parts are loaded once, away from the main thread, so the
            // first switch does not load them while the window moves (DESIGN part 17).
            let player = AVPlayer()
            let layer = AVPlayerLayer(player: player)
            _ = layer.isReadyForDisplay
            PictureEngine.warmContext()
        }
        OutputDelay.watch(core)
        NetworkWatch.start(core)
    }

    /// The network came back or changed, or the Mac woke (DESIGN part 18): the picture's waiting
    /// reads go at once (the same AVPlayer item, the same byte), and a picture that had given up
    /// is made again at the clock's place (its last frame or still meanwhile).
    func networkChanged() {
        engine?.networkChanged()
        if shown.failure != nil, failedURL != nil { again() }
    }

    /// A failed picture is tried again.
    func again() {
        failedURL = nil
        shown.failure = nil
        decide()
    }

    private func noDecoder() {
        offered = false
        guard let core else { return }
        Task.detached {
            core.setPictureHold(on: false)
            core.setVideoShape(shape: "none")
        }
    }

    // MARK: What plays

    /// The playing item is a video whose picture this app shows.
    func showsVideo(_ p: Playback?) -> Bool {
        guard offered, let c = p?.current else { return false }
        return c.isVideo && c.abilities?.video == true && p?.picture != nil
    }

    /// The song plays and a switch into its video is on its way.
    func intoVideo(_ p: Playback?) -> Bool {
        guard offered, let p, p.current?.isVideo != true else { return false }
        return pressed?.toVideo == true || (p.switchState != "none" && p.switchPicture != nil)
    }

    func leavingVideo(_ p: Playback?) -> Bool { pressed?.toVideo == false && p?.current?.isVideo == true }

    /// The big player's picture place shows the Video look now.
    var stageOn: Bool {
        guard let p = playback, p.current?.id == Store.shared.playback?.current || intoVideo(p) else { return false }
        return (showsVideo(p) && !leavingVideo(p)) || intoVideo(p)
    }

    /// The live frame shows (the playing video's, at the core's place).
    var live: Bool {
        playback?.current?.isVideo == true && shown.url != nil && shown.frame && shown.placed && shown.failure == nil
    }

    /// A video's key: "<source>|<video id>" (a video's own, or a song's video).
    func key(_ song: Song?) -> String? {
        guard let song, let source = song.source else { return nil }
        if song.isVideo {
            let id = song.sourceItemId.hasPrefix("video:") ? String(song.sourceItemId.dropFirst(6)) : song.sourceItemId
            return id.isEmpty ? nil : source.id + "|" + id
        }
        guard let video = Streaming.shared.catalogueSong(song.id)?.videoId, !video.isEmpty else { return nil }
        return source.id + "|" + video
    }

    /// What stands in the picture's place before the live frame: its exact last frame, else its
    /// still (the source's wide picture), else nothing (the dark backdrop; never the cover).
    enum Under { case frame(NSImage), still(String), none }

    var under: Under {
        let song = playback?.current
        if let key = key(song), let kept, kept.key == key { return .frame(kept.image) }
        if let song, !song.isVideo, playback?.otherVersion?.isVideo == true, let still = playback?.otherVersion?.still, !still.isEmpty {
            return .still(still)
        }
        // A video started directly: the core's own large still first (`MacPlayback.still`),
        // the still a list gave after it.
        if song?.isVideo == true, let still = Store.shared.playback?.still, !still.isEmpty { return .still(still) }
        if let key = key(song), let still = stills[key] { return .still(still) }
        return .none
    }

    /// The picture's shape: the frame's, else the link's, else 16:9.
    var aspect: CGFloat {
        if shown.url != nil, shown.width > 0, shown.height > 0 { return CGFloat(shown.width) / CGFloat(shown.height) }
        if let link = playback?.picture ?? playback?.switchPicture, link.width > 0, link.height > 0 { return CGFloat(link.width) / CGFloat(link.height) }
        return 16 / 9
    }

    /// Keep the wide stills of a source's videos (from Search and pages).
    func remember(_ videos: [CatalogueVideo]) {
        if stills.count > 2000 { stills.removeAll() }
        for v in videos where !v.cover.isEmpty { stills[v.source.id + "|" + v.id] = v.cover }
    }

    /// Plays a source's videos from `start` (their sound in Needle's engine, their picture here).
    func play(_ videos: [CatalogueVideo], from start: Int) {
        guard !videos.isEmpty else { return }
        remember(videos)
        let at = UInt32(min(max(0, start), videos.count - 1))
        Store.shared.run { $0.playCatalogueVideos(videos: videos, start: at) }
        readSoon()
    }

    // MARK: Following the core

    /// Each read of the store (the main thread's `mac_playback`, ten times a second at most):
    /// the core's full record is read away from the main thread only when it matters.
    func follow(_ now: MacPlayback) {
        // The core's large still: read (again) as soon as it is given or changes, so it stands
        // in the picture's place at once.
        if let still = now.still, !still.isEmpty, still != largeStillRead {
            largeStillRead = still
            Task { _ = await Covers.load(still, size: VideoStage.stillSize) }
        }
        let visible = Store.shared.mainVisible
        if visible != foreground { foreground = visible; decide() }
        // What a song and its video share in the big player's layout (P1: Song <-> Video moves no
        // part): the lyric line's room, and the song's heart.
        if hasPair {
            if PlayerLyricLine.shows, !pairLine { pairLine = true }
            if playback?.current?.isVideo == false, Store.shared.current != nil, !songHadHeart { songHadHeart = true }
        }
        let t = CACurrentMediaTime()
        let changed = now.current != lastItem
        let often = pressed != nil || (playback?.switchState ?? "none") != "none"
        // While the big player shows, twice a second for every item (off the main thread): the
        // core may learn a song's video some time after the song starts, and the Song | Video
        // switch then shows at once (before: every 5 s until a pair was known).
        if changed || often && t - lastRead > 0.06 || (playerOpen && t - lastRead > 0.5) || t - lastRead > 5 {
            lastItem = now.current
            read()
        }
    }

    private func read() {
        guard let core, !reading else { return }
        reading = true
        lastRead = CACurrentMediaTime()
        Task {
            let p = await Task.detached { core.playback() }.value
            reading = false
            followPlayback(p)
        }
    }

    /// A read soon (a press, a new item).
    func readSoon() { lastRead = 0; lastItem = nil }

    private func followPlayback(_ p: Playback) {
        // Another item that is not the other version of this one: the pair's shared layout goes.
        if p.current?.id != playback?.current?.id, !switching {
            if pairLine { pairLine = false }
            if songHadHeart { songHadHeart = false }
        }
        // Only a change of what the screens show tells them (not each read).
        let summary = [p.current?.id ?? "", p.switchState, p.picture?.url ?? "", p.switchPicture?.url ?? "",
                       // A pair that appears (a video's song too, whose `isVideo` is false).
                       "\(p.otherVersion != nil)", "\(p.otherVersion?.isVideo ?? false)", p.otherVersion?.still ?? "", "\(p.current?.abilities?.video ?? false)",
                       "\(p.current?.isVideo ?? false)"].joined(separator: "|")
        if summary != playbackSummary || playback == nil {
            playbackSummary = summary
            playback = p
        } else {
            playbackQuiet = p
        }
        Streaming.shared.playingSource = p.current?.source
        // The other version's still is read as soon as the pair is known (as on Windows), so it
        // stands in the picture's place at the press itself, not after a download.
        if let still = p.otherVersion?.still, !still.isEmpty, still != stillRead {
            stillRead = still
            Task { _ = await Covers.load(still, size: VideoStage.stillSize) }
        }
        followPress(p)
        readyOther(p)
        decide()
    }

    /// A change of the clock, at once (play, pause, seek, rate, a stall, a new item).
    func clockChanged(_ c: PlaybackClock) {
        engine?.follow(c)
        readSoon()
    }

    /// The big player opened or closed.
    func playerShown(_ on: Bool) {
        guard on != playerOpen else { return }
        playerOpen = on
        if on { openedAt = CACurrentMediaTime(); readSoon() }
        decide()
    }

    /// Get the other version ready once for each playing item, after 1 s of play while the big
    /// player shows it (links only; the core asks at most once).
    private func readyOther(_ p: Playback) {
        guard offered, playerOpen, let c = p.current, p.otherVersion != nil, p.playing, !p.loading,
              Store.shared.playhead.position > 1, readied != c.id else { return }
        readied = c.id
        core?.readyOtherVersion()
    }

    // MARK: The switch

    /// The side Song | Video shows lit: the pressed one, else the version that plays.
    var lit: Bool {
        if let pressed { return pressed.toVideo }
        if let p = playback, p.switchState != "none" { return p.current?.isVideo != true }
        return playback?.current?.isVideo == true
    }

    /// The other version gets ready (the quiet breathing dot).
    var busy: Bool { pressed != nil && playback?.switchState != "blending" }

    /// A switch between the song and its video runs (pressed, or the core on its way).
    var switching: Bool { pressed != nil || (playback?.switchState ?? "none") != "none" }

    /// A music video plays (its lyrics are its song's: they are timed on the song).
    var playingVideo: Bool { playback?.current?.isVideo == true }

    /// A song and its video keep one room for the lyric line under the title: when either
    /// version had the line, both keep it (P1).
    var keepsLyricRoom: Bool { hasPair && pairLine }

    /// The playing item has both versions (or a switch runs).
    var hasPair: Bool {
        guard offered, let p = playback, p.current?.id == Store.shared.playback?.current else { return false }
        return p.otherVersion != nil || p.switchState != "none" || pressed != nil
    }

    /// A press on Song | Video: the side moves at once; a press while a switch is on its way turns
    /// it round. The place after it is the core's.
    func press(toVideo: Bool) {
        guard let core else { return }
        let p = playback
        let now = CACurrentMediaTime()
        if pressed != nil || (p?.switchState ?? "none") != "none" {
            pressed = Pressed(toVideo: !lit, at: now, seen: (p?.switchState ?? "none") != "none", errorBefore: p?.error)
        } else {
            guard toVideo != lit else { return }
            pressed = Pressed(toVideo: toVideo, at: now, seen: false, errorBefore: p?.error)
        }
        Task.detached { core.switchVersion() }
        quick?.cancel()
        quick = Task { [weak self] in
            for _ in 0..<100 {
                try? await Task.sleep(for: .milliseconds(80))
                guard let self, self.pressed != nil, !Task.isCancelled else { return }
                self.read()
            }
        }
    }

    private func followPress(_ p: Playback) {
        guard var press = pressed else { return }
        // A refused switch (DESIGN part 21: "The song ends before this place. The video plays
        // on."): the sentence shows as the other switch errors do (the core's `error`, the
        // message line), and the chip goes back at once to the version that plays.
        if let error = p.error, error != press.errorBefore, p.switchState == "none" {
            pressed = nil
            return
        }
        let state = p.switchState
        if state != "none" {
            if !press.seen { press.seen = true; pressed = press }
        } else if press.seen || (p.current?.isVideo == true) == press.toVideo {
            pressed = nil
        } else if CACurrentMediaTime() - press.at > 2 {
            pressed = nil
        }
    }

    // MARK: The engine

    func attach(_ view: PictureView) {
        views.removeAll { $0 === view }
        views.append(view)
        engine.map { view.show($0.player) }
        leaving?.cancel()
        leaving = nil
        decide()
    }

    func detach(_ view: PictureView) {
        guard views.contains(where: { $0 === view }) else { return }
        views.removeAll { $0 === view }
        view.show(nil)
        decide()
    }

    func drawn() { engine?.drawn() }

    private func wanted(_ p: Playback?) -> (link: PictureLink, holding: Bool)? {
        guard let p else { return nil }
        let currentVideo = showsVideo(p)
        if p.switchState != "none", let link = p.switchPicture, !currentVideo { return (link, true) }
        if currentVideo, let link = p.picture { return (link, false) }
        return nil
    }

    private func decide() {
        guard offered, let core else { return }
        let p = playback
        let want = wanted(p)
        let held = foreground && !views.isEmpty
        if let running = engine {
            let same = want.map { running.urls.contains($0.link.url) } ?? false
            if same {
                // The player item is kept while this video is the playing item (P5): with no
                // place in view (the big player closed, the window hidden) it is parked, paused
                // with no corrections, and comes back at the clock's place, its frame meanwhile.
                leaving?.cancel()
                leaving = nil
                running.holding = (want?.holding ?? false) || !held
                if !held, let want {
                    let item = (p?.current?.id ?? "") + ":" + want.link.url
                    if told != item { tell(item) }
                }
                return
            } else if want == nil {
                running.holding = true
                told = nil
                letGo(after: 0.5)
                return
            } else if let want, !want.holding, let key = key(p?.current), key == engineKey {
                // The same video, another picture (Video quality, DESIGN part 19): the same
                // player, its item read anew at the sound's second; the last frame stands in.
                if let frame = running.lastFrame() {
                    Task { [weak self] in if let image = await frame.value { self?.kept = (key, image) } }
                }
                running.switchLink(want.link, core: core, screen: screenPixels)
                running.holding = !held
                shown.url = want.link.url
                return
            } else {
                stop()
                told = nil
            }
        }
        guard let want else { told = nil; unheldSince = nil; return }
        let item = (p?.current?.id ?? "") + ":" + want.link.url
        if !held {
            // No place shows this picture: its sound need not wait for it.
            let now = CACurrentMediaTime()
            if unheldSince == nil { unheldSince = now }
            if told != item, want.holding || !foreground || !playerOpen || now - (unheldSince ?? now) > 0.8 { tell(item) }
            if told != item, playerOpen { decideLater(0.85) }
            return
        }
        unheldSince = nil
        if want.holding, told != item { tell(item) }
        if failedURL == want.link.url || making == want.link.url { return }
        let since = CACurrentMediaTime() - openedAt
        if playerOpen, since < Self.motion {
            decideLater(Self.motion - since + 0.02)
            return
        }
        start(want.link, holding: want.holding, item: item, core: core, playing: p)
    }

    private func decideLater(_ seconds: Double) {
        later?.cancel()
        later = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard !Task.isCancelled else { return }
            self?.decide()
        }
    }

    private func start(_ link: PictureLink, holding: Bool, item: String, core: Needle, playing p: Playback?) {
        let key = key(p?.current) ?? (p?.current?.id ?? "")
        var events = PictureEngine.Events()
        events.firstFrame = { [weak self] _ in
            guard let self else { return }
            self.shown.frame = true
            if !holding { self.tell(item) }
        }
        events.size = { [weak self] w, h in
            guard let self, self.shown.width != w || self.shown.height != h else { return }
            self.shown.width = w
            self.shown.height = h
        }
        events.placed = { [weak self] at in
            guard let self, self.shown.placed != at else { return }
            self.shown.placed = at
        }
        events.stalled = { [weak self] in self?.core?.pictureStalled() }
        events.speed = { [weak self] bytes in
            guard let self else { return }
            self.bytesPerSecond = bytes
            self.tellView()
        }
        events.longWait = {
            // DESIGN part 18 point 5: the plain words; the picture still tries.
            Store.shared.notify(Store.noConnection)
        }
        events.failed = { [weak self] line, noDecoder in
            guard let self else { return }
            self.failedURL = link.url
            self.shown.failure = line
            self.tell(item)
            self.stop(keepFailure: true)
            Store.shared.notify(line)
            if noDecoder { self.noDecoder() }
        }
        making = link.url
        failedURL = nil
        shown = Shown(url: nil, width: link.width > 0 ? Int(link.width) : 16, height: link.height > 0 ? Int(link.height) : 9)
        if told != item, !holding { Task.detached { core.pictureState(ready: false) } }
        let screen = NSScreen.main.map { CGSize(width: $0.frame.width * $0.backingScaleFactor, height: $0.frame.height * $0.backingScaleFactor) }
            ?? CGSize(width: 1920, height: 1080)
        Task { [weak self] in
            let parts = await Task.detached(priority: .userInitiated) { PictureEngine.parts(link: link, core: core, screen: screen) }.value
            guard let self else { return }
            self.making = nil
            guard self.foreground, !self.views.isEmpty, self.engine == nil,
                  self.wanted(self.playback)?.link.url == link.url else {
                parts.loader.close()
                self.decide()
                return
            }
            let started = PictureEngine(link: link, parts: parts, events: events)
            started.holding = self.wanted(self.playback)?.holding ?? holding
            self.engine = started
            self.engineKey = key
            self.shown.url = link.url
            for view in self.views { view.show(started.player) }
            started.start(at: VideoClock.shared.heard())
        }
    }

    private func letGo(after seconds: Double) {
        guard leaving == nil else { return }
        leaving = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard let self, !Task.isCancelled else { return }
            self.leaving = nil
            self.stop()
            self.decide()
        }
    }

    /// The engine stops now: its exact last frame is kept for when the picture comes back (a
    /// paused video then shows the frame it was paused on, sharp).
    private func stop(keepFailure: Bool = false) {
        leaving?.cancel()
        leaving = nil
        guard let running = engine else { return }
        let key = engineKey
        if let frame = running.lastFrame(), let key {
            Task { [weak self] in
                if let image = await frame.value { self?.kept = (key, image) }
            }
        }
        for view in views { view.show(nil) }
        running.release()
        engine = nil
        engineKey = nil
        let failure = keepFailure ? shown.failure : nil
        shown = Shown(failure: failure)
    }

    private func tell(_ item: String) {
        told = item
        guard let core else { return }
        Task.detached { core.pictureState(ready: true) }
    }
}

// MARK: - The output's delay

/// The default output device's own delay (its latency, safety offset and buffer), told to the
/// core so the picture is shown when its sound is heard; again when the device changes.
enum OutputDelay {
    nonisolated static func tell(_ core: Needle) {
        guard let seconds = seconds(), seconds.isFinite, seconds >= 0, seconds < 1 else { return }
        core.setOutputLatency(seconds: seconds)
    }

    nonisolated static func watch(_ core: Needle) {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice,
                                                 mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, DispatchQueue.global(qos: .utility)) { _, _ in
            tell(core)
        }
    }

    nonisolated private static func seconds() -> Double? {
        var device = AudioDeviceID(0)
        var size = UInt32(MemoryLayout<AudioDeviceID>.size)
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice,
                                                 mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device) == noErr, device != 0 else { return nil }
        func frames(_ selector: AudioObjectPropertySelector) -> UInt32 {
            var value: UInt32 = 0
            var size = UInt32(MemoryLayout<UInt32>.size)
            var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioDevicePropertyScopeOutput, mElement: kAudioObjectPropertyElementMain)
            return AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value) == noErr ? value : 0
        }
        var rate: Float64 = 0
        var rateSize = UInt32(MemoryLayout<Float64>.size)
        var rateAddress = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyNominalSampleRate,
                                                     mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectGetPropertyData(device, &rateAddress, 0, nil, &rateSize, &rate) == noErr, rate > 0 else { return nil }
        let total = frames(kAudioDevicePropertyLatency) + frames(kAudioDevicePropertySafetyOffset) + frames(kAudioDevicePropertyBufferFrameSize)
        return Double(total) / rate
    }
}

// MARK: - The picture's place on screen

/// A place on screen for the picture: an `AVPlayerLayer` of the one engine's player, the whole
/// frame in its own shape (never cropped, never stretched). See-through until a frame is drawn.
final class PictureView: NSView {
    private let playerLayer = AVPlayerLayer()
    private var ready: NSKeyValueObservation?

    override init(frame: NSRect) {
        super.init(frame: frame)
        playerLayer.videoGravity = .resizeAspect
        playerLayer.backgroundColor = .clear
        // A layer-hosting view: the layer first, then `wantsLayer`.
        layer = playerLayer
        wantsLayer = true
        setAccessibilityLabel("The video's picture")
        setAccessibilityElement(true)
        ready = playerLayer.observe(\.isReadyForDisplay, options: [.new]) { layer, _ in
            guard layer.isReadyForDisplay else { return }
            DispatchQueue.main.async { MainActor.assumeIsolated { VideoShow.shared.drawn() } }
        }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func show(_ player: AVPlayer?) {
        guard playerLayer.player !== player else { return }
        playerLayer.player = player
    }
}

struct VideoLayer: NSViewRepresentable {
    func makeNSView(context: Context) -> PictureView {
        let view = PictureView()
        VideoShow.shared.attach(view)
        return view
    }

    func updateNSView(_ view: PictureView, context: Context) {}

    static func dismantleNSView(_ view: PictureView, coordinator: ()) {
        VideoShow.shared.detach(view)
    }
}

// MARK: - Video glow

extension VideoShow {
    /// Settings › Appearance › Video glow (the app's own setting, on at the start).
    nonisolated static let glowKey = "video-glow"

    /// A small, soft copy of the frame shown now (nil with no live picture).
    func glowFrame() -> Task<CGImage?, Never>? {
        guard live else { return nil }
        return engine?.glowFrame()
    }
}

/// Video glow (P4, as on Windows): the playing video, far out of focus and 1.6 times larger
/// than the player, centred, behind its parts. Made from small frames (about 48 points wide)
/// away from the main thread, about ten a second, each blending over the last in 160 ms (as on
/// Windows): it follows the picture, and no slow build-up shows. Its first frame comes in once,
/// short. With Reduce motion it stays still on one frame.
///
/// Its size is the player's (a GeometryReader), never the picture's: filled to its own shape,
/// the picture was wider or taller than the window and made the player's whole layout taller
/// than the screen (the title and the controls fell under its foot in full screen).
struct VideoGlow: View {
    private var store: Store { .shared }
    @AppStorage(VideoShow.glowKey) private var on = true
    @State private var frames: [GlowFrame] = []
    @State private var count = 0

    var body: some View {
        if on {
            GeometryReader { geo in
                ZStack {
                    ForEach(frames, id: \.id) { frame in
                        Image(decorative: frame.image, scale: 1)
                            .resizable()
                            .interpolation(.high)
                            .aspectRatio(contentMode: .fill)
                            .frame(width: geo.size.width * 1.6, height: geo.size.height * 1.6)
                            .blur(radius: 40, opaque: true)
                            .transition(.opacity)
                    }
                }
                .frame(width: geo.size.width, height: geo.size.height)
            }
            .opacity(0.55)
            .clipped()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
            .task(id: store.playback?.current) {
                frames = []
                while !Task.isCancelled {
                    if let next = await VideoShow.shared.glowFrame()?.value {
                        count += 1
                        let id = count
                        withAnimation(store.motion ? .easeOut(duration: 0.16) : nil) {
                            frames.append(GlowFrame(id: id, image: next))
                            if frames.count > 2 { frames.removeFirst(frames.count - 2) }
                        }
                        if !store.motion { break }
                    }
                    try? await Task.sleep(for: .milliseconds(frames.isEmpty ? 150 : 100))
                }
            }
        }
    }
}

private struct GlowFrame: Identifiable {
    let id: Int
    let image: CGImage
}

// MARK: - The network (DESIGN part 18)

/// Watches the Mac's network and its sleep: when the path comes back or changes (Wi-Fi to
/// another network, a VPN on or off, a cable) and when the Mac wakes, the picture's reads are
/// tried again at once. The sound side is the core's: when the core names its call for "the
/// network is back / changed", it is the one line marked below.
@MainActor
enum NetworkWatch {
    private static let monitor = NWPathMonitor()
    private static var last: String?
    /// The path is a hotspot, a phone's connection, or Low Data Mode (as `Store` tells the core).
    private static var metered = false

    static func start(_ core: Needle) {
        monitor.pathUpdateHandler = { path in
            // What the path is: up or not, and through which interfaces.
            let now = path.status == .satisfied ? "up " + path.availableInterfaces.map(\.name).joined(separator: ",") : "down"
            let expensive = path.isExpensive || path.isConstrained
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    metered = expensive
                    let before = last
                    last = now
                    // Back, or a different way out: tell the reads (not the first look at start).
                    guard let before, before != now, now.hasPrefix("up") else { return }
                    changed(core)
                }
            }
        }
        monitor.start(queue: DispatchQueue(label: "needle.network.watch", qos: .utility))
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { changed(core) }
        }
    }

    private static func changed(_ core: Needle) {
        VideoLog.note("network back or changed (or the Mac woke)")
        VideoShow.shared.networkChanged()
        // The sound: `set_metered` is the core's "the network changed / is back"; it retries the
        // sound at once. (`Store` tells it at every path change too; here also at wake.)
        let on = metered
        Task.detached { core.setMetered(on: on) }
    }
}

// MARK: - Video quality (DESIGN part 19)

extension VideoShow {
    /// The screen's size in pixels, for the picture's largest useful size.
    var screenPixels: CGSize {
        NSScreen.main.map { CGSize(width: $0.frame.width * $0.backingScaleFactor, height: $0.frame.height * $0.backingScaleFactor) }
            ?? CGSize(width: 1920, height: 1080)
    }

    /// The picture as it is drawn (its shorter side in points, and the screen's scale), and
    /// whether the player is full screen: the core is told in pixels, when one of them changes.
    func view(points: CGFloat, scale: CGFloat, full: Bool) {
        let lines = UInt32(max(0, (points * scale).rounded()))
        guard lines != viewLines || full != viewFull else { return }
        viewLines = lines
        viewFull = full
        tellView()
    }

    func tellView() {
        guard viewLines > 0 else { return }
        core?.pictureView(lines: viewLines, fullScreen: viewFull, bytesPerSecond: bytesPerSecond)
    }
}
