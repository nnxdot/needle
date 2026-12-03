import AppKit
import WebKit

/// Needle's Apple Music player page (`assets/apple-music-player`, its contract is PROTOCOL.md
/// there) in a `WKWebView` that is never shown. The Mac download is signed with Needle's own
/// key, so Apple's native MusicKit player is not there; WebKit's FairPlay is (see
/// `spikes/am-wkwebview`).
///
/// - The page is at `https://needle.localhost/index.html`: `loadSimulatedRequest` gives it that
///   https origin (a secure context, as on Windows). `player.js` is put inline, because WebKit
///   cannot serve https: a relative script would go to the network. Nothing is fetched from
///   `needle.localhost`. The page's files come from the app (`Contents/Resources/AppleMusicPlayer`,
///   copied there from `assets/apple-music-player` by `scripts/build-mac-app.sh`).
/// - Media plays without a click. No AirPlay from the web view (Needle's speakers are Needle's).
/// - Every navigation and popup is refused except Apple's sign-in (https on `apple.com` and its
///   subdomains), which shows in a small window that closes itself when Apple is done.
/// - The Music User Token goes to the caller in `.authorized`; this player does not store it.
///
/// Calls made before the page is loaded wait and go in order. Events come on `events`.
@MainActor
final class AppleMusicWebPlayer: NSObject {
    enum SongKind: String {
        /// An Apple Music catalogue song id (digits).
        case song
        /// A song in the listener's own Apple Music library (`i.` ids).
        case librarySong = "library-song"
    }

    enum PlayState: String {
        case loading, playing, paused, ended, failed
    }

    /// Why something failed. The listener sees the `plain` sentence that comes with it.
    enum ErrorCode: String {
        case notSignedIn = "not-signed-in"
        case noPlan = "no-plan"
        case notInCatalogue = "not-in-catalogue"
        case protectionFailed = "protection-failed"
        case network
        case tokenRefused = "token-refused"
        case unknown

        init(code: String?) { self = code.flatMap(ErrorCode.init(rawValue:)) ?? .unknown }
    }

    /// The developer token or the Music User Token. Printing it never shows it.
    struct Secret: CustomStringConvertible, CustomDebugStringConvertible {
        /// The secret itself: for the system's credential store, never for a log.
        let value: String
        init(_ value: String) { self.value = value }
        var description: String { "Secret(\(value.utf8.count) bytes)" }
        var debugDescription: String { description }
    }

    enum Event {
        /// Host: the page finished loading. If it comes again, the page loaded again (after a
        /// crash of WebKit's page process) and has forgotten everything: send `configure` again.
        case pageLoaded
        /// Apple's script is loaded and configured. `keySystem` stays empty on the Mac: MusicKit
        /// uses WebKit's own `WebKitMediaKeys` FairPlay there, which the page does not watch.
        case ready(authorized: Bool, storefront: String, keySystem: String, musicKitVersion: String)
        /// The listener is signed in. The caller keeps `userToken` (in the Keychain).
        case authorized(userToken: Secret, storefront: String)
        case signedOut
        /// `preview` only with `.playing`: true when Apple plays a 30-second preview.
        case state(PlayState, id: String, reason: ErrorCode?, preview: Bool?)
        /// About 4 a second while playing. Seconds.
        case time(position: Double, duration: Double)
        /// `detail` is Apple's own reason name, for logs; never shown.
        case error(ErrorCode, plain: String, detail: String?)
        /// Host: Apple's sign-in window opened (`true`) or closed (`false`).
        case signInWindow(shown: Bool)
        /// Host: the web view itself failed. One plain line for a log.
        case hostError(String)
    }

    struct Options {
        /// Allow Apple's sign-in window. If false, every popup is refused.
        var signInWindow = true
        /// Safari's Web Inspector can look at the page (test builds only).
        var inspectable = false
        /// Where the page's files are. Default: the app's `AppleMusicPlayer` folder.
        var pageFolder = Bundle.main.url(forResource: "AppleMusicPlayer", withExtension: nil)
        /// Where WebKit keeps MusicKit's data and Apple's own kept sign-in. Default (nil): a store
        /// of the player's own, on disk, the same at every start. Tests give `.nonPersistent()`.
        var dataStore: WKWebsiteDataStore?
    }

    static let pageURL = URL(string: "https://needle.localhost/index.html")!
    /// Apple's own kept sign-in and MusicKit's data live in their own store, apart from any
    /// other web view of Needle's. A fixed id, so the store is the same at every start.
    private static let storeID = UUID(uuidString: "6E2D4C1A-8B4F-4E0B-9A57-5B1E2C3D4A01")!

