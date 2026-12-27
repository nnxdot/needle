#!/usr/bin/env python3
"""A made-up catalogue for Needle's iPhone/iPad tests: no real service is asked.

Serves, on 127.0.0.1 only:
- the plugin "Harbour Tunes" as a plugin from a link (/plugin/list.json, its files with their
  SHA-256), for Settings > Plugins > Add from a link;
- the answers its JavaScript asks for: /search, /album/<id>, /artist/<id>, /playlist/<id>,
  /home, /song/<id>;
- covers (/cover/<name>.png, drawn here) and silent audio (/audio/<id>: zeros only);
- music videos (job 2), made by make-video-files.sh into media/ (not in the repository): their
  links (/vlinks/<id>, what the plugin's `video(id)` gives), the picture-only files
  (/picture/<file>?v=<id>&t=<n>, byte ranges, only with the header X-Needle-Test), the silent
  sound files (/sound/<file>, ranges), and their wide stills (/still/<id>.jpg).

Test modes, set with /mode?slow=1&broken=0 (and read back with /stats, which also counts every
picture request; `go` tells a test run to start): `slow` answers each picture request after 150 to 400 ms and sends at about
1.5 MB/s; `broken` answers every picture request 503. The video "hvr1" is refused (403) on its
first link and plays on a fresh one; "hvr2" is refused on every link.

The network faults of DESIGN part 18 (the device's own network is never touched):
`down=1` closes every picture request with no answer (as no network); `drop=1` cuts each picture
answer after 200 KB; `stall=1` sends 64 KB of each answer, then nothing while stall is on (at
most 60 s); `/mode?moved=1` is a changed network: every picture link given so far is refused
(403) from now on, and the next fresh link works (it may be sent again and again); `searchfail=1` answers every
search 500; /plugin3 is "Harbour Slow", ready 5 s after it starts; `trickle=1` sends
each picture answer at about 96 KB/s, so a short test file is still being read when a fault comes.

Run: python3 server.py [port] [media folder]   (8765 and ./media by default). Search answers
after 150 ms.
"""
import hashlib, http.server, json, os, random, re, struct, sys, threading, time, urllib.parse, zlib

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8765
BASE = f"http://127.0.0.1:{PORT}"
HERE = os.path.dirname(os.path.abspath(__file__))
MEDIA = sys.argv[2] if len(sys.argv) > 2 else os.path.join(HERE, "media")
MODE = {"slow": False, "broken": False, "go": False, "down": False, "drop": False, "stall": False, "trickle": False, "searchfail": False}
STATS = {"picture_requests": 0, "picture_bytes": 0, "refused": 0, "no_header": 0, "answered_503": 0, "links": 0, "sound_requests": 0,
         "closed": 0, "cut": 0, "stalled": 0, "moved_refused": 0}
# A changed network (`/mode?moved=1`): the links of each video up to this number are refused.
MOVED = {}
LOCK = threading.Lock()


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


def silent_wav(seconds=30, rate=8000):
    frames = seconds * rate
    data = b"\x00\x00" * frames
    return b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(data)) + data


ARTIST = {"id": "vlc", "name": "Velvet Lantern Club", "cover": f"{BASE}/cover/velvet.png", "web_url": "https://tunes.example.com/artist/vlc"}


def song(i, title, album="Night Ferry", album_id="nf", seconds=200, video=None):
    item = {"id": f"ht{i}", "title": title, "artist": ARTIST["name"], "artist_id": ARTIST["id"], "album": album, "album_id": album_id,
            "duration": seconds, "cover": f"{BASE}/cover/{album_id}.png", "track": i % 10, "format": "wav",
            "web_url": f"https://tunes.example.com/song/ht{i}"}
    if video:
        item["video_id"], item["video_duration"] = video
        item["video_cover"] = f"{BASE}/still/{video[0]}.jpg"
    return item


