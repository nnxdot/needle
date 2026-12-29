//! The phone remote: a small web page on this computer that phones on the same network open
//! in their browser, to see what plays and control it. Nothing to install on the phone.
//!
//! The address carries a 256-bit secret after its `#` (`/r/<path>/#<secret>`), given only by
//! the QR code in Settings; a browser never sends that part. Everything after the page itself
//! is encrypted with keys made from the secret, and each request counts once (see
//! `remote_crypto`). The remote is off until turned on, and it answers only private-network
//! addresses (which include VPNs that use them).
//!
//! Its limit: the page and its script come over plain http (a phone's browser cannot trust
//! this computer's own certificate), so someone who can change traffic on the Wi-Fi could
//! swap the script for one that sends the secret away. Reading the traffic gives nothing.
use crate::{
    audio::{Command, Player, QueueItem, Repeat},
    database::Library,
    remote_crypto::{self, AnswerWriter, Keys, Refused, Sessions},
};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

/// The port Needle tries first, so a phone's bookmark keeps working.
pub const PORT: u16 = 47380;
const MAX_BODY: usize = 64 * 1024;
const MAX_LINE: usize = 8 * 1024;
/// A whole request must arrive within this, and an answer be taken within it too.
const DEADLINE: Duration = Duration::from_secs(10);
const MAX_HEADERS: usize = 64;
const MAX_CONNECTIONS: usize = 32;

/// A new random key (for Needle for AI assistants' address).
pub fn new_key() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    (0..24)
        .map(|_| {
            let n = rng.gen_range(0..36u8);
            (if n < 10 { b'0' + n } else { b'a' + n - 10 }) as char
        })
        .collect()
}

/// A new secret for the phone remote's address (256 bits).
pub fn new_secret() -> String {
    remote_crypto::new_secret()
}

/// Whether `key` is a phone remote secret; a key from before 2.1.1 is not, and the remote
/// needs a new address (the QR code in Settings shows it).
pub fn is_secret(key: &str) -> bool {
    remote_crypto::is_secret(key)
}

/// This computer's address on the local network: IPv4 when it has one, else IPv6.
pub fn local_ip() -> IpAddr {
    ["192.168.1.1:9", "[fd00::1]:9", "[2001:db8::1]:9"]
        .iter()
        .find_map(|probe| {
            crate::cast::local_ip_for(probe.parse().unwrap())
                .ok()
                .filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
        })
        .unwrap_or(IpAddr::from([127, 0, 0, 1]))
}

