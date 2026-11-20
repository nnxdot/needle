// Throwaway test: can a WKWebView in the Mac download (Needle's own key, no Apple team) run
// Needle's Apple Music player page? See README.md. Never shows a window, never plays a sound,
// never signs in, never prints the developer token.
//   spike probe                 secure context + copy protection for each way to load a page
//   spike page <page dir> <way> the real page: configure, unsigned load + play, muted preview
//   spike popup <page dir> <way> Apple's sign-in popup, a dry run that closes before any input
// <way>: https (loadSimulatedRequest at https://needle.localhost/) or localhost (127.0.0.1 server)
import AppKit
import Network
import WebKit

setvbuf(stdout, nil, _IONBF, 0)
let started = Date()
func say(_ s: String) { print(String(format: "[%6.0f ms] ", Date().timeIntervalSince(started) * 1000) + s) }

let probeHTML = "<!doctype html><html><head><meta charset=utf-8><title>probe</title></head><body>probe</body></html>"

let probeJS = #"""
const out = {
  secure: window.isSecureContext, origin: location.origin, href: location.href,
  visibility: document.visibilityState,
  eme: typeof navigator.requestMediaKeySystemAccess, webkitMediaKeys: typeof window.WebKitMediaKeys,
  mediaSource: typeof window.MediaSource, managedMediaSource: typeof window.ManagedMediaSource,
  hls: document.createElement('audio').canPlayType('application/vnd.apple.mpegurl') || 'no',
};
if (window.WebKitMediaKeys) {
  try { out.legacyFps = 'fps.1_0 ' + WebKitMediaKeys.isTypeSupported('com.apple.fps.1_0', 'audio/mp4') + ', fps.2_0 ' + WebKitMediaKeys.isTypeSupported('com.apple.fps.2_0', 'audio/mp4'); }
  catch (e) { out.legacyFps = 'error ' + e.name; }
}
const audio = [{ contentType: 'audio/mp4; codecs="mp4a.40.2"' }];
const systems = [['com.apple.fps', ['skd', 'sinf']], ['com.widevine.alpha', ['cenc']], ['org.w3.clearkey', ['cenc', 'keyids']]];
for (const [ks, init] of systems) {
  if (typeof navigator.requestMediaKeySystemAccess !== 'function') { out[ks] = 'no EME at all'; continue; }
  try {
    const a = await navigator.requestMediaKeySystemAccess(ks, [{ initDataTypes: init, audioCapabilities: audio }]);
    let keys;
    try { await a.createMediaKeys(); keys = 'createMediaKeys ok'; } catch (e) { keys = 'createMediaKeys failed: ' + e.name; }
    out[ks] = 'GRANTED (initDataTypes ' + a.getConfiguration().initDataTypes.join(',') + '); ' + keys;
  } catch (e) { out[ks] = 'refused: ' + e.name + (e.message ? ' (' + e.message + ')' : ''); }
}
return JSON.stringify(out, null, 1);
"""#

// MARK: - A web view in a window that is never shown

@MainActor
final class Host: NSObject, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
    let window: NSWindow
    let webView: WKWebView
    private var loaded: CheckedContinuation<String?, Never>?
    var onMessage: (([String: Any]) -> Void)?
    var popup: (window: NSWindow, view: WKWebView)?
    var popupLoaded: CheckedContinuation<Void, Never>?
    var popupClosed: (() -> Void)?

    init(scheme: (String, WKURLSchemeHandler)? = nil) {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.mediaTypesRequiringUserActionForPlayback = []
        config.preferences.javaScriptCanOpenWindowsAutomatically = true
        if let (name, handler) = scheme { config.setURLSchemeHandler(handler, forURLScheme: name) }
        let ucc = WKUserContentController()
        config.userContentController = ucc
        webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 480, height: 360), configuration: config)
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 480, height: 360), styleMask: [.borderless],
                          backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = webView // never ordered front: the window is not shown
        super.init()
        ucc.add(self, name: "needle")
        webView.navigationDelegate = self
        webView.uiDelegate = self
    }

    func wait(_ start: () -> Void) async -> String? {
        await withCheckedContinuation { c in loaded = c; start() }
    }

    func webView(_ w: WKWebView, didFinish _: WKNavigation!) {
        if w === popup?.view { popupLoaded?.resume(); popupLoaded = nil; return }
        loaded?.resume(returning: nil); loaded = nil
    }
    func webView(_ w: WKWebView, didFail _: WKNavigation!, withError e: Error) { failed(w, e) }
    func webView(_ w: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError e: Error) { failed(w, e) }
    private func failed(_ w: WKWebView, _ e: Error) {
        if w === popup?.view { say("popup load failed: \((e as NSError).code)"); popupLoaded?.resume(); popupLoaded = nil; return }
        loaded?.resume(returning: "load failed: \(e.localizedDescription)"); loaded = nil
    }
    func webViewWebContentProcessDidTerminate(_: WKWebView) { say("WEB CONTENT PROCESS ENDED") }

    func webView(_ w: WKWebView, decidePolicyFor a: WKNavigationAction, decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void) {
        let u = a.request.url
        if w !== popup?.view, a.targetFrame?.isMainFrame == false {
            say("subframe navigation: \(u?.scheme ?? "")://\(u?.host ?? "")\(u?.path ?? "")")
        }
        decisionHandler(.allow)
    }

    func userContentController(_: WKUserContentController, didReceive m: WKScriptMessage) {
        guard let s = m.body as? String, let d = s.data(using: .utf8),
              let o = try? JSONSerialization.jsonObject(with: d) as? [String: Any] else { say("page sent a non-JSON message"); return }
        onMessage?(o)
    }

    // Apple's sign-in popup. Only https on apple.com and its subdomains.
    func webView(_ w: WKWebView, createWebViewWith c: WKWebViewConfiguration, for a: WKNavigationAction, windowFeatures f: WKWindowFeatures) -> WKWebView? {
        let u = a.request.url
        let where_ = "\(u?.scheme ?? "")://\(u?.host ?? "")\(u?.path ?? "")" // never the query: it carries the developer token
        guard let u, u.scheme == "https", let h = u.host?.lowercased(), h == "apple.com" || h.hasSuffix(".apple.com") else {
            say("createWebViewWith REFUSED: \(where_)")
            return nil
        }
        let width = f.width?.doubleValue ?? 650, height = f.height?.doubleValue ?? 650
        say("createWebViewWith reached for \(where_) (asked size \(Int(width))x\(Int(height)))")
        let v = WKWebView(frame: NSRect(x: 0, y: 0, width: width, height: height), configuration: c)
        v.navigationDelegate = self
        v.uiDelegate = self
        let win = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height),
                           styleMask: [.titled, .closable], backing: .buffered, defer: false)
        win.isReleasedWhenClosed = false
        win.title = "Sign in to Apple Music"
        win.contentView = v // dry run: NOT ordered front; the real host calls makeKeyAndOrderFront
        popup = (win, v)
        return v
    }

    func webViewDidClose(_ w: WKWebView) {
        if w === popup?.view {
            say("webViewDidClose for the popup (Apple's page or the dry run called window.close())")
            popup?.window.close()
            popup = nil
            popupClosed?()
        }
    }

    func send(_ o: [String: Any]) {
        let d = try! JSONSerialization.data(withJSONObject: o)
        let json = String(data: d, encoding: .utf8)!
        webView.evaluateJavaScript("window.needleReceive(\(json)); 0") { _, e in
            if let e { say("evaluateJavaScript failed: \((e as NSError).code)") }
        }
    }
}

// MARK: - b: a custom scheme

final class SchemeHandler: NSObject, WKURLSchemeHandler {
    func webView(_: WKWebView, start t: WKURLSchemeTask) {
        let d = Data(probeHTML.utf8)
        t.didReceive(URLResponse(url: t.request.url!, mimeType: "text/html", expectedContentLength: d.count, textEncodingName: "utf-8"))
        t.didReceive(d)
        t.didFinish()
    }
    func webView(_: WKWebView, stop _: WKURLSchemeTask) {}
}

// MARK: - c: a tiny http server on 127.0.0.1

final class TinyServer: @unchecked Sendable {
    let listener: NWListener
    let root: URL?
    init(root: URL?, port: UInt16) throws {
        self.root = root
        let p = NWParameters.tcp
        p.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: NWEndpoint.Port(rawValue: port)!)
        listener = try NWListener(using: p)
    }
    func start() async -> UInt16 {
        await withCheckedContinuation { c in
            var done = false
            listener.stateUpdateHandler = { [listener] s in
                if case .ready = s, !done { done = true; c.resume(returning: listener.port?.rawValue ?? 0) }
                if case .failed = s, !done { done = true; c.resume(returning: 0) }
            }
            listener.newConnectionHandler = { [self] conn in
                conn.start(queue: .main)
                conn.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, _, _ in
                    let req = String(data: data ?? Data(), encoding: .utf8) ?? ""
                    var path = req.split(separator: " ").dropFirst().first.map(String.init) ?? "/"
                    if let q = path.firstIndex(of: "?") { path = String(path[..<q]) }
                    var body = Data(probeHTML.utf8), type = "text/html", status = "200 OK"
                    if let root = self.root {
                        let name = path == "/" ? "index.html" : String(path.dropFirst())
                        if !name.contains(".."), !name.contains("/"), let d = try? Data(contentsOf: root.appendingPathComponent(name)) {
                            body = d
                            type = name.hasSuffix(".js") ? "text/javascript" : "text/html"
                        } else { body = Data("no".utf8); type = "text/plain"; status = "404 Not Found" }
                    }
                    let head = "HTTP/1.1 \(status)\r\nContent-Type: \(type); charset=utf-8\r\nContent-Length: \(body.count)\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
                    conn.send(content: Data(head.utf8) + body, completion: .contentProcessed { _ in conn.cancel() })
                }
            }
            listener.start(queue: .main)
        }
    }
}

// MARK: - Probe

@MainActor
func runProbe(_ h: Host, _ name: String, _ start: () -> Void) async {
    say("== \(name)")
    if let err = await h.wait(start) { say("   \(err)"); return }
    do {
        let r = try await h.webView.callAsyncJavaScript(probeJS, arguments: [:], in: nil, contentWorld: .page)
        print((r as? String ?? "\(String(describing: r))").split(separator: "\n").map { "   " + $0 }.joined(separator: "\n"))
    } catch { say("   script failed: \(error.localizedDescription)") }
}

@MainActor
func probe() async {
    let base = URL(string: "https://needle.localhost/")!
    do {
        let h = Host()
        await runProbe(h, "a1: loadHTMLString, baseURL https://needle.localhost/") { h.webView.loadHTMLString(probeHTML, baseURL: base) }
    }
    do {
        let h = Host()
        let url = URL(string: "https://needle.localhost/index.html")!
        let resp = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": "text/html; charset=utf-8"])!
        await runProbe(h, "a2: loadSimulatedRequest, https://needle.localhost/index.html") {
            h.webView.loadSimulatedRequest(URLRequest(url: url), response: resp, responseData: Data(probeHTML.utf8))
        }
    }
    do {
        let h = Host(scheme: ("needle-am", SchemeHandler()))
        await runProbe(h, "b: WKURLSchemeHandler, needle-am://player/index.html") {
            h.webView.load(URLRequest(url: URL(string: "needle-am://player/index.html")!))
        }
    }
    do {
        let server = try? TinyServer(root: nil, port: 0)
        if let server {
            let port = await server.start()
            for hostName in ["127.0.0.1", "localhost"] {
                let h = Host()
                await runProbe(h, "c: http server, http://\(hostName):\(port)/") {
                    h.webView.load(URLRequest(url: URL(string: "http://\(hostName):\(port)/")!))
                }
            }
            server.listener.cancel()
        } else { say("== c: the server did not start") }
    }
    do {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("am-spike-\(getpid())")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let f = dir.appendingPathComponent("index.html")
        try? probeHTML.write(to: f, atomically: true, encoding: .utf8)
        let h = Host()
        await runProbe(h, "d: loadFileURL, file://") { h.webView.loadFileURL(f, allowingReadAccessTo: dir) }
        try? FileManager.default.removeItem(at: dir)
    }
}

// MARK: - The real page

@MainActor
final class Events {
    var items: [[String: Any]] = []
    var unread: [[String: Any]] = []
    var waiters: [(Int, ([String: Any]) -> Bool, CheckedContinuation<[String: Any]?, Never>)] = []
    var nextId = 0
    func push(_ o: [String: Any]) {
        items.append(o)
        var copy = o
        if copy["userToken"] != nil { copy["userToken"] = "<secret, not printed>" }
        let line = (try? JSONSerialization.data(withJSONObject: copy, options: [.sortedKeys])).flatMap { String(data: $0, encoding: .utf8) } ?? "?"
        say("page: \(line)")
        if let i = waiters.firstIndex(where: { $0.1(o) }) { let w = waiters.remove(at: i); w.2.resume(returning: o) }
        else { unread.append(o) }
    }
    /// The next message that matches (one already come and not taken counts), or nil after `seconds`.
    func next(_ seconds: Double, where f: @escaping ([String: Any]) -> Bool) async -> [String: Any]? {
        if let i = unread.firstIndex(where: f) { return unread.remove(at: i) }
        nextId += 1
        let id = nextId
        return await withCheckedContinuation { c in
            waiters.append((id, f, c))
            DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
                MainActor.assumeIsolated {
                    if let i = self.waiters.firstIndex(where: { $0.0 == id }) { let w = self.waiters.remove(at: i); w.2.resume(returning: nil) }
                }
            }
        }
    }
}

func readToken() -> String? {
    let p = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".needle-musickit/dev-token.txt")
    // In the sandbox the home folder is the container: then the token comes on stdin.
    guard let t = (try? String(contentsOf: p, encoding: .utf8))
            ?? (isatty(0) == 0 ? String(data: FileHandle.standardInput.readDataToEndOfFile(), encoding: .utf8) : nil) else { return nil }
    let s = t.trimmingCharacters(in: .whitespacesAndNewlines)
    return s.isEmpty ? nil : s
}

@MainActor
func loadPage(_ h: Host, dir: URL, way: String) async -> String? {
    switch way {
    case "https":
        // The page at https://needle.localhost/index.html, with player.js put inline by the host
        // (WKWebView cannot serve https, so a relative script would go to the network).
        guard let html = try? String(contentsOf: dir.appendingPathComponent("index.html"), encoding: .utf8),
              let js = try? String(contentsOf: dir.appendingPathComponent("player.js"), encoding: .utf8) else { return "page files missing" }
        let tag = "<script src=\"player.js\"></script>"
        guard html.contains(tag), !js.contains("</script") else { return "index.html has no player.js tag" }
        let page = html.replacingOccurrences(of: tag, with: "<script>\n\(js)\n</script>")
        let url = URL(string: "https://needle.localhost/index.html")!
        let resp = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: ["Content-Type": "text/html; charset=utf-8"])!
        return await h.wait { h.webView.loadSimulatedRequest(URLRequest(url: url), response: resp, responseData: Data(page.utf8)) }
    case "localhost":
        guard let server = try? TinyServer(root: dir, port: 0) else { return "server failed" }
        let port = await server.start()
        servers.append(server)
        return await h.wait { h.webView.load(URLRequest(url: URL(string: "http://127.0.0.1:\(port)/index.html")!)) }
    default: return "unknown way \(way)"
    }
}
@MainActor var servers: [TinyServer] = []

@MainActor
func configured(_ h: Host, _ ev: Events) async -> Bool {
    guard let token = readToken() else { say("no developer token file"); return false }
    say("host: configure (developer token read at run time, not printed)")
    h.send(["type": "configure", "developerToken": token, "appName": "Needle", "appBuild": "spike"])
    let r = await ev.next(40) { ["ready", "error"].contains($0["type"] as? String ?? "") }
    guard let r else { say("no answer to configure in 40 s"); return false }
    return r["type"] as? String == "ready"
}

@MainActor
func page(dir: URL, way: String) async {
    let h = Host()
    let ev = Events()
    h.onMessage = { ev.push($0) }
    say("== the real page, way \(way)")
    if let e = await loadPage(h, dir: dir, way: way) { say(e); return }
    say("page loaded at \(h.webView.url?.absoluteString ?? "?")")
    let musicKit = try? await h.webView.evaluateJavaScript("String(!!(window.MusicKit))")
    _ = musicKit
    guard await configured(h, ev) else { return }
    let ver = try? await h.webView.evaluateJavaScript("String(window.MusicKit && MusicKit.version)")
    say("Apple's script loaded: MusicKit \(ver as? String ?? "?")")

    let song = "6781024437"
    say("host: volume 0, unsigned load + play of catalogue song \(song)")
    h.send(["type": "volume", "value": 0.0])
    h.send(["type": "load", "id": song, "kind": "song"])
    h.send(["type": "play"])
    var errors = 0
    while errors < 2, let e = await ev.next(10, where: { $0["type"] as? String == "error" }) { _ = e; errors += 1 }
    say("result: \(errors) error message(s) (expected 2 x not-signed-in: one for the load, one for the play)")

    // What Apple does unsigned: a 30 s preview. Muted twice (page muted, volume 0); stopped at once.
    var muted = "no"
    let sel = NSSelectorFromString("_setPageMuted:")
    if h.webView.responds(to: sel) {
        typealias F = @convention(c) (AnyObject, Selector, UInt) -> Void
        let f = unsafeBitCast(h.webView.method(for: sel), to: F.self)
        f(h.webView, sel, 1) // _WKMediaAudioMuted
        muted = "yes"
    }
    say("host: the same song with previews allowed (web view muted: \(muted), volume 0)")
    guard muted == "yes" else { say("no way to mute the web view: preview test skipped"); return }
    try? await Task.sleep(for: .milliseconds(300))
    ev.unread.removeAll()
    h.send(["type": "volume", "value": 0.0])
    h.send(["type": "load", "id": song, "kind": "song", "allowPreview": true])
    h.send(["type": "play"])
    let p = await ev.next(25) { ($0["type"] as? String == "state" && ["playing", "failed"].contains($0["state"] as? String ?? "")) }
    h.send(["type": "stop"])
    if let p, p["state"] as? String == "playing" { say("Apple played it in the hidden web view (preview flag \(p["preview"] ?? "?")); stop sent at once") }
    else { say("no playing state in 25 s (\(p.map { "\($0)" } ?? "nothing"))") }
    let ks = try? await h.webView.evaluateJavaScript("String(navigator.requestMediaKeySystemAccess ? 'eme' : 'none')")
    _ = ks
    try? await Task.sleep(for: .seconds(1))
    let audible = try? await h.webView.evaluateJavaScript("String(window.MusicKit && MusicKit.getInstance().playbackState)")
    say("after stop: MusicKit playbackState \(audible as? String ?? "?")")
}

@MainActor
func popupDryRun(dir: URL, way: String) async {
    let h = Host()
    let ev = Events()
    h.onMessage = { ev.push($0) }
    say("== sign-in popup dry run, way \(way)")
    if let e = await loadPage(h, dir: dir, way: way) { say(e); return }
    say("a popup that is not Apple's must be refused:")
    _ = try? await h.webView.evaluateJavaScript("window.open('https://example.com/', '_blank'); 0")
    try? await Task.sleep(for: .milliseconds(500))
    guard await configured(h, ev) else { return }
    say("host: authorize")
    h.send(["type": "authorize"])
    var waited = 0
    while h.popup == nil, waited < 100 { try? await Task.sleep(for: .milliseconds(100)); waited += 1 }
    guard let pop = h.popup else { say("no popup in 10 s"); return }
    await withCheckedContinuation { c in h.popupLoaded = c; DispatchQueue.main.asyncAfter(deadline: .now() + 30) { h.popupLoaded?.resume(); h.popupLoaded = nil } }
    let info = try? await pop.view.evaluateJavaScript("JSON.stringify({opener: !!window.opener, origin: location.origin, secure: window.isSecureContext, title: document.title, forms: document.forms.length})")
    say("popup page: \(info as? String ?? "no answer")")
    try? await Task.sleep(for: .seconds(2))
    say("dry run: the popup calls window.close() before anything is typed")
    _ = try? await pop.view.evaluateJavaScript("window.close(); 0")
    let r = await ev.next(30) { ["authorized", "error"].contains($0["type"] as? String ?? "") }
    say("after the popup closed: \(r?["type"] as? String ?? "no answer in 30 s")")
    if h.popup != nil { say("popup still open: closing it from the host"); h.popup?.window.close(); h.popup = nil }
}

// MARK: - Main

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let args = CommandLine.arguments
Task { @MainActor in
    say("spike \(args.dropFirst().joined(separator: " ")); macOS \(ProcessInfo.processInfo.operatingSystemVersionString)")
    switch args.count > 1 ? args[1] : "" {
    case "probe": await probe()
    case "page" where args.count > 3: await page(dir: URL(fileURLWithPath: args[2]), way: args[3])
    case "popup" where args.count > 3: await popupDryRun(dir: URL(fileURLWithPath: args[2]), way: args[3])
    default: print("use: probe | page <dir> <https|localhost> | popup <dir> <https|localhost>")
    }
    say("done")
    exit(0)
}
DispatchQueue.main.asyncAfter(deadline: .now() + 180) { print("time limit"); exit(2) }
app.run()
