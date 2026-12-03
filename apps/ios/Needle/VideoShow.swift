import AVFoundation
import StoreKit
import SwiftUI
import UIKit

/// Which music video's picture shows, and its one engine (main thread). The picture plays only
/// while a screen in front holds a place for it (the full player's Video look, full screen): in
/// the background, with the screen locked, or with only the mini player in view, the engine is
/// stopped (no decoding, no request) and the sound goes on. Back in front, the picture comes back
/// at the clock's place, with its last frame (or its still, or the cover) until then.
///
/// DESIGN part 17 (fast feel): the engine starts only after the full player's opening motion,
/// and stops only after its closing motion; during the motion the last frame or the still shows.
/// At a press on Song | Video the cover gives way to the video's still at once; the live frame
/// takes the still's place with no flash once it is at the core's place.
@MainActor @Observable
final class VideoShow {
    static let shared = VideoShow()

    /// What the screens show of the picture now.
    struct Shown: Equatable {
        /// The link the picture is read from (nil: no engine).
        var url: String?
        /// A frame is drawn.
        var frame = false
        var width = 16
        var height = 9
        /// Why it cannot show (the sound plays on), for this item's link.
        var failure: String?
        /// The picture has waited for the network past the long limit (DESIGN part 18, point 5):
        /// the frame or the still stays, and it still tries.
        var note: String?
        /// The frame drawn is at the clock's place (not an old place before a seek is ready).
        var placed = true
        var firstFrameMs = 0
    }

    /// A press on Song | Video, until the core's switch is done, turned round, or failed.
    struct Pressed: Equatable {
        var toVideo: Bool
        var at: CFTimeInterval
        var seen: Bool
        /// The core's line before the press: a new one with no switch is a refusal.
        var errorBefore: String? = nil
    }

    private(set) var shown = Shown()
    /// This build shows pictures on this device ("apart" told to the core).
    private(set) var offered = false
    private(set) var pressed: Pressed?
    /// The video the listener chose another look for (its id): the Video look comes back for the
    /// next video.
    var optedOut: String?
    /// Full screen shows the playing video's picture.
    var fullScreen = false { didSet { if fullScreen != oldValue { viewChanged() } } }
    /// The upright phone's immersive Video look shows the normal view (a tap), not the picture
    /// behind the whole player: holds while the app runs; a new start begins filled (P6, P7).
    var wholeVideo = false
    /// A short dark veil for the change with Reduce motion (a fade, not a move).
    private(set) var veil = false

