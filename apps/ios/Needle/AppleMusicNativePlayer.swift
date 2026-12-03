import Foundation
import MusicKit

/// Apple Music songs on the iPhone and iPad, with Apple's own MusicKit player. From the outside
/// it acts as the Apple Music player page does on the other systems (its contract:
/// `assets/apple-music-player/PROTOCOL.md`): the same calls, the same states, the same error
/// codes. The core's queue directs it; it never plays anything by itself.
///
/// - The player is `ApplicationMusicPlayer.shared`: Needle's own queue, never the Music app's
///   (`SystemMusicPlayer` would take over the Music app's queue).
/// - Two ways to Apple's developer token, because Needle ships two ways:
///   - `apple`: Apple's automatic token (`DefaultMusicTokenProvider`). It works only when the
///     MusicKit App Service is on for the app's id (the TestFlight id `fyi.nnx.needle2`).
///   - `needle`: Needle's own token, from `Configuration.needleToken`, through Needle's own
///     `MusicTokenProvider`. For the SideStore file (`fyi.nnx.needle`), which each person signs
///     with their own Apple ID, so no App Service can be on. On this path catalogue songs are
///     read with `MusicDataRequest` (which uses the token provider, by Apple's documentation).
///   `automatic` tries Apple's first and takes Needle's when Apple gives none.
/// - The Music User Token and the storefront go to the caller in `.authorized`. This player
///   stores no token anywhere, and never prints one.
/// - Volume: MusicKit has no volume for a third-party app, and an app may not set the phone's
///   volume. `setVolume` keeps the value and says so (`canSetVolume` is false); the listener's
///   volume buttons work as always.
/// - The simulator cannot play Apple Music: there `load` fails at once with a plain line, and
///   nothing is asked of Apple.
/// - The lock screen, Control Center, CarPlay's Now Playing: while MusicKit's player has a song,
///   the system shows MusicKit's own Now Playing for Needle and sends the remote commands to
///   MusicKit's player. `systemNowPlaying` says when that starts and ends, so Needle's own Now
///   Playing code can stand aside and come back (see `Event.systemNowPlaying`).
///
/// Events come on `events`, in order, on the main actor. One reader.
@MainActor
final class AppleMusicNativePlayer {
    enum SongKind: String, Sendable {
        /// An Apple Music catalogue song id (digits).
        case song
        /// A song in the listener's own Apple Music library (`i.` ids).
        case librarySong = "library-song"
    }

    enum PlayState: String, Sendable {
        case loading, playing, paused, ended, failed
    }

    /// Why something failed: the codes of PROTOCOL.md. The listener sees the `plain` sentence.
    enum ErrorCode: String, Sendable {
        case notSignedIn = "not-signed-in"
        case noPlan = "no-plan"
        case notInCatalogue = "not-in-catalogue"
        case protectionFailed = "protection-failed"
        case network
        case tokenRefused = "token-refused"
        case unknown

        init(code: String?) { self = code.flatMap(ErrorCode.init(rawValue:)) ?? .unknown }

        /// PROTOCOL.md's sentence for the code.
        var plain: String {
            switch self {
            case .notSignedIn: "Sign in to Apple Music to play this song."
            case .noPlan: "This Apple Music account has no plan that plays full songs."
            case .notInCatalogue: "This song is not in the Apple Music catalogue for this country."
            case .protectionFailed: "The copy protection for Apple Music did not work on this device."
            case .network: "Apple Music cannot be reached. Check the network."
            case .tokenRefused: "Apple Music did not accept Needle's key."
            case .unknown: "Apple Music could not play this song."
            }
        }
    }

    /// A developer token or a Music User Token. Printing it never shows it.
    struct Secret: CustomStringConvertible, CustomDebugStringConvertible, Sendable {
        /// The secret itself: for the core and the system's credential store, never for a log.
        let value: String
        init(_ value: String) { self.value = value }
        var description: String { "Secret(\(value.utf8.count) bytes)" }
        var debugDescription: String { description }
    }

    /// Where the developer token comes from.
    enum TokenPath: String, Sendable {
        /// Apple's automatic token (the MusicKit App Service is on for this app's id).
        case apple
        /// Needle's own token, through Needle's `MusicTokenProvider`.
        case needle
    }

    enum TokenChoice: String, Sendable, CaseIterable {
        /// Apple's when Apple gives one, else Needle's.
        case automatic
        case apple
        case needle
    }