    let events: AsyncStream<Event>
    private let sink: AsyncStream<Event>.Continuation
    private let options: Options
    private let window: NSWindow
    private let webView: WKWebView
    private var loaded = false
    private var waiting: [String] = []
    private var signIn: SignInWindow?
    private var closed = false

    init(options: Options = Options()) {
        self.options = options
        (events, sink) = AsyncStream.makeStream(of: Event.self)

        let config = WKWebViewConfiguration()
        config.websiteDataStore = options.dataStore ?? WKWebsiteDataStore(forIdentifier: Self.storeID)
        config.mediaTypesRequiringUserActionForPlayback = []
        config.allowsAirPlayForMediaPlayback = false
        // MusicKit opens Apple's sign-in with window.open, after a message and not a click.
        config.preferences.javaScriptCanOpenWindowsAutomatically = options.signInWindow
        config.preferences.isElementFullscreenEnabled = false
        config.userContentController = WKUserContentController()

        webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 480, height: 360), configuration: config)
        webView.allowsBackForwardNavigationGestures = false
        webView.isInspectable = options.inspectable
        // The window holds the web view and is never ordered front: it is never shown and never
        // takes the focus.
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 480, height: 360), styleMask: [.borderless],
                          backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = webView
        super.init()
        config.userContentController.add(WeakHandler(self), name: "needle")
        webView.navigationDelegate = self
        webView.uiDelegate = self
        loadPage()
    }

    // MARK: Host to page

    /// Gives the page the developer token (and a kept Music User Token). Send it first, and again
    /// after each `.pageLoaded` that is not the first.
    func configure(developerToken: Secret, userToken: Secret? = nil, storefront: String? = nil,
                   appName: String = "Needle", appBuild: String) {
        var m: [String: Any] = ["type": "configure", "developerToken": developerToken.value,
                                "appName": appName, "appBuild": appBuild]
        if let t = userToken?.value, !t.isEmpty { m["userToken"] = t }
        if let s = storefront, !s.isEmpty { m["storefront"] = s }
        send(m)
    }

    /// Opens Apple's sign-in window. `.authorized` comes when the listener is done.
    func authorize() { send(["type": "authorize"]) }

    func unauthorize() { send(["type": "unauthorize"]) }

    /// Loads one song, ready to play. `startAt` in seconds.
    func load(_ id: String, kind: SongKind = .song, startAt: Double? = nil) {
        send(loadMessage(id, kind, startAt, preview: false))
    }

    /// As `load`, but when the listener is not signed in, Apple may play a 30-second preview
    /// instead of failing with `not-signed-in`. For tests.
    func loadAllowingPreview(_ id: String, kind: SongKind = .song, startAt: Double? = nil) {
        send(loadMessage(id, kind, startAt, preview: true))
    }

    func play() { send(["type": "play"]) }

    func pause() { send(["type": "pause"]) }

    func seek(to seconds: Double) { send(["type": "seek", "seconds": max(0, seconds)]) }

    /// 0.0 to 1.0.
    func setVolume(_ value: Double) { send(["type": "volume", "value": min(1, max(0, value))]) }

    func stop() { send(["type": "stop"]) }

    /// Stops the page, closes the sign-in window and the web view, and ends `events`.
    func shutDown() {
        guard !closed else { return }
        if loaded { toPage(#"{"type":"stop"}"#) }
        closed = true
        closeSignIn()
        webView.pauseAllMediaPlayback(completionHandler: nil)
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "needle")
        webView.loadHTMLString("", baseURL: nil)
        window.contentView = nil
        sink.finish()
    }

    #if DEBUG
    /// Test builds: the copy protection on the page's media elements right now (WebKit's own
    /// FairPlay keys or standard EME). The page's `keySystem` does not see WebKit's own keys.
    func keySystemInUse() async -> String {
        let js = """
        [...document.querySelectorAll('audio,video')].map(m => (m.webkitKeys && m.webkitKeys.keySystem)
          || (m.mediaKeys ? 'EME keys' : 'no keys')).join(', ') || 'no media element in the page'
        """
        return (try? await webView.evaluateJavaScript(js)) as? String ?? "?"
    }
    #endif

    private func loadMessage(_ id: String, _ kind: SongKind, _ startAt: Double?, preview: Bool) -> [String: Any] {
        var m: [String: Any] = ["type": "load", "id": id, "kind": kind.rawValue]
        if let s = startAt, s > 0 { m["startAt"] = s }
        if preview { m["allowPreview"] = true }
        return m
    }

    private func send(_ message: [String: Any]) {
        guard !closed else { return }
        guard let data = try? JSONSerialization.data(withJSONObject: message),
              let json = String(data: data, encoding: .utf8) else {
            emit(.hostError("A message for the player page was not written."))
            return
        }
        if loaded { toPage(json) } else { waiting.append(json) }
    }

    private func toPage(_ json: String) {
        webView.evaluateJavaScript("window.needleReceive&&window.needleReceive(\(json));0") { [weak self] _, error in
            if let error { self?.emit(.hostError("A message did not reach the player page (\((error as NSError).code)).")) }
        }
    }

    private func emit(_ e: Event) {
        if !closed { sink.yield(e) }
    }

    // MARK: The page

    private func loadPage() {
        guard let folder = options.pageFolder,
              let html = try? String(contentsOf: folder.appendingPathComponent("index.html"), encoding: .utf8),
              let js = try? String(contentsOf: folder.appendingPathComponent("player.js"), encoding: .utf8) else {
            emit(.hostError("The Apple Music player page is not in the app."))
            return
        }
        let tag = #"<script src="player.js"></script>"#
        guard html.contains(tag), js.range(of: "</script", options: .caseInsensitive) == nil else {
            emit(.hostError("The Apple Music player page has a form this player does not know."))
            return
        }
        let page = html.replacingOccurrences(of: tag, with: "<script>\n\(js)\n</script>")
        let response = HTTPURLResponse(url: Self.pageURL, statusCode: 200, httpVersion: "HTTP/1.1",
                                       headerFields: ["Content-Type": "text/html; charset=utf-8"])!
        webView.loadSimulatedRequest(URLRequest(url: Self.pageURL), response: response, responseData: Data(page.utf8))
    }

    fileprivate func fromPage(_ body: Any) {
        guard let s = body as? String, let d = s.data(using: .utf8),
              let m = try? JSONSerialization.jsonObject(with: d) as? [String: Any],
              let type = m["type"] as? String else { return }
        let str = { (k: String) in m[k] as? String ?? "" }
        let num = { (k: String) in (m[k] as? NSNumber)?.doubleValue ?? 0 }
        switch type {
        case "ready":
            emit(.ready(authorized: m["authorized"] as? Bool ?? false, storefront: str("storefront"),
                        keySystem: str("keySystem"), musicKitVersion: str("musicKitVersion")))
        case "authorized":
            emit(.authorized(userToken: Secret(str("userToken")), storefront: str("storefront")))
        case "signedOut":
            emit(.signedOut)
        case "state":
            guard let state = PlayState(rawValue: str("state")) else { return }
            emit(.state(state, id: str("id"), reason: (m["reason"] as? String).map { ErrorCode(code: $0) },
                        preview: m["preview"] as? Bool))
        case "time":
            emit(.time(position: num("position"), duration: num("duration")))
        case "error":
            emit(.error(ErrorCode(code: m["code"] as? String), plain: str("plain"), detail: m["detail"] as? String))
        default:
            return // not in the protocol
        }
    }

    // MARK: Apple's sign-in window

    /// Only Apple's own https pages may open (MusicKit opens authorize.music.apple.com).
    nonisolated static func isAppleSignIn(_ url: URL?) -> Bool {
        guard let url, url.scheme?.lowercased() == "https", let host = url.host?.lowercased() else { return false }
        return host == "apple.com" || host.hasSuffix(".apple.com")
    }

    private func openSignIn(_ config: WKWebViewConfiguration, features: WKWindowFeatures) -> WKWebView {
        closeSignIn() // one at a time
        let width = max(400, features.width?.doubleValue ?? 650)
        let height = max(500, features.height?.doubleValue ?? 650)
        let view = WKWebView(frame: NSRect(x: 0, y: 0, width: width, height: height), configuration: config)
        view.isInspectable = options.inspectable
        let w = SignInWindow(view: view, size: NSSize(width: width, height: height)) { [weak self] in
            self?.signInClosedByListener()
        }
        view.navigationDelegate = self
        view.uiDelegate = self
        signIn = w
        NSApp.activate()
        w.window.makeKeyAndOrderFront(nil)
        emit(.signInWindow(shown: true))
        return view
    }

    /// Apple's page closed itself (it is done, or it gave up).
    private func closeSignIn() {
        guard let w = signIn else { return }
        signIn = nil
        w.close()
        emit(.signInWindow(shown: false))
    }

    /// The listener closed the window: tell the page the popup is gone, so MusicKit stops waiting.
    private func signInClosedByListener() {
        guard let w = signIn else { return }
        signIn = nil
        w.view.evaluateJavaScript("window.close()") { _, _ in }
        w.discard()
        emit(.signInWindow(shown: false))
    }
}

