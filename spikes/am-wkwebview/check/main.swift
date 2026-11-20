// Throwaway check of apps/macos/Needle/AppleMusicWebPlayer.swift, without the rest of Needle and
// without a window: no sound, no sign-in, nothing kept on disk. See ../README.md.
//   swiftc -swift-version 5 -o check ../../../apps/macos/Needle/AppleMusicWebPlayer.swift main.swift
//   ./check <repo>/assets/apple-music-player
import AppKit
import WebKit

setvbuf(stdout, nil, _IONBF, 0)
let started = Date()
func say(_ s: String) { print(String(format: "[%6.0f ms] ", Date().timeIntervalSince(started) * 1000) + s) }

func describe(_ e: AppleMusicWebPlayer.Event) -> String {
    switch e {
    case .authorized(let t, let s): return "authorized(userToken: \(t), storefront: \(s))" // Secret prints its length only
    default: return "\(e)"
    }
}

@MainActor
func check(_ folder: URL) async {
    var options = AppleMusicWebPlayer.Options()
    options.signInWindow = false // no window may show: every popup is refused
    options.pageFolder = folder
    options.dataStore = .nonPersistent()
    let player = AppleMusicWebPlayer(options: options)
    var seen: [AppleMusicWebPlayer.Event] = []
    var ended = false
    Task {
        for await e in player.events { say("event: \(describe(e))"); seen.append(e) }
        ended = true
    }
    func wait(_ seconds: Double, until f: (AppleMusicWebPlayer.Event) -> Bool) async -> Bool {
        let from = seen.count
        for _ in 0..<Int(seconds * 10) {
            if seen[from...].contains(where: f) { return true }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return false
    }

    let file = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".needle-musickit/dev-token.txt")
    guard let token = (try? String(contentsOf: file, encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines), !token.isEmpty else {
        say("no developer token"); return
    }
    say("1. configure sent at once, before the page loaded (it must wait in the queue)")
    player.configure(developerToken: .init(token), appBuild: "check")
    let ready = await wait(40) { if case .ready = $0 { return true }; return false }
    say("   ready: \(ready)")
    guard ready else { player.shutDown(); return }

    say("2. volume 0, unsigned load + play of catalogue song 6781024437")
    player.setVolume(0)
    player.load("6781024437")
    player.play()
    let refused = await wait(10) { e in
        guard case .state(.failed, _, .notSignedIn?, _) = e else { return false }
        return true
    }
    try? await Task.sleep(for: .milliseconds(500))
    let errors = seen.filter { if case .error(.notSignedIn, _, _) = $0 { return true }; return false }.count
    say("   state failed not-signed-in: \(refused); not-signed-in errors: \(errors) (expected 2)")

    say("3. authorize with the sign-in window turned off (the popup must be refused, nothing shown)")
    player.authorize()
    let gaveUp = await wait(15) { if case .error = $0 { return true }; if case .authorized = $0 { return true }; return false }
    say("   an answer came: \(gaveUp); sign-in window shown: \(seen.contains { if case .signInWindow(true) = $0 { return true }; return false })")

    say("4. stop, then shut down: the events must end")
    player.stop()
    try? await Task.sleep(for: .milliseconds(300))
    player.shutDown()
    try? await Task.sleep(for: .milliseconds(300))
    say("   events ended: \(ended)")
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let folder = URL(fileURLWithPath: CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : ".")
Task { @MainActor in
    await check(folder)
    say("done")
    exit(0)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 120) { print("time limit"); exit(2) }
app.run()
