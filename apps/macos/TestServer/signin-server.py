#!/usr/bin/env python3
"""A made-up account service for the Mac's web sign-in test (SIGNIN-APPS.md): no real service.

On 127.0.0.1 only:
- http://127.0.0.1:<port>: the plugin "Pretend Account" as a plugin from a link
  (/plugin/list.json), and the account's answers its JavaScript asks for (Home, search, the
  library with three playlists of different rights, playlists, history, likes, new playlists),
  silent audio (/audio/<id>) and one wide picture (/still.jpg, from the media folder if given).
- https://127.0.0.1:8443: the sign-in pages. /sign-in sets made-up cookies (one HttpOnly) and
  goes on by itself to /done?authuser=0 (nobody types). The certificate is made up here
  (openssl); only a debug build with `--test-sign-in-port 8443` takes it, for 127.0.0.1 only.
  The plugin's links name https://127.0.0.1 with no port (the core's rule); that debug build
  moves them to port 8443 (cookies do not depend on the port).

Every like is refused (403): the app shows the core's line and puts the heart back.

Run: python3 signin-server.py [port] [media folder]   (8770 by default)
"""
import hashlib, http.server, json, os, ssl, struct, subprocess, sys, tempfile, threading, urllib.parse

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8770
MEDIA = sys.argv[2] if len(sys.argv) > 2 else ""
BASE = f"http://127.0.0.1:{PORT}"
LOCK = threading.Lock()
# `/mode?nocookie=1`: the sign-in page sets no account cookie (SAPISID) and still goes to the
# done page, as a service's page reached while its account is not signed in there: the window
# must wait with its line, never hand cookies (the plugin's `done_cookie`).
MODE = {"nocookie": False}

TOML = """id = "pretend-account"
name = "Pretend Account"
version = "1.0.0"
description = "A made-up account service for Needle's sign-in test."
author = "Needle tests"
entry = "main.js"
permissions = ["network"]
web_sign_in = "https://127.0.0.1"
"""

JS = """// Pretend Account: a made-up source with a web sign-in (a local server only).
const BASE = "%s";
function account() { return secret("cookies"); }
function catalogue() {
  return {
    name: "Pretend Account",
    capabilities: ["search", "home", "song", "library", "playlist", "history", "like", "playlists"],
    stream_only: true,
    sign_in: "web",
    signed_in: !!account(),
    web_sign_in: { start_url: "https://127.0.0.1/sign-in", done_url: "https://127.0.0.1/done", cookie_site: "https://127.0.0.1", done_cookie: "SAPISID" },
  };
}
function sign_in(fields) {
  const text = fields.cookies || "";
  if (text.indexOf("SAPISID=") < 0) throw new Error("These cookies have no account in them");
  set_secret("cookies", text);
}
function sign_out() { delete_secret("cookies"); }
function ask(method, path, body) {
  const request = { method: method, url: BASE + path, headers: account() ? { "Cookie": account() } : {} };
  if (body !== undefined) request.body = JSON.stringify(body);
  const answer = http_request(request);
  if (answer.status >= 400) throw new Error("Pretend Account answered " + answer.status);
  return JSON.parse(answer.body);
}
function home() { return ask("GET", "/home"); }
function find(query, kinds, page) { return ask("GET", "/search?q=" + url_encode(query)); }
function song(id) { return ask("GET", "/song/" + id); }
function stream(id) { return { url: BASE + "/audio/" + id, format: "wav" }; }
function library(page) { return ask("GET", "/library?page=" + page); }
function playlist(id, page) { return ask("GET", "/playlist?id=" + id + "&page=" + page); }
function history() { return ask("GET", "/history"); }
function like_song(id, liked) { ask("POST", "/like", { id: id, liked: liked }); return {}; }
function create_playlist(title, ids) { return ask("POST", "/create", { title: title, ids: ids }); }
function edit_playlist(id, actions) { return ask("POST", "/edit", { id: id, actions: actions }); }
function delete_playlist(id) { ask("POST", "/delete", { id: id }); return {}; }
""" % BASE


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


LIST = {"needle_plugin": 1, "id": "pretend-account", "name": "Pretend Account", "version": "1.0.0",
        "description": "A made-up account service for Needle's sign-in test.", "author": "Needle tests",
        "permissions": ["network"], "heavy": False, "web_sign_in": "https://127.0.0.1",
        "files": [{"path": "plugin.toml", "sha256": sha(TOML)}, {"path": "main.js", "sha256": sha(JS)}]}


def row(i, title, liked=False, video=False):
    item = {"id": i, "title": title, "artist": "Pretend Band", "album": "Shore Lines", "album_id": "al1",
            "duration": 30, "liked": liked, "set_video_id": "e-" + i}
    if video:
        item.update({"type": "omv", "thumbnail": BASE + "/still.jpg"})
    return item


SONGS = [row("p1", "Paper Boats", liked=True), row("p2", "Low Lanterns"), row("p3", "Salt Air"), row("p4", "Harbour Glass")]
PLAYLISTS = {
    "LM": ("Liked music", ["add", "remove"], ["p1"]),
    "PL1": ("Road songs", ["rename", "delete", "add", "remove", "reorder"], ["p2", "mv1", "p3"]),
    "PL2": ("A friend's mix", [], ["p4", "p2"]),
}


