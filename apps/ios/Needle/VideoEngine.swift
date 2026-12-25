import AVFoundation
import CoreImage
import Foundation
import UIKit

/// Music videos on the iPhone and iPad (DESIGN parts 11 to 17): the PICTURE only. The SOUND of a
/// video is Needle's own engine's, as any link stream's; nothing here plays or drives it, and
/// nothing here touches the audio session. The picture follows the core's clock.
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

/// Reads a picture link for AVFoundation: each piece the player asks for is read as bounded 1 MB
/// parts, one after another, with the link's headers (a custom URL scheme makes AVFoundation ask
/// here). All of it runs on one serial queue.
///
/// When the network goes away or changes (DESIGN part 18) the picture never ends and the item
/// never fails: AVFoundation's asks stay open (the last frame stands), and
/// - a failed or stalled part (no answer, the line cut, 8 s with no byte, a server error) is
///   asked again at the same byte after 1, 2, 4, 8 s, then every 15 s, and at once when the
///   system says the network is back or has changed (`NetworkWatch`); while it waits, new asks
///   wait too (never a run of requests);
/// - a refusal (401, 403, 410: the link belongs to the old address) gets a fresh link from the
///   core (`fresh_picture(true)`), at most one in 10 s, and the read goes on at the same byte,
///   as often as the network changes;
/// - past its time (within 30 s of `expires_at`): a fresh link (`fresh_picture(false)`) first;
/// - after 2 minutes without the picture the player says so (`Net.long`), and it still tries.
final class PictureLoader: NSObject, AVAssetResourceLoaderDelegate, URLSessionDataDelegate, @unchecked Sendable {
    static let scheme = "needle-picture"
    /// The most one request "to the end" asks for: AVFoundation asks again for the rest (it
    /// also lets go of a request once it holds enough ahead).
    private static let piece: Int64 = 8 * 1024 * 1024
    /// Each request asks at most this much: a service slows a long request to about the
    /// video's own rate (proved on Android: 382 KB/s for one long request against 1.4 to 5.9 MB/s
    /// for 1 MB parts), so every ask is read as bounded 1 MB parts, one after another.
    private static let part: Int64 = 1024 * 1024
    /// The waits between tries while the picture cannot be read (DESIGN part 18).
    static let waits: [Double] = [1, 2, 4, 8, 15]
    /// After this long without the picture the player says so; it still tries.
    static let longLimit: Double = 120
    /// A fresh link at most once in this time (DESIGN part 18, point 6).
    static let freshGap: Double = 10

    /// How the reading goes: fine, waiting for the network, or waiting past the long limit.
    enum Net: Sendable, Equatable { case fine, waiting, long }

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
    /// The parts on their way, by task.
    private var loads: [Int: Load] = [:]
    /// The asks that wait for the next try.
    private var held: [Load] = []
    private var total: Int64?
    private var closed = false
    // While the picture cannot be read.
    private var downSince: CFTimeInterval?
    private var outage = 0
    private var step = 0
    private var retry: DispatchWorkItem?
    private var needsFresh = false
    private var lastFresh: CFTimeInterval = -1000
    private var watch: UUID?
    /// Told on the main thread: how the reading goes, each fresh link's address, and that the
    /// file behind the link is another one now (another size: the engine starts again).
    var onState: (@MainActor @Sendable (Net) -> Void)?
    var onFresh: (@MainActor @Sendable (String) -> Void)?
    var onChanged: (@MainActor @Sendable () -> Void)?
    /// The measured speed in bytes a second (from whole parts), told when it moves by a fifth.
    var onSpeed: (@MainActor @Sendable (UInt64) -> Void)?
    private var speed: Double = 0
    private var toldSpeed: Double = 0

    final class Load {
        let request: AVAssetResourceLoadingRequest
        var from: Int64
        let to: Int64
        var task: URLSessionDataTask?
        fileprivate var probe: PictureRetry.Probe?
        /// The link this part was asked from (a refusal of an older link needs no new one).
        var askedFrom = ""
        /// This request is being given up by us (a refusal, a retry): its end is not news.
        var dropping = false
        /// The part on its way: when it was asked and what it brought (the speed's measure).
        var partAsked: CFTimeInterval = 0
        var partBytes = 0
        init(_ request: AVAssetResourceLoadingRequest, from: Int64, to: Int64) {
            self.request = request
            self.from = from
            self.to = to
        }
        var gone: Bool { request.isCancelled || request.isFinished }
    }

