#if NEEDLE_AM_TEST
import MusicKit
import SwiftUI

/// The Apple Music test (Settings › About › Apple Music test). Only in a build with the compile
/// condition NEEDLE_AM_TEST, which no normal build has: one TestFlight build for the owner's
/// test on a real iPhone. It drives `AppleMusicNativePlayer` by hand and shows what it says.
/// A pasted developer token lives in this screen's memory only: never stored, never shown.
#if DEBUG
/// Test builds in the simulator: `-am-test` opens the test screen over everything at start, and
/// `-am-test-play` taps "Play one song" once (a shell cannot tap).
struct AppleMusicTestLaunch: ViewModifier {
    @State private var shown = CommandLine.arguments.contains("-am-test")

    func body(content: Content) -> some View {
        content.fullScreenCover(isPresented: $shown) {
            NavigationStack {
                AppleMusicTestView(playAtStart: CommandLine.arguments.contains("-am-test-play"))
                    .toolbar { Button("Done") { shown = false } }
            }
        }
    }
}
#endif

struct AppleMusicTestView: View {
    @State private var model = AppleMusicTestModel()
    var playAtStart = false

    var body: some View {
        Form {
            if !AppleMusicNativePlayer.canPlayHere {
                Section {
                    Label("This is the simulator. Apple Music cannot play here; try it on an iPhone or iPad.",
                          systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                }
            }
            Section("Now") {
                LabeledContent("Authorization", value: model.authorization)
                LabeledContent("Plan", value: model.plan)
                LabeledContent("Storefront", value: model.storefront)
                LabeledContent("Token path", value: model.tokenPath)
                LabeledContent("User token", value: model.userToken)
                LabeledContent("State", value: model.state)
                LabeledContent("Time", value: model.time)
                LabeledContent("System Now Playing", value: model.nowPlaying)
                VStack(alignment: .leading, spacing: 4) {
                    Text("Last error")
                    Text(model.lastError).font(.footnote).foregroundStyle(.secondary).textSelection(.enabled)
                }
                .accessibilityElement(children: .combine)
            }
            Section {
                Picker("Developer token", selection: $model.choice) {
                    Text("Automatic").tag(AppleMusicNativePlayer.TokenChoice.automatic)
                    Text("Apple's").tag(AppleMusicNativePlayer.TokenChoice.apple)
                    Text("Needle's").tag(AppleMusicNativePlayer.TokenChoice.needle)
                }
                SecureField("Needle's token (paste, for this test)", text: $model.pastedToken)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                Button("Use these") { model.configure() }
            } header: {
                Text("Token")
            } footer: {
                Text("Automatic takes Apple's token when the App Service is on for this app, else the pasted one. The pasted token stays in memory only.")
            }
            Section("Apple Music") {
                Button("Sign in") { model.player.authorize() }
                TextField("Catalogue song id", text: $model.songID)
                    .keyboardType(.numberPad)
                Button("Play one song") { model.playSong() }
                Button("Play one song from my library") { model.playLibrarySong() }
                Button("Pause") { model.player.pause() }
                Button("Seek to 1:00") { model.player.seek(to: 60) }
                Button("Stop") { model.player.stop() }
                Button("Sign out", role: .destructive) { model.player.unauthorize() }
            }
            Section("Log") {
                ForEach(model.log.indices.reversed(), id: \.self) { i in
                    Text(model.log[i]).font(.caption.monospaced()).foregroundStyle(.secondary)
                }
            }
        }
        .navigationTitle("Apple Music test")
        .task { await model.run(playAtStart: playAtStart) }
    }
}

@MainActor @Observable
final class AppleMusicTestModel {
    let player = AppleMusicNativePlayer()
    var choice = AppleMusicNativePlayer.TokenChoice.automatic
    var pastedToken = ""
    var songID = "6781024437"
    var authorization = MusicAuthorization.currentStatus.rawValue
    var plan = "not asked yet"
    var storefront = "not known yet"
    var tokenPath = "not known yet"
    var userToken = "none"
    var state = "nothing loaded"
    var time = "–"
    var nowPlaying = "Needle's"
    var lastError = "none"
    var log: [String] = []
    private var started = false

    func configure() {
        let pasted = pastedToken.trimmingCharacters(in: .whitespacesAndNewlines)
        var source: (@Sendable (Bool) async throws -> String)?
        if !pasted.isEmpty { source = { @Sendable _ in pasted } }
        player.configure(.init(needleToken: source, tokenChoice: choice))
        tokenPath = "not known yet"
        note("configure: \(choice.rawValue), Needle's token \(pasted.isEmpty ? "none" : "pasted")")
    }

    func playSong() {
        let id = songID.trimmingCharacters(in: .whitespaces)
        player.load(id, kind: .song)
        player.play()
    }

    /// The first song of the listener's library on the phone (MusicKit's library request).
    func playLibrarySong() {
        Task {
            do {
                var request = MusicLibraryRequest<MusicKit.Song>()
                request.limit = 1
                guard let song = try await request.response().items.first else {
                    lastError = "The library has no songs."
                    return
                }
                note("library song \(song.id.rawValue)")
                player.load(song.id.rawValue, kind: .librarySong)
                player.play()
            } catch {
                let (code, plain, detail) = AppleMusicNativePlayer.describe(error)
                lastError = "\(code.rawValue): \(plain) (\(detail ?? "-"))"
                note("library: \(code.rawValue)")
            }
        }
    }

    func run(playAtStart: Bool = false) async {
        guard !started else { return }
        started = true
        configure()
        if playAtStart { playSong() }
        for await event in player.events {
            authorization = MusicAuthorization.currentStatus.rawValue
            switch event {
            case let .ready(authorized, front, host):
                note("ready: authorized \(authorized), storefront \(front.isEmpty ? "-" : front), \(host)")
                if !front.isEmpty { storefront = front }
            case let .authorized(token, front):
                // Only its length: the token itself is never shown.
                userToken = "yes (\(token.value.utf8.count) bytes)"
                storefront = front
                note("authorized: storefront \(front)")
            case .signedOut:
                userToken = "none"
                note("signed out")
            case let .plan(p):
                plan = p.canPlayCatalogue ? "plays the catalogue" : (p.canBecomeSubscriber ? "no plan (can subscribe)" : "no plan")
                if p.cloudLibrary { plan += ", cloud library on" }
            case let .tokenPath(path):
                tokenPath = path == .apple ? "Apple's automatic token" : "Needle's token"
                note("token path: \(path.rawValue)")
            case let .state(s, id, reason, _):
                state = s.rawValue + (reason.map { " (\($0.rawValue))" } ?? "")
                if s != .playing { time = s == .loading ? "–" : time }
                note("state \(s.rawValue) \(id)\(reason.map { " " + $0.rawValue } ?? "")")
            case let .time(position, duration):
                time = "\(Self.clock(position)) / \(Self.clock(duration))"
            case let .error(code, plain, detail):
                lastError = "\(code.rawValue): \(plain)" + (detail.map { " (\($0))" } ?? "")
                note("error \(code.rawValue)")
            case let .systemNowPlaying(on):
                nowPlaying = on ? "MusicKit's" : "Needle's"
            }
        }
    }

    private func note(_ line: String) {
        log.append(line)
        if log.count > 40 { log.removeFirst(log.count - 40) }
    }

    private static func clock(_ s: Double) -> String {
        let t = Int(s.rounded(.down))
        return String(format: "%d:%02d", t / 60, t % 60)
    }
}
#endif
