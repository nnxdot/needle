import AVFoundation
import Foundation
import MediaPlayer
import SwiftUI

/// Apple Music on the iPhone and iPad: the developer pass for the core's catalogue calls, the
/// MusicKit player the core drives as its outside player, and the sign-in. Apple Music has no
/// place of its own (DESIGN part 9): its music is in the library, marked; its row is in
/// Settings beside the music server's.

// MARK: - The pass

/// Apple's developer pass for the core's catalogue calls, from Needle's token service
/// (`GET https://needle.nnx.fyi/api/apple-music-token`, `{ "token": "…", "expires": <unix s> }`,
/// 503 when it has no key). Kept in memory only: never on disk, never in a log. Asked again
/// when under 30 minutes are left or when Apple refused it, at most once a minute.
///
/// The pass is asked only while the listener is signed in to Apple Music (or signing in now):
/// with no sign-in the core gets none, so it sends no request to Apple, and the token service
/// is never asked (`open`).
final class AppleMusicPass: AppleMusicTokens, @unchecked Sendable {
    static let service = URL(string: "https://needle.nnx.fyi/api/apple-music-token")!

    /// What one ask of the service gave.
    enum Answer: Equatable {
        case token(String, Int64)
        case notSetUp
        case noNetwork
        case failed(String)
    }

    enum State: Equatable { case unknown, ready, notSetUp, noNetwork, failed(String) }

    private let lock = NSLock()
    private var token: (String, Int64)?
    private var asked: Date?
    private var open = false
    private var _state = State.unknown
    private var _asks = 0
    /// One ask of the service (the network; tests give their own).
    private let ask: @Sendable () -> Answer
    private let now: @Sendable () -> Date

    init(ask: @escaping @Sendable () -> Answer = AppleMusicPass.askService, now: @escaping @Sendable () -> Date = { Date() }) {
        self.ask = ask
        self.now = now
    }

    /// How the last ask went.
    var state: State { lock.withLock { _state } }
    /// How many times the service was asked (tests: none without a sign-in).
    var asks: Int { lock.withLock { _asks } }
    /// The pass may be asked: signed in, or signing in now.
    var isOpen: Bool { lock.withLock { open } }

    func setOpen(_ on: Bool) {
        lock.withLock {
            open = on
            // Signed out: the kept pass goes too.
            if !on { token = nil }
        }
    }

    /// The core's call (`AppleMusicTokens`), from a thread of its own: blocks on the network.
    func developerToken(refused: Bool) -> String? {
        lock.withLock { () -> String? in
            guard open else { return nil }
            if refused { token = nil }
            let clock = now()
            let seconds = Int64(clock.timeIntervalSince1970)
            if let kept = token, kept.1 - seconds > 30 * 60 { return kept.0 }
            if asked.map({ clock.timeIntervalSince($0) >= 60 }) ?? true {
                asked = clock
                _asks += 1
                switch ask() {
                case .token(let t, let expires) where !t.trimmingCharacters(in: .whitespaces).isEmpty:
                    token = (t.trimmingCharacters(in: .whitespaces), expires)
                    _state = .ready
                case .token: _state = .failed("the service gave an empty key")
                case .notSetUp: _state = .notSetUp
                case .noNetwork: _state = .noNetwork
                case .failed(let why): _state = .failed(why)
                }
            }
            // A pass near its end still works until it ends, while the service cannot be asked.
            if let kept = token, kept.1 > seconds { return kept.0 }
            return nil
        }
    }

    /// The same for MusicKit's own token path (Needle's way), off the main thread.
    func developerTokenAsync(refused: Bool) async throws -> String {
        let pass = self
        let token = await Task.detached { pass.developerToken(refused: refused) }.value
        guard let token else { throw URLError(.userAuthenticationRequired) }
        return token
    }

