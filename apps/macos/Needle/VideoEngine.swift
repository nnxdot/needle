import AVFoundation
import CoreImage
import Foundation
import AppKit

/// Music videos on the Mac (DESIGN parts 11 to 17; the iPhone app's engine): the PICTURE only. The SOUND of a
/// video is Needle's own engine's, as any link stream's; nothing here plays or drives it, and
/// nothing here touches the sound output. The picture follows the core's clock.
///
/// - `VideoClock`: the core's playback clock, told at once on each change (`set_clock_listener`).
/// - `PictureLoader`: reads the picture link in byte ranges with its headers for AVFoundation (a
///   resource loader), asks a fresh link when it is refused or past its time, and never lets a
///   failed read become a run of requests.
/// - `PictureEngine`: one picture-only `AVPlayer` (muted, no sound track, no AirPlay), anchored to
///   the clock with `setRate(_:time:atHostTime:)` and corrected about every 0.5 s.

/// Host time now, in nanoseconds: `mach_absolute_time` in nanoseconds, the core's own on Apple
/// (`CACurrentMediaTime()` × 10⁹).
func hostNowNs() -> UInt64 { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }

/// Needle's playback clock, which a video's picture follows. The core calls `changed` on its
/// playback thread; the screens hear of it on the main thread.
final class VideoClock: ClockListener, @unchecked Sendable {
    static let shared = VideoClock()
    private let lock = NSLock()
    private var current = PlaybackClock(position: 0, atNs: 0, rate: 1, playing: false, waiting: false, outputLatency: 0, generation: 0)

    var clock: PlaybackClock { lock.withLock { current } }

    func changed(clock: PlaybackClock) {
        lock.withLock { current = clock }
        DispatchQueue.main.async { MainActor.assumeIsolated { VideoShow.shared.clockChanged(clock) } }
    }

    /// Where the clock is at host time `now`: its place at `atNs`, moved on at its rate; it stands
    /// while paused or waiting.
    static func at(_ c: PlaybackClock, _ now: UInt64 = hostNowNs()) -> Double {
        guard c.playing, !c.waiting else { return c.position }
        let since = now > c.atNs ? Double(now - c.atNs) / 1e9 : 0
        return c.position + since * c.rate
    }

    /// Where the sound is as the ear hears it at host time `now`: the frame of this time shows.
    func heard(_ now: UInt64 = hostNowNs()) -> Double {
        let c = clock
        // The output's delay is in real seconds: at 2× it holds twice as much of the song.
        let moving = c.playing && !c.waiting
        return max(0, Self.at(c, now) - c.outputLatency * (moving ? c.rate : 0))
    }

    /// The host time at which the ear hears `place` (the clock moving), for the picture's anchor.
    func host(of place: Double) -> UInt64? {
        let c = clock
        guard c.playing, !c.waiting, c.rate > 0 else { return nil }
        let ahead = (place - c.position) / c.rate + c.outputLatency
        let ns = Double(c.atNs) + ahead * 1e9
        return ns > 0 && ns < Double(Int64.max) ? UInt64(ns) : nil
    }
}

/// Every request this app made for pictures (each connection), for the test runs and the log.
enum PictureCount {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var requests = 0
    nonisolated(unsafe) private static var bytes = 0
    nonisolated(unsafe) private static var refusals = 0
    nonisolated(unsafe) private static var fresh = 0

    static func request() { lock.withLock { requests += 1 } }
    static func got(_ n: Int) { lock.withLock { bytes += n } }
    static func refused() { lock.withLock { refusals += 1 } }
    static func freshLink() { lock.withLock { fresh += 1 } }
    static var now: (requests: Int, bytes: Int, refusals: Int, fresh: Int) { lock.withLock { (requests, bytes, refusals, fresh) } }
}

/// A server wait belongs to the picture origin, across signed links, players and qualities.
/// Convert HTTP dates once (prefer the server's clock), then use elapsed time including sleep.
private enum PictureRetry {
    private struct Wait {
        var until: Double
        var probing = false
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var waits: [String: Wait] = [:]
    private static var now: Double { Double(clock_gettime_nsec_np(CLOCK_MONOTONIC)) / 1e9 }

    static func origin(_ url: URL?) -> String {
        guard let url, let host = url.host?.lowercased() else { return "" }
        let scheme = url.scheme?.lowercased() ?? "https"
        return "\(scheme)://\(host):\(url.port ?? (scheme == "https" ? 443 : 80))"
    }

    static func seconds(status: Int, value: String?, date: String?, wall: Date = Date()) -> Double? {
        guard status == 429 || status == 503 else { return nil }
        let fallback: Double? = status == 429 ? 300 : nil
        guard let text = value?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return fallback }
        if text.utf8.allSatisfy({ (48...57).contains($0) }) {
            return min(86_400, max(1, Double(text) ?? 86_400))
        }
        let http = DateFormatter()
        http.locale = Locale(identifier: "en_US_POSIX")
        http.timeZone = TimeZone(secondsFromGMT: 0)
        http.dateFormat = "EEE, dd MMM yyyy HH:mm:ss 'GMT'"
        guard let target = http.date(from: text) else { return fallback }
        let reference = date.flatMap { http.date(from: $0) } ?? wall
        let delay = target.timeIntervalSince1970 - floor(reference.timeIntervalSince1970)
        return delay < 0 ? fallback : min(86_400, max(1, delay))
    }