// MARK: - The web views' delegates

extension AppleMusicWebPlayer: WKNavigationDelegate, WKUIDelegate {
    func webView(_ view: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        let url = action.request.url
        if view === webView {
            // The player: its own page, and nothing else.
            let mainFrame = action.targetFrame?.isMainFrame ?? true
            let allowed = mainFrame ? url == Self.pageURL
                : (url?.scheme == "about" || Self.isAppleSignIn(url))
            if !allowed { emit(.hostError("The player page tried to go to \(url?.host ?? "a page") and was stopped.")) }
            return allowed ? .allow : .cancel
        }
        // The sign-in window: Apple's pages only. Any other https link goes to the browser.
        if url?.scheme == "about" || Self.isAppleSignIn(url) || url?.host?.lowercased().hasSuffix(".cdn-apple.com") == true {
            return .allow
        }
        if let url, url.scheme == "https", action.navigationType == .linkActivated { NSWorkspace.shared.open(url) }
        return .cancel
    }

    func webView(_ view: WKWebView, didFinish _: WKNavigation!) {
        guard view === webView, view.url == Self.pageURL, !closed else { return }
        loaded = true
        emit(.pageLoaded)
        for json in waiting { toPage(json) }
        waiting.removeAll()
    }

    func webView(_ view: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError error: Error) {
        if view === webView { emit(.hostError("The player page did not load (\((error as NSError).code)).")) }
    }