    struct Configuration {
        /// Needle's developer token, asked only on the `needle` path. `refused`: Apple refused
        /// the last one (ask the token service for a fresh one). Nil: there is no Needle token.
        var needleToken: (@Sendable (_ refused: Bool) async throws -> String)?
        var tokenChoice: TokenChoice = .automatic
        /// The listener's storefront (such as `us`), when the caller knows it. Else MusicKit's.
        var storefront: String?
        init(needleToken: (@Sendable (_ refused: Bool) async throws -> String)? = nil,
             tokenChoice: TokenChoice = .automatic, storefront: String? = nil) {
            self.needleToken = needleToken
            self.tokenChoice = tokenChoice
            self.storefront = storefront
        }
    }

    /// What the listener's Apple Music account can do (`MusicSubscription`).
    struct Plan: Sendable, Equatable {
        var canPlayCatalogue: Bool
        var canBecomeSubscriber: Bool
        var cloudLibrary: Bool
    }

    enum Event: Sendable {
        /// After `configure`. `authorized`: Needle may use Apple Music (MusicKit's permission;
        /// the token comes in `.authorized` right after when it does). `host` is `musickit`.
        case ready(authorized: Bool, storefront: String, host: String)
        /// Signed in: the caller hands `userToken` to the core (and keeps it in the Keychain).
        case authorized(userToken: Secret, storefront: String)
        case signedOut
        /// The account's plan, after a sign-in and before each catalogue song.
        case plan(Plan)
        /// Which developer token is in use, once known.
        case tokenPath(TokenPath)
        /// `preview` with `.playing` only: always false here (MusicKit plays whole songs or
        /// fails with `no-plan`).
        case state(PlayState, id: String, reason: ErrorCode?, preview: Bool?)
        /// About 4 a second while playing. Seconds; `duration` 0 while unknown.
        case time(position: Double, duration: Double)
        /// `detail` is Apple's own reason, for logs; never shown, never holds a token.
        case error(ErrorCode, plain: String, detail: String?)
        /// True: MusicKit's player has a song, so the system's Now Playing (lock screen, Control
        /// Center, CarPlay, AirPods) is MusicKit's, and the remote commands go to MusicKit's
        /// player. False: it has none any more; Needle's own Now Playing should be set again.
        case systemNowPlaying(Bool)
    }

    let events: AsyncStream<Event>
    private let sink: AsyncStream<Event>.Continuation
    private let player = ApplicationMusicPlayer.shared

    private var configuration = Configuration()
    private var configured = false
    /// Signed out by `unauthorize`: MusicKit's permission stays (only iOS Settings takes it
    /// back), so Needle itself refuses Apple Music until the next `authorize`.
    private var signedOut = false
    private var tokenPath: TokenPath?
    private var storefront: String?

    /// The loaded song. `generation` changes with every load and stop: work of an older one
    /// sends nothing.
    private var generation = 0
    private var loadedID: String?
    private var loadedKind = SongKind.song
    private var loadError: ErrorCode?
    private var loadErrorPlain: String?
    private var loadErrorDetail: String?
    private var loadTask: Task<Void, Never>?
    private var startAt: Double = 0
    private var startApplied = false
    private var duration: Double = 0
    private var lastState: PlayState?
    private var pausedByNeedle = false
    private var watcher: Task<Void, Never>?
    private var ownsNowPlaying = false
    /// The volume asked for. Kept only: see `canSetVolume`.
    private(set) var volume: Double = 1

    /// MusicKit gives third-party apps no volume.
    let canSetVolume = false
    /// MusicKit can change the speed (`playbackRate`), not the pitch on its own.
    let canSetSpeed = true

    #if targetEnvironment(simulator)
    static let canPlayHere = false
    #else
    static let canPlayHere = true
    #endif

    init() {
        (events, sink) = AsyncStream.makeStream(of: Event.self)
    }

    // MARK: Calls (as the page's messages)

    /// What applies: where the developer token comes from, and the storefront. Answers
    /// `.ready`, then `.authorized` when Needle may already use Apple Music. A second call only
    /// changes the configuration and answers `.ready` again.
    func configure(_ configuration: Configuration) {
        self.configuration = configuration
        if configuration.tokenChoice != .automatic || tokenPath == .needle && configuration.needleToken == nil {
            tokenPath = nil
        }
        if let s = configuration.storefront, !s.isEmpty { storefront = s }
        configured = true
        let authorized = MusicAuthorization.currentStatus == .authorized && !signedOut
        emit(.ready(authorized: authorized, storefront: storefront ?? "", host: "musickit"))
        if authorized {
            Task { await signIn(asking: false) }
        }
    }