    static func record(_ response: HTTPURLResponse, requested: URL?) -> Bool {
        guard let delay = seconds(status: response.statusCode,
                                  value: response.value(forHTTPHeaderField: "Retry-After"),
                                  date: response.value(forHTTPHeaderField: "Date")) else { return false }
        let key = origin(requested ?? response.url)
        lock.withLock {
            let time = now
            waits = waits.filter { $0.value.probing || $0.value.until > time }
            var wait = waits[key] ?? Wait(until: time)
            wait.until = max(wait.until, time + delay)
            waits[key] = wait
        }
        return true
    }

    /// One request tests the server at expiry. Cancellation and completion both release it.
    final class Probe {
        let key: String
        init(_ key: String) { self.key = key }
        deinit { PictureRetry.finish(key) }
    }

    private static func finish(_ key: String) {
        lock.withLock {
            guard var wait = waits[key] else { return }
            wait.probing = false
            waits[key] = wait.until > now ? wait : nil
        }
    }

    static func remaining(_ key: String) -> Double {
        lock.withLock {
            guard let wait = waits[key] else { return 0 }
            return max(wait.probing ? 0.5 : 0, wait.until - now)
        }
    }

    static func enter(_ key: String) -> (delay: Double, probe: Probe?) {
        lock.withLock {
            guard var wait = waits[key] else { return (0, nil) }
            let delay = wait.until - now
            if delay > 0 || wait.probing { return (max(0.5, delay), nil) }
            wait.probing = true
            waits[key] = wait
            return (0, Probe(key))
        }
    }
}

/// Only minor drift gets a rate adjustment. A late picture waits for a seek at audio speed.
private func pictureRate(_ rate: Float, drift: Double) -> Float {
    guard abs(drift) <= 0.3 else { return rate }
    return min(4, max(0.25, rate * Float(1 - min(0.04, max(-0.04, drift)))))
}

/// Reads a picture link for AVFoundation: each piece the player asks for is one ranged request
/// with the link's headers (a custom URL scheme makes AVFoundation ask here). All of it runs on
/// one serial queue.
///
/// - A refusal (401, 403, 410): the core is asked for a fresh link (`fresh_picture(true)`), and
///   the piece is asked again from it; the core gives one fresh link, and a second refusal ends
///   the picture with its sentence.
/// - Past its time (within 30 s of `expires_at`): a fresh link (`fresh_picture(false)`) first.
/// - A failed read uses the network backoff. A 429 or 503 with Retry-After defers the
///   origin across requests, even when the network changes or the player is replaced.
final class PictureLoader: NSObject, AVAssetResourceLoaderDelegate, URLSessionDataDelegate, @unchecked Sendable {
    static let scheme = "needle-picture"
    /// The most one request "to the end" asks for: AVFoundation asks again for the rest (it
    /// also lets go of a request once it holds enough ahead).
    private static let piece: Int64 = 8 * 1024 * 1024
    /// The most one network request asks for (P5): every request is a BOUNDED part, never an
    /// open-ended one (a service slows those); a longer piece is read part after part.
    private static let part: Int64 = 1024 * 1024

    let queue = DispatchQueue(label: "needle.picture.loader", qos: .userInitiated)
    private let core: Needle
    private var link: PictureLink {
        didSet { originLock.withLock { origin = PictureRetry.origin(URL(string: link.url)) } }
    }
    private let originLock = NSLock()
    private var origin: String
    var serverBlocked: Bool { PictureRetry.remaining(originLock.withLock { origin }) > 0 }
    private var deferred: [Load] = []
    private var wake: Task<Void, Never>?
    private var session: URLSession!
    private var loads: [Int: Load] = [:]
    private var total: Int64?
    private var failed: String?
    /// Told on the main thread: the picture cannot show (its line, and whether the network was
    /// the cause), and each fresh link's address.
    var onFailure: (@MainActor @Sendable (String, Bool) -> Void)?
    var onFresh: (@MainActor @Sendable (String) -> Void)?
    /// Told once on the main thread when the picture has waited for the network past the long
    /// limit (2 minutes; DESIGN part 18 point 5). It still tries.
    var onLongWait: (@MainActor @Sendable () -> Void)?
    /// Told on the main thread when the measured speed changes by a fifth or more.
    var onSpeed: (@MainActor @Sendable (UInt64) -> Void)?
    private var started: [Int: (Date, Int64)] = [:]
    private var speed: Double = 0
    private var toldSpeed: Double = 0

