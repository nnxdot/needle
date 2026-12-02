import AppKit
import SwiftUI
import WebKit

// A source's sign-in on the service's own web page (the core's `WebSignIn`; the YouTube Music
// plugin's Google sign-in), as Android has it (`ui/WebSignIn.kt`): the service's page in a window
// of Needle's, its cookies handed to the plugin when the window reaches the done page. The
// listener never sees a cookie, and none is ever logged, kept, or shown.
//
// The window has a cookie store of its own (`WKWebsiteDataStore.nonPersistent()`, new for each
// sign-in, emptied and let go at its end): nothing of it is shared with Apple Music's player or
// another source, and nothing stays on disk. The sign-in under way lives here, not in the
// window or in Settings: closing Settings, Needle going behind other apps, or a player stopping
// never ends it (the lesson of Apple Music's window, 41ee8ee0).

@MainActor @Observable
final class WebSignIns {
    static let shared = WebSignIns()

    /// What a source's account row shows while it signs in, and why the last one did not work.
    struct State: Equatable {
        /// A sign-in is under way (the window is open, or the plugin is being given it).
        var signingIn = false
        /// The window is on the screen.
        var windowOpen = false
        /// Why the last sign-in did not work, in plain words (the core's own line first).
        var line: String?
    }

    private(set) var states: [String: State] = [:]
    @ObservationIgnored private var running: Running?

    func state(_ source: String) -> State { states[source] ?? State() }

    #if DEBUG
    /// Test builds: a picture of the sign-in window's page.
    func testSnapshot(to path: String) { running?.window?.snapshot(to: path) }
    #endif

    /// The sign-in under way.
    final class Running {
        let source: String
        let name: String
        let web: WebSignIn
        let seen: UInt64
        var handedOver = false
        var loaded = false
        var window: SourceSignInWindow?

        init(source: String, name: String, web: WebSignIn, seen: UInt64) {
            self.source = source
            self.name = name
            self.web = web
            self.seen = seen
        }
    }