    /// Asks for MusicKit's permission (iOS shows its own question once), checks the plan, gets
    /// the Music User Token and the storefront, and hands them over in `.authorized`.
    func authorize() {
        guard configured else { return notConfigured() }
        signedOut = false
        Task { await signIn(asking: true) }
    }

    /// Needle stops using Apple Music: the song stops, and the caller forgets the user token.
    /// MusicKit's permission and the phone's Apple ID stay; only iOS Settings changes those.
    func unauthorize() {
        guard configured else { return notConfigured() }
        signedOut = true
        stop()
        emit(.signedOut)
    }

    /// Stops what was there and readies one song: `.loading`, then `.paused` or `.failed`.
    func load(_ id: String, kind: SongKind = .song, startAt: Double? = nil) {
        guard configured else { return notConfigured() }
        stopSong(sendNowPlaying: false)
        generation += 1
        let gen = generation
        loadedID = id
        loadedKind = kind
        self.startAt = max(0, startAt ?? 0)
        startApplied = false
        setState(.loading)
        loadTask = Task { await self.prepare(id, kind, gen) }
    }

    /// Plays the loaded song (from `startAt` the first time). After a failed load it repeats
    /// that load's error.
    func play() {
        guard configured else { return notConfigured() }
        let gen = generation
        Task {
            await loadTask?.value // a play waits for its load
            guard gen == generation, let id = loadedID else {
                if gen == generation { fail(.unknown, plain: "No song is loaded.", detail: nil, id: nil) }
                return
            }
            if let code = loadError {
                fail(code, plain: loadErrorPlain ?? code.plain, detail: loadErrorDetail, id: id)
                return
            }
            do {
                pausedByNeedle = false
                if !startApplied {
                    startApplied = true
                    if startAt > 0 { player.playbackTime = startAt }
                }
                try await player.play()
                guard gen == generation else { return }
                takeNowPlaying()
                setState(.playing)
                watch(gen)
            } catch {
                guard gen == generation else { return }
                let (code, plain, detail) = Self.describe(error)
                fail(code, plain: plain, detail: detail, id: id)
            }
        }
    }

    func pause() {
        guard configured, loadedID != nil else { return }
        pausedByNeedle = true
        player.pause()
        if lastState == .playing { setState(.paused) }
    }

    func seek(to seconds: Double) {
        guard configured, loadedID != nil else { return }
        let s = max(0, duration > 0 ? min(seconds, duration) : seconds)
        if !startApplied { startAt = s } else { player.playbackTime = s }
    }

    /// 0.0 to 1.0. Kept, not applied: MusicKit gives an app no volume (`canSetVolume`).
    func setVolume(_ value: Double) {
        volume = min(1, max(0, value))
    }

    /// Changes the speed (1 is normal). For the later wiring of Speed; not in the protocol.
    func setSpeed(_ rate: Float) {
        player.state.playbackRate = max(0.5, min(2, rate))
    }

    /// Stops, forgets the song, and goes quiet: no more `state` or `time` for it.
    func stop() {
        guard configured else { return }
        stopSong(sendNowPlaying: true)
        generation += 1
    }

    // MARK: Signing in

    private func signIn(asking: Bool) async {
        var status = MusicAuthorization.currentStatus
        if status == .notDetermined, asking {
            status = await MusicAuthorization.request()
        }
        guard status == .authorized else {
            let detail = "authorization \(status.rawValue)"
            if asking {
                fail(.notSignedIn, plain: status == .notDetermined ? "Sign-in did not finish."
                     : "Needle may not use Apple Music. Allow it in Settings › Apps › Needle.", detail: detail, id: nil)
            }
            return
        }
        guard !signedOut else { return }
        if let plan = await currentPlan() { emit(.plan(plan)) }
        do {
            let (provider, developerToken) = try await tokenProvider()
            let user = try await provider.userToken(for: developerToken, options: [])
            let front = try await currentStorefront()
            guard !signedOut else { return }
            emit(.authorized(userToken: Secret(user), storefront: front))
        } catch {
            let (code, plain, detail) = Self.describe(error)
            fail(code == .unknown ? .notSignedIn : code, plain: plain, detail: detail, id: nil)
        }
    }