    // DESIGN part 18: the network went away or changed.
    /// Parts waiting for their next try (a failed or stalled read).
    private var waiting: [Load] = []
    /// Since when reads fail (nil: the last read worked).
    private var lossSince: Date?
    private var toldLong = false
    /// Goes up at each network change (or wake): a refusal after it gets a fresh link again.
    private var network = 0
    /// The network change the last fresh link (after a refusal) was asked for, and when.
    private var freshFor = -1
    private var freshAt = Date.distantPast
    /// The waits between tries of one part: about 1, 2, 4, 8 s, then each 15 s.
    private static let waits: [Double] = [1, 2, 4, 8, 15]

    final class Load {
        let request: AVAssetResourceLoadingRequest
        var from: Int64
        let to: Int64
        var tries = 0
        var task: URLSessionDataTask?
        fileprivate var probe: PictureRetry.Probe?
        /// This request is being given up by us (a refusal, a retry): its end is not news.
        var dropping = false
        init(_ request: AVAssetResourceLoadingRequest, from: Int64, to: Int64) {
            self.request = request
            self.from = from
            self.to = to
        }
    }

    init(link: PictureLink, core: Needle) {
        self.link = link
        self.origin = PictureRetry.origin(URL(string: link.url))
        self.core = core
        super.init()
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 8
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.httpMaximumConnectionsPerHost = 2
        let ops = OperationQueue()
        ops.underlyingQueue = queue
        ops.maxConcurrentOperationCount = 1
        session = URLSession(configuration: config, delegate: self, delegateQueue: ops)
    }

    /// Ends every request (the engine is let go).
    func close() {
        queue.async { [self] in
            failed = failed ?? "closed"
            for load in loads.values { load.dropping = true; load.task?.cancel() }
            loads.removeAll()
            waiting.removeAll()
            started.removeAll()
            wake?.cancel()
            wake = nil
            deferred.removeAll()
            session.invalidateAndCancel()
        }
    }

