import SwiftUI
import UIKit
import WebKit

/// A source's sign-in on its service's own web page (the core's `WebSignIn`; the YouTube Music
/// plugin's Google sign-in; SIGNIN-APPS.md): the service's page in a window of Needle's, its
/// cookies handed to the plugin when the window reaches the done page. The listener never sees
/// a cookie, and none is ever logged, kept, or shown.
///
/// The window keeps its own cookies and storage (`WKWebsiteDataStore.nonPersistent()`, a new one
/// for each sign-in, cleared before it is thrown away). The sign-in under way lives here, not in
/// the window or the page that opened it: a turn, the app going to the background, or the page
/// behind the window going away never ends it (Android's Apple Music lesson, 41ee8ee0). Close, a
/// window that does not open in a minute, Google's "may not be secure" page, or a plugin that
/// does not take the sign-in each bring back "Sign in…" with a plain line.
@MainActor @Observable
final class WebSignIns {
    static let shared = WebSignIns()

    /// What a source's account row shows while it signs in, and why the last one did not work.
    struct State: Equatable {
        /// A sign-in is under way (the window is open, or the plugin is being given it).
        var signingIn = false
        /// The window is on the screen.
        var windowOpen = false
        /// Why the last sign-in did not work, in plain words.
        var line: String?
    }

    private(set) var states: [String: State] = [:]
    @ObservationIgnored weak var store: Store?
    @ObservationIgnored private(set) var running: Running?
    #if DEBUG
    /// Test builds: the window's pages on made-up hosts (`*.example.com`) come from this address
    /// (`-test-web-sign-in http://127.0.0.1:8765`): `https://accounts.example.com/sign-in` is
    /// `<address>/accounts.example.com/sign-in`. A release build has none of this.
    @ObservationIgnored let testBase = UserDefaults.standard.string(forKey: "test-web-sign-in")
    #endif

    /// The sign-in under way.
    @MainActor final class Running {
        let source: String
        let name: String
        let web: WebSignIn
        let seen: UInt64
        /// The window's own cookies and storage, for this sign-in only.
        let data = WKWebsiteDataStore.nonPersistent()
        var handedOver = false
        weak var window: SignInWindow?

        init(source: String, name: String, web: WebSignIn, seen: UInt64) {
            self.source = source
            self.name = name
            self.web = web
            self.seen = seen
        }
    }

    func state(_ id: String) -> State { states[id] ?? State() }