    private func currentPlan() async -> Plan? {
        guard let s = try? await MusicSubscription.current else { return nil }
        return Plan(canPlayCatalogue: s.canPlayCatalogContent, canBecomeSubscriber: s.canBecomeSubscriber,
                    cloudLibrary: s.hasCloudLibraryEnabled)
    }

    private func currentStorefront() async throws -> String {
        if let storefront { return storefront }
        let code = try await MusicDataRequest.currentCountryCode
        storefront = code
        return code
    }

    /// The token provider of the path in use, and a developer token from it. Sets MusicKit's
    /// provider for `MusicDataRequest` to it.
    private func tokenProvider(refused: Bool = false) async throws -> (any MusicTokenProvider, String) {
        let options: MusicTokenRequestOptions = refused ? .ignoreCache : []
        let choice = configuration.tokenChoice
        if tokenPath != .needle, choice != .needle {
            let apple = DefaultMusicTokenProvider()
            do {
                let token = try await apple.developerToken(options: options)
                use(.apple, apple)
                return (apple, token)
            } catch {
                if choice == .apple || configuration.needleToken == nil { throw error }
            }
        }
        guard let source = configuration.needleToken else { throw MusicTokenRequestError.developerTokenRequestFailed }
        let needle = NeedleTokenProvider(source)
        let token = try await needle.developerToken(options: options)
        use(.needle, needle)
        return (needle, token)
    }

    private func use(_ path: TokenPath, _ provider: any MusicTokenProvider) {
        if tokenPath != path || path == .needle {
            MusicDataRequest.tokenProvider = provider
        }
        if tokenPath != path {
            tokenPath = path
            emit(.tokenPath(path))
        }
    }

    // MARK: Loading

    private func prepare(_ id: String, _ kind: SongKind, _ gen: Int) async {
        guard Self.canPlayHere else {
            return loadFailed(.unknown, plain: "Apple Music cannot play in the simulator. Try it on an iPhone or iPad.",
                              detail: "SIMULATOR", gen)
        }
        guard MusicAuthorization.currentStatus == .authorized, !signedOut else {
            return loadFailed(.notSignedIn, plain: ErrorCode.notSignedIn.plain, detail: nil, gen)
        }
        do {
            if kind == .song, let plan = await currentPlan() {
                emit(.plan(plan))
                if !plan.canPlayCatalogue {
                    return loadFailed(.noPlan, plain: ErrorCode.noPlan.plain, detail: "canPlayCatalogContent false", gen)
                }
            }
            guard let song = try await find(id, kind) else {
                return loadFailed(.notInCatalogue, plain: ErrorCode.notInCatalogue.plain, detail: "no song for the id", gen)
            }
            guard gen == generation else { return }
            guard song.playParameters != nil else {
                return loadFailed(.notInCatalogue, plain: ErrorCode.notInCatalogue.plain, detail: "no playParameters", gen)
            }
            duration = song.duration ?? 0
            player.state.repeatMode = MusicPlayer.RepeatMode.none
            player.state.shuffleMode = MusicPlayer.ShuffleMode.off
            player.queue = ApplicationMusicPlayer.Queue(for: [song])
            try await player.prepareToPlay()
            guard gen == generation else { return }
            pausedByNeedle = true
            setState(.paused)
        } catch {
            guard gen == generation else { return }
            let (code, plain, detail) = Self.describe(error)
            loadFailed(code, plain: plain, detail: detail, gen)
        }
    }

    /// The song for MusicKit's queue. Catalogue songs: MusicKit's catalogue request on Apple's
    /// path; on Needle's, Apple Music API through `MusicDataRequest` (Needle's provider), decoded
    /// as MusicKit's own `Song`. Library songs: MusicKit's library on the phone first, then the
    /// API's library on Needle's path. A refused developer token is asked again once.
    private func find(_ id: String, _ kind: SongKind) async throws -> MusicKit.Song? {
        do {
            return try await findOnce(id, kind)
        } catch let e as MusicDataRequest.Error where e.status == 401 {
            _ = try await tokenProvider(refused: true)
            return try await findOnce(id, kind)
        }
    }