# Harbour Lantern and its video have the same length (60 s); Tidewater's video is 8 s longer.
SONGS = [song(1, "Harbour Lantern", seconds=60, video=("hv1", 60)), song(2, "Tidewater", seconds=60, video=("hv2", 68)), song(3, "Fog Bell"),
         song(4, "Harbour Lights Out", "Low Tide", "lt", 185), song(5, "Salt Road", "Low Tide", "lt", 222)]
# Each song's sound: as long as its listed length (silence).
SOUND_SECONDS = {"ht1": 60, "ht2": 60}


def video(vid, title, seconds, kind, song_id=None, song_seconds=0):
    item = {"id": vid, "title": title, "artist": ARTIST["name"], "artist_id": ARTIST["id"], "duration": seconds, "type": kind,
            "thumbnail": f"{BASE}/still/{vid}.jpg", "web_url": f"https://tunes.example.com/video/{vid}"}
    if song_id:
        item["song_id"], item["song_duration"] = song_id, song_seconds
    return item


VIDEOS = [video("hv1", "Harbour Lantern (Official Video)", 60, "omv", "ht1", 60), video("hv2", "Tidewater (Live at the Pier)", 68, "live", "ht2", 60),
          video("hv3", "Fog Bell (Performance)", 68, "performance")]
# Test-only videos (a search for "video <id>" finds one): refused once, refused always.
TEST_VIDEOS = {"hvr1": video("hvr1", "Harbour Lantern (Refused Once)", 60, "omv"), "hvr2": video("hvr2", "Harbour Lantern (Refused)", 60, "omv")}
# Each video's picture file, its sound file, and its size.
FILES = {"hv1": ("v60-1080.mp4", "a60.mp4", 1920, 1080), "hv2": ("v68-720.mp4", "a68.mp4", 1280, 720), "hv3": ("v68-720.mp4", "a68.mp4", 1280, 720),
         "hvr1": ("v60-1080.mp4", "a60.mp4", 1920, 1080), "hvr2": ("v60-1080.mp4", "a60.mp4", 1920, 1080)}
# Route names select a fixture. Only server-owned file names reach the filesystem.
PICTURES = {entry[0]: entry[0] for entry in FILES.values()}
SOUNDS = {entry[1]: entry[1] for entry in FILES.values()}
STILLS = {vid + ".jpg": "still-" + vid + ".jpg" for vid in FILES}


def fixture(table, name):
    leaf = table.get(name)
    if leaf is None:
        return None
    root = os.path.realpath(MEDIA)
    file = os.path.join(root, leaf)
    if os.path.dirname(os.path.realpath(file)) != root or os.path.islink(file):
        return None
    return file