/// The running remote. Dropping it stops it: the old address stops working at once, even
/// for requests already on their way.
pub struct Server {
    pub port: u16,
    secret: String,
    path: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// The address to open on a phone, its secret after the `#`.
    pub fn address(&self) -> String {
        match local_ip() {
            IpAddr::V6(ip) => format!(
                "http://[{ip}]:{}/r/{}/#{}",
                self.port, self.path, self.secret
            ),
            ip => format!("http://{ip}:{}/r/{}/#{}", self.port, self.path, self.secret),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts the remote with `secret` (from [`new_secret`]).
pub fn start(player: Player, library: Library, secret: String) -> Result<Server> {
    let keys = Arc::new(
        Keys::from_secret(&secret).context("The phone remote needs a new address")?,
    );
    let listener = TcpListener::bind(("0.0.0.0", PORT))
        .or_else(|_| TcpListener::bind(("0.0.0.0", 0)))
        .context("Could not start the phone remote")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    // The same port on IPv6, for networks that have it (Windows keeps the two apart).
    let mut listeners = vec![listener];
    if let Ok(v6) = TcpListener::bind(("::", port)) {
        v6.set_nonblocking(true)?;
        listeners.push(v6);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let path = keys.path.clone();
    let (flag, prefix) = (stop.clone(), format!("/r/{path}/"));
    let open = Arc::new(AtomicUsize::new(0));
    // Sessions live only while this remote runs: a request recorded earlier never counts.
    let sessions = Arc::new(Sessions::default());
    let thread = std::thread::Builder::new()
        .name("needle-remote".into())
        .spawn(move || {
            crate::logfile::info(format!("Phone remote listening on port {port}"));
            while !flag.load(Ordering::Relaxed) {
                let accepted = listeners
                    .iter()
                    .map(|l| l.accept())
                    .find(|r| !matches!(r, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock))
                    .unwrap_or_else(|| Err(std::io::ErrorKind::WouldBlock.into()));
                match accepted {
                    Ok((stream, peer)) => {
                        let _ = stream.set_nonblocking(false);
                        // Only private-network, link-local, and loopback addresses (a VPN that
                        // uses private addresses counts too; the secret still guards it).
                        let local = match peer.ip() {
                            IpAddr::V4(ip) => {
                                ip.is_private() || ip.is_loopback() || ip.is_link_local()
                            }
                            IpAddr::V6(ip) => {
                                ip.is_loopback()
                                    || (ip.segments()[0] & 0xfe00) == 0xfc00
                                    || (ip.segments()[0] & 0xffc0) == 0xfe80
                            }
                        };
                        if !local || open.load(Ordering::Relaxed) >= MAX_CONNECTIONS {
                            continue;
                        }
                        let remote = Remote {
                            player: player.clone(),
                            library: library.clone(),
                            prefix: prefix.clone(),
                            keys: keys.clone(),
                            sessions: sessions.clone(),
                            revoked: flag.clone(),
                        };
                        let open = open.clone();
                        open.fetch_add(1, Ordering::Relaxed);
                        std::thread::spawn(move || {
                            let _ = remote.serve(stream);
                            open.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
            crate::logfile::info("Phone remote stopped");
        })?;
    Ok(Server {
        port,
        secret,
        path,
        stop,
        thread: Some(thread),
    })
}

pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) body: Vec<u8>,
    /// The page that sent it, when a browser did (for MCP's check against other sites).
    pub(crate) origin: Option<String>,
    /// For MCP's key in a header.
    pub(crate) authorization: Option<String>,
}

/// One line of the request, refusing lines longer than `MAX_LINE`.
fn read_line(reader: &mut impl BufRead) -> Result<String> {
    let mut line = String::new();
    reader.take(MAX_LINE as u64 + 1).read_line(&mut line)?;
    anyhow::ensure!(line.len() <= MAX_LINE, "Request line too long");
    Ok(line)
}

/// Reads from the connection until a deadline for the whole request, so a slow client cannot
/// hold a connection by trickling bytes.
struct Deadline<'a> {
    stream: &'a TcpStream,
    until: std::time::Instant,
}
impl Read for Deadline<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let left = self
            .until
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "Request too slow"))?;
        self.stream.set_read_timeout(Some(left))?;
        (&*self.stream).read(buffer)
    }
}

pub(crate) fn read_request(stream: &TcpStream) -> Result<Request> {
    stream.set_write_timeout(Some(DEADLINE))?;
    let mut reader = BufReader::new(Deadline {
        stream,
        until: std::time::Instant::now() + DEADLINE,
    });
    let line = read_line(&mut reader)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or_default().to_string();
    let mut length = 0usize;
    let (mut origin, mut authorization) = (None, None);
    for count in 0.. {
        anyhow::ensure!(count < MAX_HEADERS, "Too many headers");
        let header = read_line(&mut reader)?;
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let (name, value) = (name.trim(), value.trim());
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().unwrap_or(0);
            } else if name.eq_ignore_ascii_case("origin") {
                origin = Some(value.to_string());
            } else if name.eq_ignore_ascii_case("authorization") {
                authorization = Some(value.to_string());
            }
        }
    }
    anyhow::ensure!(length <= MAX_BODY, "Request too large");
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    // Nothing reads a query: the remote's requests are sealed in their bodies.
    let path = target.split_once('?').map_or(target.clone(), |(p, _)| p.to_string());
    Ok(Request {
        method,
        path,
        body,
        origin,
        authorization,
    })
}

pub(crate) fn respond(mut stream: &TcpStream, status: &str, kind: &str, body: &[u8]) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    Ok(())
}