    private func findOnce(_ id: String, _ kind: SongKind) async throws -> MusicKit.Song? {
        let (_, _) = try await tokenProvider()
        let itemID = MusicItemID(id)
        switch kind {
        case .librarySong:
            var request = MusicLibraryRequest<MusicKit.Song>()
            request.filter(matching: \.id, equalTo: itemID)
            do {
                if let song = try await request.response().items.first { return song }
            } catch where tokenPath != .needle {
                throw error
            } catch {
                // Needle's path: the API's library below.
            }
            guard tokenPath == .needle, Self.safeID(id) else { return nil }
            return try await apiSong("v1/me/library/songs/\(id)")
        case .song:
            if tokenPath == .needle {
                guard Self.safeID(id) else { return nil }
                let front = try await currentStorefront()
                return try await apiSong("v1/catalog/\(front)/songs/\(id)")
            }
            let request = MusicCatalogResourceRequest<MusicKit.Song>(matching: \.id, equalTo: itemID)
            return try await request.response().items.first
        }
    }

    private func apiSong(_ path: String) async throws -> MusicKit.Song? {
        guard let url = URL(string: "https://api.music.apple.com/\(path)") else { return nil }
        do {
            let response = try await MusicDataRequest(urlRequest: URLRequest(url: url)).response()
            return try JSONDecoder().decode(MusicItemCollection<MusicKit.Song>.self, from: response.data).first
        } catch let e as MusicDataRequest.Error where e.status == 404 {
            return nil
        }
    }

