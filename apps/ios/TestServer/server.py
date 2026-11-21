#!/usr/bin/env python3
"""A made-up catalogue for Needle's iPhone/iPad tests: no real service is asked.

Serves, on 127.0.0.1 only:
- the plugin "Harbour Tunes" as a plugin from a link (/plugin/list.json, its files with their
  SHA-256), for Settings > Plugins > Add from a link;
- the answers its JavaScript asks for: /search, /album/<id>, /artist/<id>, /playlist/<id>,
  /home, /song/<id>;
- covers (/cover/<name>.png, drawn here) and silent audio (/audio/<id>: zeros only).

Run: python3 server.py [port]   (8765 by default). Search answers after 150 ms.
"""
import hashlib, http.server, json, os, struct, sys, time, urllib.parse, zlib

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
BASE = f"http://127.0.0.1:{PORT}"
HERE = os.path.dirname(os.path.abspath(__file__))


def png(name):
    """A 300x300 cover: two colours from the name and a light band (no library needed)."""
    seed = sum(ord(c) * (i + 1) for i, c in enumerate(name))
    a = ((seed * 37) % 160 + 40, (seed * 91) % 120 + 50, (seed * 53) % 140 + 70)
    b = ((seed * 13) % 120 + 90, (seed * 29) % 110 + 60, (seed * 71) % 100 + 40)
    rows = []
    for y in range(300):
        t = y / 299
        row = bytearray([0])
        for x in range(300):
            band = 1.25 if abs((x + y) % 120 - 60) < 6 else 1.0
            row += bytes(min(255, int((a[k] * (1 - t) + b[k] * t) * band)) for k in range(3))
        rows.append(bytes(row))
    raw = zlib.compress(b"".join(rows), 6)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 300, 300, 8, 2, 0, 0, 0)) + chunk(b"IDAT", raw) + chunk(b"IEND", b"")


def silent_wav(seconds=30, rate=22050):
    frames = seconds * rate
    data = b"\x00\x00" * frames
    return b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(data)) + data


ARTIST = {"id": "vlc", "name": "Velvet Lantern Club", "cover": f"{BASE}/cover/velvet.png", "web_url": "https://tunes.example.com/artist/vlc"}


def song(i, title, album="Night Ferry", album_id="nf", seconds=200):
    return {"id": f"ht{i}", "title": title, "artist": ARTIST["name"], "artist_id": ARTIST["id"], "album": album, "album_id": album_id,
            "duration": seconds, "cover": f"{BASE}/cover/{album_id}.png", "track": i % 10, "format": "wav",
            "web_url": f"https://tunes.example.com/song/ht{i}"}


SONGS = [song(1, "Harbour Lantern"), song(2, "Tidewater"), song(3, "Fog Bell"), song(4, "Harbour Lights Out", "Low Tide", "lt", 185),
         song(5, "Salt Road", "Low Tide", "lt", 222)]
ALBUMS = [{"id": "nf", "title": "Night Ferry", "artist": ARTIST["name"], "artist_id": "vlc", "cover": f"{BASE}/cover/nf.png", "year": 2023, "count": 3,
           "web_url": "https://tunes.example.com/album/nf"},
          {"id": "lt", "title": "Low Tide", "artist": ARTIST["name"], "artist_id": "vlc", "cover": f"{BASE}/cover/lt.png", "year": 2025, "count": 2,
           "release": "ep", "web_url": "https://tunes.example.com/album/lt"}]
PLAYLIST = {"id": "hm", "title": "Harbour Mix", "owner": "Harbour Tunes", "cover": f"{BASE}/cover/hm.png", "count": 4,
            "web_url": "https://tunes.example.com/playlist/hm"}

PLUGIN_TOML = """id = "harbour-tunes"
name = "Harbour Tunes"
version = "1.0.0"
description = "A made-up catalogue for Needle's tests."
author = "Needle tests"
entry = "main.js"
permissions = ["network"]
mark = "M8 1.5 14.5 8 8 14.5 1.5 8z"
"""

PLUGIN_JS = """// Harbour Tunes: a made-up catalogue source for Needle's tests (a local server only).
const BASE = "%s";
function catalogue() {
  return { name: "Harbour Tunes", capabilities: ["search", "album", "artist", "playlist", "home", "song"], stream_only: true, sign_in: "none" };
}
function get(path) {
  const answer = http_request({ url: BASE + path });
  if (answer.status !== 200) throw new Error("Harbour Tunes answered " + answer.status);
  return JSON.parse(answer.body);
}
function find(query, kinds, page) { return get("/search?q=" + url_encode(query)); }
const album = (id) => get("/album/" + id);
const artist = (id) => get("/artist/" + id);
function playlist(id, page) { return get("/playlist/" + id); }
function home() { return get("/home"); }
function song(id) { return get("/song/" + id); }
function stream(id) { return { url: BASE + "/audio/" + id, format: "wav" }; }
""" % BASE


def sha(data):
    return hashlib.sha256(data.encode() if isinstance(data, str) else data).hexdigest()


LIST = {"needle_plugin": 1, "id": "harbour-tunes", "name": "Harbour Tunes", "version": "1.0.0",
        "description": "A made-up catalogue for Needle's tests.", "author": "Needle tests", "permissions": ["network"], "heavy": False,
        "files": [{"path": "plugin.toml", "sha256": sha(PLUGIN_TOML)}, {"path": "main.js", "sha256": sha(PLUGIN_JS)}]}


class Handler(http.server.BaseHTTPRequestHandler):
    def send(self, body, kind="application/json"):
        data = json.dumps(body).encode() if kind == "application/json" else (body.encode() if isinstance(body, str) else body)
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        path = url.path
        if path == "/plugin/list.json":
            return self.send(LIST)
        if path == "/plugin/plugin.toml":
            return self.send(PLUGIN_TOML, "text/plain")
        if path == "/plugin/main.js":
            return self.send(PLUGIN_JS, "text/javascript")
        if path.startswith("/cover/"):
            return self.send(png(path[7:]), "image/png")
        if path.startswith("/audio/"):
            return self.send(silent_wav(), "audio/wav")
        if path == "/search":
            time.sleep(0.15)
            q = urllib.parse.parse_qs(url.query).get("q", [""])[0].lower()
            songs = [s for s in SONGS if q in s["title"].lower()] or SONGS[:2]
            return self.send({"songs": songs, "albums": ALBUMS, "artists": [ARTIST], "playlists": [PLAYLIST], "more": False})
        if path.startswith("/album/"):
            found = [a for a in ALBUMS if a["id"] == path[7:]]
            if not found:
                self.send_response(404); self.end_headers(); return
            return self.send(dict(found[0], songs=[s for s in SONGS if s["album_id"] == found[0]["id"]]))
        if path.startswith("/artist/"):
            return self.send(dict(ARTIST, songs=SONGS[:3], albums=ALBUMS[:1], singles=ALBUMS[1:]))
        if path.startswith("/playlist/"):
            return self.send(dict(PLAYLIST, songs=SONGS[:4], more=False))
        if path == "/home":
            return self.send([{"title": "Fresh from the harbour", "songs": SONGS[:4]}, {"title": "Albums to know", "albums": ALBUMS}])
        if path.startswith("/song/"):
            found = [s for s in SONGS if s["id"] == path[6:]]
            return self.send(found[0] if found else SONGS[0])
        self.send_response(404)
        self.end_headers()

    def log_message(self, *args):
        pass


if __name__ == "__main__":
    http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