    /// "Sign in…": the service's page in Needle's window.
    func start(_ source: CatalogueSource) {
        guard let web = source.webSignIn, running == nil else { return }
        guard URL(string: web.startUrl)?.scheme?.lowercased() == "https" else {
            states[source.id] = State(line: "\(source.name) gave a sign-in page that is not https.")
            return
        }
        let run = Running(source: source.id, name: source.name, web: web, seen: source.accountChanges)
        running = run
        states[source.id] = State(signingIn: true)
        let window = SourceSignInWindow(run: run)
        run.window = window
        window.show()
        states[source.id]?.windowOpen = true
        // A window whose page never starts (no network, a page that never answers): not a stuck
        // "Signing in…" — back to "Sign in…" after a minute, with the line.
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(60))
            guard let self, self.running === run, !run.loaded, !run.handedOver else { return }
            self.finish(run, "The sign-in page did not open. Try again.")
        }
    }

    /// The window reached the done page: its cookies of the cookie site (`name=value; …`) and the
    /// account's number. Handed to the plugin; then the window's cookies and storage go.
    func done(_ run: Running, cookies: String, authUser: String?, extra: [String: String] = [:]) {
        guard running === run, !run.handedOver else { return }
        run.handedOver = true
        states[run.source]?.windowOpen = false
        // The window goes now; the row says "Signing in…" while the plugin is given it.
        run.window?.end()
        run.window = nil
        // The page's values (`page_values`, e.g. the channel picked) beside the cookies; the
        // core checks each one and keeps them out of every log, as it does the cookies.
        var fields = extra.filter { $0.key != "cookies" && $0.key != "auth_user" }
        fields["cookies"] = cookies
        // The account's number: 1 to 3 digits only (the core's rule), else none.
        if let authUser, (1...3).contains(authUser.count), authUser.allSatisfy(\.isASCII), authUser.allSatisfy(\.isNumber) {
            fields["auth_user"] = authUser
        }
        let core = Store.shared.core
        let source = run.source
        Task {
            // The number to see go up, read now (the list the row was drawn from may be older).
            let seen = await Task.detached { core.catalogueSources().first { $0.id == source }?.accountChanges }.value ?? run.seen
            await Task.detached { [fields] in core.sourceSignIn(plugin: source, fields: fields) }.value
            fields.removeAll()
            // The plugin's answer: `account_changes` goes up, with `signed_in` or `sign_in_error`.
            var after: CatalogueSource?
            for _ in 0..<60 {
                try? await Task.sleep(for: .milliseconds(500))
                after = await Task.detached { core.catalogueSources().first { $0.id == source } }.value
                if let a = after, a.accountChanges != seen { break }
                after = nil
            }
            await Streaming.shared.readSources()
            Streaming.shared.refresh()
            let line: String? = {
                guard let after else { return "\(run.name) did not answer the sign-in. Try again." }
                if let error = after.signInError { return error }
                return after.signedIn ? nil : "\(run.name) did not take the sign-in. Try again."
            }()
            self.finish(run, line)
        }
    }

    /// The window closed before the done page (its close button, Esc).
    func closed(_ run: Running) {
        guard running === run, !run.handedOver else { return }
        finish(run, "The sign-in window closed before the sign-in was done.")
    }

    /// Google refused the window ("This browser or app may not be secure").
    func refused(_ run: Running) {
        guard running === run, !run.handedOver else { return }
        finish(run, "Google did not allow a sign-in in this window (\"This browser or app may not be secure\").")
    }

    private func finish(_ run: Running, _ line: String?) {
        if running === run { running = nil }
        states[run.source] = State(line: line)
        run.window?.end()
        run.window = nil
    }

    /// "Sign out": the plugin forgets the account. The window's store was its own and is gone
    /// already (a new, empty one each time); the plain Home follows at once.
    func signOut(_ source: CatalogueSource) {
        states[source.id] = State()
        let (core, id, before) = (Store.shared.core, source.id, source.accountChanges)
        Task {
            await Task.detached { core.sourceSignOut(plugin: id) }.value
            for _ in 0..<20 {
                try? await Task.sleep(for: .milliseconds(300))
                let now = await Task.detached { core.catalogueSources().first { $0.id == id } }.value
                if now == nil || now?.accountChanges != before { break }
            }
            await Streaming.shared.readSources()
            Streaming.shared.refresh()
        }
    }

    // MARK: The site's words

    /// The site a source signs in to: the core's `host`, else the cookie site's.
    static func site(_ source: CatalogueSource) -> String {
        guard let web = source.webSignIn else { return source.name }
        if !web.host.isEmpty { return web.host }
        return URL(string: web.cookieSite)?.host ?? source.name
    }

    /// A sign-in on Google's pages (the risk line is about Google only).
    static func isGoogle(_ source: CatalogueSource) -> Bool {
        guard let web = source.webSignIn else { return false }
        return [web.startUrl, web.cookieSite].contains { link in
            let host = URL(string: link)?.host?.lowercased() ?? ""
            return ["google.com", "youtube.com"].contains { host == $0 || host.hasSuffix("." + $0) }
        }
    }
}

/// Whether `url` is the done page: the same scheme and host as `done`, and a path that starts
/// with its.
func isDonePage(_ url: URL?, _ done: String) -> Bool {
    guard let url, let d = URL(string: done) else { return false }
    guard url.scheme?.lowercased() == d.scheme?.lowercased(), url.host?.lowercased() == d.host?.lowercased() else { return false }
    let path = url.path.isEmpty ? "/" : url.path
    let want = d.path.isEmpty ? "/" : d.path
    return path.hasPrefix(want)
}

/// The account's number from a link's `authuser=<n>` (digits only), or nil.
func authUserOf(_ url: URL?) -> String? {
    guard let url, let item = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "authuser" }),
          let value = item.value, !value.isEmpty, value.allSatisfy(\.isNumber) else { return nil }
    return value
}

/// The sign-in window: the service's page under a title bar that names the site, closed with
/// the window's own button (or Esc). The Mac's own web view and user agent (never a faked one:
/// Google refuses those); only https pages load in it; nothing it shows is logged.
@MainActor
final class SourceSignInWindow: NSObject, WKNavigationDelegate, WKUIDelegate, NSWindowDelegate {
    private let run: WebSignIns.Running
    private let store = WKWebsiteDataStore.nonPersistent()
    private let web: WKWebView
    private let window: NSWindow
    private var ending = false