def signed(handler):
    return "SAPISID=" in (handler.headers.get("Cookie") or "")


def silent_wav(seconds=30, rate=8000):
    data = b"\x00\x00" * seconds * rate
    return b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(data)) + data


class Api(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        sys.stderr.write("api %s\n" % (a[1] if len(a) > 1 else ""))

    def send(self, body, kind="application/json", code=200):
        data = body if isinstance(body, bytes) else (body if isinstance(body, str) else json.dumps(body)).encode()
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        q = urllib.parse.parse_qs(url.query)
        p = url.path
        if p == "/mode":
            MODE["nocookie"] = q.get("nocookie", ["0"])[0] == "1"
            return self.send(MODE)
        if p == "/plugin/list.json":
            return self.send(LIST)
        if p == "/plugin/plugin.toml":
            return self.send(TOML, "text/plain")
        if p == "/plugin/main.js":
            return self.send(JS, "text/javascript")
        if p.startswith("/audio/"):
            return self.send(silent_wav(), "audio/wav")
        if p == "/still.jpg":
            f = os.path.join(MEDIA, "still-hv1.jpg") if MEDIA else ""
            return self.send(open(f, "rb").read(), "image/jpeg") if f and os.path.exists(f) else self.send(b"", "image/jpeg", 404)
        if p == "/home":
            if signed(self):
                return self.send([{"title": "Made for you (your account)", "songs": SONGS[:3]},
                                  {"title": "Played lately (your account)", "songs": SONGS[3:]}])
            return self.send([{"title": "Plain Home (not signed in)", "songs": SONGS[1:3]}])
        if p == "/search":
            return self.send({"songs": SONGS, "albums": [], "artists": [], "playlists": [], "videos": [], "more": False})
        if p.startswith("/song/"):
            found = [s for s in SONGS if s["id"] == p[6:]]
            return self.send(found[0] if found else {}, code=200 if found else 404)
        if p == "/library":
            if not signed(self):
                return self.send({"more": False})
            return self.send({"playlists": [{"id": k, "title": v[0], "count": len(v[2]), "can": v[1]} for k, v in PLAYLISTS.items()],
                              "artists": [{"id": "a1", "name": "Pretend Band"}], "more": False})
        if p == "/playlist":
            pid = q.get("id", [""])[0]
            if pid not in PLAYLISTS:
                return self.send({}, code=404)
            title, can, ids = PLAYLISTS[pid]
            songs = [row("mv1", "Paper Boats (Official Video)", video=True) if i == "mv1" else next(s for s in SONGS if s["id"] == i) for i in ids]
            return self.send({"playlist": {"id": pid, "title": title, "can": can}, "songs": songs, "more": False})
        if p == "/history":
            return self.send(SONGS[:2] if signed(self) else [])
        return self.send({}, code=404)

    def do_POST(self):
        p = urllib.parse.urlparse(self.path).path
        length = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(length) or b"{}")
        if not signed(self):
            return self.send({}, code=401)
        if p == "/like":
            # Every like is refused, for the test of the heart going back.
            return self.send({"error": "refused"}, code=403)
        if p == "/create":
            with LOCK:
                pid = "PLnew%d" % (len(PLAYLISTS) + 1)
                PLAYLISTS[pid] = (body.get("title", ""), ["rename", "delete", "add", "remove", "reorder"], list(body.get("ids", [])))
            return self.send({"id": pid})
        if p in ("/edit", "/delete"):
            return self.send({})
        return self.send({}, code=404)


PAGE = """<!doctype html><meta name=viewport content="width=device-width"><title>Pretend sign-in</title>
<body style="font: 16px -apple-system, sans-serif; padding: 40px">
<h2>Pretend Account</h2><p>A made-up sign-in page (a test). It signs in by itself in a moment.</p>
<script>setTimeout(function () { location.href = "/done?authuser=0"; }, 1500);</script>"""


class Pages(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        sys.stderr.write("page %s\n" % (a[1] if len(a) > 1 else ""))

    def do_GET(self):
        p = urllib.parse.urlparse(self.path).path
        data = (PAGE if p == "/sign-in" else "<!doctype html><title>Done</title><p>Signed in.</p>").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        if p == "/sign-in":
            # Made up: no real account has these.
            if not MODE["nocookie"]:
                self.send_header("Set-Cookie", "SAPISID=FAKEsapisid0123456789; Path=/; Secure; HttpOnly")
            self.send_header("Set-Cookie", "SID=FAKEsid9876543210; Path=/; Secure")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def https_server():
    folder = tempfile.mkdtemp(prefix="needle-signin-")
    cert, key = os.path.join(folder, "cert.pem"), os.path.join(folder, "key.pem")
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=127.0.0.1",
                    "-keyout", key, "-out", cert], check=True, capture_output=True)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 8443), Pages)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(cert, key)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    return server


if __name__ == "__main__":
    pages = https_server()
    threading.Thread(target=pages.serve_forever, daemon=True).start()
    http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Api).serve_forever()
