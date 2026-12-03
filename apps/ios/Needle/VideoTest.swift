#if DEBUG
import AVFoundation
import SwiftUI
import UIKit

/// Test builds only (the whole file is in `#if DEBUG`; a Release build holds none of it).
///
/// Music video runs in the simulator, with the made-up plugin "Harbour Tunes" on the local test
/// server (apps/ios/TestServer/server.py, 127.0.0.1:8765): no real service is asked, and every
/// sound is silence. `-video-script phone|pad` runs the steps below by itself and writes what it
/// measures to the log and to a label ("video-results"); its step shows in "video-phase", where
/// a UI test takes a picture at each "shot:<name>" and does each "do:<what>" (the home screen,
/// the lock button, turning the device).

/// The times of one switch (DESIGN part 17): press → something seen, → the other version's sound,
/// → the live frame; and the first frame of a video that starts.
@MainActor
final class VideoTimes {
    static let shared = VideoTimes()
    private(set) var lines: [String] = []
    private var pressAt: CFTimeInterval?
    private var toVideo = false
    private var from: String?
    private var stillAt: CFTimeInterval?
    private var soundAt: CFTimeInterval?
    private var liveAt: CFTimeInterval?
    private var store: Store? { Store.shared }

    func note(_ line: String) {
        lines.append(line)
        store?.core.logInfo(message: "Video test: " + line)
        VideoTest.shared.results = lines.joined(separator: "\n")
    }

    func pressed(toVideo: Bool) {
        pressAt = CACurrentMediaTime()
        self.toVideo = toVideo
        from = store?.playback?.current?.id
        stillAt = nil
        soundAt = nil
        liveAt = nil
        FrameWatch.shared.core = store?.core
        FrameWatch.shared.begin(toVideo ? "switch to video" : "switch to song", seconds: 2.5)
    }

    /// The still (or the last frame) is in the picture's place.
    func stillShown() {
        guard let pressAt, toVideo, stillAt == nil else { return }
        stillAt = CACurrentMediaTime()
        note(String(format: "switch to video: still shown %.0f ms after the press", (stillAt! - pressAt) * 1000))
    }

    /// The player's place for the picture came or went (at a press: the cover or the still).
    func stage(_ on: Bool) {
        guard let pressAt, CACurrentMediaTime() - pressAt < 1 else { return }
        note(String(format: "switch to %@: the picture's place changed %.0f ms after the press", toVideo ? "video" : "song",
                    (CACurrentMediaTime() - pressAt) * 1000))
    }

    func follow(_ p: Playback?) {
        guard let pressAt else { return }
        let now = CACurrentMediaTime()
        if soundAt == nil, let id = p?.current?.id, id != from {
            soundAt = now
            note(String(format: "switch to %@: the other version is the playing item %.0f ms after the press", toVideo ? "video" : "song", (now - pressAt) * 1000))
        }
        checkLive()
        if now - pressAt > 12 { self.pressAt = nil }
    }

    func placed() { checkLive() }

    func firstFrame(_ ms: Int) {
        note("engine: first frame \(ms) ms after its start")
        checkLive()
    }

    private func checkLive() {
        guard let pressAt, toVideo, liveAt == nil, VideoShow.shared.live(store?.playback) else { return }
        liveAt = CACurrentMediaTime()
        note(String(format: "switch to video: live frame at the core's place %.0f ms after the press", (liveAt! - pressAt) * 1000))
    }
}

/// The picture against the clock, frame by frame: at each screen frame, the item time of the
/// frame the engine shows against where the ear hears the sound at that frame's display time.
@MainActor
final class DriftWatch: NSObject {
    static let shared = DriftWatch()
    private var link: CADisplayLink?
    private var samples: [Double] = []
    private var lastShown: Double = -1

