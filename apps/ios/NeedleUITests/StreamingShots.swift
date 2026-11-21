import XCTest

/// Streaming (job 1) on the iPhone and iPad: the checks inside the app, and the pictures.
/// Silent: -stub-player keeps every press from the player; the Apple Music songs play in a
/// made-up player that makes no sound (-fake-apple), and the made-up plugin "Harbour Tunes"
/// answers from a local test server (apps/ios/TestServer/server.py on 127.0.0.1:8765). No real
/// service is asked: online lookups are off (-offline-test), Apple's pass stays closed.
///
/// Pictures go to SHOTS_DIR (TEST_RUNNER_SHOTS_DIR on the xcodebuild line) as they are taken.
final class StreamingShots: XCTestCase {
    private let link = "http://127.0.0.1:8765/plugin/list.json"
    private var prefix: String { UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "iphone" }

    override func setUp() {
        continueAfterFailure = true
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
    @discardableResult
    private func launch(_ args: [String], settle: UInt32 = 6) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-stub-player", "-offline-test"] + args
        app.launch()
        _ = app.staticTexts["test-presses"].waitForExistence(timeout: 240)
        let welcome = app.buttons["Look Around First"]
        if welcome.exists { welcome.tap(); sleep(3) }
        sleep(settle)
        return app
    }

    /// The checks' text, once they are done.
    private func checks(_ app: XCUIApplication) -> String {
        let label = app.staticTexts.matching(identifier: "streaming-checks").firstMatch
        let start = Date()
        while Date().timeIntervalSince(start) < 120 {
            if label.exists, !label.label.hasPrefix("checks: running") { return label.label }
            sleep(2)
        }
        return label.exists ? label.label : "checks: never came"
    }

    // MARK: Checks

    /// No sign-in: no request to Apple and no pass asked; old search answers dropped.
    func test1ChecksSignedOut() {
        let app = launch(["-demo-library", "-streaming-checks"], settle: 4)
        let text = checks(app)
        print("STREAMING CHECKS (signed out)\n" + text)
        XCTAssertTrue(text.hasPrefix("checks:") && !text.contains("FAIL") && !text.contains("never came"), text)
        app.terminate()
    }

    /// Add from a link: the offer, then Add (the plugin comes turned off).
    func test2PluginFromLink() {
        let app = launch(["-route", "plugins", "-plugin-link", link], settle: 4)
        let add = app.buttons["Add"]
        XCTAssertTrue(add.waitForExistence(timeout: 60), "the offer came")
        sleep(1)
        shot("\(prefix)-plugin-link-offer")
        add.tap()
        sleep(4)
        shot("\(prefix)-plugins-added")
        app.terminate()
    }

    /// With Apple Music made up (signed in) and the plugin on: the stream-only refusals and the
    /// ids come from the core.
    func test3ChecksWithSources() {
        let app = launch(["-fake-apple", "-fake-apple-library", "-enable-plugin", "harbour-tunes", "-streaming-checks"], settle: 4)
        let text = checks(app)
        print("STREAMING CHECKS (sources)\n" + text)
        XCTAssertTrue(text.hasPrefix("checks:") && !text.contains("FAIL") && !text.contains("never came"), text)
        app.terminate()
    }

    // MARK: Pictures

    private let sources = ["-fake-apple", "-enable-plugin", "harbour-tunes"]

    func test4PhonePictures() {
        XCUIDevice.shared.orientation = .portrait
        pictures(theme: "night", all: true)
        pictures(theme: "day", all: false)
        launch(["-theme", "night"], settle: 2).terminate()
    }

    func test5PadPictures() {
        for (orientation, name) in [(UIDeviceOrientation.landscapeLeft, "side"), (.portrait, "standing")] {
            XCUIDevice.shared.orientation = orientation
            sleep(2)
            padPictures(name)
        }
        XCUIDevice.shared.orientation = .portrait
    }

