import ObjectiveC
import XCTest

/// Music videos (job 2) on the iPhone and iPad: the app runs its own steps (`-video-script`,
/// VideoTest.swift, Debug builds only) and says each in "video-phase"; this test takes a picture
/// at each "shot:<name>" and does what only a test can ("do:home", "do:lock", turning, scrolling).
/// Silent: every sound of the made-up plugin "Harbour Tunes" (apps/ios/TestServer/server.py on
/// 127.0.0.1:8765) is silence; no real service is asked (-offline-test).
/// Pictures go to SHOTS_DIR (TEST_RUNNER_SHOTS_DIR on the xcodebuild line) as they are taken.
final class VideoShots: XCTestCase {
    private var app: XCUIApplication!

    override func setUp() {
        continueAfterFailure = true
        Self.noIdleWait()
    }

    override func tearDown() {
        app?.terminate()
    }

    /// The app moves all the time while a video plays (its picture, its clock): a test that waits
    /// for it to be still before each step would wait a minute each time. Only this test target.
    private static func noIdleWait() {
        guard let cls = NSClassFromString("XCUIApplicationProcess") else { return }
        if let m = class_getInstanceMethod(cls, NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:")) {
            let block: @convention(block) (AnyObject, Bool) -> Void = { _, _ in }
            method_setImplementation(m, imp_implementationWithBlock(block))
        }
        if let m = class_getInstanceMethod(cls, NSSelectorFromString("waitForQuiescenceIncludingAnimationsIdle:isPreEvent:")) {
            let block: @convention(block) (AnyObject, Bool, Bool) -> Void = { _, _, _ in }
            method_setImplementation(m, imp_implementationWithBlock(block))
        }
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
        print("VIDEO SHOT \(name)")
    }

    /// The picture as the person sees it: the simulator gives a device on its side in its
    /// upright buffer, so it is turned back here.
    private func upright(_ screen: XCUIScreenshot) -> Data {
        let image = screen.image
        let landscape = XCUIDevice.shared.orientation.isLandscape
        // The image knows its turn while its pixels do not: drawn again, the turn is applied
        // (its own PNG data would be the turned buffer).
        if landscape, image.size.width > image.size.height {
            let format = UIGraphicsImageRendererFormat()
            format.scale = image.scale
            return UIGraphicsImageRenderer(size: image.size, format: format).image { _ in image.draw(at: .zero) }.pngData()
                ?? screen.pngRepresentation
        }
        guard landscape, let cg = image.cgImage else { return screen.pngRepresentation }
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

    private func run(_ script: String) {
        XCUIDevice.shared.orientation = .portrait
        app = XCUIApplication()
        app.launchArguments = ["-offline-test", "-video-test", "-frame-watch", "-video-script", script, "-theme", "night"]
        app.launch()
        // On the loaded mini the app's first window comes well after the launch returns: asked
        // for too early, the system has no window to give ("kAXErrorServerNotFound").
        sleep(90)
        let phase = app.staticTexts.matching(identifier: "video-phase").firstMatch
        XCTAssertTrue(phase.waitForExistence(timeout: 900), "the app came up")
        let welcome = app.buttons["Look Around First"]
        if welcome.exists { welcome.tap() }
        // The app's steps start now (they wait for this word on the test server).
        if let go = URL(string: "http://127.0.0.1:8765/mode?go=1") { _ = try? Data(contentsOf: go) }
        var last = ""
        let start = Date()
        while Date().timeIntervalSince(start) < 3600 {
            let now = phase.exists ? phase.label : last
            if now != last {
                last = now
                print("VIDEO PHASE \(now)")
                if now == "video: done" { break }
                act(now)
            }
            usleep(250_000)
        }
        let results = app.staticTexts.matching(identifier: "video-results").firstMatch
        print("VIDEO RESULTS\n" + (results.exists ? results.label : "none"))
        let frames = app.staticTexts.matching(identifier: "frame-watch").firstMatch
        print("FRAME WATCH\n" + (frames.exists ? frames.label : "none"))
        XCTAssertEqual(last, "video: done")
    }

    private func act(_ phase: String) {
        let device = XCUIDevice.shared
        if phase.hasPrefix("shot:") {
            shot(String(phase.dropFirst(5)))
            return
        }
        switch phase {
        case "do:home":
            device.press(.home)
            sleep(12)
            app.activate()
        case "do:lock":
            let lock = NSSelectorFromString("pressLockButton")
            guard device.responds(to: lock) else { return }
            device.perform(lock)
            sleep(3)
            device.perform(lock)
            sleep(4)
            shot("video-lock-screen-song-cover")
            device.press(.home)
            sleep(3)
            app.activate()
        case "do:landscape":
            device.orientation = .landscapeLeft
        case "do:portrait":
            device.orientation = .portrait
        case "do:scroll-to-videos":
            for _ in 0..<6 {
                let head = app.staticTexts["Videos"].firstMatch
                // In view, under the bar at the top, in the upper half.
                if head.exists, head.frame.minY > 140, head.frame.minY < app.frame.height * 0.5 { break }
                app.swipeUp(velocity: .slow)
                sleep(1)
            }
        default:
            break
        }
    }

    func test1Phone() { run("phone") }
    func test2Faults() { run("faults") }
    func test3Pad() { run("pad") }
    func test4Lists() { run("lists") }
    func test5Port() { run("port") }
    func test6Network() { run("network") }
}