    /// A tap on the picture (P7): the normal view, or filled again. With Reduce motion a short
    /// fade over it. The core hears the new drawn size once the change is done.
    func toggleWhole(reduce: Bool) {
        if reduce {
            withAnimation(.easeOut(duration: 0.12)) { veil = true }
            Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(130))
                guard let self else { return }
                var now = Transaction()
                now.disablesAnimations = true
                withTransaction(now) { self.wholeVideo.toggle() }
                withAnimation(.easeOut(duration: 0.12)) { self.veil = false }
            }
        } else {
            wholeVideo.toggle()
        }
        Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(320))
            self?.viewChanged()
        }
    }
    /// Full screen was opened by the phone turning on its side (it closes when it stands again).
    @ObservationIgnored var fullBySide = false
    /// The video whose full screen the listener closed while the phone lay on its side.
    @ObservationIgnored var sideClosed: String?
    /// The last frame shown, kept while the picture is away (by the video's key).
    private(set) var kept: (key: String, image: UIImage)?

    @ObservationIgnored private weak var store: Store?
    @ObservationIgnored private var core: Needle?
    @ObservationIgnored private var engine: PictureEngine?
    @ObservationIgnored private var engineKey: String?
    /// The places on screen for the picture.
    @ObservationIgnored private var views: [PictureView] = []
    @ObservationIgnored private var foreground = true
    @ObservationIgnored private var playback: Playback?
    @ObservationIgnored private var failedURL: String?
    /// The item whose picture the core was told is ready (or will not show).
    @ObservationIgnored private var told: String?
    @ObservationIgnored private var unheldSince: CFTimeInterval?
    @ObservationIgnored private var readied: String?
    /// The full player shows, and since when (its opening motion).
    @ObservationIgnored private(set) var playerOpen = false
    @ObservationIgnored private var openedAt: CFTimeInterval = 0
    @ObservationIgnored private var later: Task<Void, Never>?
    @ObservationIgnored private var leaving: Task<Void, Never>?
    @ObservationIgnored private var quick: Task<Void, Never>?
    /// Each video's wide still, as its source gave it ("<source>|<video id>").
    @ObservationIgnored private var stills: [String: String] = [:]
    @ObservationIgnored private var prefetched: Set<String> = []

    /// The opening and closing motion of the full player (its zoom).
    static let motion: Double = 0.45
    /// The fade at a switch: 0.25 s; none with Reduce motion.
    static func fade(_ reduce: Bool) -> Animation? { reduce ? nil : .easeInOut(duration: 0.25) }

    // MARK: Start

    /// At start: this app shows pictures apart from the sound ("apart"), the sound of a video
    /// waits for its first frame at its start (1.5 s at most), the clock comes here, and the
    /// output's delay (the route's, AirPods' and AirPlay's too) is told, again on each change.
    func start(_ store: Store) {
        self.store = store
        let core = store.core
        self.core = core
        VideoLog.core = core
        offered = true
        // "Video glow" is on at the start; a listener who turned it off keeps that.
        UserDefaults.standard.register(defaults: [Self.glowKey: true])
        checkFactsAllowed()
        Task.detached {
            core.setVideoShape(shape: "apart")
            core.setPictureHold(on: true)
            core.setClockListener(listener: VideoClock.shared)
            Self.tellLatency(core)
        }
        NotificationCenter.default.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil) { _ in
            Task.detached { Self.tellLatency(core) }
        }
        // The picture stops in the background and with the screen locked: told by the system
        // itself too, not only by the window's scene.
        NotificationCenter.default.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { VideoShow.shared.foreground(false) }
        }
        NotificationCenter.default.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated { VideoShow.shared.foreground(true) }
        }
        // AVFoundation's player parts are loaded once, away from the main thread, so the first
        // switch does not load them while the screen moves (DESIGN part 17).
        Task.detached(priority: .utility) {
            let player = AVPlayer()
            let layer = AVPlayerLayer(player: player)
            let output = AVPlayerItemVideoOutput(pixelBufferAttributes: nil)
            let item = AVPlayerItem(asset: AVURLAsset(url: URL(string: "\(PictureLoader.scheme)://warm/up.mp4")!))
            item.add(output)
            _ = (layer.isReadyForDisplay, item.status)
            PictureEngine.warmContext()
        }
    }

    /// The route's own delay after Needle's output: the system's buffer and the device's delay.
    nonisolated private static func tellLatency(_ core: Needle) {
        let session = AVAudioSession.sharedInstance()
        let seconds = session.outputLatency + session.ioBufferDuration
        guard seconds.isFinite, seconds >= 0, seconds < 1 else { return }
        core.setOutputLatency(seconds: seconds)
        VideoLog.note(String(format: "output latency %.3f s", seconds))
    }

    /// The picture could not be shown on this device at all: videos rest here.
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

    /// The song plays and a switch into its video is on its way (pressed, or getting ready).
    func intoVideo(_ p: Playback?) -> Bool {
        guard offered, let p, p.current?.isVideo != true else { return false }
        return pressed?.toVideo == true || (p.switchState != "none" && p.switchPicture != nil)
    }

    /// The video plays and the listener pressed Song: the picture gives way to the cover at once.
    func leavingVideo(_ p: Playback?) -> Bool { pressed?.toVideo == false && p?.current?.isVideo == true }

    /// The player's place for the picture shows the Video look (the picture, its still).
    func stageOn(_ p: Playback?) -> Bool {
        (showsVideo(p) && !leavingVideo(p) && optedOut != p?.current?.id) || intoVideo(p)
    }

    /// The live frame shows (the playing video's, at the core's place).
    func live(_ p: Playback?) -> Bool {
        p?.current?.isVideo == true && shown.url != nil && shown.frame && shown.placed && shown.failure == nil
    }

    /// A video's key: "<source>|<video id>" (a video's own, or a song's video).
    func key(_ song: Song?) -> String? {
        guard let song, let source = song.source else { return nil }
        if song.isVideo {
            let id = song.sourceItemId.hasPrefix("video:") ? String(song.sourceItemId.dropFirst(6)) : song.sourceItemId
            return id.isEmpty ? nil : source.id + "|" + id
        }
        guard let video = store?.streaming.catalogueSong(song.id)?.videoId, !video.isEmpty else { return nil }
        return source.id + "|" + video
    }

    /// What stands in the picture's place before the live frame: its last frame, else its still
    /// (the source's wide picture), else nothing known (the cover stays).
    enum Under { case frame(UIImage), still(String), none }

    func under(_ song: Song?) -> Under {
        let key = key(song)
        if let key, let kept, kept.key == key { return .frame(kept.image) }
        // The core's own still of the video a song switches to (`other_version.still`), known
        // before the press.
        if let song, !song.isVideo, song.id == playback?.current?.id, playback?.otherVersion?.isVideo == true,
           let still = playback?.otherVersion?.still, !still.isEmpty {
            return .still(still)
        }
        if let key, let still = stills[key] { return .still(still) }
        return .none
    }

    /// The picture's shape before its first frame: the frame's, else the link's, else 16:9.
    func aspect(_ p: Playback?) -> CGFloat {
        if shown.url != nil, shown.width > 0, shown.height > 0 { return CGFloat(shown.width) / CGFloat(shown.height) }
        if let link = p?.picture ?? p?.switchPicture, link.width > 0, link.height > 0 { return CGFloat(link.width) / CGFloat(link.height) }
        return 16 / 9
    }

    // MARK: Video facts (Debug and TestFlight test builds only: PORT-1123 P5)

    /// The last start's first frame (ms) and the last switch's press to the live frame (ms).
    @ObservationIgnored private var lastFirstFrame: Int?
    @ObservationIgnored private var lastSwitchLive: Int?
    @ObservationIgnored private var pressAt: CFTimeInterval?
    /// A long press on "Video" may copy the facts: a Debug build, or a TestFlight one.
    @ObservationIgnored private(set) var factsAllowed = false

    private func checkFactsAllowed() {
        #if DEBUG
        factsAllowed = true
        #else
        Task { [weak self] in
            // TestFlight (and Xcode) builds: StoreKit says "sandbox"; an App Store one "production".
            if let result = try? await AppTransaction.shared, case .verified(let t) = result {
                self?.factsAllowed = t.environment != .production
            }
        }
        #endif
    }

    private func noteLive() {
        guard let at = pressAt, live(playback) else { return }
        lastSwitchLive = Int((CACurrentMediaTime() - at) * 1000)
        pressAt = nil
    }

    /// The short text a long press copies.
    func factsText() -> String {
        let link = playback?.picture ?? playback?.switchPicture
        var lines = ["Needle video facts"]
        lines.append("size \(shown.width)x\(shown.height), \(link.map { String(format: "%.0f", $0.fps) } ?? "?") fps")
        if let facts = engine?.facts() {
            lines.append("frames dropped \(facts.dropped)")
            lines.append("last minute: \(facts.seeks) corrections by seek, \(facts.rates) by rate")
            let now = engine.map { Int(($0.itemTime - VideoClock.shared.heard()) * 1000) } ?? 0
            lines.append("picture vs clock now \(now) ms, worst \(facts.worstMs) ms")
        } else {
            lines.append("no picture engine now")
        }
        lines.append("first frame: last start \(lastFirstFrame.map { "\($0) ms" } ?? "not yet"), last switch \(lastSwitchLive.map { "\($0) ms" } ?? "not yet")")
        // The core's facts of the last 40 plugin calls and the last switch (wait-free).
        if let core {
            lines.append("Plugin calls:")
            lines.append(core.pluginCallFacts())
        }
        return lines.joined(separator: "\n")
    }

    func copyFacts() {
        guard factsAllowed else { return }
        UIPasteboard.general.string = factsText()
        store?.message = "Video facts copied"
    }

    /// "Video glow" (Settings › Appearance › The player; on at the start): a soft, slow, blurred copy of the
    /// playing video behind the player, from small frames made away from the main thread.
    static let glowKey = "videoGlow"
    private(set) var glow: UIImage?
    @ObservationIgnored private var glowTimer: Timer?

    private func followGlow() {
        let on = UserDefaults.standard.bool(forKey: Self.glowKey) && engine != nil && playerOpen && foreground
        if !on {
            glowTimer?.invalidate()
            glowTimer = nil
            if glow != nil, engine == nil || !UserDefaults.standard.bool(forKey: Self.glowKey) { glow = nil }
            return
        }
        guard glowTimer == nil else { return }
        let timer = Timer(timeInterval: 0.8, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.takeGlow() } }
        timer.tolerance = 0.2
        RunLoop.main.add(timer, forMode: .common)
        glowTimer = timer
        takeGlow()
    }

    private func takeGlow() {
        guard let frame = engine?.smallFrame() else { return }
        Task { [weak self] in
            guard let image = await frame.value, let self else { return }
            withAnimation(.easeInOut(duration: 0.8)) { self.glow = image }
        }
    }

    /// Keep the wide stills of a source's videos (from Search and pages).
    func remember(_ videos: [CatalogueVideo]) {
        if stills.count > 2000 { stills.removeAll() }
        for v in videos where !v.cover.isEmpty { stills[v.source.id + "|" + v.id] = v.cover }
    }

    /// Plays a source's videos from `start` (their sound in Needle's engine, their picture here).
    func play(_ videos: [CatalogueVideo], from start: Int) {
        guard let store, !videos.isEmpty else { return }
        remember(videos)
        let at = UInt32(min(max(0, start), videos.count - 1))
        store.activateAudio()
        store.run { $0.playCatalogueVideos(videos: videos, start: at) }
        store.played()
    }

    // MARK: Following the core

    /// Each new state of the player (the store's reads).
    func follow(_ p: Playback?) {
        playback = p
        followGlow()
        followPress(p)
        readyOther(p)
        prefetchStill(p)
        decide()
    }

    /// A change of the clock, at once (play, pause, seek, rate, a stall, a new item).
    func clockChanged(_ c: PlaybackClock) {
        engine?.follow(c)
        // Paused (also after a seek while paused): the exact frame shown is kept, so it comes
        // back sharp after the engine rests, after Song and back, after the player closes.
        if !c.playing, engine != nil {
            pausedKeep?.cancel()
            pausedKeep = Task { [weak self] in
                try? await Task.sleep(for: .milliseconds(700))
                guard let self, !Task.isCancelled, !VideoClock.shared.clock.playing else { return }
                self.keepFrame()
            }
        }
        // A new item (the switch's end) shows at once, not at the next read.
        store?.tickSoon()
    }

    func foreground(_ on: Bool) {
        guard foreground != on else { return }
        foreground = on
        VideoLog.note((on ? "in front" : "in the background") + " (picture requests so far \(PictureCount.now.requests))")
        decide()
    }

    func playerShown(_ on: Bool) {
        playerOpen = on
        if on { openedAt = CACurrentMediaTime() }
        decide()
    }

    /// Get the other version ready once for each playing item, after 1 s of play while the full
    /// player shows it (links only; the core asks at most once).
    private func readyOther(_ p: Playback?) {
        guard offered, playerOpen, let p, let c = p.current, p.otherVersion != nil, p.playing, !p.loading,
              (store?.position ?? 0) > 1, readied != c.id else { return }
        readied = c.id
        core?.readyOtherVersion()
        VideoLog.note("ready the other version of \(c.id)")
    }

    /// The still of the playing item's video is loaded while the player shows it, so a press
    /// shows it at once.
    private func prefetchStill(_ p: Playback?) {
        guard playerOpen, p?.otherVersion?.isVideo == true || p?.current?.isVideo == true,
              case .still(let link) = under(p?.current), !prefetched.contains(link) else {
            // Video → Song: the song's cover is the still (`other_version.still`).
            if playerOpen, p?.current?.isVideo == true, p?.otherVersion?.isVideo == false,
               let cover = p?.otherVersion?.still, !cover.isEmpty, !prefetched.contains(cover) {
                prefetched.insert(cover)
                Task { _ = await Covers.load(cover, size: 1000) }
            }
            return
        }
        prefetched.insert(link)
        Task { _ = await Covers.load(link, size: Self.stillSize) }
    }

    static let stillSize = 1280

    /// DESIGN part 18, point 5: the words after the long limit.
    static let noConnection = "No connection. Needle tries again when it is back."

    /// The line over the picture: why it cannot show, or that it waits for the network.
    var line: String? { shown.failure ?? shown.note }

    // MARK: The switch

    /// The side Song | Video shows lit: the pressed one, else the version that plays.
    func lit(_ p: Playback?) -> Bool {
        if let pressed { return pressed.toVideo }
        // A switch the core is on (also after a press's own time is over): the side it goes to.
        if let p, p.switchState != "none" { return p.current?.isVideo != true }
        return p?.current?.isVideo == true
    }

    /// The other version gets ready (a small quiet mark on the side pressed).
    func busy(_ p: Playback?) -> Bool { pressed != nil && p?.switchState != "blending" }

    /// A press on Song | Video: the side moves at once; a press while a switch is on its way
    /// turns it round.
    func press(toVideo: Bool) {
        guard let core else { return }
        let p = playback
        let now = CACurrentMediaTime()
        if pressed != nil || (p?.switchState ?? "none") != "none" {
            pressed = Pressed(toVideo: !lit(p), at: now, seen: (p?.switchState ?? "none") != "none", errorBefore: p?.error)
        } else {
            guard toVideo != lit(p) else { return }
            pressed = Pressed(toVideo: toVideo, at: now, seen: false, errorBefore: p?.error)
        }
        VideoLog.note("switch pressed: to \(pressed?.toVideo == true ? "video" : "song") (state \(p?.switchState ?? "none"))")
        pressAt = pressed?.toVideo == true ? now : nil
        #if DEBUG
        VideoTimes.shared.pressed(toVideo: pressed?.toVideo == true)
        #endif
        Task.detached { core.switchVersion() }
        // Quick reads while the switch goes on, so each step shows at once.
        quick?.cancel()
        quick = Task { [weak self] in
            for _ in 0..<100 {
                try? await Task.sleep(for: .milliseconds(60))
                guard let self, self.pressed != nil, !Task.isCancelled else { return }
                self.store?.tickSoon()
            }
        }
    }

    private func followPress(_ p: Playback?) {
        guard var press = pressed else { return }
        let state = p?.switchState ?? "none"
        if state != "none" {
            if !press.seen { press.seen = true; pressed = press }
        } else if press.seen || (p?.current?.isVideo == true) == press.toVideo {
            pressed = nil
        } else if let error = p?.error, error != press.errorBefore {
            // Refused (DESIGN part 21: "The song ends before this place. The video plays on."):
            // the chip shows what plays at once; the sentence shows as the app's message.
            pressed = nil
        } else if CACurrentMediaTime() - press.at > 2 {
            // The core changed it at once (paused) or never began.
            pressed = nil
        }
        #if DEBUG
        VideoTimes.shared.follow(p)
        #endif
    }

    // MARK: The engine

    func attach(_ view: PictureView) {
        views.removeAll { $0 === view }
        views.append(view)
        engine.map { view.show($0.player) }
        leaving?.cancel()
        leaving = nil
        decide()
        viewChanged()
    }

    func detach(_ view: PictureView) {
        guard views.contains(where: { $0 === view }) else { return }
        views.removeAll { $0 === view }
        view.show(nil)
        decide()
        viewChanged()
    }

    /// A view's layer drew a frame of the engine's player.
    func drawn() { engine?.drawn() }

    /// The link the screen wants now: a switch's video (held at its first frame while the song
    /// still plays), or the playing video's own.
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
            // The picture's link changed while it played (a fresh one): the same engine.
            var same = want.map { running.urls.contains($0.link.url) } ?? false
            // Another link from the core for the same video, the same size (after a network
            // change, DESIGN part 18): the same engine reads from it; the player stays.
            if !same, foreground, let want, let k = key(p?.current), k == engineKey {
                if want.link.width == running.linkSize.width, want.link.height == running.linkSize.height {
                    running.adopt(want.link)
                } else if running.swapping != want.link.url {
                    // Another quality of the same video (DESIGN part 19): another file in the
                    // same player and layers, at the sound's second; the last frame stands in.
                    keepFrame()
                    running.swap(to: want.link, core: core, screen: Self.screenSize)
                }
                same = true
            }
            if !foreground {
                // The background, the screen locked: no decoding, no request, at once.
                stop()
                told = nil
            } else if same, held {
                leaving?.cancel()
                leaving = nil
                running.parked = false
                running.holding = want?.holding ?? false
                return
            } else if same {
                // No screen holds it (the player closes, only the mini player shows): the engine
                // and its item are kept, paused, while the video plays and the app is in front,
                // so the player opens again at once (PORT-1123 P5). Freed in the background and
                // when the item changes.
                if !running.parked {
                    keepFrame()
                    running.parked = true
                }
                return
            } else if want == nil {
                // Back to the song: the last frame stays while the screen fades to the cover,
                // then the engine goes.
                running.holding = true
                told = nil
                letGo(after: 0.5)
                return
            } else {
                // Another video's picture.
                stop()
                told = nil
            }
        }
        guard let want else { told = nil; unheldSince = nil; return }
        let item = (p?.current?.id ?? "") + ":" + want.link.url
        if !held {
            // No screen shows this picture: its sound need not wait for it (after a short grace
            // while the player opens on it).
            let now = CACurrentMediaTime()
            if unheldSince == nil { unheldSince = now }
            if told != item, want.holding || !foreground || !playerOpen || now - (unheldSince ?? now) > 0.8 { tell(item) }
            if told != item, playerOpen { decideLater(0.85) }
            return
        }
        unheldSince = nil
        // A switch into a video never holds its sound back for the first frame: the still shows
        // meanwhile (DESIGN part 17).
        if want.holding, told != item { tell(item) }
        if failedURL == want.link.url || making == want.link.url { return }
        // The player's opening motion first: the still or the last frame meanwhile.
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
        events.firstFrame = { [weak self] ms in
            guard let self else { return }
            self.shown.frame = true
            self.shown.firstFrameMs = ms
            if !holding { self.lastFirstFrame = ms }
            self.noteLive()
            if !holding { self.tell(item) }
            #if DEBUG
            VideoTimes.shared.firstFrame(ms)
            #endif
        }
        events.size = { [weak self] w, h in
            guard let self, self.shown.width != w || self.shown.height != h else { return }
            self.shown.width = w
            self.shown.height = h
            self.viewChanged()
        }
        events.placed = { [weak self] at in
            guard let self, self.shown.placed != at else { return }
            self.shown.placed = at
            if at { self.noteLive() }
            #if DEBUG
            if at { VideoTimes.shared.placed() }
            #endif
        }
        events.network = { [weak self] state in
            guard let self else { return }
            let note = state == .long ? Self.noConnection : nil
            if self.shown.note != note { self.shown.note = note }
        }
        events.stalled = { [weak self] in
            guard let core = self?.core else { return }
            core.pictureStalled()
        }
        events.speed = { [weak self] bytes in
            guard let self else { return }
            self.speed = bytes
            self.viewChanged()
        }
        events.restart = { [weak self] in
            guard let self else { return }
            VideoLog.note("picture starts again (another file behind the link)")
            self.stop()
            self.decide()
        }
        events.failed = { [weak self] line, noDecoder in
            guard let self else { return }
            VideoLog.note("failed: \(line)")
            self.failedURL = link.url
            self.shown.failure = line
            self.tell(item)
            self.stop(keepFailure: true)
            if noDecoder { self.noDecoder() }
        }
        // The player's parts are made away from the main thread; until then the still (or the
        // last frame) shows, and nothing else starts another engine.
        making = link.url
        failedURL = nil
        shown = Shown(url: nil, width: link.width > 0 ? Int(link.width) : 16, height: link.height > 0 ? Int(link.height) : 9)
        if told != item, !holding { Task.detached { core.pictureState(ready: false) } }
        let screen = Self.screenSize
        let asked = CACurrentMediaTime()
        Task { [weak self] in
            let parts = await Task.detached(priority: .userInitiated) { PictureEngine.parts(link: link, core: core, screen: screen) }.value
            guard let self else { return }
            self.making = nil
            // Still wanted, by a screen in front?
            guard self.foreground, !self.views.isEmpty, self.engine == nil,
                  self.wanted(self.playback)?.link.url == link.url else {
                parts.loader.close()
                self.decide()
                return
            }
            let made = CACurrentMediaTime()
            let started = PictureEngine(link: link, parts: parts, events: events)
            started.holding = self.wanted(self.playback)?.holding ?? holding
            self.engine = started
            self.engineKey = key
            self.shown.url = link.url
            for view in self.views { view.show(started.player) }
            self.toldView = nil
            self.viewChanged()
            VideoLog.note("engine start (\(holding ? "held for a switch" : "playing"))")
            started.start(at: VideoClock.shared.heard())
            VideoLog.note(String(format: "engine made in %.0f ms away from the main thread, %.1f ms on it",
                                 (made - asked) * 1000, (CACurrentMediaTime() - made) * 1000))
        }
    }

    /// The picture whose engine is being made (away from the main thread).
    @ObservationIgnored private var making: String?

    static var screenSize: CGSize {
        (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.screen.nativeBounds.size ?? CGSize(width: 1920, height: 1080)
    }

    // MARK: What Auto needs from this device (DESIGN part 19)

    /// The reader's measured speed, bytes a second (0 before a measure).
    @ObservationIgnored private var speed: UInt64 = 0
    @ObservationIgnored private var toldView: (lines: UInt32, full: Bool, speed: UInt64)?

    /// The picture's place, its size, full screen or the speed changed: the core hears the lines
    /// the picture is drawn with (pixels, the shorter side, the largest place showing it), full
    /// screen or not, and the speed; again only when one changes (the lines by more than 4 %).
    func viewChanged() {
        guard let core, engine != nil else { return }
        let aspect = CGFloat(max(1, shown.width)) / CGFloat(max(1, shown.height))
        let lines = views.map { $0.drawnLines(aspect: aspect) }.max() ?? 0
        guard lines > 0 else { return }
        if let told = toldView, told.full == fullScreen, told.speed == speed,
           abs(Double(lines) - Double(told.lines)) <= Double(told.lines) * 0.04 { return }
        toldView = (lines, fullScreen, speed)
        let full = fullScreen, bytes = speed
        core.pictureView(lines: lines, fullScreen: full, bytesPerSecond: bytes)
    }

    /// The engine goes after `seconds` unless a screen holds it again.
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

    @ObservationIgnored private var pausedKeep: Task<Void, Never>?

    /// The frame the engine shows now, kept (made into a picture away from the main thread).
    private func keepFrame() {
        guard let running = engine, let key = engineKey, let frame = running.lastFrame() else { return }
        Task { [weak self] in
            if let image = await frame.value { self?.kept = (key, image) }
        }
    }

    /// The engine stops now: its last frame is kept for when the picture comes back.
    private func stop(keepFailure: Bool = false) {
        leaving?.cancel()
        leaving = nil
        pausedKeep?.cancel()
        guard let running = engine else { return }
        // Paused, the frame kept at the pause is that exact frame: it stays.
        if VideoClock.shared.clock.playing || kept?.key != engineKey { keepFrame() }
        for view in views { view.show(nil) }
        running.release()
        engine = nil
        engineKey = nil
        let failure = keepFailure ? shown.failure : nil
        shown = Shown(failure: failure)
        VideoLog.note("engine stop")
    }

    private func tell(_ item: String) {
        told = item
        guard let core else { return }
        Task.detached { core.pictureState(ready: true) }
    }

    /// A failed picture is tried again (the listener chose the Video look again).
    func again() {
        failedURL = nil
        shown.failure = nil
        decide()
    }

    #if DEBUG
    /// Test runs: the engine's place against the clock now.
    var engineDrift: Double? { engine.map { $0.itemTime - VideoClock.shared.heard() } }
    var running: Bool { engine != nil }
    /// Test runs: which engine reads the picture (the same one through a network fault).
    var engineID: ObjectIdentifier? { engine.map(ObjectIdentifier.init) }
    var engineOutput: AVPlayerItemVideoOutput? { engine?.output }
    #endif
}