    /// Ids go into a link: letters, digits, `.`, `-`, `_` only (as the core's client).
    private static func safeID(_ id: String) -> Bool {
        !id.isEmpty && id.count <= 128 && id.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || "._-".contains($0)) }
    }

    private func loadFailed(_ code: ErrorCode, plain: String, detail: String?, _ gen: Int) {
        guard gen == generation else { return }
        loadError = code
        loadErrorPlain = plain
        loadErrorDetail = detail
        fail(code, plain: plain, detail: detail, id: loadedID)
    }

    // MARK: Watching the player

    /// About 4 a second while a song is loaded: the state, and the time while playing.
    private func watch(_ gen: Int) {
        guard watcher == nil else { return }
        watcher = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                guard let self, gen == self.generation, !Task.isCancelled else { return }
                self.tick()
            }
        }
    }

    private func tick() {
        guard loadedID != nil, loadError == nil else { return }
        let status = player.state.playbackStatus
        let position = player.playbackTime
        let entry = player.queue.currentEntry
        switch status {
        case .playing, .seekingForward, .seekingBackward:
            pausedByNeedle = false
            setState(.playing)
            emit(.time(position: position, duration: duration))
        case .paused, .interrupted, .stopped:
            // MusicKit has no "ended": a song that played to its end leaves the player
            // stopped, or paused at (or back at the start of) its end, or with no entry.
            let atEnd = duration > 0 && position >= duration - 1.0
            let ended = lastState == .playing && !pausedByNeedle
                && (status == .stopped || entry == nil || atEnd || (status == .paused && position < 0.5))
            if ended {
                setState(.ended)
                watcher?.cancel()
                watcher = nil
                releaseNowPlaying()
            } else if lastState == .playing {
                setState(.paused)
            }
        @unknown default:
            break
        }
    }

    // MARK: Now Playing hooks

    private func takeNowPlaying() {
        guard !ownsNowPlaying else { return }
        ownsNowPlaying = true
        emit(.systemNowPlaying(true))
    }

    private func releaseNowPlaying() {
        guard ownsNowPlaying else { return }
        ownsNowPlaying = false
        emit(.systemNowPlaying(false))
    }

    // MARK: Helpers

    private func stopSong(sendNowPlaying: Bool) {
        loadTask?.cancel()
        loadTask = nil
        watcher?.cancel()
        watcher = nil
        if loadedID != nil {
            player.stop()
            player.queue = []
        }
        loadedID = nil
        loadError = nil
        loadErrorPlain = nil
        loadErrorDetail = nil
        duration = 0
        lastState = nil
        // A new load keeps the system's Now Playing with MusicKit (no flash of Needle's own
        // between two Apple Music songs); a stop gives it back.
        if sendNowPlaying { releaseNowPlaying() }
    }

    private func setState(_ state: PlayState, reason: ErrorCode? = nil) {
        guard let id = loadedID, state != lastState else { return }
        lastState = state
        emit(.state(state, id: id, reason: reason, preview: state == .playing ? false : nil))
    }

    private func fail(_ code: ErrorCode, plain: String, detail: String?, id: String?) {
        emit(.error(code, plain: plain, detail: detail))
        if id != nil, id == loadedID {
            lastState = nil
            setState(.failed, reason: code)
            watcher?.cancel()
            watcher = nil
            releaseNowPlaying()
        }
    }

    private func notConfigured() {
        emit(.error(.unknown, plain: "The player is not configured yet.", detail: nil))
    }

    private func emit(_ e: Event) { sink.yield(e) }

    /// MusicKit's and the system's errors as PROTOCOL.md's codes. `detail` names the error's
    /// kind and number only (never a token).
    static func describe(_ error: Error) -> (ErrorCode, String, String?) {
        if let e = error as? MusicTokenRequestError {
            let detail = "MusicTokenRequestError.\(e.rawValue)"
            switch e {
            case .developerTokenRequestFailed: return (.tokenRefused, ErrorCode.tokenRefused.plain, detail)
            case .privacyAcknowledgementRequired:
                return (.notSignedIn, "Open the Music app once and accept Apple's privacy note, then try again.", detail)
            case .userNotSignedIn:
                return (.notSignedIn, "Sign in with your Apple ID in Settings › Apps › Music, then try again.", detail)
            case .permissionDenied, .userTokenRevoked: return (.notSignedIn, ErrorCode.notSignedIn.plain, detail)
            case .userTokenRequestFailed: return (.unknown, "Apple Music did not let Needle sign in.", detail)
            case .unknown: return (.unknown, ErrorCode.unknown.plain, detail)
            @unknown default: return (.unknown, ErrorCode.unknown.plain, detail)
            }
        }
        if let e = error as? MusicSubscription.Error {
            let detail = "MusicSubscription.Error.\(e.rawValue)"
            return e == .privacyAcknowledgementRequired
                ? (.notSignedIn, "Open the Music app once and accept Apple's privacy note, then try again.", detail)
                : (.notSignedIn, ErrorCode.notSignedIn.plain, detail)
        }
        if let e = error as? MusicDataRequest.Error {
            let detail = "HTTP \(e.status) code \(e.code)"
            switch e.status {
            case 401: return (.tokenRefused, ErrorCode.tokenRefused.plain, detail)
            case 403 where e.code == 40303: return (.noPlan, ErrorCode.noPlan.plain, detail)
            case 403: return (.notSignedIn, ErrorCode.notSignedIn.plain, detail)
            case 404: return (.notInCatalogue, ErrorCode.notInCatalogue.plain, detail)
            case 500...: return (.network, ErrorCode.network.plain, detail)
            default: return (.unknown, ErrorCode.unknown.plain, detail)
            }
        }
        if let e = error as? URLError { return (.network, ErrorCode.network.plain, "URLError \(e.code.rawValue)") }
        if error is DecodingError { return (.unknown, ErrorCode.unknown.plain, "DecodingError") }
        let ns = error as NSError
        let detail = "\(ns.domain) \(ns.code)"
        // MediaPlayer's errors (MusicKit's player plays through it): MPError's numbers.
        if ns.domain == "MPErrorDomain" {
            switch ns.code {
            case 1: return (.notSignedIn, ErrorCode.notSignedIn.plain, detail)        // permissionDenied
            case 2: return (.noPlan, ErrorCode.noPlan.plain, detail)                  // cloudServiceCapabilityMissing
            case 3, 7: return (.network, ErrorCode.network.plain, detail)            // networkConnectionFailed, requestTimedOut
            case 4: return (.notInCatalogue, ErrorCode.notInCatalogue.plain, detail)  // notFound
            case 5: return (.unknown, "This song cannot play here.", detail)          // notSupported
            default: return (.unknown, ErrorCode.unknown.plain, detail)
            }
        }
        if ns.domain == NSURLErrorDomain { return (.network, ErrorCode.network.plain, detail) }
        return (.unknown, ErrorCode.unknown.plain, detail)
    }
}

/// Needle's own developer token for MusicKit (the `needle` path): MusicKit asks it for the
/// developer token and gets the Music User Token for it itself (`MusicUserTokenProvider`).
private final class NeedleTokenProvider: MusicUserTokenProvider, MusicDeveloperTokenProvider, @unchecked Sendable {
    private let source: @Sendable (Bool) async throws -> String

    init(_ source: @escaping @Sendable (Bool) async throws -> String) {
        self.source = source
        super.init()
    }

    func developerToken(options: MusicTokenRequestOptions) async throws -> String {
        let token = try await source(options.contains(.ignoreCache))
        guard !token.isEmpty else { throw MusicTokenRequestError.developerTokenRequestFailed }
        return token
    }
}