    /// "Sign in…": the service's page in Needle's window, over whatever is on the screen.
    func start(_ source: CatalogueSource) {
        guard let web = source.webSignIn, running == nil else { return }
        let run = Running(source: source.id, name: source.name, web: web, seen: source.accountChanges)
        running = run
        states[source.id] = State(signingIn: true)
        guard URL(string: web.startUrl)?.scheme?.lowercased() == "https", let top = Self.topController() else {
            finish(run, "The sign-in window could not open. Try again.")
            return
        }
        let window = SignInWindow(run: run)
        run.window = window
        top.present(window, animated: true)
        // No window in a minute: no sign-in, and a plain line.
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(60))
            guard let self, self.running === run, !run.handedOver, !self.state(run.source).windowOpen else { return }
            self.finish(run, "The sign-in window did not open. Try again.")
        }
    }

    func windowShown(_ run: Running) {
        guard running === run else { return }
        states[run.source]?.windowOpen = true
    }

    /// The window reached the done page: its cookies of the cookie site (`name=value; …`) and the
    /// account's number. Handed to the plugin; then the window's cookies and storage go.
    func done(_ run: Running, cookies: String, authUser: String?) {
        guard running === run, !run.handedOver, let store else { return }
        run.handedOver = true
        states[run.source]?.windowOpen = false
        run.window?.end()
        var given = ["cookies": cookies]
        if let authUser { given["auth_user"] = authUser }
        let fields = given
        let core = store.core
        let (source, name) = (run.source, run.name)
        Task { [weak self] in
            // The number to see go up, read now (the list the row was drawn from may be older).
            let seen = await Task.detached { core.catalogueSources().first { $0.id == source }?.accountChanges }.value ?? run.seen
            await Task.detached { core.sourceSignIn(plugin: source, fields: fields) }.value
            Self.clear(run.data)
            // The plugin's answer: `account_changes` goes up, with `signed_in` or `sign_in_error`.
            var after: CatalogueSource?
            for _ in 0..<60 {
                try? await Task.sleep(for: .milliseconds(500))
                after = await Task.detached { core.catalogueSources().first { $0.id == source } }.value
                if let now = after, now.accountChanges != seen { break }
                after = nil
            }
            guard let self else { return }
            await self.store?.streaming.readSources()
            let line: String? = if let after {
                after.signInError ?? (after.signedIn ? nil : "\(name) did not take the sign-in. Try again.")
            } else {
                "\(name) did not answer the sign-in. Try again."
            }
            self.finish(run, line)
        }
    }

    /// The window closed before the done page (Close, or the system closed it).
    func closed(_ run: Running) {
        guard running === run, !run.handedOver else { return }
        Self.clear(run.data)
        finish(run, "The sign-in window closed before the sign-in was done.")
    }

    /// Google refused the window ("This browser or app may not be secure").
    func refused(_ run: Running) {
        guard running === run, !run.handedOver else { return }
        Self.clear(run.data)
        finish(run, "Google did not allow a sign-in in this window (\"This browser or app may not be secure\").")
    }

    private func finish(_ run: Running, _ line: String?) {
        if running === run { running = nil }
        states[run.source] = State(line: line)
        run.window?.end()
    }

    /// "Sign out": the plugin forgets the account; the plain Home at once.
    func signOut(_ source: CatalogueSource) {
        guard let store else { return }
        states[source.id] = State()
        let (core, id, before) = (store.core, source.id, source.accountChanges)
        Task { [weak self] in
            await Task.detached { core.sourceSignOut(plugin: id) }.value
            // Read until the plain Home is the core's answer (account_changes goes up).
            for _ in 0..<20 {
                try? await Task.sleep(for: .milliseconds(300))
                let now = await Task.detached { core.catalogueSources().first { $0.id == id } }.value
                if now == nil || now?.accountChanges != before { break }
            }
            await self?.store?.streaming.readSources()
        }
    }

    #if DEBUG
    /// Test builds: a page (Google's own sign-in page) in the window, to see it load and stay.
    /// Nothing is ever taken from it: its done page is never reached.
    func openForTest(url: String) {
        guard running == nil, let top = Self.topController() else { return }
        let web = WebSignIn(startUrl: url, doneUrl: "https://done.invalid/", cookieSite: "https://done.invalid", host: URL(string: url)?.host ?? "", doneCookie: "")
        let run = Running(source: "test-page", name: "Test", web: web, seen: 0)
        running = run
        let window = SignInWindow(run: run)
        run.window = window
        top.present(window, animated: true)
    }

    func closeTest() {
        guard let run = running, run.source == "test-page" else { return }
        Self.clear(run.data)
        finish(run, nil)
    }
    #endif

    /// The window's cookies and storage go (each sign-in has its own store; this empties it).
    static func clear(_ data: WKWebsiteDataStore) {
        Task { await data.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) }
    }

    /// The controller on top in the window in front, to show the sign-in window over it.
    private static func topController() -> UIViewController? {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        var top = (scene?.keyWindow ?? scene?.windows.first)?.rootViewController
        while let next = top?.presentedViewController { top = next }
        return top
    }

    // MARK: Words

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
            return host == "google.com" || host.hasSuffix(".google.com") || host == "youtube.com" || host.hasSuffix(".youtube.com")
        }
    }

    /// Whether `url` is the done page: the same scheme and host as `done`, and a path that
    /// starts with its path.
    nonisolated static func isDonePage(_ url: URL?, _ done: String) -> Bool {
        guard let url, let d = URL(string: done) else { return false }
        guard url.scheme?.lowercased() == d.scheme?.lowercased(), url.host?.lowercased() == d.host?.lowercased() else { return false }
        let path = url.path.isEmpty ? "/" : url.path
        let want = d.path.isEmpty ? "/" : d.path
        return path.hasPrefix(want)
    }

    /// The account's number from a link's `authuser=<n>` (digits only), or nil.
    nonisolated static func authUser(_ url: URL?) -> String? {
        guard let url, let value = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "authuser" })?.value,
              !value.isEmpty, value.allSatisfy(\.isNumber) else { return nil }
        return value
    }
}