    /// One GET to the service. The pass never goes into an error or a log line.
    @Sendable static func askService() -> Answer {
        var request = URLRequest(url: service, timeoutInterval: 15)
        request.setValue("Needle/" + (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"),
                         forHTTPHeaderField: "User-Agent")
        let done = DispatchSemaphore(value: 0)
        final class Box: @unchecked Sendable { var answer = Answer.noNetwork }
        let box = Box()
        URLSession.shared.dataTask(with: request) { data, response, error in
            defer { done.signal() }
            guard error == nil, let http = response as? HTTPURLResponse else { box.answer = .noNetwork; return }
            if http.statusCode == 503 { box.answer = .notSetUp; return }
            guard http.statusCode == 200 else { box.answer = .failed("the key service answered \(http.statusCode)"); return }
            struct Reply: Decodable { let token: String; let expires: Int64 }
            guard let data, let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
                box.answer = .failed("the key service's answer could not be read")
                return
            }
            box.answer = .token(reply.token, reply.expires)
        }.resume()
        done.wait()
        return box.answer
    }
}

// MARK: - The player the core drives

/// MusicKit's player as the core's outside player "apple-music". The core calls it from its
/// playback thread; the work goes to the main actor and the call returns at once.
final class AppleMusicHost: OutsidePlayerHost, @unchecked Sendable {
    private weak var link: AppleMusicLink?

    init(_ link: AppleMusicLink) { self.link = link }

    func load(id: String, kind: String, startAt: Double) {
        Task { @MainActor [link] in link?.load(id, kind: kind, startAt: startAt) }
    }
    func play() { Task { @MainActor [link] in link?.player.play() } }
    func pause() { Task { @MainActor [link] in link?.player.pause() } }
    func seek(seconds: Double) { Task { @MainActor [link] in link?.player.seek(to: seconds) } }
    /// MusicKit gives an app no volume: the core is told (`volume: false`) and sends none.
    func setVolume(volume: Float) {}
    func setRate(rate: Float) { Task { @MainActor [link] in link?.player.setSpeed(rate) } }
    func stop() { Task { @MainActor [link] in link?.player.stop() } }
    /// It seeks and reports its time four times a second; it changes speed, not pitch; it has
    /// no volume of its own (the system's volume is the listener's).
    func can() -> OutsideCan { OutsideCan(seek: true, exactTime: true, rate: true, pitch: false, volume: false) }
}

/// Apple Music for the app: the sign-in, the player, and what Settings shows.
@MainActor @Observable
final class AppleMusicLink {
    nonisolated static let player = "apple-music"

    @ObservationIgnored let pass: AppleMusicPass
    @ObservationIgnored private(set) lazy var player = AppleMusicNativePlayer()
    @ObservationIgnored private weak var store: Store?
    @ObservationIgnored private var configured = false
    @ObservationIgnored private var listening: Task<Void, Never>?
    @ObservationIgnored private var lastPlain: String?

    /// The core's word on the sign-in and the library.
    private(set) var status = AppleMusicStatus(started: false, signedIn: false, storefront: "", songs: 0, lastSync: nil,
                                               syncing: false, error: nil, hasPlayer: false, mark: "apple-music")
    /// "Sign in…" was pressed and Apple has not answered yet.
    private(set) var signingIn = false
    /// What went wrong at the last sign-in, in plain words.
    private(set) var problem: String?
    /// The account's plan, when MusicKit said it.
    private(set) var plan: AppleMusicNativePlayer.Plan?
    /// MusicKit's player has a song: the system's Now Playing is MusicKit's (see `Store`).
    private(set) var ownsNowPlaying = false

    init(store: Store, pass: AppleMusicPass) {
        self.store = store
        self.pass = pass
    }

    var signedIn: Bool { status.signedIn }

    /// At start: the core's Apple Music source with this app's pass, and MusicKit's player as
    /// its outside player. No request to Apple and no pass asked unless the listener signed in
    /// before (the core then brings the library up to date, at most every 30 minutes).
    func start(_ core: Needle, register: Bool = true) {
        // Off the main thread: the kept sign-in is read from the system's store, and the source
        // starts (both may wait). Each step says so in the log.
        let (pass, host) = (pass, register ? AppleMusicHost(self) : nil)
        Task.detached {
            core.logInfo(message: "Apple Music: starting")
            pass.setOpen(core.appleMusicUserToken() != nil)
            core.appleMusicStart(tokens: pass)
            if let host { core.registerOutsidePlayer(name: AppleMusicLink.player, player: host) }
            let status = core.appleMusicStatus()
            core.logInfo(message: "Apple Music: started (signed in: \(status.signedIn))")
            await MainActor.run {
                self.started = true
                self.apply(status)
                if status.signedIn { self.configure() }
                self.store?.streaming.refresh()
            }
        }
    }