    init(link: PictureLink, core: Needle) {
        self.link = link
        self.origin = PictureRetry.origin(URL(string: link.url))
        self.core = core
        super.init()
        let config = URLSessionConfiguration.ephemeral
        // A part with no byte for 8 s counts as stalled: asked again.
        config.timeoutIntervalForRequest = 8
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.httpMaximumConnectionsPerHost = 2
        // No waiting inside URLSession for a network: the waits are this reader's own.
        config.waitsForConnectivity = false
        let ops = OperationQueue()
        ops.underlyingQueue = queue
        ops.maxConcurrentOperationCount = 1
        session = URLSession(configuration: config, delegate: self, delegateQueue: ops)
        watch = NetworkWatch.shared.listen { [weak self] change in self?.networkChanged(change) }
    }

    /// Ends every request (the engine is let go).
    func close() {
        if let watch { NetworkWatch.shared.stop(watch) }
        queue.async { [self] in
            closed = true
            retry?.cancel()
            retry = nil
            for load in loads.values { load.dropping = true; load.task?.cancel() }
            loads.removeAll()
            held.removeAll()
            wake?.cancel()
            wake = nil
            deferred.removeAll()
            session.invalidateAndCancel()
        }
    }

    /// Another link for the same picture (the core gave one, the same size): read from it now.
    func adopt(_ next: PictureLink) {
        queue.async { [self] in
            guard !closed, next.url != link.url else { return }
            let previous = origin
            link = next
            if previous != origin, !deferred.isEmpty {
                wake?.cancel()
                resumeDeferred()
            }
            VideoLog.note("picture link taken from the core")
            if needsFresh || downSince != nil {
                needsFresh = false
                step = 0
                tryAgain()
            }
        }
    }

    // MARK: AVFoundation asks

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
        if closed {
            request.finishLoading(with: NSError(domain: "Needle", code: 1, userInfo: [NSLocalizedDescriptionKey: "closed"]))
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
        // While the picture waits, a new ask waits for the next try too.
        if downSince != nil || needsFresh { hold(load) } else { send(load) }
        return true
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        deferred.removeAll { $0.request === request }
        for (id, load) in loads where load.request === request {
            load.dropping = true
            load.task?.cancel()
            loads.removeValue(forKey: id)
        }
        held.removeAll { $0.request === request }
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
        guard !closed else { return }
        let pending = deferred
        deferred.removeAll()
        for load in pending { send(load) }
    }

    /// One bounded 1 MB part of the ask, from its next byte (never open-ended).
    private func send(_ load: Load) {
        guard !closed, !load.gone else { return }
        let wait = PictureRetry.remaining(origin)
        if wait > 0 { return deferPart(load, seconds: wait) }
        if let expires = link.expiresAt, expires < Int64(Date().timeIntervalSince1970) + 30,
           CACurrentMediaTime() - lastFresh >= Self.freshGap {
            // Past its time: a fresh one first (if none comes, the old one is tried).
            _ = renew(refused: false)
        }
        guard let url = URL(string: link.url) else { return hold(load) }
        // Renewal can change the origin while this request is waiting.
        let admission = PictureRetry.enter(origin)
        if admission.delay > 0 { return deferPart(load, seconds: admission.delay) }
        load.probe = admission.probe
        var asked = URLRequest(url: url)
        for header in link.headers { asked.setValue(header.value, forHTTPHeaderField: header.name) }
        let end = min(load.to, load.from + Self.part - 1)
        asked.setValue("bytes=\(load.from)-\(end)", forHTTPHeaderField: "Range")
        let task = session.dataTask(with: asked)
        load.dropping = false
        load.task = task
        load.askedFrom = link.url
        load.partAsked = CACurrentMediaTime()
        load.partBytes = 0
        loads[task.taskIdentifier] = load
        PictureCount.request()
        VideoLog.note("request \(PictureCount.now.requests) bytes \(load.from)-\(load.to)")
        task.resume()
    }

