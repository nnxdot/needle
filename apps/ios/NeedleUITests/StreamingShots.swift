import XCTest

/// Streaming (job 1) on the iPhone and iPad: the checks inside the app, and the pictures.
/// Silent: -stub-player keeps every press from the player; the Apple Music songs play in a
/// made-up player that makes no sound (-fake-apple), and the made-up plugin "Harbour Tunes"
/// answers from a local test server (apps/ios/TestServer/server.py on 127.0.0.1:8765). No real
/// service is asked: online lookups are off (-offline-test), Apple's pass stays closed.
///
/// Each page comes through a needle://test link (Debug builds only). Opening a link from a test
/// starts the app again with the same flags, so each link says the whole state it wants.
/// Pictures go to SHOTS_DIR (TEST_RUNNER_SHOTS_DIR on the xcodebuild line) as they are taken.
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

    /// Opens a page or a state through needle://test (the app starts again), then waits.
    private func go(_ query: String, wait: UInt32 = 8) {
        app.open(URL(string: "needle://test?" + query)!)
        _ = app.staticTexts["test-presses"].waitForExistence(timeout: 300)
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

    // MARK: Signed out: the checks, the Apple Music row

    func test1SignedOut() {
        XCUIDevice.shared.orientation = .portrait
        launch(["-demo-library", "-streaming-checks"])
        assertChecks("signed out")
        go("route=settings")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-settings-apple-music-row")
        go("route=applemusic")
        shot("\(prefix)-apple-music-signed-out")
    }

    // MARK: With sources: Apple Music made up (signed in) and the plugin on

    private let sources = ["-fake-apple", "-fake-apple-library", "-fake-apple-play", "2001", "-theme", "night"]

    func test2PhoneWithSources() {
        XCUIDevice.shared.orientation = .portrait
        launch(sources + ["-streaming-checks"], settle: 10)
        // The made-up plugin from its link (it comes turned off), then on, with two of its
        // songs in the library.
        go("link-sheet=\(link)", wait: 4)
        let add = app.buttons["Add"].firstMatch
        if add.waitForExistence(timeout: 300) {
            sleep(2)
            shot("\(prefix)-plugin-link-offer")
            add.tap()
            sleep(8)
            shot("\(prefix)-plugins-added")
        } else {
            XCTFail("the plugin's offer never came")
        }
        go("enable=harbour-tunes", wait: 8)
        go("add-plugin-songs=harbour-tunes", wait: 12)
        assertChecks("sources")
        // "Play next" from a source song's menu, with its message.
        go("search=tidewater", wait: 12)
        shot("\(prefix)-search-tidewater")
        let row = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Tidewater'")).firstMatch
        if row.waitForExistence(timeout: 30) {
            row.press(forDuration: 1.2)
            sleep(2)
            shot("\(prefix)-source-song-menu")
            let next = app.buttons["Play Next"].firstMatch
            if next.waitForExistence(timeout: 10) { next.tap(); sleep(1); shot("\(prefix)-play-next-message") }
        }
        for look in ["", "-light"] {
            let theme = look.isEmpty ? "night" : "day"
            // Search: library results and both sources' groups for the same words; the plugin
            // answers at once, Apple Music (made up) after 3 s.
            go("theme=\(theme)&delay=3000&search=harbour", wait: 4)
            shot("\(prefix)-search-library-and-sources\(look)")
            app.swipeUp(); sleep(1)
            shot("\(prefix)-search-two-sources-loading\(look)")
            sleep(5)
            shot("\(prefix)-search-two-sources-arrived\(look)")
            app.swipeUp(); sleep(1)
            shot("\(prefix)-search-two-sources-arrived-2\(look)")
            go("theme=\(theme)&tab=home", wait: 10)
            for _ in 0..<5 { app.swipeUp() }
            sleep(3)
            shot("\(prefix)-home-source-shelves\(look)")
            go("theme=\(theme)&album=Salt and Satellites".replacingOccurrences(of: " ", with: "%20"), wait: 12)
            shot("\(prefix)-album-partly-added\(look)")
        }
        go("theme=night", wait: 3)
        for page in ["songs", "albums", "artists"] {
            go("route=\(page)", wait: 8)
            shot("\(prefix)-\(page)-marks")
        }
        go("source-artist=apple-music%7Cr.jh%7CJuniper%20Hale", wait: 12)
        shot("\(prefix)-source-artist")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-source-artist-2")
        go("artist=Juniper%20Hale", wait: 14)
        app.swipeUp(); sleep(2)
        shot("\(prefix)-library-artist-more-from")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-library-artist-more-from-2")
        go("delay=10000&source-album=l.nf", wait: 3)
        shot("\(prefix)-source-album-loading")
        sleep(10)
        shot("\(prefix)-source-album-whole")
        go("source-album=l.broken", wait: 8)
        shot("\(prefix)-source-album-failed")
        go("source-album=l.empty", wait: 8)
        shot("\(prefix)-source-album-no-songs")
        go("source-playlist=1", wait: 10)
        shot("\(prefix)-service-playlist")
        go("route=applemusic", wait: 6)
        shot("\(prefix)-apple-music-signed-in")
        // The player with the made-up Apple Music song: the mark beside the format chip, the
        // system's volume; More with its resting tools; Speed and pitch resting.
        go("player=open", wait: 10)
        shot("\(prefix)-player-apple-music")
        lockScreen()
        go("player=open&more=1", wait: 16)
        shot("\(prefix)-player-more-resting")
        app.swipeUp(); sleep(2)
        shot("\(prefix)-player-more-resting-2")
        go("player=open&sheet=speed", wait: 10)
        shot("\(prefix)-speed-resting")
    }

    func test3PadWithSources() {
        XCUIDevice.shared.orientation = .landscapeLeft
        launch(sources, settle: 10)
        go("install-link=\(link)", wait: 15)
        go("enable=harbour-tunes", wait: 8)
        go("add-plugin-songs=harbour-tunes", wait: 12)
        for way in ["side", "standing"] {
            if way == "standing" { XCUIDevice.shared.orientation = .portrait; sleep(4) }
            let p = "ipad-\(way)"
            go("delay=3000&search=harbour", wait: 4)
            shot("\(p)-search-loading")
            sleep(5)
            shot("\(p)-search-arrived")
            go("tab=home", wait: 10)
            for _ in 0..<5 { app.swipeUp() }
            sleep(3)
            shot("\(p)-home-source-shelves")
            go("source-artist=apple-music%7Cr.jh%7CJuniper%20Hale", wait: 12)
            shot("\(p)-source-artist")
            go("album=Salt%20and%20Satellites", wait: 12)
            shot("\(p)-album-partly-added")
            go("route=albums", wait: 8)
            shot("\(p)-albums-marks")
            go("player=open", wait: 12)
            shot("\(p)-player-apple-music")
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
    }

    /// No source at all (no Apple Music sign-in, the plugin off): the app as 2.0.7 is.
    func test4NoSource() {
        XCUIDevice.shared.orientation = .portrait
        launch(["-disable-plugin", "harbour-tunes", "-theme", "night"], settle: 10)
        go("tab=home", wait: 8)
        shot("\(prefix)-no-source-home")
        go("search=harbour", wait: 10)
        shot("\(prefix)-no-source-search")
        go("route=settings", wait: 6)
        shot("\(prefix)-no-source-settings")
    }
}