    init(run: WebSignIns.Running) {
        self.run = run
        let config = WKWebViewConfiguration()
        config.websiteDataStore = store
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        web = WKWebView(frame: NSRect(x: 0, y: 0, width: 520, height: 680), configuration: config)
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 520, height: 680),
                          styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false)
        super.init()
        web.navigationDelegate = self
        web.uiDelegate = self
        window.title = "Sign in to \(run.web.host.isEmpty ? URL(string: run.web.cookieSite)?.host ?? run.name : run.web.host)"
        window.isReleasedWhenClosed = false
        window.identifier = NSUserInterfaceItemIdentifier("sign-in")
        window.delegate = self
        // The page, and above it a bar: one plain line when the page alone is not the sign-in
        // yet, and "Finish sign-in" once the account's cookie is there.
        notice.alignment = .left
        notice.font = .systemFont(ofSize: 13, weight: .medium)
        notice.lineBreakMode = .byWordWrapping
        notice.maximumNumberOfLines = 2
        notice.setContentHuggingPriority(.defaultLow, for: .horizontal)
        finish.bezelStyle = .rounded
        finish.controlSize = .small
        finish.target = self
        finish.action = #selector(finishNow)
        finish.isHidden = true
        bar.orientation = .horizontal
        bar.spacing = 10
        bar.edgeInsets = NSEdgeInsets(top: 6, left: 12, bottom: 2, right: 12)
        bar.isHidden = true
        let stack = NSStackView(views: [bar, web])
        stack.orientation = .vertical
        stack.spacing = 4
        stack.setHuggingPriority(.defaultLow, for: .vertical)
        window.contentView = stack
        window.minSize = NSSize(width: 380, height: 460)
        window.center()
    }

    /// "Finish signing in on <source>'s own page": the done page without the account's cookie.
    private let notice = NSTextField(labelWithString: "")
    /// The manual way out: it loads the done page (on the done page it finishes at once).
    private let finish = NSButton(title: "Finish sign-in", target: nil, action: nil)
    private lazy var bar = NSStackView(views: [notice, finish])
    /// Each second: the account's cookie, the done page, a rest beside it.
    private var tick: Timer?
    /// The address, also when a page changes it without a load (a single-page site).
    private var watchingURL: NSKeyValueObservation?
    /// When the window last moved to another address or finished a page.
    private var lastMove = Date()
    /// Reads of the page's values on the done page so far (at most 5, a second apart).
    private var valueTries = 0
    private var checking = false

    func show() {
        window.makeKeyAndOrderFront(nil)
        if let url = URL(string: run.web.startUrl) { web.load(URLRequest(url: url)) }
        watchingURL = web.observe(\.url, options: [.new]) { [weak self] _, _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.moved() } }
        }
        tick = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.everySecond() }
        }
    }

    /// The sign-in ended: the window's cookies and storage go, then the window.
    func end() {
        guard !ending else { return }
        ending = true
        tick?.invalidate()
        tick = nil
        watchingURL = nil
        web.stopLoading()
        web.navigationDelegate = nil
        store.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) {}
        window.orderOut(nil)
        window.close()
    }

    // MARK: The pages

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void) {
        guard let url = action.request.url else { decisionHandler(.cancel); return }
        #if DEBUG
        // Test builds (`--test-sign-in-port <n>`): the made-up sign-in's pages on 127.0.0.1 (the
        // core's https site without a port) come from this Mac's test server on that port.
        if let port = SourceSignInWindow.testPort, url.host == "127.0.0.1", url.port == nil, url.scheme == "https",
           var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            parts.port = port
            if let moved = parts.url {
                decisionHandler(.cancel)
                webView.load(URLRequest(url: moved))
                return
            }
        }
        #endif
        // A link that asks for a new window (`target=_blank`): one of the service's own pages
        // loads in this window (a channel picker, a Google step); any other is refused.
        if action.targetFrame == nil {
            decisionHandler(.cancel)
            if trusted(url) { webView.load(URLRequest(url: url)) }
            return
        }
        // Only the service's pages: no app links, no other schemes.
        let scheme = url.scheme?.lowercased()
        decisionHandler(scheme == "https" || url.absoluteString == "about:blank" ? .allow : .cancel)
    }

    /// A page of the sign-in's own sites: https, under the registrable domain of `start_url` or
    /// of `cookie_site` (for YouTube Music: google.com, youtube.com).
    private func trusted(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https", let host = url.host?.lowercased() else { return false }
        let bases = [run.web.startUrl, run.web.cookieSite].compactMap { URL(string: $0)?.host.map(Self.registrable) }
        return bases.contains { host == $0 || host.hasSuffix("." + $0) }
    }

    /// The domain a host is under (its last two names; an address as it is).
    private static func registrable(_ host: String) -> String {
        let host = host.lowercased()
        if host.allSatisfy({ $0.isNumber || $0 == "." || $0 == ":" }) { return host }
        let parts = host.split(separator: ".")
        return parts.count <= 2 ? host : parts.suffix(2).joined(separator: ".")
    }

    /// On a page of the cookie site's domain (www.youtube.com for music.youtube.com).
    private func underCookieDomain(_ url: URL?) -> Bool {
        guard let host = url?.host?.lowercased(), let site = URL(string: run.web.cookieSite)?.host else { return false }
        let base = Self.registrable(site)
        return host == base || host.hasSuffix("." + base)
    }

    /// The address changed (a load, or a single-page site's own move): the done page counts.
    private func moved() {
        guard !ending, !run.handedOver else { return }
        lastMove = Date()
        if isDonePage(web.url, run.web.doneUrl) {
            checkDone()
        } else {
            valueTries = 0
            notice.isHidden = true
            refreshBar()
        }
    }

    /// Each second: the account's cookie (it shows "Finish sign-in"), the done page (its values,
    /// its cookie), and a rest of 3 s beside the done page with the cookie there (the done page
    /// is loaded then: a channel picked on www.youtube.com, for one).
    private func everySecond() {
        guard !ending, !run.handedOver else { return }
        if isDonePage(web.url, run.web.doneUrl) { checkDone(); return }
        let wanted = run.web.doneCookie
        guard !wanted.isEmpty else { return }
        readCookies { [weak self] _, names in
            guard let self, !self.ending, !self.run.handedOver else { return }
            let has = names.contains(wanted)
            self.finish.isHidden = !has
            self.refreshBar()
            if has, self.underCookieDomain(self.web.url), !self.web.isLoading, Date().timeIntervalSince(self.lastMove) >= 3 {
                self.loadDone()
            }
        }
    }

    @objc private func finishNow() {
        if isDonePage(web.url, run.web.doneUrl) { checkDone() } else { loadDone() }
    }

    private func loadDone() {
        guard let url = URL(string: run.web.doneUrl) else { return }
        lastMove = Date()
        web.load(URLRequest(url: url))
    }

    private func refreshBar() {
        bar.isHidden = notice.isHidden && finish.isHidden
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        run.loaded = true
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard !ending, !run.handedOver else { return }
        let url = webView.url
        #if DEBUG
        // Test builds: which page the window is on (its host and path only: never a query,
        // never a cookie).
        Store.shared.core.logInfo(message: "Sign-in window: on \(url?.host ?? "-")\(url?.path ?? "")")
        #endif
        lastMove = Date()
        if isDonePage(url, run.web.doneUrl) {
            checkDone()
            return
        }
        notice.isHidden = true
        refreshBar()
        let link = url?.absoluteString ?? ""
        // Google's refusal of embedded windows.
        if link.contains("/signin/rejected") || link.contains("disallowed_useragent") {
            WebSignIns.shared.refused(run)
            return
        }
        if let host = url?.host?.lowercased(), host == "google.com" || host.hasSuffix(".google.com") {
            webView.evaluateJavaScript("(document.body && document.body.innerText.indexOf('may not be secure') >= 0) ? 1 : 0") { [weak self] found, _ in
                guard let self, (found as? Int) == 1 else { return }
                WebSignIns.shared.refused(self.run)
            }
        }
    }

    /// On the done page: the sign-in is done only when the account's cookie (`done_cookie`, when
    /// the core names one) is on the cookie site. Without it (the service's page reached while
    /// its account is not signed in there) the window stays, with one plain line, and looks
    /// again each second while it is on the done page. Never cookies without it.
    private func checkDone() {
        guard !checking else { return }
        checking = true
        readCookies { [weak self] text, names in
            guard let self else { return }
            guard !self.ending, !self.run.handedOver, isDonePage(self.web.url, self.run.web.doneUrl) else { self.checking = false; return }
            let wanted = self.run.web.doneCookie
            guard let text, wanted.isEmpty || names.contains(wanted) else {
                self.checking = false
                self.notice.stringValue = "Finish signing in on \(self.run.name)'s own page"
                self.notice.isHidden = false
                self.refreshBar()
                return
            }
            self.notice.isHidden = true
            self.refreshBar()
            // The page's own values (the channel picked, the account's number): after the page
            // has set them by script — at once, then each second for up to 5 seconds.
            self.readPageValues { values, whole in
                self.checking = false
                guard !self.ending, !self.run.handedOver, isDonePage(self.web.url, self.run.web.doneUrl) else { return }
                self.valueTries += 1
                guard whole || self.valueTries >= 5 else { return }
                var extra = values
                // The page's account number wins over the done link's `authuser`.
                let authUser = extra.removeValue(forKey: "auth_user") ?? authUserOf(self.web.url)
                WebSignIns.shared.done(self.run, cookies: text, authUser: authUser, extra: extra)
            }
        }
    }

    /// The core's `page_values` read from the page: each dotted name walked from `window`, one
    /// small script that only reads those names and gives back strings and numbers. A name or a
    /// path that is not plain is never asked. `whole`: every value was there.
    private func readPageValues(_ then: @escaping @MainActor ([String: String], Bool) -> Void) {
        let wanted = run.web.pageValues.filter { field, path in
            let plain = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "_"))
            let parts = path.split(separator: ".", omittingEmptySubsequences: false)
            return !field.isEmpty && field.count <= 32 && field.unicodeScalars.allSatisfy(plain.contains)
                && !parts.isEmpty && parts.count <= 8
                && parts.allSatisfy { !$0.isEmpty && $0.unicodeScalars.allSatisfy(plain.union(CharacterSet(charactersIn: "$")).contains) }
        }.prefix(4)
        guard !wanted.isEmpty else { then([:], true); return }
        let list = wanted.map { [$0.key, $0.value.split(separator: ".").map(String.init)] as [Any] }
        guard let data = try? JSONSerialization.data(withJSONObject: list), let json = String(data: data, encoding: .utf8) else { then([:], true); return }
        let script = """
        (function (p) { var o = {}; for (var i = 0; i < p.length; i++) { var v = window; var parts = p[i][1];
          for (var j = 0; j < parts.length; j++) { if (v === null || v === undefined) { break; } v = v[parts[j]]; }
          if (typeof v === "string" || typeof v === "number") { o[p[i][0]] = String(v); } }
          return JSON.stringify(o); })(\(json))
        """
        web.evaluateJavaScript(script) { result, _ in
            let found = (result as? String).flatMap { $0.data(using: .utf8) }
                .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: String] } ?? [:]
            MainActor.assumeIsolated { then(found, found.count == wanted.count) }
        }
    }

    /// The cookie site's cookies (HttpOnly ones too) as one `Cookie:` text (nil when none), and
    /// their names.
    private func readCookies(_ then: @escaping @MainActor (String?, Set<String>) -> Void) {
        let host = URL(string: run.web.cookieSite)?.host?.lowercased() ?? ""
        store.httpCookieStore.getAllCookies { cookies in
            let now = Date()
            let mine = cookies.filter { c in
                let domain = c.domain.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
                let matches = host == domain || host.hasSuffix("." + domain)
                return matches && (c.expiresDate.map { $0 > now } ?? true)
            }
            let text = mine.map { "\($0.name)=\($0.value)" }.joined(separator: "; ")
            let names = Set(mine.map(\.name))
            MainActor.assumeIsolated { then(text.isEmpty ? nil : text, names) }
        }
    }

    /// A popup or `window.open` of the service's own pages opens in this window (the sign-in has
    /// one window); any other new window is refused.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if let url = action.request.url, trusted(url) { webView.load(URLRequest(url: url)) }
        return nil
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        window.close()
    }

    #if DEBUG
    /// Test builds: the page as WebKit draws it, as a PNG (a test copy's window is never in
    /// front, and the screen's picture of it stays blank).
    func snapshot(to path: String) {
        web.takeSnapshot(with: nil) { image, _ in
            guard let image, let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
                  let png = rep.representation(using: .png, properties: [:]) else { return }
            try? png.write(to: URL(fileURLWithPath: path))
        }
    }

    nonisolated static var testPort: Int? {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "--test-sign-in-port"), args.indices.contains(i + 1) else { return nil }
        return Int(args[i + 1])
    }

    /// Test builds: the test server's own made-up certificate, for 127.0.0.1 only.
    func webView(_ webView: WKWebView, didReceive challenge: URLAuthenticationChallenge,
                 completionHandler: @escaping @MainActor @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        if SourceSignInWindow.testPort != nil, challenge.protectionSpace.host == "127.0.0.1",
           challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
           let trust = challenge.protectionSpace.serverTrust {
            completionHandler(.useCredential, URLCredential(trust: trust))
        } else {
            completionHandler(.performDefaultHandling, nil)
        }
    }
    #endif

    // MARK: The window

    func windowWillClose(_ notification: Notification) {
        if !ending {
            ending = true
            tick?.invalidate()
            tick = nil
            watchingURL = nil
            web.stopLoading()
            store.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) {}
            WebSignIns.shared.closed(run)
        }
    }
}