    /// A fresh link from the core (it asks the source: never on the main thread).
    private func renew(refused: Bool) -> Bool {
        lastFresh = CACurrentMediaTime()
        do {
            guard let next = try core.freshPicture(refused: refused) else { return false }
            PictureCount.freshLink()
            VideoLog.note("fresh link (refused \(refused))")
            link = next
            let url = next.url
            if let onFresh { DispatchQueue.main.async { MainActor.assumeIsolated { onFresh(url) } } }
            return true
        } catch {
            VideoLog.note("no fresh link: \(Store.words(error))")
            return false
        }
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
            var size: Int64?
            if let range = http.value(forHTTPHeaderField: "Content-Range"), let slash = range.lastIndex(of: "/") {
                size = Int64(range[range.index(after: slash)...])
            } else if http.statusCode == 200, http.expectedContentLength > 0 {
                size = http.expectedContentLength
            }
            if let size, let total, size != total {
                // Another file behind the link now (another size): its bytes do not go on from
                // here. The engine starts again from the core's link.
                completionHandler(.cancel)
                drop(dataTask)
                VideoLog.note("picture file changed (\(total) -> \(size) bytes)")
                closed = true
                if let onChanged { DispatchQueue.main.async { MainActor.assumeIsolated { onChanged() } } }
                return
            }
            if let size { total = size }
            if let info = load.request.contentInformationRequest, info.contentLength == 0, let total {
                info.contentType = AVFileType.mp4.rawValue
                info.contentLength = total
                info.isByteRangeAccessSupported = true
            }
            completionHandler(.allow)
            if downSince != nil { back() }
        case 401, 403, 410:
            completionHandler(.cancel)
            drop(dataTask)
            PictureCount.refused()
            VideoLog.note("refused \(http.statusCode)")
            // Asked from an older link: the newer one is tried at once.
            if load.askedFrom != link.url { return send(load) }
            needsFresh = true
            down(load, why: "refused \(http.statusCode)")
            // A fresh link at once (unless one was asked less than 10 s ago).
            retry?.cancel()
            retry = nil
            tryAgain()
        default:
            completionHandler(.cancel)
            drop(dataTask)
            down(load, why: "answer \(http.statusCode)")
        }
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let load = loads[dataTask.taskIdentifier], !load.dropping else { return }
        PictureCount.got(data.count)
        load.request.dataRequest?.respond(with: data)
        load.from += Int64(data.count)
        load.partBytes += data.count
    }

    /// A whole part's speed (at least 256 KB, so the asking time counts little), eased.
    private func measured(_ load: Load) {
        let took = CACurrentMediaTime() - load.partAsked
        guard load.partBytes >= 256 * 1024, took > 0.01 else { return }
        let now = Double(load.partBytes) / took
        speed = speed == 0 ? now : speed * 0.6 + now * 0.4
        guard toldSpeed == 0 || abs(speed - toldSpeed) > toldSpeed * 0.2, let onSpeed else { return }
        toldSpeed = speed
        let told = UInt64(speed)
        DispatchQueue.main.async { MainActor.assumeIsolated { onSpeed(told) } }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let load = loads.removeValue(forKey: task.taskIdentifier), !load.dropping else { return }
        load.probe = nil
        if let error {
            if (error as NSError).code == NSURLErrorCancelled { return }
            // Cut, stalled (8 s with no byte), no network: from the byte it got to.
            return down(load, why: "read failed \((error as NSError).code)")
        }
        measured(load)
        // The ask's next part, until all of it is read (or AVFoundation let go of it).
        if load.from <= load.to, !load.gone { return send(load) }
        load.request.finishLoading()
    }

    private func drop(_ task: URLSessionTask) {
        guard let load = loads.removeValue(forKey: task.taskIdentifier) else { return }
        load.dropping = true
        load.task = nil
    }

    // MARK: Waiting for the network (DESIGN part 18)

    /// A part could not be read: it waits for the next try (the item goes on, the frame stands).
    private func down(_ load: Load, why: String) {
        VideoLog.note("picture waits: \(why)")
        if downSince == nil {
            downSince = CACurrentMediaTime()
            outage += 1
            step = 0
            tell(.waiting)
            let this = outage
            queue.asyncAfter(deadline: .now() + Self.longLimit) { [weak self] in
                guard let self, !self.closed, self.downSince != nil, self.outage == this else { return }
                self.tell(.long)
            }
        }
        hold(load)
    }

    private func hold(_ load: Load) {
        load.task = nil
        if !held.contains(where: { $0 === load }) { held.append(load) }
        if retry == nil { schedule() }
    }

    /// The next try: after the next wait (1, 2, 4, 8, then 15 s), or after `seconds`.
    private func schedule(after seconds: Double? = nil) {
        retry?.cancel()
        let wait = seconds ?? Self.waits[min(step, Self.waits.count - 1)]
        if seconds == nil { step += 1 }
        let item = DispatchWorkItem { [weak self] in self?.tryAgain() }
        retry = item
        queue.asyncAfter(deadline: .now() + wait, execute: item)
    }

    /// Tries the waiting asks again: a fresh link first when the old one was refused.
    private func tryAgain() {
        retry?.cancel()
        retry = nil
        guard !closed else { return }
        let wait = PictureRetry.remaining(origin)
        if wait > 0 { return schedule(after: wait) }
        held.removeAll { $0.gone }
        if needsFresh {
            let since = CACurrentMediaTime() - lastFresh
            if since < Self.freshGap { return schedule(after: Self.freshGap - since) }
            // One ask for each refusal (DESIGN part 18, point 6): with none, the next try reads
            // the link it has; a new refusal may ask again.
            needsFresh = false
            guard renew(refused: true) else { return schedule() }
        }
        let waiting = held
        held = []
        for load in waiting { send(load) }
    }

    /// A part was answered: the waiting is over; every waiting ask goes on at once.
    private func back() {
        let lasted = CACurrentMediaTime() - (downSince ?? CACurrentMediaTime())
        VideoLog.note(String(format: "picture back after %.1f s", lasted))
        downSince = nil
        step = 0
        retry?.cancel()
        retry = nil
        tell(.fine)
        let waiting = held
        held = []
        for load in waiting { send(load) }
    }

    /// The system says the network is back or has changed: try now, from the first wait again.
    private func networkChanged(_ change: NetworkWatch.Change) {
        queue.async { [self] in
            guard !closed, change != .gone else { return }
            if change == .changed {
                // Parts on their way over the old network: asked again on the new one, at the
                // byte they got to.
                for (id, load) in loads {
                    load.dropping = true
                    load.probe = nil
                    load.task?.cancel()
                    loads.removeValue(forKey: id)
                    if !held.contains(where: { $0 === load }) { held.append(load) }
                }
            }
            guard !held.isEmpty || needsFresh else { return }
            step = 0
            retry?.cancel()
            retry = nil
            tryAgain()
        }
    }

    private func tell(_ state: Net) {
        guard let onState else { return }
        DispatchQueue.main.async { MainActor.assumeIsolated { onState(state) } }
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
        /// How the reading goes (DESIGN part 18): the frame stands while it waits.
        var network: (PictureLoader.Net) -> Void = { _ in }
        /// The file behind the link is another one now: start again from the core's link.
        var restart: () -> Void = {}
        /// The picture waited for data while the sound went on (one call for one stall).
        var stalled: () -> Void = {}
        /// The reader's measured speed, bytes a second.
        var speed: (UInt64) -> Void = { _ in }
    }

    let player: AVPlayer
    /// The picture file read now; another quality of the same video is another item in the same
    /// player (`swap`, DESIGN part 19).
    private var item: AVPlayerItem
    private var loader: PictureLoader
    /// Every link of the file read now (a fresh one is still this picture).
    private(set) var urls: Set<String>
    /// Kept for the last frame and the test runs' measures.
    private(set) var output: AVPlayerItemVideoOutput
    private let events: Events
    /// The item's watches (made again for another item), and the player's own.
    private var observations: [NSKeyValueObservation] = []
    private var playerWatch: NSKeyValueObservation?
    private var stallNote: NSObjectProtocol?
    /// One stall told; told again only after the picture played on.
    private var stalledNow = false
    /// The link another item is being made for (the newest wins).
    private(set) var swapping: String?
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
    /// The picture cannot be read now (DESIGN part 18): no correction until it is back, then
    /// one look at the sound's clock.
    private var waitingNet = false
    /// The link's size, for a link the core gives later for the same picture.
    private(set) var linkSize: (width: UInt32, height: UInt32)
    /// No screen shows the picture now (the player closed, the app in front): the engine and its
    /// item are kept, paused (no decoding), so the player opens again at once (PORT-1123 P5).
    var parked = false {
        didSet {
            guard parked != oldValue, !released else { return }
            if parked {
                player.pause()
            } else {
                lastClock = nil
                follow(VideoClock.shared.clock)
            }
        }
    }

    // What the owner's "Video facts" say: corrections in the last minute, the worst distance.
    private var seekTimes: [CFTimeInterval] = []
    private var rateTimes: [CFTimeInterval] = []
    private var worst: [(at: CFTimeInterval, drift: Double)] = []

    struct Facts {
        let seeks: Int
        let rates: Int
        let worstMs: Int
        let dropped: Int
    }

    /// The last minute's corrections, the worst distance from the clock, the frames dropped.
    func facts() -> Facts {
        let now = CACurrentMediaTime()
        let dropped = item.accessLog()?.events.reduce(0) { $0 + max(0, $1.numberOfDroppedVideoFrames) } ?? 0
        return Facts(seeks: seekTimes.filter { now - $0 < 60 }.count, rates: rateTimes.filter { now - $0 < 60 }.count,
                     worstMs: Int((worst.filter { now - $0.at < 60 }.map { abs($0.drift) }.max() ?? 0) * 1000), dropped: dropped)
    }

    private func note(_ list: inout [CFTimeInterval]) {
        let now = CACurrentMediaTime()
        list.append(now)
        list.removeAll { now - $0 > 60 }
    }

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

    /// One picture file's parts: its reader, its item, its frames.
    struct ItemParts: @unchecked Sendable {
        let item: AVPlayerItem
        let loader: PictureLoader
        let output: AVPlayerItemVideoOutput
    }

    nonisolated static func itemParts(link: PictureLink, core: Needle, screen: CGSize) -> ItemParts {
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
        return ItemParts(item: item, loader: loader, output: output)
    }

    nonisolated static func parts(link: PictureLink, core: Needle, screen: CGSize) -> Parts {
        let file = itemParts(link: link, core: core, screen: screen)
        let (item, loader, output) = (file.item, file.loader, file.output)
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
        linkSize = (link.width, link.height)
        self.events = events
        player = parts.player
        item = parts.item
        loader = parts.loader
        output = parts.output
        super.init()
        hookLoader()
    }

    private func hookLoader() {
        loader.onFresh = { [weak self] url in self?.urls.insert(url) }
        let source = ObjectIdentifier(loader)
        loader.onState = { [weak self] state in
            guard let self, ObjectIdentifier(self.loader) == source else { return }
            self.network(state)
        }
        loader.onChanged = { [weak self] in
            guard let self, !self.released, ObjectIdentifier(self.loader) == source else { return }
            self.events.restart()
        }
        loader.onSpeed = { [weak self] bytes in self?.events.speed(bytes) }
    }

    /// Another picture of the same video (another quality, DESIGN part 19): another file, read
    /// in the same player on the same layers, at the sound's second. The last frame stands in
    /// (`placed` is false until the new item is at the clock's place).
    func swap(to link: PictureLink, core: Needle, screen: CGSize) {
        guard !released, swapping != link.url else { return }
        swapping = link.url
        events.placed(false)
        VideoLog.note("picture swaps to \(link.width)x\(link.height)")
        Task { [weak self] in
            let file = await Task.detached(priority: .userInitiated) { PictureEngine.itemParts(link: link, core: core, screen: screen) }.value
            guard let self, !self.released, self.swapping == link.url else { file.loader.close(); return }
            self.swapping = nil
            self.install(file, link: link)
        }
    }

    private func install(_ file: ItemParts, link: PictureLink) {
        observations.removeAll()
        if let stallNote { NotificationCenter.default.removeObserver(stallNote) }
        stallNote = nil
        loader.close()
        item = file.item
        loader = file.loader
        output = file.output
        urls = [link.url]
        linkSize = (link.width, link.height)
        hookLoader()
        ready = false
        waitingNet = false
        pausedForServer = false
        seeking = false
        stalledNow = false
        lastClock = nil
        lastSeekAt = 0
        player.pause()
        watchItem()
        player.replaceCurrentItem(with: item)
    }

    /// A link the core gives for this same picture (after a network change, a refusal): the
    /// reader goes on from it; the player and its item stay.
    func adopt(_ link: PictureLink) {
        guard !released, !urls.contains(link.url) else { return }
        urls.insert(link.url)
        loader.adopt(link)
    }

    /// The reader waits for the network, or is back: back, the picture looks at the sound's
    /// clock again at once (a seek when it is off), as after a jump.
    private func network(_ state: PictureLoader.Net) {
        guard !released else { return }
        let waiting = state != .fine
        if waiting != waitingNet {
            waitingNet = waiting
            VideoLog.note(waiting ? "picture waits for the network" : "picture back: follows the clock")
            if waiting {
                player.pause()
            } else {
                lastClock = nil
                follow(VideoClock.shared.clock)
            }
        }
        events.network(state)
    }

    /// Starts reading, to show the frame of `at` (where the sound is heard, or a switch's place).
    func start(at: Double) {
        startAt = at
        watchItem()
        // Waiting to play for want of data while the sound goes on: a stall (DESIGN part 19).
        playerWatch = player.observe(\.timeControlStatus, options: [.new]) { [weak self] player, _ in
            let status = player.timeControlStatus
            let reason = player.reasonForWaitingToPlay
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.timeControl(status, reason) } }
        }
        player.replaceCurrentItem(with: item)
        let timer = Timer(timeInterval: 0.5, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.correct() } }
        timer.tolerance = 0.05
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    private func watchItem() {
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
        stallNote = NotificationCenter.default.addObserver(forName: AVPlayerItem.playbackStalledNotification, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.stalled("its data ran out") }
        }
    }

    private func timeControl(_ status: AVPlayer.TimeControlStatus, _ reason: AVPlayer.WaitingReason?) {
        if status == .playing { stalledNow = false; return }
        if status == .waitingToPlayAtSpecifiedRate, reason == .toMinimizeStalls { stalled("waiting for data") }
    }

    /// The picture waits for data while the sound's clock goes on: told once for this stall.
    private func stalled(_ why: String) {
        let c = VideoClock.shared.clock
        guard ready, firstShown, !released, !stalledNow, !loader.serverBlocked, !holding, !parked, !seeking, c.playing, !c.waiting,
              CACurrentMediaTime() - lastSeekAt > 1 else { return }
        stalledNow = true
        VideoLog.note("picture stalled (\(why))")
        events.stalled()
    }

    /// A layer that shows this picture drew its first frame (any layer).
    func drawn() {
        guard !firstShown, !released else { return }
        firstShown = true
        let ms = Int((CACurrentMediaTime() - began) * 1000)
        VideoLog.note("first frame in \(ms) ms")
        events.firstFrame(ms)
    }

    func release() {
        guard !released else { return }
        released = true
        timer?.invalidate()
        observations.removeAll()
        playerWatch = nil
        if let stallNote { NotificationCenter.default.removeObserver(stallNote) }
        stallNote = nil
        loader.close()
        player.pause()
        player.replaceCurrentItem(with: nil)
    }

    /// The frame shown now, copied at once (before the engine goes), made into a picture away
    /// from the main thread.
    func lastFrame() -> Task<UIImage?, Never>? {
        guard let buffer = output.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: nil) else { return nil }
        let box = PixelBox(buffer)
        return Task.detached(priority: .utility) {
            let image = CIImage(cvPixelBuffer: box.buffer)
            guard let cg = PixelBox.context.createCGImage(image, from: image.extent) else { return nil }
            return UIImage(cgImage: cg)
        }
    }

    var itemTime: Double { player.currentTime().seconds }

    /// A small copy of the frame shown now (for "Video glow"): 48 points wide, made away from the
    /// main thread.
    func smallFrame() -> Task<UIImage?, Never>? {
        guard let buffer = output.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: nil) else { return nil }
        let box = PixelBox(buffer)
        return Task.detached(priority: .utility) {
            let image = CIImage(cvPixelBuffer: box.buffer)
            let scale = 48 / max(1, image.extent.width)
            let small = image.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
            guard let cg = PixelBox.context.createCGImage(small, from: small.extent) else { return nil }
            return UIImage(cgImage: cg)
        }
    }

    /// The picture context, made once at start away from the main thread.
    nonisolated static func warmContext() { _ = PixelBox.context }

    private func status(_ status: AVPlayerItem.Status) {
        guard !released else { return }
        switch status {
        case .readyToPlay where !ready:
            ready = true
            VideoLog.note("ready in \(Int((CACurrentMediaTime() - began) * 1000)) ms")
            guard !parked, !waitForServer() else { return }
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
                fail("This \(Device.name.lowercased()) cannot show this video. The sound plays.", noDecoder: true, network: false)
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
        // While the picture waits for the network, nothing moves it: back, it looks again.
        guard ready, !released, !waitingNet, !waitForServer(), !seeking else { return }
        if pausedForServer {
            pausedForServer = false
            shownRate = clockRate
        }
        let moving = c.playing && !c.waiting && !holding && !parked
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
        if !holding, !parked, jumped {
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
        note(&seekTimes)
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
        guard ready, !released, !holding, !parked, !waitingNet, item.status == .readyToPlay, !waitForServer(), !seeking else { return }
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
        if moving {
            worst.append((now, drift))
            worst.removeAll { now - $0.at > 60 }
        }
        if !moving {
            // Still: the right frame, once, at most one seek a second.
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
            if abs(nudged - shownRate) > 0.004 { note(&rateTimes) }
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