    func start() {
        guard link == nil else { return }
        let l = CADisplayLink(target: self, selector: #selector(tick(_:)))
        l.add(to: .main, forMode: .common)
        link = l
    }

    @objc private func tick(_ link: CADisplayLink) {
        guard let output = VideoShow.shared.engineOutput else { return }
        let host = link.targetTimestamp
        let time = output.itemTime(forHostTime: host)
        guard output.hasNewPixelBuffer(forItemTime: time) else { return }
        var shown = CMTime.invalid
        guard output.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: &shown) != nil, shown.isValid else { return }
        let c = VideoClock.shared.clock
        guard c.playing, !c.waiting, VideoShow.shared.live(Store.shared?.playback) else { return }
        let heard = VideoClock.shared.heard(UInt64(host * 1e9))
        if shown.seconds != lastShown { samples.append(heard - shown.seconds); lastShown = shown.seconds }
        if samples.count > 20000 { samples.removeFirst(10000) }
    }

    /// The lag (heard − frame, ms) since the last call: median, 95th, worst, and how many frames.
    func take(_ what: String) {
        let all = samples.sorted()
        samples = []
        let picked = VideoLog.takeDrifts()
        guard !all.isEmpty else {
            VideoTimes.shared.note("\(what): no frames measured (check drifts \(picked.count))")
            return
        }
        func at(_ q: Double) -> Double { all[min(all.count - 1, Int(Double(all.count - 1) * q))] * 1000 }
        let worst = (all.map { abs($0) }.max() ?? 0) * 1000
        let checks = picked.isEmpty ? "" : String(format: "; 0.5 s checks: worst %.0f ms of %d", (picked.map { abs($0) }.max() ?? 0) * 1000, picked.count)
        VideoTimes.shared.note(String(format: "%@: lag behind the sound p50 %.1f ms, p95 %.1f ms, worst |%.1f| ms, %d frames%@", what, at(0.5), at(0.95), worst, all.count, checks))
    }
}

@MainActor @Observable
final class VideoTest {
    static let shared = VideoTest()
    var phase = "video: waiting"
    var results = ""
    @ObservationIgnored private var store: Store?
    @ObservationIgnored private var window: WindowState?
    private let server = "http://127.0.0.1:8765"
    private let source = "harbour-tunes"
    private var group: CatalogueGroup?