/// The sign-in window: a title with the site, Close, and the service's page. The phone's own
/// user agent (none is made up: Google refuses made-up agents), JavaScript on, only https pages,
/// its own cookie store.
final class SignInWindow: UIViewController, WKNavigationDelegate, WKUIDelegate {
    let run: WebSignIns.Running
    private var web: WKWebView?
    /// Closed by Needle (the sign-in ended), not by the listener.
    private var ending = false
    /// One plain line under the bar: the done page came, but the service's own sign-in did not.
    private let note = UILabel()
    /// The done page is being watched for the service's sign-in cookie (`done_cookie`).
    private var watching = false
    #if DEBUG
    /// A test page loaded here as its made-up host's own (`loadHTMLString`): let it through once.
    private var allowNext: URL?
    #endif

    init(run: WebSignIns.Running) {
        self.run = run
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = UIDevice.current.userInterfaceIdiom == .pad ? .formSheet : .fullScreen
        // A swipe does not close it by accident: Close does.
        isModalInPresentation = true
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let config = WKWebViewConfiguration()
        config.websiteDataStore = run.data
        config.defaultWebpagePreferences.allowsContentJavaScript = true
        let web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = self
        web.uiDelegate = self
        web.allowsBackForwardNavigationGestures = true
        web.translatesAutoresizingMaskIntoConstraints = false
        self.web = web

        let title = UILabel()
        // The site, always: what the listener said yes to (the core's `host`).
        let host = run.web.host.isEmpty ? (URL(string: run.web.cookieSite)?.host ?? run.name) : run.web.host
        title.text = "Sign in to \(host)"
        title.font = .preferredFont(forTextStyle: .headline)
        title.adjustsFontForContentSizeCategory = true
        title.lineBreakMode = .byTruncatingTail
        let close = UIButton(type: .system, primaryAction: UIAction(title: "Close") { [weak self] _ in self?.closeTapped() })
        close.titleLabel?.font = .preferredFont(forTextStyle: .body)
        close.setContentHuggingPriority(.required, for: .horizontal)
        note.font = .preferredFont(forTextStyle: .footnote)
        note.adjustsFontForContentSizeCategory = true
        note.textColor = .secondaryLabel
        note.numberOfLines = 0
        note.isHidden = true
        let bar = UIStackView(arrangedSubviews: [title, close])
        bar.axis = .horizontal
        bar.alignment = .center
        bar.spacing = 12
        bar.isLayoutMarginsRelativeArrangement = true
        bar.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 12)
        bar.translatesAutoresizingMaskIntoConstraints = false
        let top = UIStackView(arrangedSubviews: [bar, note])
        top.axis = .vertical
        top.isLayoutMarginsRelativeArrangement = true
        top.directionalLayoutMargins = NSDirectionalEdgeInsets(top: 0, leading: 0, bottom: 6, trailing: 0)
        note.translatesAutoresizingMaskIntoConstraints = false
        top.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(top)
        view.addSubview(web)
        NSLayoutConstraint.activate([
            top.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            top.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            top.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            bar.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            note.leadingAnchor.constraint(equalTo: top.leadingAnchor, constant: 16),
            web.topAnchor.constraint(equalTo: top.bottomAnchor),
            web.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        if let start = URL(string: run.web.startUrl) { web.load(URLRequest(url: start)) }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        WebSignIns.shared.windowShown(run)
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        // Gone before the done page, and not because the sign-in ended.
        if !ending, !run.handedOver, presentingViewController == nil { WebSignIns.shared.closed(run) }
    }

    private func closeTapped() {
        ending = true
        dismiss(animated: true)
        WebSignIns.shared.closed(run)
    }

    /// The sign-in ended (done, refused, or not taken): the window goes.
    func end() {
        ending = true
        web?.stopLoading()
        if presentingViewController != nil, !isBeingDismissed { dismiss(animated: true) }
    }

    // MARK: The pages

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = navigationAction.request.url else { return .cancel }
        if url.absoluteString == "about:blank" { return .allow }
        #if DEBUG
        if let base = WebSignIns.shared.testBase, url.host?.lowercased().hasSuffix(".example.com") == true {
            if allowNext == url { allowNext = nil; return .allow }
            Task { await self.loadTestPage(url, base: base) }
            return .cancel
        }
        #endif
        // Only the service's pages: https, no app links, no other schemes.
        return url.scheme?.lowercased() == "https" ? .allow : .cancel
    }