    // MARK: AVFoundation asks

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
        if let failed {
            request.finishLoading(with: NSError(domain: "Needle", code: 1, userInfo: [NSLocalizedDescriptionKey: failed]))
            return true
        }
        var from: Int64 = 0
        var length: Int64 = 2
        if let data = request.dataRequest {
            from = data.currentOffset
            if data.requestsAllDataToEndOfResource {
                length = min(total.map { $0 - from } ?? Self.piece, Self.piece)
            } else {
                length = Int64(data.requestedLength) - (data.currentOffset - data.requestedOffset)
            }
        }
        length = max(1, length)
        let load = Load(request, from: from, to: from + length - 1)
        start(load)
        return true
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        waiting.removeAll { $0.request === request }
        deferred.removeAll { $0.request === request }
        for (id, load) in loads where load.request === request {
            load.dropping = true
            load.task?.cancel()
            loads.removeValue(forKey: id)
        }
    }

    // MARK: Requests

    /// All outstanding AVFoundation asks share one cancellable timer. Network changes,
    /// renewals and other successful tasks cannot shorten a server's wait.
    private func deferPart(_ load: Load, seconds: Double) {
        load.task = nil
        if !deferred.contains(where: { $0 === load }) { deferred.append(load) }
        guard wake == nil else { return }
        wake = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(seconds)) } catch { return }
            self?.queue.async { [weak self] in self?.resumeDeferred() }
        }
    }

    private func resumeDeferred() {
        wake = nil
        guard failed == nil else { return }
        let pending = deferred
        deferred.removeAll()
        for load in pending { start(load) }
    }

    private func start(_ load: Load) {
        guard failed == nil, !load.request.isCancelled, !load.request.isFinished else { return }
        let wait = PictureRetry.remaining(origin)
        if wait > 0 { return deferPart(load, seconds: wait) }
        if let expires = link.expiresAt, expires < Int64(Date().timeIntervalSince1970) + 30 {
            // Past its time: a fresh link first; not got now (no network), tried again later.
            if case .failure = renew(refused: false) { return again(load, network: true) }
        }
        guard let url = URL(string: link.url) else { return fail(load, line: nil, network: false) }
        // Renewal can change the origin while this request is waiting.
        let admission = PictureRetry.enter(origin)
        if admission.delay > 0 { return deferPart(load, seconds: admission.delay) }
        load.probe = admission.probe
        var asked = URLRequest(url: url)
        for header in link.headers { asked.setValue(header.value, forHTTPHeaderField: header.name) }
        let end = min(load.to, load.from + Self.part - 1)
        asked.setValue("bytes=\(load.from)-\(end)", forHTTPHeaderField: "Range")
        let task = session.dataTask(with: asked)
        // A piece asked again (after a refusal, a retry) is this request's now: its end counts.
        load.dropping = false
        load.task = task
        loads[task.taskIdentifier] = load
        started[task.taskIdentifier] = (Date(), load.from)
        PictureCount.request()
        VideoLog.note("request \(PictureCount.now.requests) bytes \(load.from)-\(end) (of \(load.to))")
        task.resume()
    }

    /// A fresh link from the core (it asks the source: never on the main thread). A failure is
    /// the core's sentence (nil: it had none to give).
    private func renew(refused: Bool) -> Result<Void, Failure> {
        do {
            guard let next = try core.freshPicture(refused: refused) else { return .failure(Failure(message: "")) }
            PictureCount.freshLink()
            VideoLog.note("fresh link (refused \(refused))")
            link = next
            let url = next.url
            if let onFresh { DispatchQueue.main.async { MainActor.assumeIsolated { onFresh(url) } } }
            return .success(())
        } catch {
            return .failure(Failure(message: error.message))
        }
    }

    /// A refusal (401, 403, 410), most often the old address after the network changed: one
    /// fresh link from the core for each network change (never two within 10 s), and the read
    /// goes on at the same byte. Refused again on the same network: the core's sentence.
    private func refused(_ load: Load) {
        let since = Date().timeIntervalSince(freshAt)
        if freshFor == network {
            // A fresh link for this network was refused too: the picture cannot show.
            return fail(load, line: nil, network: false)
        }
        if since < 10 {
            // Too soon after the last fresh link: the next try after the 10 s.
            waiting.append(load)
            queue.asyncAfter(deadline: .now() + (10 - since)) { [self] in retry(load) }
            return
        }
        freshFor = network
        freshAt = Date()
        switch renew(refused: true) {
        case .success: start(load)
        // The source could not be asked now (no network yet): tried again, with the waits.
        case .failure(let f) where f.message.isEmpty || lossSince != nil: again(load, network: true)
        case .failure(let f): fail(load, line: f.message, network: false)
        }
    }

    /// The network came back or changed, or the Mac woke: every waiting part is tried at once,
    /// and a refusal may get a fresh link again.
    func networkChanged() {
        queue.async { [self] in
            network += 1
            let all = waiting
            waiting.removeAll()
            VideoLog.note("network changed: \(all.count) parts tried again at once")
            for load in all where failed == nil && !load.request.isCancelled && !load.request.isFinished {
                start(load)
            }
        }
    }

    /// One part read: its speed (bytes a second, smoothed), told when it moves by a fifth or
    /// more (for Auto, DESIGN part 19). Small parts (under 64 KB) are not measured.
    private func measure(_ task: Int, to end: Int64) {
        guard let (at, from) = started.removeValue(forKey: task) else { return }
        let bytes = end - from
        let seconds = Date().timeIntervalSince(at)
        guard bytes >= 65_536, seconds > 0.01 else { return }
        let now = Double(bytes) / seconds
        speed = speed == 0 ? now : speed * 0.7 + now * 0.3
        guard toldSpeed == 0 || abs(speed - toldSpeed) / toldSpeed >= 0.2 else { return }
        toldSpeed = speed
        let told = UInt64(speed)
        if let onSpeed { DispatchQueue.main.async { MainActor.assumeIsolated { onSpeed(told) } } }
    }

    private func retry(_ load: Load) {
        guard let i = waiting.firstIndex(where: { $0 === load }) else { return }
        waiting.remove(at: i)
        guard failed == nil, !load.request.isCancelled, !load.request.isFinished else { return }
        start(load)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        // Even a request cancelled by a seek can carry a longer server deadline.
        guard let http = response as? HTTPURLResponse else { completionHandler(.cancel); return }
        let limited = PictureRetry.record(http, requested: dataTask.originalRequest?.url)
        guard let load = loads[dataTask.taskIdentifier] else {
            completionHandler(.cancel)
            return
        }
        load.probe = nil
        if limited {
            completionHandler(.cancel)
            loads.removeValue(forKey: dataTask.taskIdentifier)
            load.dropping = true
            return deferPart(load, seconds: max(0.5, PictureRetry.remaining(origin)))
        }
        switch http.statusCode {
        case 200, 206:
            if let range = http.value(forHTTPHeaderField: "Content-Range"), let slash = range.lastIndex(of: "/"),
               let size = Int64(range[range.index(after: slash)...]) {
                total = size
            } else if http.statusCode == 200, http.expectedContentLength > 0 {
                total = http.expectedContentLength
            }
            if let info = load.request.contentInformationRequest, info.contentLength == 0, let total {
                info.contentType = AVFileType.mp4.rawValue
                info.contentLength = total
                info.isByteRangeAccessSupported = true
            }
            // The network answers again.
            if lossSince != nil { VideoLog.note("reads work again") }
            lossSince = nil
            toldLong = false
            load.tries = 0
            completionHandler(.allow)
        case 401, 403, 410:
            completionHandler(.cancel)
            load.dropping = true
            loads.removeValue(forKey: dataTask.taskIdentifier)
            PictureCount.refused()
            VideoLog.note("refused \(http.statusCode)")
            refused(load)
        default:
            completionHandler(.cancel)
            load.dropping = true
            loads.removeValue(forKey: dataTask.taskIdentifier)
            VideoLog.note("answer \(http.statusCode)")
            again(load, network: false)
        }
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let load = loads[dataTask.taskIdentifier] else { return }
        PictureCount.got(data.count)
        load.request.dataRequest?.respond(with: data)
        load.from += Int64(data.count)
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        let begun = started.removeValue(forKey: task.taskIdentifier)
        guard let load = loads.removeValue(forKey: task.taskIdentifier), !load.dropping else { return }
        load.probe = nil
        if let error {
            if (error as NSError).code == NSURLErrorCancelled { return }
            VideoLog.note("read failed: \((error as NSError).code)")
            again(load, network: true)
            return
        }
        if let begun { started[task.taskIdentifier] = begun }
        measure(task.taskIdentifier, to: load.from)
        // One part read: the next part of the same piece, until AVFoundation has what it asked.
        if load.from <= load.to, failed == nil, !load.request.isCancelled, !load.request.isFinished {
            load.tries = 0
            start(load)
            return
        }
        load.request.finishLoading()
    }

    /// A failed or stalled read (no network, a timeout, a server error): the same part again,
    /// from the same byte, after about 1, 2, 4, 8 s and then each 15 s, and at once when the
    /// network comes back or changes (`networkChanged`). The AVPlayer item keeps waiting (the
    /// part is never ended with an error), so nothing is torn down. Past 2 minutes the player
    /// is told once (its plain words), and it still tries. Only one part waits at a time per ask
    /// of AVFoundation: never a run of requests.
    private func again(_ load: Load, network: Bool) {
        guard failed == nil, !load.request.isCancelled, !load.request.isFinished else { return }
        let now = Date()
        if lossSince == nil { lossSince = now }
        if !toldLong, let since = lossSince, now.timeIntervalSince(since) >= 120 {
            toldLong = true
            if let onLongWait { DispatchQueue.main.async { MainActor.assumeIsolated { onLongWait() } } }
        }
        let wait = Self.waits[min(load.tries, Self.waits.count - 1)]
        load.tries += 1
        load.dropping = false
        waiting.append(load)
        VideoLog.note("part again in \(Int(wait)) s (try \(load.tries), \(network ? "network" : "server"))")
        queue.asyncAfter(deadline: .now() + wait) { [self] in retry(load) }
    }

    private func fail(_ load: Load, line: String?, network: Bool) {
        let words = line ?? (network ? "No network: the video's picture cannot load. The sound plays."
                                     : "The video's picture cannot be shown now; its sound plays on.")
        failed = words
        wake?.cancel()
        wake = nil
        deferred.removeAll()
        waiting.removeAll()
        VideoLog.note("picture failed: \(words)")
        load.request.finishLoading(with: NSError(domain: "Needle", code: 2, userInfo: [NSLocalizedDescriptionKey: words]))
        for other in loads.values {
            other.dropping = true
            other.task?.cancel()
            other.request.finishLoading(with: NSError(domain: "Needle", code: 2, userInfo: [NSLocalizedDescriptionKey: words]))
        }
        loads.removeAll()
        if let onFailure { DispatchQueue.main.async { MainActor.assumeIsolated { onFailure(words, network) } } }
    }
}

