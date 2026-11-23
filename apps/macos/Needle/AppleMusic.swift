import AppKit
import SwiftUI

/// Apple Music on the Mac: the developer pass for the core's catalogue calls, the Apple Music
/// player page (`AppleMusicWebPlayer`, FairPlay in a hidden web view) the core drives as its
/// outside player, and the sign-in from Settings. Apple Music has no place of its own (DESIGN
/// part 9): its music is in the library, marked; its row is in Settings beside the music
/// servers'.

// MARK: - The pass

/// Apple's developer pass, from Needle's token service (`GET
/// https://needle.nnx.fyi/api/apple-music-token`, `{ "token": "…", "expires": <unix s> }`, 503
/// when it has no key). In memory only: never on disk, never in a log. Asked again when under 30
/// minutes are left or when Apple refused it, at most once a minute.
///
/// The pass is asked only while the listener is signed in to Apple Music (or signing in now):
/// with no sign-in the core gets none, so it sends no request to Apple, and the token service is
/// never asked.
final class AppleMusicPass: AppleMusicTokens, @unchecked Sendable {
    static let service = URL(string: "https://needle.nnx.fyi/api/apple-music-token")!

    enum Answer: Equatable {
        case token(String, Int64)
        case notSetUp
        case noNetwork
        case failed(String)
    }

    private let lock = NSLock()
    private var token: (String, Int64)?
    private var asked: Date?
    private var open = false
    private var _asks = 0
    private let ask: @Sendable () -> Answer

    init(ask: @escaping @Sendable () -> Answer = AppleMusicPass.askService) {
        self.ask = ask
    }

    /// How many times the service was asked (none without a sign-in).
    var asks: Int { lock.withLock { _asks } }
    var isOpen: Bool { lock.withLock { open } }

    func setOpen(_ on: Bool) {
        lock.withLock {
            open = on
            if !on { token = nil }
        }
    }