    static var script: String? {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "-video-script"), args.indices.contains(i + 1) else { return nil }
        return args[i + 1]
    }

    func run(_ store: Store, _ window: WindowState) async {
        guard self.store == nil, let script = Self.script else { return }
        self.store = store
        self.window = window
        // No welcome screen over the steps.
        if !store.app.welcomed { store.updateApp { $0.welcomed = true } }
        DriftWatch.shared.start()
        await prepare()
        switch script {
        case "pad": await pad()
        case "lists": await lists()
        case "port": await port()
        case "faults": await faults()
        case "network": await network()
        default: await phone()
        }
        phase = "video: done"
        VideoTimes.shared.note("requests in all: \(PictureCount.now.requests), bytes \(PictureCount.now.bytes), refusals \(PictureCount.now.refusals), fresh links \(PictureCount.now.fresh)")
        if let text = await serverStats() { VideoTimes.shared.note("server: " + text) }
        VideoTimes.shared.note(FrameWatch.shared.text)
    }

    // MARK: Steps

    private func wait(_ seconds: Double) async { try? await Task.sleep(for: .seconds(seconds)) }

    private func step(_ name: String) {
        phase = name
        store?.core.logInfo(message: "Video test step: " + name)
    }

    /// A picture: the step holds still long enough for the UI test to see it and take it.
    private func shot(_ name: String, hold: Double = 6) async {
        step("shot:" + name)
        await wait(hold)
    }

    /// Something only the UI test can do (the home screen, the lock, turning): it says it is
    /// done by the change it makes; at most `limit` seconds.
    private func ask(_ what: String, until done: @escaping @MainActor () -> Bool, limit: Double = 90) async -> Bool {
        step("do:" + what)
        let start = CACurrentMediaTime()
        while CACurrentMediaTime() - start < limit {
            if done() { return true }
            await wait(0.3)
        }
        return false
    }

    private func mode(_ query: String) async {
        guard let url = URL(string: server + "/mode?" + query) else { return }
        _ = try? await URLSession.shared.data(from: url)
    }

    private func serverStats() async -> String? {
        guard let url = URL(string: server + "/stats"), let (data, _) = try? await URLSession.shared.data(from: url) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private func pictureRequests() async -> Int {
        guard let text = await serverStats(), let data = text.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return -1 }
        return json["picture_requests"] as? Int ?? -1
    }

    /// The plugin from its link, on; then its group for "harbour" (its songs and videos known).
    private func prepare() async {
        guard let store else { return }
        step("video: waiting for the test")
        // The UI test says it watches (it waits a while for the app's first window).
        for _ in 0..<600 {
            if let text = await serverStats(), text.contains("\"go\": true") { break }
            await wait(1)
        }
        step("video: preparing")
        await mode("slow=0&broken=0")
        // One song or video over and over: the test's 1-minute files never run out mid-step.
        store.core.setRepeat(mode: .one)
        let link = server + "/plugin/list.json"
        if !(store.core.plugins().contains { $0.id == source }) {
            if let offer = await store.load({ try $0.lookAtPluginLink(link: link) }) {
                _ = await store.load { try $0.installPluginOffer(token: offer.token) }
            }
        }
        store.core.setPluginEnabled(id: source, on: true)
        for _ in 0..<60 {
            store.streaming.refresh()
            await wait(1)
            if let found = await store.load({ [source] in try $0.catalogueSearchSource(source: source, query: "all", page: 0) }), found.songs.count > 2 {
                group = found
                break
            }
        }
        if let group {
            _ = store.streaming.songs(group.songs)
            VideoShow.shared.remember(group.videos)
            VideoTimes.shared.note("ready: \(group.songs.count) songs, \(group.videos.count) videos from \(group.source.name)")
        } else {
            VideoTimes.shared.note("FAIL: the made-up plugin never answered")
        }
    }

    private func playSong(_ title: String) async {
        guard let store, let group, let i = group.songs.firstIndex(where: { $0.title == title }) else { return }
        store.streaming.play(group.songs, from: i)
        for _ in 0..<40 where store.playback?.current?.title != title { await wait(0.25) }
    }

    private func playVideo(_ id: String, list: [CatalogueVideo]? = nil) async {
        guard let store else { return }
        var videos = list ?? []
        if videos.isEmpty, let found = await store.load({ [source] in try $0.catalogueSearchSource(source: source, query: "video " + id, page: 0) }) {
            videos = found.videos
        }
        guard let i = videos.firstIndex(where: { $0.id == id }) else { VideoTimes.shared.note("FAIL: no video \(id)"); return }
        VideoShow.shared.play(videos, from: i)
        for _ in 0..<40 where store.playback?.current?.isVideo != true { await wait(0.25) }
    }

    private func openPlayer(_ on: Bool) async {
        window?.showPlayer = on
        await wait(2)
    }

    /// Waits until the playing item has a pair, and the switch shows.
    private func waitForPair() async {
        for _ in 0..<40 where store?.playback?.otherVersion == nil { await wait(0.25) }
    }

    private func press(_ toVideo: Bool) { VideoShow.shared.press(toVideo: toVideo) }

    private func waitForSwitch() async {
        for _ in 0..<60 where VideoShow.shared.pressed != nil { await wait(0.2) }
    }

    private func seek(_ seconds: Double) {
        store?.core.seek(seconds: seconds)
    }

    private func speed(_ value: Float) {
        guard let store else { return }
        var pace = store.tempo
        pace.speed = value
        store.setTempo(pace)
    }

    // MARK: The iPhone run

    private func phone() async {
        guard let store else { return }
        // 1. A song with a video; the player open on it (Song | Video, Song lit).
        await playSong("Harbour Lantern")
        await openPlayer(true)
        await waitForPair()
        await wait(3)
        await shot("video-switch-song")
        // 2. Song → Video (the same length: the same place), measured.
        press(true)
        await wait(0.5)
        await shot("video-switch-just-pressed", hold: 1)
        await waitForSwitch()
        await wait(2)
        await shot("video-switch-video-same-place")
        // 3. The picture against the clock: after 30 s.
        DriftWatch.shared.take("before")
        seek(3)
        await wait(2)
        DriftWatch.shared.take("2 s after a seek to 0:03")
        await wait(30)
        DriftWatch.shared.take("after 30 s of play")
        await shot("video-timing-30s", hold: 3)
        // 4. A pause: the frame stands at the clock's place.
        store.toggle()
        await wait(3)
        let still = VideoShow.shared.engineDrift.map { String(format: "%.0f ms", $0 * 1000) } ?? "none"
        VideoTimes.shared.note("paused 3 s: the engine is \(still) from the clock")
        await shot("video-paused", hold: 3)
        store.toggle()
        await wait(4)
        DriftWatch.shared.take("4 s after the pause")
        // 5. A seek.
        seek(45)
        await wait(4)
        DriftWatch.shared.take("4 s after a seek to 0:45")
        await shot("video-after-seek", hold: 3)
        // 6. At 1.25 speed.
        seek(10)
        await wait(2)
        DriftWatch.shared.take("after the seek to 0:10")
        speed(1.25)
        await wait(10)
        DriftWatch.shared.take("10 s at 1.25 speed")
        await shot("video-speed-125", hold: 3)
        speed(1)
        seek(5)
        await wait(2)
        // 7. Looks: immersive off and on, More's Look row, full screen.
        store.updateApp { $0.immersiveCover = false }
        await wait(2)
        await shot("video-look-immersive-off")
        store.updateApp { $0.immersiveCover = true }
        await wait(2)
        await shot("video-look-immersive")
        NotificationCenter.default.post(name: .testShowMore, object: nil)
        await wait(2)
        await shot("video-more-look-row")
        NotificationCenter.default.post(name: .testClose, object: nil)
        await wait(2)
        VideoShow.shared.fullScreen = true
        await wait(3)
        await shot("video-full-screen")
        VideoShow.shared.fullScreen = false
        await wait(2)
        // 8. The phone on its side: the picture large.
        _ = await ask("landscape") { (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.effectiveGeometry.interfaceOrientation.isLandscape == true }
        await wait(3)
        await shot("video-phone-on-its-side")
        _ = await ask("portrait") { (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.effectiveGeometry.interfaceOrientation.isPortrait == true }
        await wait(3)
        // 9. Video → Song.
        seek(10)
        await wait(2)
        press(false)
        await waitForSwitch()
        await wait(2)
        await shot("video-switch-back-song")
        // 10. Another length: Tidewater (60 s) and its live video (68 s) starts at its start.
        await playSong("Tidewater")
        await openPlayer(true)
        await waitForPair()
        await wait(9)
        press(true)
        await waitForSwitch()
        await wait(2)
        await shot("video-switch-other-length")
        press(false)
        await waitForSwitch()
        await wait(3)
        // 11. A slow link (each request 150 to 400 ms, 1.5 MB/s): a switch both ways.
        await mode("slow=1")
        await playSong("Harbour Lantern")
        // A new list leaves no song for a moment: the player closes by itself then.
        await openPlayer(true)
        await waitForPair()
        await wait(6)
        press(true)
        await wait(0.3)
        await shot("video-switch-slow-getting-ready", hold: 1)
        await waitForSwitch()
        await wait(3)
        DriftWatch.shared.take("slow link, 3 s after the switch")
        press(false)
        await waitForSwitch()
        await mode("slow=0")
        await wait(2)
        // 12. Background and back: the engine stops, no request meanwhile; back, the picture
        // comes back at the clock's place.
        press(true)
        await waitForSwitch()
        await wait(4)
        DriftWatch.shared.take("before the background")
        let before = await pictureRequests()
        if await ask("home", until: { UIApplication.shared.applicationState == .background }) {
            let gone = CACurrentMediaTime()
            await wait(2)
            let at2 = await pictureRequests()
            await wait(8)
            let at10 = await pictureRequests()
            VideoTimes.shared.note("background: picture requests (server) before \(before), when seen back \(at2) then \(at10); the app's own counts at each change are in the log")
            _ = await ask("activate", until: { UIApplication.shared.applicationState == .active })
            let back = CACurrentMediaTime()
            for _ in 0..<60 where !VideoShow.shared.live(store.playback) { await wait(0.1) }
            VideoTimes.shared.note(String(format: "back in front after %.0f s: live frame at the clock's place %.0f ms after", back - gone, (CACurrentMediaTime() - back) * 1000))
            await wait(3)
            DriftWatch.shared.take("3 s after coming back")
            await shot("video-back-from-background", hold: 3)
        } else {
            VideoTimes.shared.note("FAIL: the app never went to the background")
        }
        // 13. The lock screen: the song's cover and name (the UI test takes its picture, then
        // unlocks and brings the app back).
        if await ask("lock", until: { UIApplication.shared.applicationState != .active }, limit: 30) {
            for _ in 0..<200 where UIApplication.shared.applicationState != .active { await wait(0.3) }
        }
        await wait(3)
        // 14. The player closes and opens with a video (frame times), twice; the mini player.
        await openPlayer(false)
        await wait(2)
        let closed = await pictureRequests()
        await wait(6)
        VideoTimes.shared.note("mini player only: engine running \(VideoShow.shared.running), picture requests \(closed) then \(await pictureRequests()) 6 s later")
        await shot("video-mini-player-sign")
        for _ in 0..<2 {
            await openPlayer(true)
            await wait(3)
            await openPlayer(false)
            await wait(3)
        }
        // 15. A queue of videos: the sign in the queue.
        if let group {
            await playVideo("hv1", list: group.videos)
            await openPlayer(true)
            window?.playerPane = "queue"
            await wait(4)
            await shot("video-queue-sign")
            NotificationCenter.default.post(name: .testClose, object: nil)
            await wait(2)
        }
        // 16. Videos in Search and on the artist's page.
        await openPlayer(false)
        NotificationCenter.default.post(name: .testTab, object: "search")
        await wait(2)
        NotificationCenter.default.post(name: .testSearch, object: "harbour")
        await wait(6)
        await shot("video-search", hold: 3)
        _ = await ask("scroll-to-videos", until: { false }, limit: 8)
        await shot("video-search-videos-group")
        window?.opening = .sourceArtist(source, "vlc", "Velvet Lantern Club")
        await wait(6)
        _ = await ask("scroll-to-videos", until: { false }, limit: 8)
        await shot("video-artist-page-videos")
    }

    // MARK: The network goes away or changes (DESIGN part 18): the picture side

    /// The test server's faults, picture only (the sound plays on from the same server), each on
    /// a fresh start of the video while its file is still being read (about 96 KB/s): the line
    /// cut, a stall, no network for 30 s, a changed network twice (old links refused). After
    /// each: the same item and the same engine, the live frame back at the clock.
    private func network() async {
        guard let store else { return }
        await mode("trickle=1")
        func begin(_ name: String) async -> (String?, ObjectIdentifier?) {
            await openPlayer(false)
            await playVideo("hv3")
            await openPlayer(true)
            for _ in 0..<160 where !VideoShow.shared.live(store.playback) { await wait(0.25) }
            await wait(3)
            step("network: " + name)
            return (store.playback?.current?.id, VideoShow.shared.engineID)
        }
        func back(_ name: String, _ item: String?, _ engine: ObjectIdentifier?) async {
            let began = CACurrentMediaTime()
            var near = false
            for _ in 0..<120 {
                if VideoShow.shared.live(store.playback), let d = VideoShow.shared.engineDrift, abs(d) < 0.1 { near = true; break }
                await wait(0.25)
            }
            VideoTimes.shared.note(String(format: "%@: back %@ in %.1f s, same item %@, same engine %@, playing %@, line \"%@\", drift %ld ms",
                                          name, "\(near)", CACurrentMediaTime() - began, "\(store.playback?.current?.id == item)",
                                          "\(VideoShow.shared.engineID == engine)", "\(store.playback?.playing == true)",
                                          VideoShow.shared.line ?? "none", Int((VideoShow.shared.engineDrift ?? 9) * 1000)))
        }
        func fault(_ name: String, _ on: String, _ off: String, seconds: Double) async {
            let (item, engine) = await begin(name)
            let asked = await pictureRequests()
            await mode(on)
            await wait(seconds)
            let during = await pictureRequests() - asked
            let line = VideoShow.shared.line ?? "none"
            await mode(off)
            VideoTimes.shared.note("\(name): \(during) picture requests in \(Int(seconds)) s, line then \"\(line)\"")
            await back(name, item, engine)
        }
        await fault("line cut", "drop=1", "drop=0", seconds: 8)
        await fault("stall", "stall=1", "stall=0", seconds: 12)
        await fault("no network 30 s", "down=1", "down=0", seconds: 30)
        // Wi-Fi -> mobile data -> Wi-Fi: every link given so far is refused, twice, 15 s apart.
        let (item, engine) = await begin("moved")
        let fresh = PictureCount.now.fresh, refusals = PictureCount.now.refusals
        await mode("moved=1")
        await wait(15)
        await back("changed network", item, engine)
        await mode("moved=1")
        await wait(15)
        await back("changed network again", item, engine)
        VideoTimes.shared.note("changed network twice: fresh links \(PictureCount.now.fresh - fresh), refusals \(PictureCount.now.refusals - refusals)")
        await mode("trickle=0")
        await openPlayer(false)
    }

    // MARK: Faults: refused links, a broken server

    private func faults() async {
        guard let store else { return }
        await openPlayer(false)
        // Refused once: one fresh link, then it plays.
        await playVideo("hvr1")
        await openPlayer(true)
        // As long as it takes on a busy machine (at most 40 s).
        for _ in 0..<160 where !VideoShow.shared.live(store.playback) { await wait(0.25) }
        await wait(2)
        VideoTimes.shared.note("refused once: live \(VideoShow.shared.live(store.playback)), fresh links \(PictureCount.now.fresh), refusals \(PictureCount.now.refusals), requests \(PictureCount.now.requests)")
        await shot("video-refused-once-plays")
        // Refused always: the core's sentence, the sound on, and no run of requests.
        let start = PictureCount.now.requests
        await playVideo("hvr2")
        await openPlayer(true)
        for _ in 0..<160 where VideoShow.shared.shown.failure == nil { await wait(0.25) }
        await wait(12)
        let after12 = PictureCount.now.requests
        await wait(20)
        VideoTimes.shared.note("refused always: failure \"\(VideoShow.shared.shown.failure ?? "none")\", playing \(store.playback?.playing == true), requests \(after12 - start) in 12 s, \(PictureCount.now.requests - start) in 32 s")
        await shot("video-refused-twice-line")
        // A broken server (every picture request 503): at most a few requests, then a line.
        await mode("broken=1")
        let broken = PictureCount.now.requests
        await playVideo("hv3")
        await openPlayer(true)
        await wait(30)
        VideoTimes.shared.note("server answers 503: failure \"\(VideoShow.shared.shown.failure ?? "none")\", playing \(store.playback?.playing == true), requests \(PictureCount.now.requests - broken) in 30 s")
        await shot("video-broken-server-line")
        await mode("broken=0")
        // A slow link: a video with no song that starts as a video (the hold), its first frame.
        await mode("slow=1")
        await playVideo("hv3")
        await openPlayer(true)
        await wait(8)
        DriftWatch.shared.take("slow link, a video started as a video")
        await shot("video-slow-start")
        await mode("slow=0")
        // Last (in earlier runs the core played nothing more after it): a video of a song,
        // started as a video, then its end with "repeat one" on, and off.
        await playVideo("hv1")
        await openPlayer(true)
        await wait(6)
        VideoTimes.shared.note("a video started as a video: playing \(store.playback?.current?.isVideo == true && store.playback?.playing == true), live \(VideoShow.shared.live(store.playback))")
        await shot("video-started-as-video")
        seek(55)
        await wait(10)
        VideoTimes.shared.note("10 s after a seek to 0:55 with repeat one: current \(store.playback?.current?.shown ?? "none"), playing \(store.playback?.playing == true), at \(Int(store.position)) s")
        store.core.setRepeat(mode: .off)
        seek(55)
        await wait(10)
        VideoTimes.shared.note("10 s after a seek to 0:55 with repeat off: current \(store.playback?.current?.shown ?? "none"), video \(store.playback?.current?.isVideo == true), playing \(store.playback?.playing == true)")
        store.core.setRepeat(mode: .one)
    }

    // MARK: The port round (PORT-1123): one start, four pictures

    private func port() async {
        guard let store else { return }
        // "Video glow" on for these pictures (PORT-1123 P4).
        UserDefaults.standard.set(true, forKey: VideoShow.glowKey)
        await playSong("Harbour Lantern")
        await openPlayer(true)
        await waitForPair()
        await wait(4)
        await shot("port-song-switch-badge")
        press(true)
        await waitForSwitch()
        await wait(5)
        await shot("port-video-edge")
        store.updateApp { $0.immersiveCover = false }
        await wait(3)
        store.toggle()
        await wait(3)
        await shot("port-video-card-paused")
        NotificationCenter.default.post(name: .testShowMore, object: nil)
        await wait(3)
        await shot("port-more-look-row")
        // An unverified plugin's offer (the core's words), with the owner's long texts; then the
        // plugins list with its small "Unverified" label.
        NotificationCenter.default.post(name: .testClose, object: nil)
        await openPlayer(false)
        UserDefaults.standard.set(server + "/plugin2/list.json", forKey: "plugin-link")
        window?.opening = .plugins
        await wait(10)
        await shot("port-plugin-offer-unverified")
        NotificationCenter.default.post(name: .testClose, object: nil)
        UserDefaults.standard.removeObject(forKey: "plugin-link")
        await wait(4)
        await shot("port-plugins-unverified-label")
    }

    // MARK: Lists and the small players

    private func lists() async {
        guard let store, let group else { return }
        // A video plays; the player closes: the mini player wears the song's cover and the sign.
        await playVideo("hv1", list: group.videos)
        await openPlayer(true)
        await wait(6)
        await openPlayer(false)
        await wait(4)
        await shot("video-mini-player-sign")
        // Search: the sources asked again first.
        store.streaming.refresh()
        await wait(3)
        VideoTimes.shared.note("search: \(store.streaming.searching.count) sources to ask")
        NotificationCenter.default.post(name: .testTab, object: "search")
        await wait(2)
        NotificationCenter.default.post(name: .testSearch, object: "harbour")
        await wait(20)
        await shot("video-search", hold: 8)
        _ = await ask("scroll-to-videos", until: { false }, limit: 45)
        await shot("video-search-videos-group", hold: 10)
        window?.opening = .sourceArtist(source, "vlc", "Velvet Lantern Club")
        await wait(15)
        _ = await ask("scroll-to-videos", until: { false }, limit: 45)
        await shot("video-artist-page-videos", hold: 10)
    }

    // MARK: The iPad run

    private func pad() async {
        guard let store else { return }
        await playSong("Harbour Lantern")
        await openPlayer(true)
        await waitForPair()
        await wait(3)
        press(true)
        await waitForSwitch()
        await wait(4)
        for way in ["standing", "side"] {
            if way == "side" {
                _ = await ask("landscape") { (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.effectiveGeometry.interfaceOrientation.isLandscape == true }
                await wait(4)
            }
            UserDefaults.standard.set("queue", forKey: NowPlayingView.sidePaneKey)
            await wait(3)
            await shot("video-ipad-\(way)-pane")
            UserDefaults.standard.set("", forKey: NowPlayingView.sidePaneKey)
            await wait(3)
            await shot("video-ipad-\(way)")
            store.updateApp { $0.immersiveCover = false }
            await wait(3)
            await shot("video-ipad-\(way)-immersive-off")
            store.updateApp { $0.immersiveCover = true }
            await wait(2)
        }
        DriftWatch.shared.take("iPad, the whole run")
        _ = await ask("portrait") { (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.effectiveGeometry.interfaceOrientation.isPortrait == true }
    }
}

/// The labels a UI test reads.
struct VideoTestLabels: View {
    var body: some View {
        if VideoTest.script != nil {
            VStack(alignment: .leading, spacing: 0) {
                Text(VideoTest.shared.phase).accessibilityIdentifier("video-phase")
                Text(VideoTest.shared.results.isEmpty ? "results:" : VideoTest.shared.results).accessibilityIdentifier("video-results")
            }
            .font(.system(size: 2)).opacity(0.05).allowsHitTesting(false)
        }
    }
}
#endif