/// One video's picture: a picture-only `AVPlayer` (muted; the file has no sound track; no AirPlay
/// of the picture; it pauses in the background), read through `PictureLoader`, kept in time with
/// Needle's clock:
/// - A jump of the clock (a seek, a new place, the start): an exact seek a little ahead (the
///   time a seek takes here lately), then `setRate(_:time:atHostTime:)` with the host time at
///   which the ear hears that place.
/// - Every 0.5 s: use a small rate correction for minor drift only. After a server wait or
///   a large gap, move directly to the place now heard.
@MainActor
final class PictureEngine: NSObject {
    struct Events {
        var firstFrame: (Int) -> Void = { _ in }
        var size: (Int, Int) -> Void = { _, _ in }
        var failed: (String, Bool) -> Void = { _, _ in }
        var placed: (Bool) -> Void = { _ in }
        /// The picture has waited for the network past the long limit (it still tries).
        var longWait: () -> Void = {}
        /// The picture had to wait for data while the sound went on.
        var stalled: () -> Void = {}
        /// The reader's measured speed (bytes a second), when it changes.
        var speed: (UInt64) -> Void = { _ in }
    }

    let player: AVPlayer
    private var item: AVPlayerItem
    private var loader: PictureLoader
    /// Every link this engine has read (a fresh one is still this picture).
    private(set) var urls: Set<String>
    /// Kept for the last frame and the test runs' measures.
    private(set) var output: AVPlayerItemVideoOutput
    private let events: Events
    private var observations: [NSKeyValueObservation] = []
    private var ready = false
    private var released = false
    private var timer: Timer?
    private var lastClock: PlaybackClock?
    private var clockRate: Float = 1
    private var shownRate: Float = 1
    private var seekTook = 0.35
    private var pausedForServer = false
    private var seeking = false
    private var lastSeekAt: CFTimeInterval = 0
    private let began = CACurrentMediaTime()
    private var firstShown = false
    private var startAt: Double = 0
    /// During a switch into this video: held at its first frame; the clock is still the song's.
    var holding = false {
        didSet {
            guard holding != oldValue else { return }
            // Let go (the clock is now this video's): where it is now is looked at at once.
            if oldValue { lastClock = nil }
            follow(VideoClock.shared.clock)
        }
    }