// MARK: - A source's account in Settings › Plugins

/// A source that signs in on its service's own page (Settings › Plugins › the plugin): signed
/// out, one row with Sign In… and one plain line about the risk for Google; signed in, the
/// account and Sign Out.
struct SourceAccountPart: View {
    private var store: Store { .shared }
    let pluginID: String
    @State private var askSignOut = false

    var body: some View {
        if let source = Streaming.shared.sources.first(where: { $0.id == pluginID && $0.webSignIn != nil }) {
            let state = WebSignIns.shared.state(source.id)
            let line = state.line ?? source.signInError
            VStack(alignment: .leading, spacing: 4) {
                Divider().padding(.vertical, 4)
                HStack(alignment: .center, spacing: 10) {
                    Image(systemName: "person.crop.circle").font(.system(size: 18)).foregroundStyle(.secondary)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(source.signedIn ? "Signed in" : "Not signed in").font(.needle(.callout).weight(.medium))
                        Text(source.signedIn ? "Home, search and the heart use your account"
                             : state.windowOpen ? "Finish in the sign-in window"
                             : state.signingIn ? "Signing in…"
                             : "Sign in to \(WebSignIns.site(source)) for \(source.name)")
                            .font(.needle(.caption)).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if source.signedIn {
                        Button("Sign Out…") { askSignOut = true }
                    } else {
                        Button(state.signingIn ? "Signing in…" : "Sign In…") { WebSignIns.shared.start(source) }
                            .disabled(state.signingIn)
                    }
                }
                if let line, !source.signedIn {
                    Text(line).font(.needle(.caption)).foregroundStyle(store.plainColors.danger)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if !source.signedIn, WebSignIns.isGoogle(source) {
                    Text("Google may limit an account that signs in here. A spare account is safer.")
                        .font(.needle(.caption)).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                // The account's playlists: how their sync goes (the core's one line), and Sync Now
                // for a signed-in source that keeps playlists there.
                if !source.syncStatus.isEmpty || (source.signedIn && source.canEditPlaylists) {
                    HStack(spacing: 10) {
                        if !source.syncStatus.isEmpty {
                            Text(source.syncStatus).font(.needle(.caption)).foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer(minLength: 8)
                        if source.signedIn, source.canEditPlaylists {
                            Button("Sync Now") { syncNow(source) }
                                .controlSize(.small)
                                .disabled(syncing(source))
                        }
                    }
                    .padding(.leading, 28)
                }
            }
            // The sync line changes in the core: read when the part shows, and every 3 s while
            // it says the playlists are syncing.
            .task(id: syncing(source)) {
                await Streaming.shared.readSources()
                while syncing(source), !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(3))
                    await Streaming.shared.readSources()
                }
            }
            .confirmationDialog("Sign out of \(source.name)?", isPresented: $askSignOut) {
                Button("Sign Out", role: .destructive) { WebSignIns.shared.signOut(source) }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Needle forgets the account. You can sign in again at any time.")
            }
        }
    }

    /// The core says the account's playlists are being synced now.
    private func syncing(_ source: CatalogueSource) -> Bool {
        Streaming.shared.sources.first { $0.id == source.id }?.syncStatus.hasPrefix("Syncing") == true
    }

    /// "Sync Now": the core starts it and returns at once; a refusal (one under way, a rest,
    /// signed out) is its own plain line.
    private func syncNow(_ source: CatalogueSource) {
        let id = source.id
        Task {
            if case .failure(let failure) = await store.read({ try $0.sourceSyncPlaylists(plugin: id) }) {
                store.notify(failure.message)
            }
            await Streaming.shared.readSources()
        }
    }
}

/// One quiet line above a signed-out source's shelves on Home: its Home is the plain one until
/// the listener signs in.
struct SourceSignInLine: View {
    private var store: Store { .shared }
    let source: CatalogueSource

