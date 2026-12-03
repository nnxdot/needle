#if DEBUG
import SwiftUI

/// Test builds with `-signin-test` (and `-test-web-sign-in <test server>`): one look at a source's
/// sign-in with no real account (SIGNIN-APPS.md). The made-up "Account Tunes" plugin comes from
/// the test server's link; its sign-in pages on `*.example.com` come from the test server too.
/// Each step that wants a picture is a line in `signin-steps.txt` in Needle's data folder (the
/// test run on the Mac mini takes the screenshot when the line comes). Last, Google's own
/// sign-in page opens in the window and stays (nobody types; nothing is sent).
@MainActor
final class SignInTest {
    static let shared = SignInTest()
    private var started = false
    private let server = "http://127.0.0.1:8765"
    private let plugin = "account-tunes"

    func run(_ store: Store, _ window: WindowState) async {
        guard !started, CommandLine.arguments.contains("-signin-test") else { return }
        started = true
        let file = store.dataFolder.appendingPathComponent("signin-steps.txt")
        try? "".write(to: file, atomically: true, encoding: .utf8)
        func step(_ name: String) {
            let line = name + "\n"
            if let handle = try? FileHandle(forWritingTo: file) {
                handle.seekToEndOfFile()
                handle.write(Data(line.utf8))
                try? handle.close()
            }
            store.core.logInfo(message: "Sign-in test step: " + name)
        }
        func wait(_ seconds: Double) async { try? await Task.sleep(for: .seconds(seconds)) }
        let id = plugin
        func source() -> CatalogueSource? { store.streaming.sources.first { $0.id == id } }

        if !store.app.welcomed { store.updateApp { $0.welcomed = true } }
        await wait(4)
        // The plugin from its link, then on.
        if !store.core.plugins().contains(where: { $0.id == id }) {
            let link = server + "/plugin4/list.json"
            if let offer = await store.load({ try $0.lookAtPluginLink(link: link) }) {
                _ = await store.load { try $0.installPluginOffer(token: offer.token) }
            }
        }
        store.core.setPluginEnabled(id: id, on: true)
        await store.streaming.settle(plugin: id, on: true)
        // A slow simulator publishes it later than settle's 10 s: wait for it (at most a minute).
        for _ in 0..<120 where source() == nil {
            await store.streaming.readSources()
            await wait(0.5)
        }
        step("source on: \(source() != nil), sign-in \(source()?.webSignIn != nil), signed in \(source()?.signedIn == true)")
        NotificationCenter.default.post(name: .testTab, object: "home")
        await wait(8)
        step("shot:1-home-signed-out")
        await wait(4)
        window.opening = .plugin(id)
        await wait(5)
        step("shot:2-plugin-account")
        await wait(3)
        if let s = source() { WebSignIns.shared.start(s) }
        await wait(1.5)
        step("shot:3-signin-window")
        // The pretend page goes on by itself (2.5 s) to the done page; the plugin answers.
        for _ in 0..<40 where source()?.signedIn != true { await wait(0.5) }
        await wait(3)
        let result = source()?.signedIn == true ? "signed in" : "NOT signed in: " + (WebSignIns.shared.state(id).line ?? source()?.signInError ?? "no line")
        step("shot:4-plugin-signed-in (\(result))")
        await wait(4)
        NotificationCenter.default.post(name: .testRoot, object: nil)
        NotificationCenter.default.post(name: .testTab, object: "home")
        await wait(8)
        step("shot:5-home-account")
        await wait(4)
        // A like refused: the account's song plays, the heart is pressed.
        if let shelf = store.streaming.home.first(where: { $0.source.id == id && !$0.shelf.songs.isEmpty }) {
            store.streaming.play(shelf.shelf.songs, from: 0)
            await wait(3)
            window.showPlayer = true
            await wait(3)
            if let song = store.playback?.current { _ = await store.streaming.toggleHeart(song, wasOn: false) }
            await wait(0.8)
            step("shot:6-like-refused (\(store.message ?? "no message"))")
            await wait(4)
            window.showPlayer = false
            await wait(2)
        } else {
            step("no account shelf to play from")
        }
        // A playlist's rights: the account's "Harbour picks" is not the account's own: read only.
        var theirs: Playlist?
        for n in 0..<20 {
            theirs = (await store.load { try $0.playlists() } ?? []).first { $0.name == "Harbour picks" }
            if theirs != nil { break }
            if n == 6 { store.core.sourceSync(plugin: id) }
            await wait(1)
        }
        if let theirs {
            window.opening = .playlist(theirs)
            await wait(5)
            step("shot:7-playlist-theirs (rename \(theirs.canRename), add \(theirs.canAddSongs), remove \(theirs.canRemoveSongs), delete \(theirs.canDelete))")
            await wait(4)
        } else {
            step("no account playlist came")
        }
        // Google's own sign-in page in the window: it loads and stays.
        WebSignIns.shared.openForTest(url: "https://accounts.google.com/ServiceLogin?service=youtube")
        await wait(15)
        step("shot:8-google-page")
        await wait(3)
        WebSignIns.shared.closeTest()
        step("done")
    }
}
#endif