/// The page with its script: the crypto (noble, vendored) put in where it says.
fn page() -> &'static str {
    static PAGE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        include_str!("remote.html").replace(
            "<!--needle-crypto-->",
            &format!("<script>{}</script>", include_str!("remote_noble.js")),
        )
    });
    &PAGE
}

/// One connection's view of the running remote.
struct Remote {
    player: Player,
    library: Library,
    prefix: String,
    keys: Arc<Keys>,
    sessions: Arc<Sessions>,
    revoked: Arc<AtomicBool>,
}

impl Remote {
    fn serve(&self, stream: TcpStream) -> Result<()> {
        let request = read_request(&stream)?;
        let route = request
            .path
            .strip_prefix(&self.prefix)
            .filter(|_| !self.revoked.load(Ordering::Relaxed));
        let Some(route) = route else {
            // A wrong address looks the same as a page that does not exist. Its id is too long
            // to guess, so there is no need to slow down wrong ones.
            return respond(&stream, "404 Not Found", "text/plain", b"Not found");
        };
        match (request.method.as_str(), route) {
            // The page holds no secret: it reads it from its own address, after the `#`.
            ("GET", "") => {
                let page = page().as_bytes();
                let mut out = &stream;
                write!(
                    out,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n",
                    page.len()
                )?;
                out.write_all(page)?;
                Ok(())
            }
            ("POST", "x") => self.sealed(&stream, &request.body),
            _ => respond(&stream, "404 Not Found", "text/plain", b"Not found"),
        }
    }

    /// One encrypted request. One not sealed with this address's secret gets the same answer
    /// as a wrong address.
    fn sealed(&self, stream: &TcpStream, body: &[u8]) -> Result<()> {
        let Some((nonce, plain)) = remote_crypto::open_request(&self.keys, body) else {
            return respond(stream, "404 Not Found", "text/plain", b"Not found");
        };
        let ask: Value = serde_json::from_slice(&plain).unwrap_or_default();
        let op = ask["op"].as_str().unwrap_or_default();
        if op == "hello" {
            let session = self.sessions.start();
            return self.answer(stream, nonce, json!({ "status": 200 }), |out| {
                out.write_all(&serde_json::to_vec(&json!({ "session": session }))?)
            });
        }
        let session = ask["s"].as_str().unwrap_or_default();
        match self.sessions.take(session, ask["c"].as_u64().unwrap_or(0)) {
            Ok(()) => {}
            // The phone says hello again and asks once more.
            Err(Refused::Unknown) => {
                return respond(stream, "410 Gone", "text/plain", b"Say hello again");
            }
            Err(Refused::Replayed) => {
                return respond(stream, "409 Conflict", "text/plain", b"Already done");
            }
        }
        let json_answer = |status: u16, body: Value| -> Result<()> {
            self.answer(stream, nonce, json!({ "status": status }), |out| {
                out.write_all(&serde_json::to_vec(&body)?)
            })
        };
        match op {
            "state" => json_answer(200, state(&self.player)),
            "search" => {
                let query = ask["q"].as_str().unwrap_or_default();
                let tracks = self.library.search(query).unwrap_or_default();
                let found: Vec<Value> = tracks
                    .iter()
                    .filter(|t| !t.missing)
                    .take(50)
                    .map(|t| {
                        json!({ "id": t.id, "title": t.title, "artist": t.display_artist(),
                                "album": t.album, "duration": t.duration, "format": t.format, "cover": t.artwork.is_some() })
                    })
                    .collect();
                json_answer(200, json!(found))
            }
            "cover" => self.cover(stream, nonce, ask["id"].as_str().unwrap_or_default()),
            "audio" => self.audio(stream, nonce, &ask),
            "act" => {
                let action = ask["action"].as_str().unwrap_or_default();
                let body = match &ask["body"] {
                    Value::Null => vec![],
                    body => serde_json::to_vec(body)?,
                };
                match act(action, &body, &self.player, &self.library) {
                    Ok(()) => json_answer(200, json!({})),
                    Err(e) => json_answer(400, json!({ "error": format!("{e:#}") })),
                }
            }
            _ => json_answer(404, json!({ "error": "Not found" })),
        }
    }

