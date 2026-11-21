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
            try? upright(screen).write(to: URL(fileURLWithPath: folder).appendingPathComponent(name + ".png"))
        }
    }

    /// The picture as the person sees it: the simulator gives a device on its side in its
    /// upright buffer, so it is turned back here.
    private func upright(_ screen: XCUIScreenshot) -> Data {
        let image = screen.image
        let landscape = XCUIDevice.shared.orientation.isLandscape
        guard landscape, image.size.height > image.size.width, let cg = image.cgImage else { return screen.pngRepresentation }
        let (w, h) = (CGFloat(cg.width), CGFloat(cg.height))
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let turned = UIGraphicsImageRenderer(size: CGSize(width: h, height: w), format: format).image { ctx in
            let c = ctx.cgContext
            c.translateBy(x: 0, y: w)
            c.rotate(by: -.pi / 2)
            UIImage(cgImage: cg).draw(in: CGRect(x: 0, y: 0, width: w, height: h))
        }
        return turned.pngData() ?? screen.pngRepresentation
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
    /// The app with NO source (no Apple Music sign-in, no plugin): as 2.0.7 is. Then the checks.
    func test1SignedOut() {
        XCUIDevice.shared.orientation = .portrait
        launch(["-demo-library", "-streaming-checks"], settle: 12)
        shot("\(prefix)-no-source-home")
        go("search=demo", wait: 10)
        shot("\(prefix)-no-source-search")
        assertChecks("signed out")
        go("route=settings", wait: 6)
        shot("\(prefix)-settings-apple-music-row")
        go("route=applemusic", wait: 6)
        shot("\(prefix)-apple-music-signed-out")
    }

    /// Frame times while the full player opens and closes (DESIGN part 17), with the playing
    /// song as it is: a press on the mini player, then Close.
    private func measurePlayer(_ title: String, _ label: String) {
        let mini = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", title)).firstMatch
        guard mini.waitForExistence(timeout: 60) else { XCTFail("no mini player for \(title)"); return }
        mini.tap()
        sleep(3)
        shot("\(prefix)-player-\(label)")
        let close = app.buttons["Close the player"].firstMatch
        if close.waitForExistence(timeout: 20) { close.tap() }
        sleep(3)
        let frames = app.staticTexts.matching(identifier: "frame-watch").firstMatch
        print("FRAME WATCH (\(label))\n" + (frames.exists ? frames.label : "none"))
    }

    // MARK: With sources: Apple Music made up (signed in) and the plugin on

    private let sources = ["-fake-apple", "-fake-apple-library", "-fake-apple-play", "2001", "-theme", "night", "-frame-watch"]

    func test2PhoneWithSources() {
        XCUIDevice.shared.orientation = .portrait
        launch(sources + ["-streaming-checks"], settle: 10)
        // The made-up plugin from its link (it comes turned off), then on, with two of its
        // songs in the library.
        go("link-sheet=\(link)", wait: 4)
        let add = app.buttons["Add"].firstMatch
        if add.waitForExistence(timeout: 300) {
            sleep(2)
            add.tap()
            sleep(8)
        } else {
            XCTFail("the plugin's offer never came")
        }
        go("enable=harbour-tunes", wait: 8)
        go("add-plugin-songs=harbour-tunes", wait: 12)
        assertChecks("sources")
        // Frame times: the full player with the (made-up) Apple Music song, then with a
        // plugin's song (silent audio through Needle's own engine).
        go("tab=home", wait: 8)
        measurePlayer("Cinder Avenue", "frames-apple-music")
        go("play-source=harbour-tunes", wait: 16)
        measurePlayer("Harbour Lantern", "frames-plugin-song")
        // Loading, held back: the plugin answers at once, Apple Music (made up) after 40 s.
        go("delay=40000&search=harbour", wait: 4)
        app.swipeUp(); sleep(1)
        app.swipeUp(); sleep(1)
        shot("\(prefix)-search-apple-music-loading")
        sleep(40)
        shot("\(prefix)-search-apple-music-arrived")
        go("delay=40000&source-album=l.nf", wait: 4)
        shot("\(prefix)-source-album-loading")
        sleep(40)
        shot("\(prefix)-source-album-whole")
        go("delay=40000&source-playlist=1", wait: 4)
        shot("\(prefix)-service-playlist-loading")
        go("source-playlist=1", wait: 10)
        shot("\(prefix)-service-playlist")
        go("route=applemusic", wait: 6)
        shot("\(prefix)-apple-music-signed-in")
        go("route=settings", wait: 6)
        app.swipeUp(); sleep(2)
        shot("\(prefix)-settings-apple-music-row-signed-in")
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
            go("delay=40000&search=harbour", wait: 4)
            shot("\(p)-search-loading")
            sleep(40)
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