    var body: some View {
        let state = WebSignIns.shared.state(source.id)
        // A refused or ended sign-in says why here too, where the listener is (not only in
        // Settings): the window's line, else the core's `sign_in_error`.
        let problem = state.line ?? source.signInError
        HStack(spacing: 10) {
            Text(problem ?? "Your own \(source.name) Home, after you sign in")
                .font(.needle(.callout)).foregroundStyle(problem == nil ? store.colors.ink2 : store.colors.danger)
                .lineLimit(2)
            Spacer(minLength: 8)
            Button(state.signingIn ? "Signing in…" : "Sign In…") { WebSignIns.shared.start(source) }
                .buttonStyle(.link)
                .disabled(state.signingIn)
        }
    }
}

// MARK: - The heart that likes on the service

extension Store {
    /// The playing item's source when it takes likes now (signed in, `can_like`): the heart likes
    /// the song there, in the library or not.
    var likeSource: CatalogueSource? {
        guard let p = playback, let id = p.current else { return nil }
        let streaming = Streaming.shared
        guard let sourceID = streaming.catalogueSong(id)?.source.id ?? streaming.playingSource?.id ?? current?.sourcePlugin else { return nil }
        return streaming.sources.first { $0.id == sourceID && $0.signedIn && $0.canLike }
    }
}

/// The heart for a signed-in source's song: it starts from the core's word (`is_favorite`, which
/// asks the service's answer: `liked`), likes or unlikes on the service, and goes back with the
/// core's line when the service refuses ("<source> did not take the like.").
struct LikeHeart: View {
    private var store: Store { .shared }
    var size: CGFloat = 14
    var light = false
    @State private var on = false

    var body: some View {
        let id = store.playback?.current ?? ""
        Heart(on: on, size: size, light: light) { toggle(id) }
            .task(id: "\(id)|\(store.likeSource?.accountChanges ?? 0)|\(store.libraryVersion)") {
                guard !id.isEmpty else { return }
                on = await store.load { $0.isFavorite(id: id) } ?? false
            }
    }

    private func toggle(_ id: String) {
        guard !id.isEmpty else { return }
        let was = on
        on.toggle()
        let name = store.likeSource?.name ?? "The source"
        Task {
            switch await store.read({ try $0.toggleFavorite(id: id) }) {
            case .success(let liked):
                on = liked
                // A library row is a favourite too: its lists read again.
                store.libraryChanged()
            case .failure(let failure):
                on = was
                store.notify(failure.message.isEmpty ? "\(name) did not take the like." : failure.message)
            }
        }
    }
}
