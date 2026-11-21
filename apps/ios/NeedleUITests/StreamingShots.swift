import XCTest

/// Streaming (job 1) on the iPhone and iPad: the checks inside the app, and the pictures.
/// Silent: -stub-player keeps every press from the player; the Apple Music songs play in a
/// made-up player that makes no sound (-fake-apple), and the made-up plugin "Harbour Tunes"
/// answers from a local test server (apps/ios/TestServer/server.py on 127.0.0.1:8765). No real
/// service is asked: online lookups are off (-offline-test), Apple's pass stays closed.
///
/// One start of the app per test (a busy Mac takes minutes for each): the pages come through
/// needle://test links (Debug builds only). Pictures go to SHOTS_DIR (TEST_RUNNER_SHOTS_DIR on
/// the xcodebuild line) as they are taken.
final class StreamingShots: XCTestCase {
    private let link = "http://127.0.0.1:8765/plugin/list.json"
    private var prefix: String { UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "iphone" }
    private var app: XCUIApplication!

    override func setUp() {
        continueAfterFailure = true
    }

    override func tearDown() {
        app?.terminate()
    }

    private func shot(_ name: String) {
        let screen = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: screen)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let folder = ProcessInfo.processInfo.environment["SHOTS_DIR"] {
            try? screen.pngRepresentation.write(to: URL(fileURLWithPath: folder).appendingPathComponent(name + ".png"))
        }
    }

    /// Starts the app with these flags and waits until it is up (a busy Mac can take minutes).
    private func launch(_ args: [String], settle: UInt32 = 8) {
        app = XCUIApplication()
        app.launchArguments = ["-stub-player", "-offline-test"] + args
        app.launch()
        XCTAssertTrue(app.staticTexts["test-presses"].waitForExistence(timeout: 900), "the app came up")
        let welcome = app.buttons["Look Around First"]
        if welcome.exists { welcome.tap(); sleep(3) }
        sleep(settle)
    }

    /// Opens a page or a state through needle://test, then waits.
    private func go(_ query: String, wait: UInt32 = 5) {
        app.open(URL(string: "needle://test?" + query)!)
        sleep(wait)
    }

    /// The checks' text, once they are done.
    private func checks() -> String {
        let label = app.staticTexts.matching(identifier: "streaming-checks").firstMatch
        let start = Date()
        while Date().timeIntervalSince(start) < 600 {
            if label.exists, !label.label.hasPrefix("checks: running") { return label.label }
            sleep(3)
        }
        return label.exists ? label.label : "checks: never came"
    }

    private func assertChecks(_ title: String) {
        let text = checks()
        print("STREAMING CHECKS (\(title))\n" + text)
        XCTAssertTrue(text.hasPrefix("checks:") && !text.contains("FAIL") && !text.contains("never came"), text)
    }

    private func tab(_ name: String) {
        let bar = app.tabBars.buttons[name]
        if bar.exists { bar.tap() } else { app.buttons[name].firstMatch.tap() }
        sleep(3)
    }

    // MARK: Signed out: the checks, Add from a link, the Apple Music row

    func test1SignedOut() {
        XCUIDevice.shared.orientation = .portrait
        launch(["-demo-library", "-streaming-checks", "-route", "plugins", "-plugin-link", link])
        let add = app.buttons["Add"]
        if add.waitForExistence(timeout: 120) {
            sleep(1)
            shot("\(prefix)-plugin-link-offer")
            add.tap()
            sleep(6)
            shot("\(prefix)-plugins-added")
        } else {
            XCTFail("the plugin's offer never came")
        }
        assertChecks("signed out")
        go("route=settings")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-settings-apple-music-row")
        go("route=applemusic")
        shot("\(prefix)-apple-music-signed-out")
    }

    // MARK: With sources: Apple Music made up (signed in) and the plugin on

    private let sources = ["-fake-apple", "-fake-apple-library", "-enable-plugin", "harbour-tunes", "-fake-apple-play", "2001"]
    private let noPlugin = ["-fake-apple", "-fake-apple-library", "-fake-apple-play", "2001"]

    func test2PhoneWithSources() {
        XCUIDevice.shared.orientation = .portrait
        launch(sources + ["-streaming-checks", "-tab", "search", "-theme", "night", "-route", "plugins", "-plugin-link", link], settle: 12)
        // The made-up plugin from its link (it comes turned off), then on, with two of its songs
        // in the library.
        let add = app.buttons["Add"].firstMatch
        if add.waitForExistence(timeout: 600) {
            shot("\(prefix)-plugin-link-offer")
            add.tap()
            sleep(8)
            shot("\(prefix)-plugins-added")
        } else {
            XCTFail("the plugin's offer never came")
        }
        go("close=1&root=1", wait: 4)
        go("enable=harbour-tunes", wait: 8)
        go("add-plugin-songs=harbour-tunes", wait: 10)
        assertChecks("sources")
        // "Play next" from a source song's menu, with its message.
        tab("Search")
        let field = app.searchFields.firstMatch
        if field.waitForExistence(timeout: 30) {
            field.tap()
            field.typeText("tidewater")
            sleep(8)
            let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Tidewater'")).firstMatch
            if row.waitForExistence(timeout: 30) {
                row.press(forDuration: 1.2)
                sleep(2)
                shot("\(prefix)-source-song-menu")
                let next = app.buttons["Play Next"].firstMatch
                if next.waitForExistence(timeout: 10) { next.tap(); sleep(1); shot("\(prefix)-play-next-message") }
            }
            field.buttons["Clear text"].firstMatch.tap()
        }
        for look in ["", "-light"] {
            if look == "-light" { go("theme=day", wait: 4) }
            search(look)
            go("close=1&root=1", wait: 3)
            tab("Home")
            for _ in 0..<5 { app.swipeUp() }
            sleep(3)
            shot("\(prefix)-home-source-shelves\(look)")
            go("album=Salt and Satellites", wait: 10)
            shot("\(prefix)-album-partly-added\(look)")
        }
        go("theme=night", wait: 4)
        for page in ["songs", "albums", "artists"] {
            go("route=\(page)", wait: 6)
            shot("\(prefix)-\(page)-marks")
        }
        go("source-artist=apple-music|r.jh|Juniper Hale", wait: 10)
        shot("\(prefix)-source-artist")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-source-artist-2")
        go("artist=Juniper Hale", wait: 12)
        app.swipeUp(); sleep(2)
        shot("\(prefix)-library-artist-more-from")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-library-artist-more-from-2")
        go("delay=8000&source-album=l.nf", wait: 4)
        shot("\(prefix)-source-album-loading")
        sleep(9)
        shot("\(prefix)-source-album-whole")
        go("delay=900&source-album=l.broken", wait: 6)
        shot("\(prefix)-source-album-failed")
        go("source-album=l.empty", wait: 6)
        shot("\(prefix)-source-album-no-songs")
        go("source-playlist=1", wait: 8)
        shot("\(prefix)-service-playlist")
        go("route=applemusic", wait: 5)
        shot("\(prefix)-apple-music-signed-in")
        // The player with the made-up Apple Music song: the mark beside the format chip, the
        // system's volume; More with its resting tools; Speed and pitch resting.
        go("player=open", wait: 8)
        shot("\(prefix)-player-apple-music")
        lockScreen()
        go("player=open", wait: 6)
        go("more=1", wait: 6)
        shot("\(prefix)-player-more-resting")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-player-more-resting-2")
        go("player=close&sheet=speed", wait: 6)
        shot("\(prefix)-speed-resting")
        go("sheet=none", wait: 2)
    }

    /// Search: the plugin answers at once, Apple Music (made up) after 3 s: each group on its own.
    private func search(_ look: String) {
        go("close=1&root=1&delay=3000", wait: 3)
        tab("Search")
        let field = app.searchFields.firstMatch
        guard field.waitForExistence(timeout: 30) else { XCTFail("no search field"); return }
        field.tap()
        if let old = field.value as? String, !old.isEmpty, old != "Songs, albums, artists, lyrics" {
            field.buttons["Clear text"].firstMatch.tap()
        }
        field.typeText("harbour")
        sleep(2)
        app.swipeUp()
        sleep(1)
        shot("\(prefix)-search-two-sources-loading\(look)")
        sleep(5)
        shot("\(prefix)-search-two-sources-arrived\(look)")
        app.swipeUp()
        sleep(1)
        shot("\(prefix)-search-two-sources-arrived-2\(look)")
        go("delay=900", wait: 1)
    }

    func test3PadWithSources() {
        XCUIDevice.shared.orientation = .landscapeLeft
        launch(sources + ["-tab", "search", "-theme", "night"], settle: 12)
        go("install-link=\(link)", wait: 15)
        go("enable=harbour-tunes", wait: 8)
        go("add-plugin-songs=harbour-tunes", wait: 10)
        for way in ["side", "standing"] {
            if way == "standing" { XCUIDevice.shared.orientation = .portrait; sleep(4) }
            let p = "ipad-\(way)"
            go("close=1&root=1&delay=3000", wait: 3)
            tab("Search")
            let field = app.searchFields.firstMatch
            if field.waitForExistence(timeout: 30) {
                field.tap()
                if way == "standing" { field.buttons["Clear text"].firstMatch.tap() }
                field.typeText("harbour")
                sleep(2)
                app.swipeUp(); sleep(1)
                shot("\(p)-search-loading")
                sleep(5)
                shot("\(p)-search-arrived")
            }
            go("delay=900", wait: 1)
            go("close=1&root=1", wait: 3)
            tab("Home")
            for _ in 0..<5 { app.swipeUp() }
            sleep(3)
            shot("\(p)-home-source-shelves")
            go("source-artist=apple-music|r.jh|Juniper Hale", wait: 10)
            shot("\(p)-source-artist")
            go("album=Salt and Satellites", wait: 10)
            shot("\(p)-album-partly-added")
            go("route=albums", wait: 6)
            shot("\(p)-albums-marks")
            go("player=open", wait: 8)
            shot("\(p)-player-apple-music")
            go("player=close", wait: 3)
        }
        XCUIDevice.shared.orientation = .portrait
    }

    /// The lock screen with the playing (made-up) Apple Music song, when the simulator lets a
    /// test press the lock button; then the phone is woken again.
    private func lockScreen() {
        let device = XCUIDevice.shared
        let lock = NSSelectorFromString("pressLockButton")
        guard device.responds(to: lock) else { return }
        device.perform(lock)
        sleep(2)
        device.perform(lock)
        sleep(3)
        shot("\(prefix)-lock-screen-apple-music")
        device.press(.home)
        sleep(3)
        app.activate()
        sleep(3)
    }

    /// No source at all (no Apple Music sign-in, the plugin off): the app as 2.0.7 is.
    func test4NoSource() {
        XCUIDevice.shared.orientation = .portrait
        launch(["-disable-plugin", "harbour-tunes", "-theme", "night"], settle: 10)
        tab("Home")
        shot("\(prefix)-no-source-home")
        tab("Search")
        let field = app.searchFields.firstMatch
        if field.waitForExistence(timeout: 30) {
            field.tap()
            field.typeText("harbour")
            sleep(6)
            shot("\(prefix)-no-source-search")
        }
        go("route=settings", wait: 5)
        shot("\(prefix)-no-source-settings")
    }
}