    /// A page that opens a new window opens here.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for navigationAction: WKNavigationAction,
                 windowFeatures: WKWindowFeatures) -> WKWebView? {
        if navigationAction.targetFrame == nil, let url = navigationAction.request.url, url.scheme?.lowercased() == "https" { webView.load(URLRequest(url: url)) }
        return nil
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard !run.handedOver, !ending else { return }
        let url = webView.url
        if WebSignIns.isDonePage(url, run.web.doneUrl) {
            Task { await takeCookies(at: url) }
            return
        }
        let text = url?.absoluteString ?? ""
        // Google's refusal of embedded windows.
        if text.contains("/signin/rejected") || text.contains("disallowed_useragent") {
            WebSignIns.shared.refused(run)
            return
        }
        if url?.host?.lowercased().hasSuffix("google.com") == true {
            webView.evaluateJavaScript("(document.body && document.body.innerText.indexOf('may not be secure') >= 0) ? 1 : 0") { [weak self] found, _ in
                guard let self, (found as? Int) == 1 else { return }
                WebSignIns.shared.refused(self.run)
            }
        }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        ending = true
        dismiss(animated: true)
        WebSignIns.shared.closed(run)
    }

    /// The cookie site's cookies (HttpOnly ones too) as one `Cookie:` text, a few tries while the
    /// store catches up with the page; none yet: the window stays (the sign-in is not done).
    /// With the core's `done_cookie`, the sign-in is done only once a cookie of that name is
    /// there for the cookie site: on the done page without it (the service's own page not signed
    /// in yet, as YouTube Music after Google's sign-in), the window stays with one plain line and
    /// looks again every second while it is on the done page. No cookies are handed without it.
    private func takeCookies(at url: URL?) async {
        guard let site = URL(string: run.web.cookieSite)?.host?.lowercased() else { return }
        let needed = run.web.doneCookie.trimmingCharacters(in: .whitespaces)
        if watching { return }
        watching = true
        defer { watching = false }
        var tries = 0
        while !run.handedOver, !ending {
            let all = await run.data.httpCookieStore.allCookies()
            let mine = all.filter { cookie in
                let domain = cookie.domain.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "."))
                return site == domain || site.hasSuffix("." + domain)
            }
            let ready = needed.isEmpty ? !mine.isEmpty : mine.contains { $0.name == needed }
            if ready {
                note.isHidden = true
                let text = mine.map { "\($0.name)=\($0.value)" }.joined(separator: "; ")
                WebSignIns.shared.done(run, cookies: text, authUser: WebSignIns.authUser(web?.url ?? url))
                return
            }
            tries += 1
            if needed.isEmpty {
                // As before: a few tries while the store catches up, then the window stays.
                if tries >= 6 { return }
                try? await Task.sleep(for: .milliseconds(300))
            } else {
                // Not signed in on the service's own page yet: the line, and a look each second
                // while the window is still on the done page.
                if tries >= 2 {
                    note.text = "Finish signing in on \(run.name)'s own page"
                    note.isHidden = false
                }
                try? await Task.sleep(for: .seconds(1))
                guard WebSignIns.isDonePage(web?.url, run.web.doneUrl) else { return }
            }
        }
    }

    #if DEBUG
    /// A made-up page from the test address, shown as its made-up host's own.
    private func loadTestPage(_ url: URL, base: String) async {
        var link = base + "/" + (url.host ?? "") + (url.path.isEmpty ? "/" : url.path)
        if let query = url.query { link += "?" + query }
        guard let from = URL(string: link), let (data, _) = try? await URLSession.shared.data(from: from) else { return }
        allowNext = url
        web?.loadHTMLString(String(decoding: data, as: UTF8.self), baseURL: url)
    }
    #endif
}