    func webViewWebContentProcessDidTerminate(_ view: WKWebView) {
        if view === webView, !closed {
            // The page forgot everything; it loads again and `.pageLoaded` asks for `configure`.
            loaded = false
            emit(.hostError("WebKit's page process for the player stopped; the page loads again."))
            loadPage()
        } else if view === signIn?.view {
            closeSignIn()
        }
    }

    func webView(_ view: WKWebView, createWebViewWith config: WKWebViewConfiguration, for action: WKNavigationAction,
                 windowFeatures: WKWindowFeatures) -> WKWebView? {
        let url = action.request.url
        // MusicKit's popup from the player; in the same web view setup, so window.opener works.
        if view === webView, options.signInWindow, Self.isAppleSignIn(url) {
            return openSignIn(config, features: windowFeatures)
        }
        // A link inside the sign-in that opens a new window ("Forgot password"): the browser.
        if view === signIn?.view, let url, Self.isAppleSignIn(url) { NSWorkspace.shared.open(url) }
        return nil
    }

    func webViewDidClose(_ view: WKWebView) {
        if view === signIn?.view { closeSignIn() }
    }
}

/// The small window that shows Apple's sign-in.
@MainActor
private final class SignInWindow: NSObject, NSWindowDelegate {
    let window: NSWindow
    let view: WKWebView
    private let onListenerClose: () -> Void
    private var closing = false

    init(view: WKWebView, size: NSSize, onListenerClose: @escaping () -> Void) {
        self.view = view
        self.onListenerClose = onListenerClose
        window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled, .closable],
                          backing: .buffered, defer: false)
        super.init()
        window.isReleasedWhenClosed = false
        window.title = "Sign in to Apple Music"
        window.contentView = view
        window.delegate = self
        window.center()
    }

    func windowWillClose(_: Notification) {
        guard !closing else { return }
        closing = true
        onListenerClose()
    }

    /// The page asked to close (or a new sign-in replaces this one).
    func close() {
        closing = true
        window.close()
        discard()
    }

    func discard() {
        view.navigationDelegate = nil
        view.uiDelegate = nil
        window.delegate = nil
        if window.isVisible { window.orderOut(nil) }
        // The web view goes after the page had its chance to run window.close().
        let v = view
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { v.removeFromSuperview() }
    }
}

/// The page's messages, without the content controller keeping the player alive.
private final class WeakHandler: NSObject, WKScriptMessageHandler {
    weak var player: AppleMusicWebPlayer?
    init(_ player: AppleMusicWebPlayer) { self.player = player }

    func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
        MainActor.assumeIsolated { player?.fromPage(message.body) }
    }
}