    /// Started (`start` is done).
    @ObservationIgnored private var started = false

    #if DEBUG
    /// Test builds (`-fake-apple`): a made-up signed-in state; the real pass stays closed.
    @ObservationIgnored var testStatus: AppleMusicStatus?
    #endif

    /// The core's word on the sign-in again, read off the main thread.
    func refresh() {
        guard let core = store?.core, started else { return }
        #if DEBUG
        if let testStatus {
            if testStatus != status { status = testStatus }
            return
        }
        #endif
        Task {
            let next = await Task.detached { core.appleMusicStatus() }.value
            apply(next)
        }
    }

    private func apply(_ next: AppleMusicStatus) {
        #if DEBUG
        if let testStatus { if testStatus != status { status = testStatus }; return }
        #endif
        if next != status { status = next }
        // The pass follows the sign-in (signed out elsewhere: closed).
        if !signingIn { pass.setOpen(next.signedIn) }
    }

    /// MusicKit's player, ready: Apple's own token first for playing (the MusicKit App
    /// Service), Needle's pass when Apple gives none.
    private func configure() {
        guard !configured else { return }
        configured = true
        let pass = pass
        listen()
        player.configure(.init(needleToken: { refused in try await pass.developerTokenAsync(refused: refused) },
                               tokenChoice: .automatic,
                               storefront: status.storefront.isEmpty ? nil : status.storefront))
    }

    /// The core asks for a song.
    func load(_ id: String, kind: String, startAt: Double) {
        configure()
        player.load(id, kind: kind == "library-song" ? .librarySong : .song, startAt: startAt)
    }

    func signIn() {
        problem = nil
        signingIn = true
        pass.setOpen(true)
        configure()
        player.authorize()
    }

    func signOut() {
        guard let store else { return }
        store.run { try $0.appleMusicSignOut() }
        if configured { player.unauthorize() }
        pass.setOpen(false)
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            refresh()
            store.libraryChanged()
        }
    }

    func updateNow() {
        store?.core.appleMusicUpdateNow()
        Task { try? await Task.sleep(for: .milliseconds(300)); refresh() }
    }

    /// MusicKit's events, to the core and the screen.
    private func listen() {
        listening?.cancel()
        let events = player.events
        listening = Task { [weak self] in
            for await event in events {
                guard let self else { return }
                self.handle(event)
            }
        }
    }

    private func handle(_ event: AppleMusicNativePlayer.Event) {
        guard let store else { return }
        let core = store.core
        switch event {
        case .ready:
            break
        case .authorized(let token, let storefront):
            // A new sign-in, or a token that changed: the core keeps it and reads the library.
            let explicit = signingIn
            let value = token.value
            Task.detached {
                if explicit || core.appleMusicUserToken() != value {
                    let result = Result { try core.appleMusicSignIn(userToken: value, storefront: storefront) }
                    await MainActor.run {
                        if case .failure(let error) = result { self.problem = Store.words(error) }
                        self.signingIn = false
                        self.refresh()
                        store.libraryChanged()
                    }
                } else {
                    await MainActor.run { self.signingIn = false; self.refresh() }
                }
            }
        case .signedOut:
            refresh()
        case .plan(let plan):
            self.plan = plan
        case .tokenPath:
            break
        case .state(let state, let id, let reason, _):
            let plain = state == .failed ? (lastPlain ?? reason?.plain) : nil
            core.outsidePlayerState(name: Self.player, id: id, state: state.rawValue, reason: reason?.rawValue, plain: plain)
            if state != .failed { lastPlain = nil }
        case .time(let position, let duration):
            core.outsidePlayerTime(name: Self.player, position: position, duration: duration)
        case .error(let code, let plain, _):
            lastPlain = plain
            // A sign-in that went wrong says so on the row.
            if signingIn {
                problem = plain
                signingIn = false
                pass.setOpen(status.signedIn)
            }
            _ = code
        case .systemNowPlaying(let on):
            ownsNowPlaying = on
            store.musicKitNowPlaying(on)
        }
    }
}