    /// The player's parts, made away from the main thread (the first of them took over a second
    /// there on a busy device: DESIGN part 17).
    struct Parts: @unchecked Sendable {
        let player: AVPlayer
        let item: AVPlayerItem
        let loader: PictureLoader
        let output: AVPlayerItemVideoOutput
    }

    nonisolated static func parts(link: PictureLink, core: Needle, screen: CGSize) -> Parts {
        let loader = PictureLoader(link: link, core: core)
        let asset = AVURLAsset(url: URL(string: "\(PictureLoader.scheme)://picture/\(UUID().uuidString).mp4")!)
        asset.resourceLoader.setDelegate(loader, queue: loader.queue)
        let item = AVPlayerItem(asset: asset)
        // A few seconds ahead: about one more 2 s fragment than is shown.
        item.preferredForwardBufferDuration = 6
        // No more lines than the screen needs, and at most 1080.
        let long = min(1920, max(screen.width, screen.height)), short = min(1080, min(screen.width, screen.height))
        item.preferredMaximumResolution = CGSize(width: long, height: short)
        // Its frames for the last frame only, in the decoder's own format (no conversion).
        let output = AVPlayerItemVideoOutput(pixelBufferAttributes: nil)
        item.add(output)
        let player = AVPlayer()
        player.isMuted = true
        player.allowsExternalPlayback = false
        player.automaticallyWaitsToMinimizeStalling = false
        player.preventsDisplaySleepDuringVideoPlayback = false
        player.audiovisualBackgroundPlaybackPolicy = .pauses
        player.actionAtItemEnd = .pause
        return Parts(player: player, item: item, loader: loader, output: output)
    }

    init(link: PictureLink, parts: Parts, events: Events) {
        urls = [link.url]
        self.events = events
        player = parts.player
        item = parts.item
        loader = parts.loader
        output = parts.output
        super.init()
        listen(loader)
    }

    private func listen(_ loader: PictureLoader) {
        let source = ObjectIdentifier(loader)
        loader.onFailure = { [weak self] line, network in
            guard let self, ObjectIdentifier(self.loader) == source else { return }
            self.fail(line, noDecoder: false, network: network)
        }
        loader.onFresh = { [weak self] url in self?.urls.insert(url) }
        loader.onLongWait = { [weak self] in self?.events.longWait() }
        loader.onSpeed = { [weak self] bytes in self?.events.speed(bytes) }
    }

    /// Another picture of the same video (Video quality: another height, DESIGN part 19): the
    /// same AVPlayer and the same place on screen; only its item is new, read through a new
    /// reader from the byte AVFoundation asks for the sound's second (the file is another one,
    /// so its bytes are not the old file's). The last frame stands in until the new picture is
    /// at the clock's place: no new player, no black frame, nothing moves, the sound goes on.
    func switchLink(_ link: PictureLink, core: Needle, screen: CGSize) {
        guard !released else { return }
        let next = Self.parts(link: link, core: core, screen: screen)
        let old = loader
        observations.removeAll()
        if let stall { NotificationCenter.default.removeObserver(stall) }
        item = next.item
        loader = next.loader
        output = next.output
        urls.insert(link.url)
        listen(next.loader)
        ready = false
        pausedForServer = false
        seeking = false
        lastClock = nil
        lastSeekAt = 0
        player.pause()
        events.placed(false)
        startAt = VideoClock.shared.heard()
        observe()
        player.replaceCurrentItem(with: next.item)
        old.close()
        VideoLog.note("picture link changed (quality): \(link.height) lines, same player")
    }

    /// The picture waited for data while the sound went on (one call for one stall).
    private var stall: NSObjectProtocol?

