#if DEBUG
import AppKit
import SwiftUI

/// Test builds only: `--am-test` opens a small window that drives `AppleMusicWebPlayer` (the
/// Apple Music player page in a hidden web view) with the owner's own Apple Music sign-in. It
/// plays sound. `--am-song <id>` plays another catalogue song (default 6781024437).
/// The developer token is read when Needle starts, from `~/.needle-musickit/dev-token.txt`; the
/// Music User Token stays in memory until Needle quits. Nothing is stored or written to a log.
/// Use a test library: `--data-dir /tmp/...`.
@MainActor
enum AppleMusicTest {
    private static var window: NSWindow?
    private static var model: AppleMusicTestModel?

    static func startIfAsked() {
        guard CommandLine.arguments.contains("--am-test") else { return }
        let model = AppleMusicTestModel()
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 620, height: 170), styleMask: [.titled, .closable, .miniaturizable],
                         backing: .buffered, defer: false)
        w.isReleasedWhenClosed = false
        w.title = "Apple Music test (test build)"
        w.contentView = NSHostingView(rootView: AppleMusicTestView(model: model))
        w.center()
        w.makeKeyAndOrderFront(nil)
        window = w
        self.model = model
    }
}

@MainActor @Observable
private final class AppleMusicTestModel {
    let player = AppleMusicWebPlayer(options: .init(signInWindow: true, inspectable: true))
    var signedIn = "not known yet"
    var state = "nothing loaded"
    var time = "-"
    var keySystem = "-"
    var lastError = "none"
    var ready = false
    private let song: String
    private let developerToken: AppleMusicWebPlayer.Secret?
    private var userToken: AppleMusicWebPlayer.Secret?

    init() {
        let args = CommandLine.arguments
        song = args.firstIndex(of: "--am-song").flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil } ?? "6781024437"
        let file = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".needle-musickit/dev-token.txt")
        let token = (try? String(contentsOf: file, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
        developerToken = token.flatMap { $0.isEmpty ? nil : AppleMusicWebPlayer.Secret($0) }
        if developerToken == nil { lastError = "No developer token in ~/.needle-musickit/dev-token.txt" }
        Task { [weak self, events = player.events] in
            for await e in events { self?.handle(e) }
        }
    }

    private func handle(_ e: AppleMusicWebPlayer.Event) {
        switch e {
        case .pageLoaded:
            ready = false
            if let developerToken {
                let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
                player.configure(developerToken: developerToken, userToken: userToken, appBuild: build)
            }
        case let .ready(authorized, storefront, keySystem, version):
            ready = true
            signedIn = authorized ? "yes (\(storefront))" : "no"
            self.keySystem = keySystem.isEmpty ? "not told by the page (MusicKit \(version))" : keySystem
            player.setVolume(0.5)
        case let .authorized(token, storefront):
            userToken = token
            signedIn = "yes (\(storefront))"
        case .signedOut:
            userToken = nil
            signedIn = "no"
        case let .state(s, _, reason, preview):
            state = s.rawValue + (preview == true ? " (30-second PREVIEW)" : "") + (reason.map { ", \($0.rawValue)" } ?? "")
            if s == .playing {
                Task { self.keySystem = "in use: " + (await self.player.keySystemInUse()) }
            }
        case let .time(position, duration):
            time = "\(clock(position)) / \(clock(duration))"
        case let .error(code, plain, detail):
            lastError = "\(code.rawValue): \(plain)" + (detail.map { " [\($0)]" } ?? "")
        case let .signInWindow(shown):
            if shown { lastError = "none" }
        case let .hostError(text):
            lastError = "web view: \(text)"
        }
    }

    func signIn() { player.authorize() }
    func playOneSong() { player.load(song); player.play() }
    func pause() { player.pause() }
    func seekToOneMinute() { player.seek(to: 60) }
    func signOut() { player.unauthorize() }

    private func clock(_ s: Double) -> String {
        let t = Int(s.rounded(.down))
        return String(format: "%d:%02d", t / 60, t % 60)
    }
}

private struct AppleMusicTestView: View {
    let model: AppleMusicTestModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Button("Sign in") { model.signIn() }
                Button("Play one song") { model.playOneSong() }
                Button("Pause") { model.pause() }
                Button("Seek to 1:00") { model.seekToOneMinute() }
                Button("Sign out") { model.signOut() }
            }
            .disabled(!model.ready)
            Text("Signed in: \(model.signedIn)   State: \(model.state)   Time: \(model.time)")
            Text("Key system: \(model.keySystem)")
            Text("Last error: \(model.lastError)")
        }
        .font(.system(size: 12))
        .textSelection(.enabled)
        .padding(16)
        .frame(minWidth: 620, alignment: .leading)
    }
}
#endif