    /// An encrypted answer: `head`, then what `body` writes, sealed as it goes.
    fn answer(
        &self,
        stream: &TcpStream,
        nonce: [u8; remote_crypto::NONCE],
        head: Value,
        body: impl FnOnce(&mut AnswerWriter<std::io::BufWriter<&TcpStream>>) -> std::io::Result<()>,
    ) -> Result<()> {
        let mut out = stream;
        // No length: the answer ends when the connection closes (after the sealed last frame).
        write!(
            out,
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
        )?;
        let mut writer = AnswerWriter::new(
            std::io::BufWriter::with_capacity(remote_crypto::FRAME, stream),
            &self.keys,
            nonce,
            &head,
        )?;
        body(&mut writer)?;
        writer.finish()?;
        Ok(())
    }

    /// A song's cover, sent from its file a little at a time, so many phones asking at once
    /// never hold whole images in memory.
    fn cover(&self, stream: &TcpStream, nonce: [u8; remote_crypto::NONCE], id: &str) -> Result<()> {
        let file = self
            .library
            .track(id)
            .ok()
            .flatten()
            .and_then(|t| t.artwork)
            .and_then(|path| std::fs::File::open(path).ok())
            .and_then(|file| {
                let length = file.metadata().ok()?.len();
                (length <= 20 << 20).then_some((file, length))
            });
        let Some((mut file, length)) = file else {
            return self.answer(stream, nonce, json!({ "status": 404 }), |_| Ok(()));
        };
        let mut head = [0u8; 12];
        let read = file.read(&mut head)?;
        let head = head[..read].to_vec();
        let kind = if head.starts_with(&[0x89, b'P', b'N', b'G']) {
            "image/png"
        } else if head.starts_with(b"RIFF") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        self.answer(
            stream,
            nonce,
            json!({ "status": 200, "type": kind, "length": length }),
            |out| {
                out.write_all(&head)?;
                std::io::copy(&mut file.take(length - read as u64), out)?;
                Ok(())
            },
        )
    }

    /// A song's file, or part of it (`from`, `to`: bytes, both in), for Needle on a phone to
    /// play (Connect). Songs of a CUE sheet, and ones from music servers, have no file of their
    /// own to send.
    fn audio(&self, stream: &TcpStream, nonce: [u8; remote_crypto::NONCE], ask: &Value) -> Result<()> {
        let id = ask["id"].as_str().unwrap_or_default();
        let file = self
            .library
            .track(id)
            .ok()
            .flatten()
            .filter(|t| t.cue.is_none() && !t.missing && !t.path.starts_with(crate::sources::SCHEME))
            .and_then(|t| std::fs::File::open(&t.path).ok())
            .and_then(|file| Some((file.metadata().ok()?.len(), file)));
        let Some((total, mut file)) = file else {
            return self.answer(stream, nonce, json!({ "status": 404 }), |_| Ok(()));
        };
        let from = ask["from"].as_u64();
        let start = from.unwrap_or(0);
        if total == 0 || start >= total {
            return self.answer(
                stream,
                nonce,
                json!({ "status": 416, "total": total }),
                |_| Ok(()),
            );
        }
        let end = ask["to"].as_u64().unwrap_or(total - 1).min(total - 1).max(start);
        let length = end - start + 1;
        let status = if from.is_some() { 206 } else { 200 };
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(start))?;
        self.answer(
            stream,
            nonce,
            json!({ "status": status, "total": total, "from": start, "length": length }),
            |out| {
                std::io::copy(&mut file.take(length), out)?;
                Ok(())
            },
        )
    }
}