    private func observe() {
        stall = NotificationCenter.default.addObserver(forName: AVPlayerItem.playbackStalledNotification, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.released, !self.holding, !self.seeking, !self.loader.serverBlocked else { return }
                let c = VideoClock.shared.clock
                if c.playing, !c.waiting { self.events.stalled() }
            }
        }
        observations.append(item.observe(\.status, options: [.new]) { [weak self] item, _ in
            let status = item.status
            let observed = ObjectIdentifier(item)
            DispatchQueue.main.async { MainActor.assumeIsolated {
                guard let self, ObjectIdentifier(self.item) == observed else { return }
                self.status(status)
            } }
        })
        observations.append(item.observe(\.presentationSize, options: [.new]) { [weak self] item, _ in
            let size = item.presentationSize
            DispatchQueue.main.async { MainActor.assumeIsolated {
                if size.width > 0, size.height > 0 { self?.events.size(Int(size.width), Int(size.height)) }
            } }
        })
    }

    /// Starts reading, to show the frame of `at` (where the sound is heard, or a switch's place).
    func start(at: Double) {
        startAt = at
        observe()
        player.replaceCurrentItem(with: item)
        let timer = Timer(timeInterval: 0.5, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.correct() } }
        timer.tolerance = 0.05
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// A layer that shows this picture drew its first frame (any layer).
    func drawn() {
        guard !firstShown, !released else { return }
        firstShown = true
        let ms = Int((CACurrentMediaTime() - began) * 1000)
        VideoLog.note("first frame in \(ms) ms")
        events.firstFrame(ms)
    }

    /// The network came back or changed, or the Mac woke (DESIGN part 18): the waiting reads go
    /// at once, and the picture is placed at the clock's place again (the sound's).
    func networkChanged() {
        loader.networkChanged()
        lastClock = nil
        follow(VideoClock.shared.clock)
    }

    func release() {
        guard !released else { return }
        released = true
        timer?.invalidate()
        observations.removeAll()
        if let stall { NotificationCenter.default.removeObserver(stall); self.stall = nil }
        loader.close()
        player.pause()
        player.replaceCurrentItem(with: nil)
    }

    /// The frame shown now, copied at once (before the engine goes), made into a picture away
    /// from the main thread.
    func lastFrame() -> Task<NSImage?, Never>? {
        guard let buffer = output.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: nil) else { return nil }
        let box = PixelBox(buffer)
        return Task.detached(priority: .utility) {
            let image = CIImage(cvPixelBuffer: box.buffer)
            guard let cg = PixelBox.context.createCGImage(image, from: image.extent) else { return nil }
            return NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
        }
    }

    var itemTime: Double { player.currentTime().seconds }

    /// The picture context, made once at start away from the main thread.
    nonisolated static func warmContext() { _ = PixelBox.context }

    private func status(_ status: AVPlayerItem.Status) {
        guard !released else { return }
        switch status {
        case .readyToPlay where !ready:
            ready = true
            VideoLog.note("ready in \(Int((CACurrentMediaTime() - began) * 1000)) ms")
            guard !waitForServer() else { return }
            // The first place: the held one (a switch), else where the sound is.
            if holding {
                seek(to: startAt, moving: false)
            } else {
                let c = VideoClock.shared.clock
                lastClock = c
                seek(to: VideoClock.shared.heard(), moving: c.playing && !c.waiting)
            }
        case .failed:
            let error = item.error as NSError?
            VideoLog.note("item failed: \(error?.domain ?? "") \(error?.code ?? 0)")
            let decoder = [AVError.Code.decoderNotFound.rawValue, AVError.Code.decoderTemporarilyUnavailable.rawValue, AVError.Code.decodeFailed.rawValue,
                           AVError.Code.formatUnsupported.rawValue, AVError.Code.fileFormatNotRecognized.rawValue].contains(error?.code ?? 0)
                && error?.domain == AVFoundationErrorDomain
            if decoder {
                fail("This Mac cannot show this video. The sound plays.", noDecoder: true, network: false)
            } else {
                fail(nil, noDecoder: false, network: false)
            }
        default:
            break
        }
    }

    private var failedOnce = false

    private func fail(_ line: String?, noDecoder: Bool, network: Bool) {
        guard !failedOnce, !released else { return }
        failedOnce = true
        events.failed(line ?? "The video's picture cannot be shown now; its sound plays on.", noDecoder)
    }

    /// Pause only this muted picture. A seek or a network change during the wait
    /// cannot start more reads or put a stale frame back in motion.
    private func waitForServer() -> Bool {
        guard loader.serverBlocked else { return false }
        if !pausedForServer {
            pausedForServer = true
            lastClock = nil
            player.pause()
        }
        return true
    }

    /// One change of Needle's clock.
    func follow(_ c: PlaybackClock) {
        guard ready, !released, !waitForServer(), !seeking else { return }
        if pausedForServer {
            pausedForServer = false
            shownRate = clockRate
        }
        let moving = c.playing && !c.waiting && !holding
        let rate = Float(min(4, max(0.25, c.rate)))
        if rate != clockRate {
            clockRate = rate
            shownRate = rate
        }
        // Only a jump of the clock seeks here (a seek, a switch's new place, a new item); a
        // picture just behind is the 0.5 s check's.
        let before = lastClock
        lastClock = c
        let jumped = before.map { abs(c.position - VideoClock.at($0, c.atNs)) > 0.3 } ?? true
        if !holding, jumped {
            let target = VideoClock.shared.heard()
            if abs(itemTime - target) > 0.3 {
                seek(to: target, moving: moving)
                return
            }
        }
        moving ? anchor() : player.pause()
    }

    /// Moves at the clock's rate, with the frame of this place at the host time the ear hears it.
    private func anchor() {
        let place = itemTime
        // A host time in the past would tell AVPlayer to race through the missing frames.
        if place.isFinite, let host = VideoClock.shared.host(of: place), host > hostNowNs() {
            player.setRate(shownRate, time: .invalid, atHostTime: CMTime(value: CMTimeValue(host), timescale: 1_000_000_000))
        } else {
            player.rate = shownRate
        }
    }

    private func seek(to target: Double, moving: Bool) {
        guard target.isFinite, !seeking, !waitForServer() else { return }
        let c = VideoClock.shared.clock
        clockRate = Float(min(4, max(0.25, c.rate)))
        shownRate = clockRate
        let duration = item.duration.seconds
        var lead = moving ? seekTook * Double(clockRate) : 0
        if duration.isFinite, target + lead >= duration { lead = 0 }
        let to = max(0, target + lead)
        let owner = ObjectIdentifier(item)
        let started = CACurrentMediaTime()
        seeking = true
        lastSeekAt = started
        events.placed(false)
        player.pause()
        VideoLog.note(String(format: "seek to %.3f (lead %d ms)", to, Int(lead * 1000)))
        player.seek(to: CMTime(seconds: to, preferredTimescale: 90_000), toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] finished in
            DispatchQueue.main.async { MainActor.assumeIsolated {
                guard let self, !self.released, ObjectIdentifier(self.item) == owner else { return }
                self.seeking = false
                guard finished, !self.waitForServer() else {
                    self.lastClock = nil
                    return
                }
                let took = CACurrentMediaTime() - started
                VideoLog.note("seek ready in \(Int(took * 1000)) ms")
                // The next lead: what a seek while moving took here lately (at most 0.7 s).
                if moving, took <= 1.5 { self.seekTook = self.seekTook * 0.5 + min(0.7, max(0.1, took)) * 0.5 }
                // The clock, hold or rate may have changed during this seek. A slow
                // completion is never permission to replay the frames missed meanwhile.
                if took >= 4 { self.lastClock = nil }
                self.follow(VideoClock.shared.clock)
                if !self.seeking { self.events.placed(true) }
            } }
        }
    }

    /// Every 0.5 s: where the picture is against the sound.
    private func correct() {
        guard ready, !released, !holding, item.status == .readyToPlay, !waitForServer(), !seeking else { return }
        if pausedForServer || lastClock == nil {
            follow(VideoClock.shared.clock)
            if !seeking { events.placed(true) }
            return
        }
        let c = VideoClock.shared.clock
        let target = VideoClock.shared.heard()
        let drift = itemTime - target
        guard drift.isFinite else { return }
        let moving = c.playing && !c.waiting
        let now = CACurrentMediaTime()
        VideoLog.drift(drift, moving: moving)
        if !moving {
            if abs(drift) > 0.034, now - lastSeekAt > 1 { seek(to: target, moving: false) }
            return
        }
        let rate = clockRate
        // A seek at most once in four seconds. Never use a rate boost for a large gap
        // while that seek is unavailable.
        if abs(drift) > 0.3, now - lastSeekAt > 4 {
            seek(to: target, moving: true)
        } else if abs(drift) > 0.02, abs(drift) <= 0.3 {
            let nudged = pictureRate(rate, drift: drift)
            shownRate = nudged
            player.rate = nudged
        } else if shownRate != rate {
            shownRate = rate
            player.rate = rate
        } else if player.rate == 0 {
            anchor()
        }
    }
}