LINKS = {}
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
  return { name: "Harbour Tunes", capabilities: ["search", "album", "artist", "playlist", "home", "song", "video"], stream_only: true, sign_in: "none" };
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
function video(id) { return get("/vlinks/" + id); }
""" % BASE


def sha(data):
    return hashlib.sha256(data.encode() if isinstance(data, str) else data).hexdigest()


LIST = {"needle_plugin": 1, "id": "harbour-tunes", "name": "Harbour Tunes", "version": "1.0.0",
        "description": "A made-up catalogue for Needle's tests.", "author": "Needle tests", "permissions": ["network"], "heavy": False,
        "files": [{"path": "plugin.toml", "sha256": sha(PLUGIN_TOML)}, {"path": "main.js", "sha256": sha(PLUGIN_JS)}]}


def picture_link(vid):
    """What `video(id)` gives: a fresh picture link each time (its own number), and the sound."""
    picture, sound, w, h = FILES[vid]
    with LOCK:
        LINKS[vid] = LINKS.get(vid, 0) + 1
        n = LINKS[vid]
        STATS["links"] += 1
    file = fixture(PICTURES, picture)
    size = os.path.getsize(file) if file and os.path.isfile(file) else 0
    return {"id": vid, "expires_at": int(time.time()) + 6 * 3600, "headers": {"X-Needle-Test": "picture"},
            "picture": {"url": f"{BASE}/picture/{picture}?v={vid}&t={n}", "codec": "avc1.640028", "mime": "video/mp4", "width": w, "height": h,
                        "fps": 30, "bitrate": 4000000 if h == 1080 else 2000000, "size": size},
            "sound": {"url": f"{BASE}/sound/{sound}", "format": "m4a", "headers": {"X-Needle-Test": "sound"}}}


# The offer view's long texts (an old Android report: texts broken before Add).
PLUGIN2_TOML = PLUGIN_TOML.replace('id = "harbour-tunes"', 'id = "offer-test"').replace('name = "Harbour Tunes"', 'name = "YouTube Music"')     .replace('author = "Needle tests"', 'author = "Independent (not YouTube or Google)"').replace('permissions = ["network"]', 'permissions = ["files", "network"]')
LIST2 = dict(LIST, id="offer-test", name="YouTube Music", author="Independent (not YouTube or Google)", permissions=["files", "network"],
             heavy=True, files=[{"path": "plugin.toml", "sha256": sha(PLUGIN2_TOML)}, {"path": "main.js", "sha256": sha(PLUGIN_JS)}])


# A late publish (the sources' race, 2026-11-24): the same source, whose script works 5 s before
# it is ready, so the core's plugin thread publishes it well after a switch or the start.
PLUGIN3_TOML = PLUGIN_TOML.replace('id = "harbour-tunes"', 'id = "harbour-slow"').replace('name = "Harbour Tunes"', 'name = "Harbour Slow"')
PLUGIN3_JS = """// Harbour Slow: ready 5 s after it starts (a test of a late publish).
const readyAt = Date.now() + 5000;
while (Date.now() < readyAt) {}
""" + PLUGIN_JS
LIST3 = dict(LIST, id="harbour-slow", name="Harbour Slow",
             files=[{"path": "plugin.toml", "sha256": sha(PLUGIN3_TOML)}, {"path": "main.js", "sha256": sha(PLUGIN3_JS)}])


# A source that signs in on its service's own page (SIGNIN-APPS.md), with no real service:
# "Account Tunes" asks to sign in to the made-up music.example.com. The app's test builds load
# the window's pages on *.example.com from here (-test-web-sign-in <this address>): the start page
# goes on by itself to the done page, which sets made-up cookies. Signed in, its Home, library
# and playlists are the account's; a like and a playlist change are refused.
PLUGIN4_TOML = """id = "account-tunes"
name = "Account Tunes"
version = "1.0.0"
description = "A made-up source with an account, for Needle's tests."
author = "Needle tests"
entry = "main.js"
permissions = ["network"]
web_sign_in = "https://music.example.com"
mark = "M8 1.5 14.5 8 8 14.5 1.5 8z"
"""
PLUGIN4_JS = """// Account Tunes: a made-up source with an account (a local server only).
const BASE = "%s";
function account() { return secret("cookies"); }
function catalogue() {
  return {
    name: "Account Tunes",
    capabilities: ["search", "album", "artist", "playlist", "home", "song", "video", "library", "like", "playlists"],
    stream_only: true,
    sign_in: "web",
    signed_in: !!account(),
    web_sign_in: {
      start_url: "https://accounts.example.com/sign-in?next=music",
      done_url: "https://music.example.com/done",
      cookie_site: "https://music.example.com",
    },
  };
}
function sign_in(fields) {
  const text = fields.cookies || "";
  if (text.indexOf("SID=") < 0) throw new Error("These cookies have no account in them");
  set_secret("cookies", text);
}
function sign_out() { delete_secret("cookies"); }
function get(path) {
  const answer = http_request({ url: BASE + path });
  if (answer.status !== 200) throw new Error("Account Tunes answered " + answer.status);
  return JSON.parse(answer.body);
}
function find(query, kinds, page) { return get("/search?q=" + url_encode(query)); }
const album = (id) => get("/album/" + id);
const artist = (id) => get("/artist/" + id);
function playlist(id, page) { return get((account() ? "/acct/playlist/" : "/playlist/") + id); }
function home() { return get(account() ? "/acct/home" : "/home"); }
function library(page) { return account() ? get("/acct/library") : { more: false }; }
function song(id) { return get("/song/" + id); }
function stream(id) { return { url: BASE + "/audio/" + id, format: "wav" }; }
function video(id) { return get("/vlinks/" + id); }
function like_song(id, liked) { throw new Error("The pretend service does not take likes"); }
function create_playlist(title, ids) { return { error: "The pretend service makes no playlists." }; }
function edit_playlist(id, actions) { return { error: "The pretend service takes no changes." }; }
function delete_playlist(id) { return { error: "The pretend service deletes nothing." }; }
""" % BASE
LIST4 = dict(LIST, id="account-tunes", name="Account Tunes", description="A made-up source with an account, for Needle's tests.",
             web_sign_in="https://music.example.com",
             files=[{"path": "plugin.toml", "sha256": sha(PLUGIN4_TOML)}, {"path": "main.js", "sha256": sha(PLUGIN4_JS)}])
# The account's playlists and their rights ("Liked music": add and remove only; one not the
# account's: nothing).
ACCOUNT_PLAYLISTS = [
    ("lm", "Liked music", ["add", "remove"]),
    ("trip", "Road trip", ["rename", "delete", "add", "remove", "reorder"]),
    ("theirs", "Harbour picks", []),
]
SIGN_IN_PAGE = """<!doctype html><meta name=viewport content="width=device-width,initial-scale=1">
<body style="font:17px -apple-system;padding:24px"><h2>Pretend sign-in</h2><p>A made-up account page. Going on…</p>
<script>setTimeout(function(){ location.href = "https://music.example.com/done?authuser=0"; }, 2500);</script></body>"""
DONE_PAGE = """<!doctype html><meta name=viewport content="width=device-width,initial-scale=1">
<script>document.cookie = "SID=FAKEsid0123456789; path=/"; document.cookie = "HSID=FAKEhsid000111; path=/";</script>
<body style="font:17px -apple-system;padding:24px"><h2>Signed in</h2><p>A made-up done page.</p></body>"""


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def plain(self, code):
        self.send_response(code)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def send_file(self, path, kind, slow=False, cut=None, stall=False):
        """A file in byte ranges (one range), as a real service sends it. `cut`: the line is
        cut after that many bytes; `stall`: after 64 KB nothing comes while stall is on."""
        if path is None or not os.path.isfile(path):
            return self.plain(404)
        total = os.path.getsize(path)
        start, end = 0, total - 1
        ranged = re.match(r"bytes=(\d*)-(\d*)", self.headers.get("Range", ""))
        if ranged:
            if ranged.group(1):
                start = int(ranged.group(1))
                end = min(int(ranged.group(2)), total - 1) if ranged.group(2) else total - 1
            else:
                start = max(0, total - int(ranged.group(2)))
            if start >= total:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{total}")
                self.send_header("Content-Length", "0")
                self.end_headers()
                return 0
        length = end - start + 1
        self.send_response(206 if ranged else 200)
        self.send_header("Content-Type", kind)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(length))
        if ranged:
            self.send_header("Content-Range", f"bytes {start}-{end}/{total}")
        self.end_headers()
        sent = 0
        with open(path, "rb") as f:
            f.seek(start)
            left = length
            while left > 0:
                if cut is not None and sent >= cut:
                    self.close_connection = True
                    return sent
                if stall and sent >= 64 * 1024:
                    began = time.time()
                    while MODE["stall"] and time.time() - began < 60:
                        time.sleep(0.2)
                    stall = False
                if MODE["trickle"]:
                    time.sleep(0.66)
                block = f.read(min(left, 64 * 1024))
                if not block:
                    break
                try:
                    self.wfile.write(block)
                except (BrokenPipeError, ConnectionResetError):
                    return sent
                sent += len(block)
                left -= len(block)
                if slow:
                    time.sleep(len(block) / 1_500_000)
        return sent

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
        # A second plugin, only to look at its offer (never added by a test): the owner's texts.
        if path == "/plugin4/list.json":
            return self.send(LIST4)
        if path == "/plugin4/plugin.toml":
            return self.send(PLUGIN4_TOML, "text/plain")
        if path == "/plugin4/main.js":
            return self.send(PLUGIN4_JS, "text/javascript")
        if path.startswith("/accounts.example.com/sign-in"):
            return self.send(SIGN_IN_PAGE, "text/html")
        if path.startswith("/music.example.com/done"):
            return self.send(DONE_PAGE, "text/html")
        if path == "/acct/home":
            return self.send([{"title": "Mixed for your account", "songs": SONGS[2:6]}, {"title": "Your albums", "albums": ALBUMS}])
        if path == "/acct/library":
            return self.send({"playlists": [{"id": i, "title": t, "count": 2, "can": can} for i, t, can in ACCOUNT_PLAYLISTS],
                              "artists": [ARTIST], "more": False})
        if path.startswith("/acct/playlist/"):
            found = [p for p in ACCOUNT_PLAYLISTS if p[0] == path[15:]]
            if not found:
                return self.plain(404)
            pid, title, can = found[0]
            rows = [dict(song, set_video_id=f"{pid}-e{n}") for n, song in enumerate(SONGS[:2])]
            if pid == "trip":
                # A music video in the playlist, in its place (a wide picture, plays as a video).
                rows.append({"id": "hv1", "type": "omv", "title": "Harbour Lantern (Official Video)", "artist": ARTIST["name"],
                             "duration": 60, "thumbnail": f"{BASE}/still/hv1.jpg", "set_video_id": f"{pid}-e2"})
            return self.send({"id": pid, "title": title, "owner": "You", "cover": f"{BASE}/cover/{pid}.png", "count": len(rows),
                              "can": can, "songs": rows, "more": False})
        if path == "/plugin3/list.json":
            return self.send(LIST3)
        if path == "/plugin3/plugin.toml":
            return self.send(PLUGIN3_TOML, "text/plain")
        if path == "/plugin3/main.js":
            return self.send(PLUGIN3_JS, "text/javascript")
        if path == "/plugin2/list.json":
            return self.send(LIST2)
        if path == "/plugin2/plugin.toml":
            return self.send(PLUGIN2_TOML, "text/plain")
        if path == "/plugin2/main.js":
            return self.send(PLUGIN_JS, "text/javascript")
        if path == "/plugin/list.json":
            return self.send(LIST)
        if path == "/plugin/plugin.toml":
            return self.send(PLUGIN_TOML, "text/plain")
        if path == "/plugin/main.js":
            return self.send(PLUGIN_JS, "text/javascript")
        if path.startswith("/cover/"):
            return self.send(png(path[7:]), "image/png")
        if path.startswith("/audio/"):
            return self.send(silent_wav(SOUND_SECONDS.get(path[7:], 30)), "audio/wav")
        if path == "/mode":
            q = urllib.parse.parse_qs(url.query)
            for key in MODE:
                if key in q:
                    MODE[key] = q[key][0] == "1"
            if q.get("moved", ["0"])[0] == "1":
                with LOCK:
                    MOVED.update(LINKS)
            return self.send(dict(MODE))
        if path == "/stats":
            with LOCK:
                return self.send(dict(STATS, **MODE))
        if path.startswith("/vlinks/"):
            vid = path[8:]
            if vid not in FILES:
                return self.send({"error": "Harbour Tunes has no such video."})
            return self.send(picture_link(vid))
        if path.startswith("/still/"):
            name = fixture(STILLS, path[7:])
            if name is None:
                return self.plain(404)
            return self.send_file(name, "image/jpeg") if os.path.isfile(name) else self.send(png(path[7:]), "image/png")
        if path.startswith("/sound/"):
            with LOCK:
                STATS["sound_requests"] += 1
            return self.send_file(fixture(SOUNDS, path[7:]), "audio/mp4")
        if path.startswith("/picture/"):
            q = urllib.parse.parse_qs(url.query)
            vid, n = q.get("v", [""])[0], int(q.get("t", ["0"])[0] or 0)
            with LOCK:
                STATS["picture_requests"] += 1
            if MODE["slow"]:
                time.sleep(random.uniform(0.15, 0.4))
            if self.headers.get("X-Needle-Test") != "picture":
                with LOCK:
                    STATS["no_header"] += 1
                return self.plain(403)
            if (vid == "hvr1" and n <= 1) or vid == "hvr2":
                with LOCK:
                    STATS["refused"] += 1
                return self.plain(403)
            if MODE["broken"]:
                with LOCK:
                    STATS["answered_503"] += 1
                return self.plain(503)
            if MODE["down"]:
                with LOCK:
                    STATS["closed"] += 1
                self.close_connection = True
                return
            if n <= MOVED.get(vid, 0):
                with LOCK:
                    STATS["moved_refused"] += 1
                return self.plain(403)
            if MODE["drop"]:
                with LOCK:
                    STATS["cut"] += 1
            if MODE["stall"]:
                with LOCK:
                    STATS["stalled"] += 1
            sent = self.send_file(fixture(PICTURES, path[9:]), "video/mp4", slow=MODE["slow"],
                                  cut=200 * 1024 if MODE["drop"] else None, stall=MODE["stall"])
            with LOCK:
                STATS["picture_bytes"] += sent or 0
            return
        if path == "/search" and MODE["searchfail"]:
            # A source that answers its search with an error (Search must say so).
            return self.plain(500)
        if path == "/search":
            time.sleep(0.15)
            q = urllib.parse.parse_qs(url.query).get("q", [""])[0].lower()
            if q.startswith("video "):
                wanted = q[6:].strip()
                found = TEST_VIDEOS.get(wanted) or next((v for v in VIDEOS if v["id"] == wanted), None)
                return self.send({"songs": [], "albums": [], "artists": [], "playlists": [], "videos": [found] if found else [], "more": False})
            songs = SONGS if q == "all" else [s for s in SONGS if q in s["title"].lower()] or SONGS[:2]
            return self.send({"songs": songs, "albums": ALBUMS, "artists": [ARTIST], "playlists": [PLAYLIST], "videos": VIDEOS, "more": False})
        if path.startswith("/album/"):
            found = [a for a in ALBUMS if a["id"] == path[7:]]
            if not found:
                return self.plain(404)
            # Night Ferry's answer carries its songs' videos too (a source's album page shows them).
            videos = VIDEOS[:2] if found[0]["id"] == "nf" else []
            return self.send(dict(found[0], songs=[s for s in SONGS if s["album_id"] == found[0]["id"]], videos=videos))
        if path.startswith("/artist/"):
            return self.send(dict(ARTIST, songs=SONGS[:3], albums=ALBUMS[:1], singles=ALBUMS[1:], videos=VIDEOS))
        if path.startswith("/playlist/"):
            return self.send(dict(PLAYLIST, songs=SONGS[:4], more=False))
        if path == "/home":
            return self.send([{"title": "Fresh from the harbour", "songs": SONGS[:4]}, {"title": "Albums to know", "albums": ALBUMS}])
        if path.startswith("/song/"):
            found = [s for s in SONGS if s["id"] == path[6:]]
            return self.send(found[0] if found else SONGS[0])
        self.plain(404)

    def log_message(self, *args):
        pass


if __name__ == "__main__":
    http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