// MARK: - A source's account in Settings

/// A source that signs in on its service's own page (Settings › Plugins › the plugin): signed
/// out, one row with Sign in… and a plain line about the risk for Google; signed in, the account
/// and Sign out.
struct SourceAccountSection: View {
    @Environment(Store.self) private var store
    let pluginID: String
    @State private var askSignOut = false

    var body: some View {
        let signIns = WebSignIns.shared
        if let source = store.streaming.sources.first(where: { $0.id == pluginID && $0.webSignIn != nil }) {
            let state = signIns.state(source.id)
            let line = state.line ?? source.signInError
            if !source.signedIn {
                Section {
                    HStack(spacing: 12) {
                        SettingLabel(title: "Not signed in",
                                     detail: state.windowOpen ? "Finish in the sign-in window"
                                         : state.signingIn ? "Signing in…"
                                         // The site the listener said yes to, for this plugin (the core's `host`).
                                         : "Sign in to \(WebSignIns.site(source)) for \(source.name)",
                                     icon: "person.crop.circle", tint: .gray)
                        Spacer(minLength: 0)
                        Button(state.signingIn ? "Signing in…" : "Sign in…") { signIns.start(source) }
                            .buttonStyle(.bordered)
                            .disabled(state.signingIn)
                    }
                } header: {
                    Text("Account")
                } footer: {
                    VStack(alignment: .leading, spacing: 4) {
                        if let line { Text(line).foregroundStyle(.red) }
                        if WebSignIns.isGoogle(source) { Text("Google may limit an account that signs in here. A spare account is safer.") }
                    }
                }
            } else {
                Section("Account") {
                    SettingLabel(title: "Signed in", detail: "Home, search and the heart use your account", icon: "person.crop.circle.badge.checkmark", tint: .green)
                    Button(role: .destructive) { askSignOut = true } label: {
                        Label("Sign out", systemImage: "rectangle.portrait.and.arrow.right")
                    }
                    .confirmationDialog("Sign out of \(source.name)?", isPresented: $askSignOut, titleVisibility: .visible) {
                        Button("Sign Out", role: .destructive) { signIns.signOut(source) }
                    } message: {
                        Text("Needle forgets the account. You can sign in again at any time.")
                    }
                }
            }
        }
    }
}

/// Home's quiet line above a signed-out source's shelves: "Sign in to <host> for <plugin name>".
struct SourceSignInLine: View {
    @Environment(\.wide) private var wide
    let source: CatalogueSource

    var body: some View {
        let state = WebSignIns.shared.state(source.id)
        // Why the last sign-in did not work (the window's line, else the core's `sign_in_error`).
        let line = state.signingIn ? nil : state.line ?? source.signInError
        Button { WebSignIns.shared.start(source) } label: {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Image(systemName: "person.crop.circle")
                    Text(state.signingIn ? "Signing in…" : "Sign in to \(WebSignIns.site(source)) for \(source.name)").lineLimit(2)
                }
                .foregroundStyle(.secondary)
                if let line { Text(line).foregroundStyle(.red).lineLimit(3) }
            }
            .font(.needle(.footnote))
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .buttonStyle(.plain)
        .disabled(state.signingIn)
        .padding(.horizontal, Tiles.margin(wide))
        .padding(.top, 14)
    }
}
