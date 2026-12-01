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
    func done(_ run: Running, cookies: String, authUser: String?) {
        guard running === run, !run.handedOver else { return }
        run.handedOver = true
        states[run.source]?.windowOpen = false
        // The window goes now; the row says "Signing in…" while the plugin is given it.
        run.window?.end()
        run.window = nil
        var fields = ["cookies": cookies]
        if let authUser { fields["auth_user"] = authUser }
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
        // The page, and above it one plain line when the page alone is not the sign-in yet.
        notice.isHidden = true
        notice.alignment = .center
        notice.font = .systemFont(ofSize: 13, weight: .medium)
        notice.lineBreakMode = .byWordWrapping
        notice.maximumNumberOfLines = 2
        let stack = NSStackView(views: [notice, web])
        stack.orientation = .vertical
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 0, left: 0, bottom: 0, right: 0)
        stack.setHuggingPriority(.defaultLow, for: .vertical)
        window.contentView = stack
        window.minSize = NSSize(width: 380, height: 460)
        window.center()
    }

    /// "Finish signing in on <source>'s own page": the done page without the account's cookie.
    private let notice = NSTextField(labelWithString: "")
    /// While the window is on the done page without the cookie: looked at again each second.
    private var waiting: Timer?

    func show() {
        window.makeKeyAndOrderFront(nil)
        if let url = URL(string: run.web.startUrl) { web.load(URLRequest(url: url)) }
    }

    /// The sign-in ended: the window's cookies and storage go, then the window.
    func end() {
        guard !ending else { return }
        ending = true
        waiting?.invalidate()
        waiting = nil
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
        // Only the service's pages: no app links, no other schemes.
        let scheme = url.scheme?.lowercased()
        decisionHandler(scheme == "https" || url.absoluteString == "about:blank" ? .allow : .cancel)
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
        if isDonePage(url, run.web.doneUrl) {
            checkDone()
            return
        }
        stopWaiting()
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
        readCookies { [weak self] text, names in
            guard let self, !self.ending, !self.run.handedOver, isDonePage(self.web.url, self.run.web.doneUrl) else { return }
            let wanted = self.run.web.doneCookie
            if let text, wanted.isEmpty || names.contains(wanted) {
                self.stopWaiting()
                WebSignIns.shared.done(self.run, cookies: text, authUser: authUserOf(self.web.url))
                return
            }
            self.notice.stringValue = "Finish signing in on \(self.run.name)'s own page"
            self.notice.isHidden = false
            if self.waiting == nil {
                self.waiting = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
                    MainActor.assumeIsolated { self?.checkDone() }
                }
            }
        }
    }

    private func stopWaiting() {
        waiting?.invalidate()
        waiting = nil
        notice.isHidden = true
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

    /// A page that asks for a new window opens in this one (the sign-in has one window).
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if action.targetFrame == nil, let url = action.request.url { webView.load(URLRequest(url: url)) }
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
            waiting?.invalidate()
            waiting = nil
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
            }
            .confirmationDialog("Sign out of \(source.name)?", isPresented: $askSignOut) {
                Button("Sign Out", role: .destructive) { WebSignIns.shared.signOut(source) }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Needle forgets the account. You can sign in again at any time.")
            }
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