extension PictureEngine {
    /// A small, soft copy of the frame shown now, for Video glow: about 48 points wide, blurred,
    /// made away from the main thread.
    func glowFrame() -> Task<CGImage?, Never>? {
        guard let buffer = output.copyPixelBuffer(forItemTime: player.currentTime(), itemTimeForDisplay: nil) else { return nil }
        let box = PixelBox(buffer)
        return Task.detached(priority: .utility) {
            let image = CIImage(cvPixelBuffer: box.buffer)
            let scale = 48 / max(1, image.extent.width)
            let small = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
            let soft = small.clampedToExtent().applyingGaussianBlur(sigma: 3).cropped(to: small.extent)
            return PixelBox.context.createCGImage(soft, from: small.extent)
        }
    }
}

/// A frame handed to another thread (Core Video buffers may be read from any thread).
private final class PixelBox: @unchecked Sendable {
    static let context = CIContext(options: [.cacheIntermediates: false])
    let buffer: CVPixelBuffer
    init(_ buffer: CVPixelBuffer) { self.buffer = buffer }
}

/// Lines for the log about the picture (debug builds and the test runs; nothing in a release
/// build but the start and its failures), and the drift measures of the test runs.
enum VideoLog {
    nonisolated(unsafe) static var core: Needle?
    private static let lock = NSLock()
    nonisolated(unsafe) private static var drifts: [Double] = []

    static func note(_ line: String) {
        #if DEBUG
        core?.logInfo(message: "Video: " + line)
        #endif
    }

    /// The 0.5 s check's drift while the picture moves (debug builds only).
    static func drift(_ drift: Double, moving: Bool) {
        #if DEBUG
        guard moving else { return }
        lock.withLock {
            drifts.append(drift)
            if drifts.count > 4000 { drifts.removeFirst() }
        }
        #endif
    }

    static func takeDrifts() -> [Double] { lock.withLock { let all = drifts; drifts = []; return all } }
}