    /// The core's call (`AppleMusicTokens`), and the player page's: blocks on the network, so
    /// never on the main thread.
    func developerToken(refused: Bool) -> String? {
        lock.withLock { () -> String? in
            guard open else { return nil }
            if refused { token = nil }
            let clock = Date()
            let seconds = Int64(clock.timeIntervalSince1970)
            if let kept = token, kept.1 - seconds > 30 * 60 { return kept.0 }
            if asked.map({ clock.timeIntervalSince($0) >= 60 }) ?? true {
                asked = clock
                _asks += 1
                if case .token(let t, let expires) = ask(), !t.trimmingCharacters(in: .whitespaces).isEmpty {
                    token = (t.trimmingCharacters(in: .whitespaces), expires)
                }
            }
            if let kept = token, kept.1 > seconds { return kept.0 }
            return nil
        }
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

/// The Apple Music player page as the core's outside player "apple-music". The core calls it on
/// its playback thread; the work goes to the main actor and the call returns at once.
final class AppleMusicHost: OutsidePlayerHost, @unchecked Sendable {
    private weak var link: AppleMusicLink?

    init(_ link: AppleMusicLink) { self.link = link }

    func load(id: String, kind: String, startAt: Double) {
        Task { @MainActor [link] in link?.load(id, kind: kind, startAt: startAt) }
    }
    func play() { Task { @MainActor [link] in link?.player?.play() } }
    func pause() { Task { @MainActor [link] in link?.player?.pause() } }
    func seek(seconds: Double) { Task { @MainActor [link] in link?.player?.seek(to: seconds) } }
    func setVolume(volume: Float) { Task { @MainActor [link] in link?.player?.setVolume(Double(volume)) } }
    /// The page cannot change speed through its protocol today (`rate: false`).
    func setRate(rate: Float) {}
    func stop() { Task { @MainActor [link] in link?.player?.stop() } }
    /// It seeks and reports its time four times a second; it has a volume; no speed, no pitch.
    func can() -> OutsideCan { OutsideCan(seek: true, exactTime: true, rate: false, pitch: false, volume: true) }
}

/// Apple Music for the app: the sign-in, the player page, and what Settings shows.
@MainActor @Observable
final class AppleMusicLink {
    nonisolated static let player = "apple-music"

    @ObservationIgnored let pass = AppleMusicPass()
    /// The player page, made only when it is needed: signed in before, or Sign in pressed.
    @ObservationIgnored private(set) var player: AppleMusicWebPlayer?
    @ObservationIgnored private var core: Needle?
    @ObservationIgnored private var listening: Task<Void, Never>?
    @ObservationIgnored private var lastPlain: String?
    @ObservationIgnored private var started = false
    @ObservationIgnored private var registered = false
    /// A song the core asked for before the page was ready.
    @ObservationIgnored private var waitingLoad: (String, String, Double)?

    private(set) var status = AppleMusicStatus(started: false, signedIn: false, storefront: "", songs: 0, lastSync: nil,
                                               syncing: false, error: nil, hasPlayer: false, mark: "apple-music")
    /// "Sign in…" was pressed and Apple has not answered yet.
    private(set) var signingIn = false
    /// What went wrong at the last sign-in, in plain words.
    private(set) var problem: String?

    var signedIn: Bool { status.signedIn }

    /// At start: the core's Apple Music source with this app's pass. No request to Apple and no
    /// pass asked unless the listener signed in before (the core then brings the library up to
    /// date, at most every 30 minutes, and the player page is made and registered).
    func start(_ core: Needle) {
        self.core = core
        let pass = pass
        Task.detached {
            pass.setOpen(core.appleMusicUserToken() != nil)
            core.appleMusicStart(tokens: pass)
            let status = core.appleMusicStatus()
            await MainActor.run {
                self.started = true
                self.apply(status)
                if status.signedIn { self.makePlayer() }
                Streaming.shared.refresh()
            }
        }
    }

    /// The core's word on the sign-in again, read off the main thread.
    func refresh() {
        guard let core, started else { return }
        Task {
            let next = await Task.detached { core.appleMusicStatus() }.value
            apply(next)
        }
    }

    private func apply(_ next: AppleMusicStatus) {
        if next != status { status = next }
        if !signingIn { pass.setOpen(next.signedIn) }
    }

    /// The player page: made, given the pass (away from the main thread) and the kept sign-in,
    /// and registered as the outside player once it is ready.
    private func makePlayer() {
        guard player == nil else { return }
        let page = AppleMusicWebPlayer()
        player = page
        listening?.cancel()
        let events = page.events
        listening = Task { [weak self] in
            for await event in events { self?.handle(event) }
        }
    }

    private func configure() {
        guard let core, let page = player else { return }
        let pass = pass
        let storefront = status.storefront
        let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        Task {
            let (developer, user) = await Task.detached { (pass.developerToken(refused: false), core.appleMusicUserToken()) }.value
            guard let developer else {
                if signingIn { problem = "Apple Music cannot be reached now. Try again later."; signingIn = false }
                return
            }
            page.configure(developerToken: AppleMusicWebPlayer.Secret(developer), userToken: user.map { AppleMusicWebPlayer.Secret($0) },
                           storefront: storefront.isEmpty ? nil : storefront, appBuild: build)
        }
    }

    /// The core asks for a song.
    func load(_ id: String, kind: String, startAt: Double) {
        guard let page = player, registered else {
            waitingLoad = (id, kind, startAt)
            makePlayer()
            return
        }
        page.load(id, kind: kind == "library-song" ? .librarySong : .song, startAt: startAt)
    }

    func signIn() {
        problem = nil
        signingIn = true
        pass.setOpen(true)
        if player == nil { makePlayer() } else { player?.authorize() }
        wantsSignIn = true
    }

    /// Sign in was pressed before the page was ready: it opens Apple's window once it is.
    @ObservationIgnored private var wantsSignIn = false

    func signOut() {
        let store = Store.shared
        store.run { try $0.appleMusicSignOut() }
        player?.unauthorize()
        pass.setOpen(false)
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            refresh()
            store.libraryChanged()
            Streaming.shared.refresh()
        }
    }

    func updateNow() {
        core?.appleMusicUpdateNow()
        Task { try? await Task.sleep(for: .milliseconds(300)); refresh() }
    }

    /// The page's events, to the core and the screen.
    private func handle(_ event: AppleMusicWebPlayer.Event) {
        guard let core else { return }
        switch event {
        case .pageLoaded:
            // A first load, or the page loaded again after WebKit's page process stopped.
            if registered { core.unregisterOutsidePlayer(name: Self.player); registered = false }
            configure()
        case .ready:
            if !registered {
                core.registerOutsidePlayer(name: Self.player, player: AppleMusicHost(self))
                registered = true
            }
            if let (id, kind, at) = waitingLoad {
                waitingLoad = nil
                load(id, kind: kind, startAt: at)
            }
            if wantsSignIn {
                wantsSignIn = false
                player?.authorize()
            }
        case .authorized(let token, let storefront):
            // A new sign-in, or a token that changed: the core keeps it and reads the library.
            let explicit = signingIn
            let value = token.value
            Task.detached {
                if explicit || core.appleMusicUserToken() != value {
                    let result = Result { try core.appleMusicSignIn(userToken: value, storefront: storefront) }
                    await MainActor.run {
                        if case .failure(let error) = result { self.problem = error.message }
                        self.signingIn = false
                        self.refresh()
                        Store.shared.libraryChanged()
                        Streaming.shared.refresh()
                    }
                } else {
                    await MainActor.run { self.signingIn = false; self.refresh() }
                }
            }
        case .signedOut:
            refresh()
        case .state(let state, let id, let reason, _):
            let plain = state == .failed ? lastPlain : nil
            core.outsidePlayerState(name: Self.player, id: id, state: state.rawValue, reason: reason?.rawValue, plain: plain)
            if state != .failed { lastPlain = nil }
        case .time(let position, let duration):
            core.outsidePlayerTime(name: Self.player, position: position, duration: duration)
        case .error(_, let plain, _):
            lastPlain = plain
            if signingIn {
                problem = plain
                signingIn = false
                pass.setOpen(status.signedIn)
            }
        case .signInWindow(let shown):
            // The listener closed Apple's window without signing in.
            if !shown, signingIn {
                Task {
                    try? await Task.sleep(for: .seconds(2))
                    if signingIn { signingIn = false; pass.setOpen(status.signedIn) }
                }
            }
        case .hostError(let line):
            core.logInfo(message: "Apple Music page: " + line)
        }
    }
}

// MARK: - Settings

/// Apple Music in Settings › Library, beside the music servers: sign in, how the library is
/// doing, Update now, Sign out, and the one note. As the music server's card.
struct AppleMusicCard: View {
    private var store: Store { .shared }
    @State private var confirmSignOut = false