    /// The iPhone's pictures; `all` false: only the three that also come in the other look.
    private func pictures(theme: String, all: Bool) {
        let look = theme == "day" ? "-light" : ""
        // Search: the plugin answers at once, Apple Music (made up) after 3 s.
        do {
            let app = launch(sources + ["-theme", theme, "-tab", "search", "-fake-apple-delay", "3000"])
            let field = app.searchFields.firstMatch
            if field.waitForExistence(timeout: 30) {
                field.tap()
                field.typeText("harbour")
                sleep(1)
                app.swipeUp()
                sleep(1)
                shot("\(prefix)-search-two-sources-loading\(look)")
                sleep(4)
                shot("\(prefix)-search-two-sources-arrived\(look)")
                app.swipeUp()
                sleep(1)
                shot("\(prefix)-search-two-sources-arrived-2\(look)")
            }
            app.terminate()
        }
        // Home: the sources' shelves at its end.
        do {
            let app = launch(sources + ["-theme", theme], settle: 8)
            for _ in 0..<4 { app.swipeUp() }
            sleep(2)
            shot("\(prefix)-home-source-shelves\(look)")
            app.terminate()
        }
        // A library album partly added: the missing songs in their place.
        do {
            let app = launch(sources + ["-theme", theme, "-album", "Salt and Satellites"], settle: 8)
            shot("\(prefix)-album-partly-added\(look)")
            app.terminate()
        }
        guard all else { return }
        // Songs, Albums, Artists with their marks.
        for page in ["songs", "albums", "artists"] {
            let app = launch(sources + ["-route", page], settle: 6)
            shot("\(prefix)-\(page)-marks")
            app.terminate()
        }
        // A source's artist page, and a library artist with "More from Apple Music".
        do {
            let app = launch(sources + ["-open-source-artist", "apple-music|r.jh|Juniper Hale"], settle: 7)
            shot("\(prefix)-source-artist")
            app.swipeUp(); sleep(1)
            shot("\(prefix)-source-artist-2")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-artist", "Juniper Hale"], settle: 9)
            app.swipeUp(); sleep(1)
            shot("\(prefix)-library-artist-more-from")
            app.swipeUp(); sleep(1)
            shot("\(prefix)-library-artist-more-from-2")
            app.terminate()
        }
        // A source's album: loading (placeholder rows after 300 ms), whole, not out yet greyed.
        do {
            let app = launch(sources + ["-fake-apple-delay", "8000", "-open-source-album", "l.nf"], settle: 1)
            sleep(4)
            shot("\(prefix)-source-album-loading")
            sleep(8)
            shot("\(prefix)-source-album-whole")
            app.terminate()
        }
        // A failed request: the source's sentence and Try Again; an empty answer's line.
        do {
            let app = launch(sources + ["-open-source-album", "l.broken"], settle: 6)
            shot("\(prefix)-source-album-failed")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-open-source-album", "l.empty"], settle: 6)
            shot("\(prefix)-source-album-no-songs")
            app.terminate()
        }
        // A playlist on the service.
        do {
            let app = launch(sources + ["-open-source-playlist"], settle: 7)
            shot("\(prefix)-service-playlist")
            app.terminate()
        }
        // The player with an Apple Music song (the made-up player): the mark beside the format,
        // the system's volume; More with its resting tools; Speed and pitch resting.
        do {
            let app = launch(sources + ["-fake-apple-play", "2001", "-open-player"], settle: 10)
            shot("\(prefix)-player-apple-music")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-fake-apple-play", "2001", "-open-player", "-show-more"], settle: 12)
            shot("\(prefix)-player-more-resting")
            app.swipeUp(); sleep(1)
            shot("\(prefix)-player-more-resting-2")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-fake-apple-play", "2001", "-open-player", "-sheet", "speed"], settle: 12)
            shot("\(prefix)-speed-resting")
            app.terminate()
        }
        // Settings: the Apple Music row, signed out (the real state) and signed in (made up).
        do {
            let app = launch(["-route", "settings"], settle: 4)
            shot("\(prefix)-settings-apple-music-row")
            app.terminate()
        }
        do {
            let app = launch(["-route", "applemusic"], settle: 4)
            shot("\(prefix)-apple-music-signed-out")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-route", "applemusic"], settle: 4)
            shot("\(prefix)-apple-music-signed-in")
            app.terminate()
        }
    }

    private func padPictures(_ way: String) {
        let p = "ipad-\(way)"
        do {
            let app = launch(sources + ["-theme", "night", "-tab", "search", "-fake-apple-delay", "3000"])
            let field = app.searchFields.firstMatch
            if field.waitForExistence(timeout: 30) {
                field.tap()
                field.typeText("harbour")
                sleep(1)
                app.swipeUp()
                sleep(1)
                shot("\(p)-search-loading")
                sleep(4)
                shot("\(p)-search-arrived")
            }
            app.terminate()
        }
        do {
            let app = launch(sources, settle: 8)
            for _ in 0..<4 { app.swipeUp() }
            sleep(2)
            shot("\(p)-home-source-shelves")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-open-source-artist", "apple-music|r.jh|Juniper Hale"], settle: 7)
            shot("\(p)-source-artist")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-album", "Salt and Satellites"], settle: 8)
            shot("\(p)-album-partly-added")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-fake-apple-play", "2001", "-open-player"], settle: 12)
            shot("\(p)-player-apple-music")
            app.terminate()
        }
        do {
            let app = launch(sources + ["-route", "albums"], settle: 6)
            shot("\(p)-albums-marks")
            app.terminate()
        }
    }
}