// MARK: - Settings

/// "just now", "5 min ago", "3 h ago", "2 days ago".
func agoText(_ seconds: Int64) -> String {
    switch max(0, seconds) {
    case ..<60: "just now"
    case ..<3600: "\(seconds / 60) min ago"
    case ..<86_400: "\(seconds / 3600) h ago"
    default: "\(seconds / 86_400) days ago"
    }
}

extension AppleMusicLink {
    /// The row's one line in Settings.
    var line: String {
        if signingIn { return "Answer Apple's question to sign in." }
        guard status.signedIn else { return "Not signed in" }
        if status.syncing { return "Getting your Apple Music library…" }
        let when = status.lastSync.map { " · updated " + agoText(Int64(Date().timeIntervalSince1970) - $0) } ?? ""
        return "Signed in. \(count(Int(status.songs), "song"))\(when)."
    }
}

/// Apple Music in Settings, beside the music server: sign in, how the library is doing, Update
/// now, Sign out, and the one note.
struct AppleMusicSettingsView: View {
    @Environment(Store.self) private var store
    @State private var confirmSignOut = false

    var body: some View {
        let apple = store.streaming.apple
        Form {
            Section {
                HStack(spacing: 12) {
                    SourceMark(source: SongSource(id: "apple-music", name: "Apple Music", mark: nil, kind: "built_in"), size: 15)
                        .foregroundStyle(.white)
                        .frame(width: 28, height: 28)
                        .background(Color.pink.gradient, in: .soft(Corner.small))
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Apple Music")
                        Text(apple.signedIn || apple.signingIn ? apple.line : "Not signed in. Your Apple Music library shows with your own songs.")
                            .font(.needle(.caption)).foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 8)
                    if !apple.signedIn {
                        Button(apple.signingIn ? "Signing in…" : "Sign in…") { apple.signIn() }
                            .buttonStyle(.borderedProminent)
                            .buttonBorderShape(.capsule)
                            .disabled(apple.signingIn)
                    }
                }
                if let problem = apple.problem {
                    Text(problem).font(.needle(.footnote)).foregroundStyle(.red)
                }
                if let error = apple.status.error, apple.signedIn {
                    Text(error).font(.needle(.footnote)).foregroundStyle(.red)
                }
            } footer: {
                if apple.signedIn {
                    Text("Songs play from Apple Music. They cannot be kept on this \(Device.name.lowercased()) or saved as files.")
                }
            }
            if apple.signedIn {
                Section {
                    Button {
                        apple.updateNow()
                    } label: {
                        HStack {
                            SettingLabel(title: apple.status.syncing ? "Updating…" : "Update now", detail: "Get your Apple Music library again.",
                                         icon: "arrow.triangle.2.circlepath", tint: .blue)
                            Spacer()
                            if apple.status.syncing { ProgressView() }
                        }
                    }
                    .foregroundStyle(.primary)
                    .disabled(apple.status.syncing)
                    Button { confirmSignOut = true } label: {
                        SettingLabel(title: "Sign out", detail: "Its songs stay, marked missing, until you sign in again.",
                                     icon: "rectangle.portrait.and.arrow.right", tint: .red)
                    }
                    .foregroundStyle(.primary)
                }
            }
        }
        .navigationTitle("Apple Music")
        .navigationBarTitleDisplayMode(.inline)
        .themed()
        .confirmationDialog("Sign out of Apple Music?", isPresented: $confirmSignOut, titleVisibility: .visible) {
            Button("Sign Out", role: .destructive) { apple.signOut() }
        } message: {
            Text("Its songs stay in your library, marked missing, until you sign in again.")
        }
        .task {
            while !Task.isCancelled {
                apple.refresh()
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
}