    var body: some View {
        let apple = Streaming.shared.apple
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                SourceMark(source: SongSource(id: "apple-music", name: "Apple Music", mark: nil, kind: "built_in"), size: 13)
                    .foregroundStyle(.white)
                    .frame(width: 26, height: 26)
                    .background(Color.cyan.gradient, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Apple Music")
                    Text(line(apple)).font(.needle(.callout)).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                if apple.signedIn {
                    Button(apple.status.syncing ? "Updating…" : "Update now") { apple.updateNow() }
                        .disabled(apple.status.syncing)
                        .help("Get your Apple Music library again")
                    Button("Sign Out…", role: .destructive) { confirmSignOut = true }
                } else {
                    Button(apple.signingIn ? "Signing in…" : "Sign in…") { apple.signIn() }
                        .buttonStyle(.borderedProminent)
                        .disabled(apple.signingIn)
                }
            }
            if let problem = apple.problem {
                Text(problem).font(.needle(.caption)).foregroundStyle(store.plainColors.danger)
            }
            if let error = apple.status.error, apple.signedIn {
                Text(error).font(.needle(.caption)).foregroundStyle(store.plainColors.danger)
            }
            if apple.signedIn {
                Text("Songs play from Apple Music. They cannot be kept on this Mac or saved as files.")
                    .font(.needle(.caption)).foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 4)
        .confirmationDialog("Sign out of Apple Music?", isPresented: $confirmSignOut) {
            Button("Sign Out", role: .destructive) { apple.signOut() }
        } message: {
            Text("Its songs stay in your library, marked missing, until you sign in again.")
        }
        .task {
            while !Task.isCancelled {
                apple.refresh()
                try? await Task.sleep(for: .seconds(apple.status.syncing || apple.signingIn ? 1 : 5))
            }
        }
    }

    private func line(_ apple: AppleMusicLink) -> String {
        if apple.signingIn { return "Sign in in Apple's window." }
        guard apple.status.signedIn else { return "Not signed in. Your Apple Music library shows with your own songs." }
        if apple.status.syncing { return "Getting your Apple Music library…" }
        let when = apple.status.lastSync.map { " · updated " + Date(timeIntervalSince1970: TimeInterval($0)).formatted(.relative(presentation: .named)) } ?? ""
        return "Signed in. \(count(Int(apple.status.songs), "song"))\(when)."
    }
}