/// What the phone shows.
pub fn state(player: &Player) -> Value {
    let state = player.state();
    let current = state.current.as_ref().map(|item| {
        let t = &item.track;
        json!({ "id": t.id, "title": t.title, "artist": t.display_artist(), "album": t.album,
                "duration": t.duration, "cover": t.artwork.is_some(), "format": t.format })
    });
    let queue: Vec<Value> = state
        .queue
        .iter()
        .take(50)
        .enumerate()
        .map(|(i, item)| {
            json!({ "index": i, "id": item.track.id, "title": item.track.title,
                    "artist": item.track.display_artist(), "album": item.track.album,
                    "duration": item.track.duration, "format": item.track.format, "cover": item.track.artwork.is_some() })
        })
        .collect();
    json!({
        "playing": state.playing,
        "position": state.position,
        "volume": state.volume,
        "output": state.output,
        "repeat": match state.repeat { Repeat::Off => "off", Repeat::All => "all", Repeat::One => "one" },
        "current": current,
        "queue": queue,
        "lyrics_shift": state.lyrics_shift,
        "lyrics_timed": state.lyrics_timed,
        "sound_loading": state.sound_loading,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Body {
    seconds: f64,
    value: f32,
    index: usize,
    /// The song picked from Up next, so a queue that changed since still plays it.
    id: String,
    /// Repeat: "off", "all", or "one".
    mode: String,
    ids: Vec<String>,
}

/// Carry out what the phone asked for.
pub fn act(action: &str, body: &[u8], player: &Player, library: &Library) -> Result<()> {
    let body: Body = if body.is_empty() {
        Body::default()
    } else {
        serde_json::from_slice(body).context("The request is not valid")?
    };
    let items = |ids: &[String]| -> Result<Vec<QueueItem>> {
        Ok(library
            .tracks_by_ids(&ids.iter().take(500).cloned().collect::<Vec<_>>())?
            .into_iter()
            .filter(|t| !t.missing)
            .map(|track| QueueItem {
                track: track.into(),
                reason: "Chosen on a phone".into(),
            })
            .collect())
    };
    let command = match action {
        "toggle" => Command::Toggle,
        "next" => Command::Next,
        "previous" => Command::Previous,
        "seek" if body.seconds.is_finite() && body.seconds >= 0. => Command::Seek(body.seconds),
        "volume" if (0.0..=1.0).contains(&body.value) => Command::Volume(body.value),
        "jump" => {
            // Checked now for a clear answer, and again by the player when it jumps, in case
            // the queue changes in between.
            anyhow::ensure!(
                player.state().queue.iter().any(|q| q.track.id == body.id),
                "That song is no longer up next"
            );
            Command::JumpTo(body.id, body.index)
        }
        "play" => Command::Play(items(&body.ids)?),
        "next-up" => Command::PlayNext(items(&body.ids)?),
        "shuffle" => Command::Shuffle,
        "repeat" => Command::Repeat(match body.mode.as_str() {
            "all" => Repeat::All,
            "one" => Repeat::One,
            "off" => Repeat::Off,
            _ => anyhow::bail!("Repeat is off, all, or one"),
        }),
        "enqueue" => Command::Enqueue(items(&body.ids)?),
        _ => anyhow::bail!("Unknown action"),
    };
    player.send(command);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote_crypto::{Client, seal_request};

    fn http() -> reqwest::blocking::Client {
        crate::tls::client()
    }

    #[test]
    fn the_remote_needs_its_secret_and_controls_the_player() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let song = dir.path().join("song.flac");
        std::fs::write(&song, b"fLaC and some music").unwrap();
        library
            .upsert(&crate::model::Track {
                id: "t1".into(),
                path: song.to_string_lossy().into(),
                title: "Harbor Lights".into(),
                artist: "Mara Quinn".into(),
                duration: 200.,
                artwork: Some({
                    let cover = dir.path().join("cover.png");
                    let mut png = vec![0x89, b'P', b'N', b'G'];
                    png.extend(std::iter::repeat_n(7u8, 100_000));
                    std::fs::write(&cover, png).unwrap();
                    cover.to_string_lossy().into()
                }),
                ..Default::default()
            })
            .unwrap();
        let player = Player::new(library.clone());
        // An address from before 2.1.1 is not a secret: the remote needs a new one.
        assert!(start(player.clone(), library.clone(), new_key()).is_err());
        let secret = new_secret();
        let server = start(player.clone(), library.clone(), secret.clone()).unwrap();
        let address = server.address();
        let (path, after) = address.split_once('#').unwrap();
        assert_eq!(after, secret);
        assert!(!path.contains(&secret), "the secret is never in the part that is sent");
        let port = server.port;
        let local = format!("http://127.0.0.1:{port}/r/{}/#{secret}", server.path);
        let base = format!("http://127.0.0.1:{port}/r/{}/", server.path);
        // The page: no secret in it, the crypto inside.
        let page = http().get(&base).send().unwrap();
        assert_eq!(page.status(), 200);
        assert!(page.headers()["content-security-policy"].to_str().unwrap().contains("connect-src 'self'"));
        let page = page.text().unwrap();
        assert!(page.contains("<title>Needle</title>") && page.contains("NeedleCrypto"));
        assert!(!page.contains(&secret) && !page.contains("<!--needle-crypto-->"));
        let get = |path: &str| http().get(format!("http://127.0.0.1:{port}{path}")).send().unwrap().status().as_u16();
        assert_eq!(get("/r/wrongkeywrongkeywrong/"), 404);
        // Nothing answers in the clear any more.
        assert_eq!(get(&format!("/r/{}/api/state", server.path)), 404);
        assert_eq!(get(&format!("/r/{secret}/")), 404);

        let client = Client::new(&local, http(), http()).unwrap();
        let (status, state) = client.json(json!({ "op": "state" })).unwrap();
        assert_eq!((status, state["playing"].as_bool()), (200, Some(false)));
        // The cover comes whole, with its type.
        let (head, mut cover) = client.ask(json!({ "op": "cover", "id": "t1" })).unwrap();
        assert_eq!(head["type"], "image/png");
        let mut bytes = vec![];
        cover.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.len(), 100_004);
        assert_eq!(client.json(json!({ "op": "cover", "id": "none" })).unwrap().0, 404);
        // The song's file, whole or in part, for a phone to play.
        let (head, mut audio) = client.ask(json!({ "op": "audio", "id": "t1" })).unwrap();
        let mut bytes = vec![];
        audio.read_to_end(&mut bytes).unwrap();
        assert_eq!((head["status"].as_u64(), bytes.as_slice()), (Some(200), &b"fLaC and some music"[..]));
        let (head, mut part) = client.ask(json!({ "op": "audio", "id": "t1", "from": 5, "to": 7 })).unwrap();
        let mut bytes = vec![];
        part.read_to_end(&mut bytes).unwrap();
        assert_eq!((head["status"].as_u64(), head["total"].as_u64(), bytes.as_slice()), (Some(206), Some(19), &b"and"[..]));
        assert_eq!(client.json(json!({ "op": "audio", "id": "t1", "from": 50 })).unwrap().0, 416);
        assert_eq!(client.json(json!({ "op": "audio", "id": "none" })).unwrap().0, 404);
        let (_, found) = client.json(json!({ "op": "search", "q": "harbor lights" })).unwrap();
        assert_eq!(found[0]["title"], "Harbor Lights");
        let act = |action: &str, body: Value| client.json(json!({ "op": "act", "action": action, "body": body })).unwrap().0;
        assert_eq!(act("volume", json!({ "value": 0.3 })), 200);
        assert_eq!(act("volume", json!({ "value": 7 })), 400);
        assert_eq!(act("enqueue", json!({ "ids": ["t1"] })), 200);
        assert_eq!(act("explode", Value::Null), 400);
        assert_eq!(act("repeat", json!({ "mode": "one" })), 200);
        assert_eq!(act("repeat", json!({ "mode": "twice" })), 400);
        assert_eq!(act("shuffle", Value::Null), 200);
        // Up next is picked by song, not only by place: a song no longer there is refused.
        assert_eq!(act("jump", json!({ "index": 0, "id": "not-up-next" })), 400);
        let start = std::time::Instant::now();
        while (player.state().volume - 0.3).abs() > 1e-6 && start.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!((player.state().volume - 0.3).abs() < 1e-6);

        // A request recorded on the way and sent again does nothing.
        let keys = Keys::from_secret(&secret).unwrap();
        let post = |body: Vec<u8>| {
            http().post(format!("{base}x")).body(body).send().unwrap().status().as_u16()
        };
        let hello = {
            let (nonce, body) = seal_request(&keys, br#"{"op":"hello"}"#);
            let answer = http().post(format!("{base}x")).body(body).send().unwrap().bytes().unwrap();
            let (_, body) = remote_crypto::open_answer(&keys, nonce, &answer).unwrap();
            serde_json::from_slice::<Value>(&body).unwrap()["session"].as_str().unwrap().to_string()
        };
        let toggle = seal_request(&keys, json!({ "op": "act", "action": "volume", "body": { "value": 0.5 }, "s": hello, "c": 1 }).to_string().as_bytes()).1;
        assert_eq!(post(toggle.clone()), 200);
        assert_eq!(post(toggle.clone()), 409);
        // Changed on the way, or sealed with another secret: as if the address did not exist.
        let mut changed = toggle.clone();
        changed[40] ^= 1;
        assert_eq!(post(changed), 404);
        let other = Keys::from_secret(&new_secret()).unwrap();
        assert_eq!(post(seal_request(&other, br#"{"op":"hello"}"#).1), 404);
        // A session the remote does not know (it started again): 410, and the client says
        // hello again by itself.
        let stale = seal_request(&keys, json!({ "op": "state", "s": "gone", "c": 1 }).to_string().as_bytes()).1;
        assert_eq!(post(stale), 410);
        // Very long lines are refused.
        let long = format!("/r/{}/{}", server.path, "a".repeat(MAX_LINE * 2));
        let refused = http().get(format!("http://127.0.0.1:{port}{long}")).send().map_or(true, |r| r.status() != 200);
        assert!(refused);
        // IPv6 works too, where the computer has it.
        if let Ok(response) = http().get(format!("http://[::1]:{port}/r/{}/", server.path)).send() {
            assert_eq!(response.status(), 200);
        }
        // A new address locks the old one out at once.
        drop(server);
        assert!(client.json(json!({ "op": "state" })).is_err());
        player.shutdown();
    }

    /// The page's own script against this server, in Node (where it is installed): the same
    /// keys, sealing, frames and sessions as the Rust side. Run with NEEDLE_NODE=node.
    #[test]
    fn the_page_script_talks_to_the_remote() {
        let Ok(node) = std::env::var("NEEDLE_NODE") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        library
            .upsert(&crate::model::Track {
                id: "t1".into(),
                path: dir.path().join("a.flac").to_string_lossy().into(),
                title: "Harbor Lights".into(),
                artist: "Mara Quinn".into(),
                duration: 200.,
                ..Default::default()
            })
            .unwrap();
        let player = Player::new(library.clone());
        let secret = new_secret();
        let server = start(player.clone(), library, secret.clone()).unwrap();
        let link = format!("http://127.0.0.1:{}/r/{}/#{secret}", server.port, server.path);
        let script = dir.path().join("page.js");
        std::fs::write(&script, page_script()).unwrap();
        let test = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/remote_page.cjs");
        let out = std::process::Command::new(node)
            .arg(test)
            .arg(&script)
            .arg(&link)
            .output()
            .unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{said}");
        assert!(said.contains("PAGE OK"), "{said}");
        let start = std::time::Instant::now();
        while (player.state().volume - 0.25).abs() > 1e-6 && start.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!((player.state().volume - 0.25).abs() < 1e-6, "the page's request reached the player");
        player.shutdown();
    }

    /// The page's scripts (noble, then Needle's own), as Node runs them.
    fn page_script() -> String {
        let page = page();
        let mut scripts = String::new();
        let mut rest = page;
        while let Some(at) = rest.find("<script>") {
            let after = &rest[at + 8..];
            let end = after.find("</script>").unwrap();
            scripts.push_str(&after[..end]);
            scripts.push('\n');
            rest = &after[end..];
        }
        scripts
    }
}