// MARK: - The picture's place on screen

/// A place on screen for the picture: an `AVPlayerLayer` of the one engine's player (the picture
/// letterboxed in it, never stretched). It is see-through until a frame is drawn.
final class PictureView: UIView {
    override class var layerClass: AnyClass { AVPlayerLayer.self }
    private var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
    private var ready: NSKeyValueObservation?

    override init(frame: CGRect) {
        super.init(frame: frame)
        playerLayer.videoGravity = .resizeAspect
        backgroundColor = .clear
        isUserInteractionEnabled = false
        accessibilityLabel = "The video's picture"
        isAccessibilityElement = true
        ready = playerLayer.observe(\.isReadyForDisplay, options: [.new]) { layer, _ in
            guard layer.isReadyForDisplay else { return }
            DispatchQueue.main.async { MainActor.assumeIsolated { VideoShow.shared.drawn() } }
        }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layoutSubviews() {
        super.layoutSubviews()
        VideoShow.shared.viewChanged()
    }

    /// The shorter side, in pixels, of the picture as this place draws it: whole (fit) or
    /// filling its place (fill: larger than the place), with the place's scale on screen (P7's
    /// normal view is the same place, scaled). 0 while not on a screen.
    func drawnLines(aspect: CGFloat) -> UInt32 {
        guard window != nil, bounds.width > 0, bounds.height > 0, aspect > 0 else { return 0 }
        let place = convert(bounds, to: nil).size
        guard place.width > 0, place.height > 0 else { return 0 }
        let box = place.width / place.height
        let fill = playerLayer.videoGravity == .resizeAspectFill
        // Fit: the side that meets the place first sets the size; fill: the other one.
        let byWidth = fill ? aspect < box : aspect >= box
        let size = byWidth ? CGSize(width: place.width, height: place.width / aspect)
                           : CGSize(width: place.height * aspect, height: place.height)
        return UInt32((min(size.width, size.height) * traitCollection.displayScale).rounded())
    }

    func show(_ player: AVPlayer?) {
        guard playerLayer.player !== player else { return }
        playerLayer.player = player
    }

    /// Fill (sides cut) or whole: the same layer and player, only its gravity changes, in about
    /// 250 ms ease-out (PORT-1123 P6); with Reduce motion at once.
    func setFill(_ fill: Bool, animated: Bool) {
        let gravity: AVLayerVideoGravity = fill ? .resizeAspectFill : .resizeAspect
        guard playerLayer.videoGravity != gravity else { return }
        CATransaction.begin()
        CATransaction.setAnimationDuration(animated ? 0.25 : 0)
        CATransaction.setAnimationTimingFunction(CAMediaTimingFunction(name: .easeOut))
        CATransaction.setDisableActions(!animated)
        playerLayer.videoGravity = gravity
        CATransaction.commit()
        VideoShow.shared.viewChanged()
    }
}

struct VideoLayer: UIViewRepresentable {
    /// Scaled to fill its frame (sides cut) instead of whole (PORT-1123 P6).
    var fill = false
    var reduceMotion = false

    func makeUIView(context: Context) -> PictureView {
        let view = PictureView()
        view.setFill(fill, animated: false)
        VideoShow.shared.attach(view)
        return view
    }

    func updateUIView(_ view: PictureView, context: Context) {
        view.setFill(fill, animated: !reduceMotion)
    }

    static func dismantleUIView(_ view: PictureView, coordinator: ()) {
        VideoShow.shared.detach(view)
    }
}
