//! Connect: Needle on a computer, over the phone remote's address (its QR code in the
//! computer's Settings). The phone can control it, search it, play its songs here (streamed
//! over the home network), and move what plays from one to the other.
use crate::{Needle, NeedleError, Result};
use needle_core::{
    audio::{Command, QueueItem},
    model::Track,
    sources,
};
use needle_core::remote_crypto::Client;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// The plugin name streamed computer songs go by (`source://needle-pc/<id>`).
pub(crate) const PC: &str = "needle-pc";

/// The computer's remote, while connected: the client that encrypts every request (made
/// from its address, with the secret after the `#`, as the QR code gives it).
static REMOTE: Mutex<Option<Arc<Client>>> = Mutex::new(None);

#[derive(Clone, uniffi::Record)]
pub struct PcSong {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub format: String,
    /// Where to load its cover from, when it has one.
    pub cover: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct PcState {
    pub playing: bool,
    pub position: f64,
    pub volume: f32,
    /// "off", "all", or "one".
    pub repeat: String,
    pub current: Option<PcSong>,
    pub up_next: Vec<PcSong>,
    /// The lyrics' clock of the computer's playing item (see `Playback::lyrics_shift` and
    /// `lyrics_timed`): 0 and true from a computer that does not say.
    #[uniffi(default = 0.0)]
    pub lyrics_shift: f64,
    #[uniffi(default = true)]
    pub lyrics_timed: bool,
    /// The computer's playing item's sound is being downloaded now (see
    /// `Playback::sound_loading`): false from a computer that does not say.
    #[uniffi(default = false)]
    pub sound_loading: bool,
}

fn http() -> Result<reqwest::blocking::Client> {
    needle_core::tls::client_builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| NeedleError::Failed(format!("{e}")))
}

/// For songs and covers through the proxy: a limit on connecting only, so a long song over
/// slow Wi-Fi is not cut off (the player notices a stall itself).
fn stream_http() -> Result<reqwest::blocking::Client> {
    needle_core::tls::client_builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(None)
        .build()
        .map_err(|e| NeedleError::Failed(format!("{e}")))
}

fn pc() -> Result<Arc<Client>> {
    REMOTE
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| NeedleError::Failed("Connect to Needle on your computer first".into()))
}

fn song(v: &Value) -> PcSong {
    let id = v["id"].as_str().unwrap_or_default().to_string();
    PcSong {
        // Covers come encrypted: the app loads them through this phone's own small proxy.
        cover: (v["cover"].as_bool() != Some(false))
            .then(|| proxy::link("cover", &id).ok())
            .flatten(),
        title: v["title"].as_str().unwrap_or_default().into(),
        artist: v["artist"].as_str().unwrap_or_default().into(),
        album: v["album"].as_str().unwrap_or_default().into(),
        duration: v["duration"].as_f64().unwrap_or_default(),
        format: v["format"].as_str().unwrap_or_default().into(),
        id,
    }
}

fn failed(error: anyhow::Error) -> NeedleError {
    NeedleError::Failed(format!("Your computer did not answer: {error:#}"))
}

/// Asks the computer, for a JSON answer.
fn ask(question: Value) -> Result<Value> {
    let (status, body) = pc()?.json(question).map_err(failed)?;
    if status == 200 {
        Ok(body)
    } else {
        Err(NeedleError::Failed(
            body["error"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("Your computer answered {status}")),
        ))
    }
}

/// A computer song as a track this phone can play: streamed from the computer.
pub(crate) fn streamed(song: &PcSong) -> Track {
    Track {
        id: sources::track_id(PC, &song.id),
        path: sources::path_for(PC, &song.id),
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        duration: song.duration,
        format: song.format.clone(),
        ..Default::default()
    }
}

/// The link to stream one of the computer's songs: through this phone's own proxy, which
/// asks the computer for it encrypted (see [`proxy`]).
pub(crate) fn stream_link(id: &str) -> anyhow::Result<String> {
    if REMOTE.lock().unwrap().is_none() {
        anyhow::bail!("Not connected to Needle on your computer");
    }
    proxy::link("audio", id)
}

impl Needle {
    fn pc_post(&self, action: &str, body: Value) -> Result<()> {
        ask(json!({ "op": "act", "action": action, "body": body })).map(|_| ())
    }
}

#[uniffi::export]
impl Needle {
    /// Connects to Needle on a computer with its phone remote address (from the QR code in
    /// its Settings › Remote). Returns the song it plays, if any.
    pub fn connect_pc(&self, link: String) -> Result<Option<String>> {
        let mut link = link.trim().to_string();
        if !link.starts_with("http://") && !link.starts_with("https://") {
            link = format!("http://{link}");
        }
        if !link.contains("/r/") {
            return Err(NeedleError::Failed(
                "That is not a Needle remote address. Scan the QR code in your computer's Settings › Phone remote."
                    .into(),
            ));
        }
        let client = Client::new(&link, http()?, stream_http()?)
            .map_err(|e| NeedleError::Failed(format!("{e:#}")))?;
        let (status, state) = client.json(json!({ "op": "state" })).map_err(|e| {
            NeedleError::Failed(format!(
                "Needle on your computer did not answer ({e:#}). Check that the phone remote is on and both are on the same network."
            ))
        })?;
        if status != 200 {
            return Err(NeedleError::Failed(format!(
                "Needle on your computer answered {status}"
            )));
        }
        *REMOTE.lock().unwrap() = Some(Arc::new(client));
        self.library.set_json("android.pc", &Some(link)).ok();
        Ok(state["current"]["title"].as_str().map(str::to_string))
    }

    /// Connects again to the computer used last time; `false` when there was none or it
    /// did not answer.
    pub fn reconnect_pc(&self) -> bool {
        let saved: Option<Option<String>> = self.library.get_json("android.pc").ok().flatten();
        match saved.flatten() {
            Some(link) => self.connect_pc(link).is_ok(),
            None => false,
        }
    }

    pub fn disconnect_pc(&self) {
        *REMOTE.lock().unwrap() = None;
        let _ = self.library.set_json("android.pc", &None::<String>);
    }

    pub fn pc_connected(&self) -> bool {
        REMOTE.lock().unwrap().is_some()
    }

    /// What Needle on the computer plays.
    pub fn pc_state(&self) -> Result<PcState> {
        let v = ask(json!({ "op": "state" }))?;
        Ok(PcState {
            playing: v["playing"].as_bool().unwrap_or(false),
            position: v["position"].as_f64().unwrap_or(0.),
            volume: v["volume"].as_f64().unwrap_or(1.) as f32,
            repeat: v["repeat"].as_str().unwrap_or("off").into(),
            current: v["current"].is_object().then(|| song(&v["current"])),
            up_next: v["queue"]
                .as_array()
                .map(|q| q.iter().map(song).collect())
                .unwrap_or_default(),
            lyrics_shift: v["lyrics_shift"].as_f64().unwrap_or(0.),
            lyrics_timed: v["lyrics_timed"].as_bool().unwrap_or(true),
            sound_loading: v["sound_loading"].as_bool().unwrap_or(false),
        })
    }

    /// "toggle", "next", "previous", or "shuffle" on the computer.
    pub fn pc_do(&self, action: String) -> Result<()> {
        self.pc_post(&action, json!({}))
    }

    pub fn pc_seek(&self, seconds: f64) -> Result<()> {
        self.pc_post("seek", json!({ "seconds": seconds }))
    }

    /// "off", "all", or "one".
    pub fn pc_repeat(&self, mode: String) -> Result<()> {
        self.pc_post("repeat", json!({ "mode": mode }))
    }

    /// Plays the song `index` places into what is up next on the computer (`id` makes sure
    /// the list has not changed meanwhile).
    pub fn pc_jump(&self, index: u32, id: String) -> Result<()> {
        self.pc_post("jump", json!({ "index": index, "id": id }))
    }

    /// Adds the computer's songs `ids` to the end of what is up next there.
    pub fn pc_enqueue(&self, ids: Vec<String>) -> Result<()> {
        self.pc_post("enqueue", json!({ "ids": ids }))
    }

    /// Puts the computer's songs `ids` next in line there.
    pub fn pc_play_next(&self, ids: Vec<String>) -> Result<()> {
        self.pc_post("next-up", json!({ "ids": ids }))
    }

    pub fn pc_volume(&self, value: f32) -> Result<()> {
        self.pc_post("volume", json!({ "value": value.clamp(0., 1.) }))
    }

    /// Plays the computer's songs `ids` on the computer.
    pub fn pc_play(&self, ids: Vec<String>) -> Result<()> {
        self.pc_post("play", json!({ "ids": ids }))
    }

    pub fn pc_search(&self, query: String) -> Result<Vec<PcSong>> {
        let found = ask(json!({ "op": "search", "q": query }))?;
        Ok(found
            .as_array()
            .map(|list| list.iter().map(song).collect())
            .unwrap_or_default())
    }

    /// Plays the computer's songs here, streamed over the network, from `start`.
    pub fn play_from_pc(&self, songs: Vec<PcSong>, start: u32, at: f64) {
        let items: Vec<QueueItem> = songs
            .iter()
            .map(|s| QueueItem {
                track: streamed(s),
                reason: "From your computer".into(),
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let start = (start as usize).min(items.len() - 1);
        self.player.send(Command::PlayAt(items, start));
        if at > 1. {
            self.player.send(Command::Seek(at));
        }
    }

    /// Moves what the computer plays to this phone: the same song and place, and what is up
    /// next; the computer pauses.
    pub fn move_from_pc(&self) -> Result<bool> {
        let state = self.pc_state()?;
        let Some(current) = state.current.clone() else {
            return Ok(false);
        };
        let mut songs = vec![current];
        songs.extend(state.up_next);
        if state.playing {
            self.pc_do("toggle".into())?;
        }
        self.play_from_pc(songs, 0, state.position);
        Ok(true)
    }

    /// Moves what this phone plays to the computer: the computer finds the same songs in its
    /// library (by title and artist), plays them from the same place, and the phone pauses.
    pub fn move_to_pc(&self) -> Result<u32> {
        let state = self.player.state();
        let Some(current) = state.current.clone() else {
            return Ok(0);
        };
        let mut wanted: Vec<Track> = vec![current.track.clone()];
        wanted.extend(state.queue.iter().take(40).map(|q| q.track.clone()));
        let mut ids = vec![];
        for (index, track) in wanted.iter().enumerate() {
            // A song streamed from the computer is already one of its own.
            if let Some((PC, id)) = sources::parse_path(&track.path) {
                ids.push(id);
                continue;
            }
            let found = self.pc_search(handoff_query(track))?;
            if let Some(same) = found.iter().find(|s| {
                s.title.eq_ignore_ascii_case(&track.title)
                    && s.artist.eq_ignore_ascii_case(track.display_artist())
            }) {
                ids.push(same.id.clone());
            } else if index == 0 {
                return Err(NeedleError::Failed(
                    "Your computer does not have this song".into(),
                ));
            }
        }
        if ids.is_empty() {
            return Err(NeedleError::Failed(
                "Your computer does not have this song".into(),
            ));
        }
        self.pc_play(ids.clone())?;
        if state.position > 1. {
            // The computer opens the song first; then it can move to the place.
            std::thread::sleep(Duration::from_millis(700));
            let _ = self.pc_seek(state.position);
        }
        if state.playing {
            self.player.send(Command::Toggle);
        }
        Ok(ids.len() as u32)
    }
}

fn handoff_query(track: &Track) -> String {
    format!(
        "title = {} and artist = {}",
        needle_core::query::quote(&track.title),
        needle_core::query::quote(track.display_artist())
    )
}

/// This phone's own small server for the computer's songs and covers, on 127.0.0.1 only: the
/// player and the app's picture loader ask it with plain links, and it asks the computer
/// encrypted. Its links hold a random token, so another app on the phone cannot use it.
mod proxy {
    use super::REMOTE;
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        sync::OnceLock,
        time::Duration,
    };

    struct Proxy {
        port: u16,
        token: String,
    }

    fn proxy() -> anyhow::Result<&'static Proxy> {
        static PROXY: OnceLock<Result<Proxy, String>> = OnceLock::new();
        PROXY
            .get_or_init(|| start().map_err(|e| format!("{e:#}")))
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// The link for a computer song's `kind` ("audio" or "cover").
    pub(super) fn link(kind: &str, id: &str) -> anyhow::Result<String> {
        let proxy = proxy()?;
        Ok(format!(
            "http://127.0.0.1:{}/{}/{kind}/{}",
            proxy.port,
            proxy.token,
            encode(id)
        ))
    }

    fn start() -> anyhow::Result<Proxy> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let token = needle_core::remote_crypto::new_secret();
        let prefix = format!("/{token}/");
        std::thread::Builder::new()
            .name("needle-pc-proxy".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    let prefix = prefix.clone();
                    std::thread::spawn(move || {
                        let _ = serve(stream, &prefix);
                    });
                }
            })?;
        Ok(Proxy { port, token })
    }

    fn plain(mut stream: &TcpStream, status: &str) -> anyhow::Result<()> {
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )?;
        Ok(())
    }

    /// `bytes=a-b` or `bytes=a-`.
    fn range(value: &str) -> Option<(u64, Option<u64>)> {
        let (from, to) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
        Some((from.trim().parse().ok()?, to.trim().parse().ok()))
    }

    fn serve(stream: TcpStream, prefix: &str) -> anyhow::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        (&mut reader).take(8192).read_line(&mut line)?;
        let path = line.split_whitespace().nth(1).unwrap_or_default().to_string();
        let mut asked = None;
        for _ in 0..64 {
            let mut header = String::new();
            (&mut reader).take(8192).read_line(&mut header)?;
            if header.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.trim().eq_ignore_ascii_case("range")
            {
                asked = range(value);
            }
        }
        let Some((kind, id)) = path.strip_prefix(prefix).and_then(|rest| rest.split_once('/'))
        else {
            return plain(&stream, "404 Not Found");
        };
        if kind != "audio" && kind != "cover" {
            return plain(&stream, "404 Not Found");
        }
        let Some(pc) = REMOTE.lock().unwrap().clone() else {
            return plain(&stream, "404 Not Found");
        };
        let mut ask = json!({ "op": kind, "id": decode(id) });
        if let Some((from, to)) = asked.filter(|_| kind == "audio") {
            ask["from"] = from.into();
            if let Some(to) = to {
                ask["to"] = to.into();
            }
        }
        let Ok((head, mut body)) = pc.ask_stream(ask) else {
            return plain(&stream, "502 Bad Gateway");
        };
        let total = head["total"].as_u64().unwrap_or(0);
        let status = match head["status"].as_u64() {
            Some(200) => "200 OK",
            Some(206) => "206 Partial Content",
            Some(416) => {
                let mut out = &stream;
                write!(
                    out,
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )?;
                return Ok(());
            }
            _ => return plain(&stream, "404 Not Found"),
        };
        let mut header = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
            head["type"].as_str().unwrap_or("application/octet-stream")
        );
        if let Some(length) = head["length"].as_u64() {
            header.push_str(&format!("Content-Length: {length}\r\n"));
            if status.starts_with("206") {
                let from = head["from"].as_u64().unwrap_or(0);
                header.push_str(&format!(
                    "Content-Range: bytes {from}-{}/{total}\r\n",
                    from + length.max(1) - 1
                ));
            }
        }
        if kind == "audio" {
            header.push_str("Accept-Ranges: bytes\r\n");
        }
        header.push_str("\r\n");
        let mut out = &stream;
        out.write_all(header.as_bytes())?;
        // A change on the way stops the copy (the answer does not open): the player asks
        // again, never plays changed bytes.
        std::io::copy(&mut body, &mut out)?;
        Ok(())
    }

    fn encode(id: &str) -> String {
        id.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                b => format!("%{b:02X}"),
            })
            .collect()
    }

    fn decode(text: &str) -> String {
        let bytes = text.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%'
                && let Some(b) = text
                    .get(i + 1..i + 3)
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                out.push(b);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[cfg(test)]
    #[test]
    fn ids_and_ranges_go_through_whole() {
        assert_eq!(decode(&encode("a b/é%")), "a b/é%");
        assert_eq!(range("bytes=10-"), Some((10, None)));
        assert_eq!(range("bytes=10-19"), Some((10, Some(19))));
        assert_eq!(range("items=1-2"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use needle_core::{audio::Player, database::Library, remote};

    /// The phone finds, controls, and streams from Needle on a computer through its remote.
    #[test]
    fn the_phone_connects_to_a_computer() {
        let computer = tempfile::tempdir().unwrap();
        let library = Library::open(computer.path()).unwrap();
        let song = computer.path().join("harbor.flac");
        std::fs::write(&song, b"fLaC the music itself").unwrap();
        library
            .upsert(&Track {
                id: "t1".into(),
                path: song.to_string_lossy().into(),
                title: "Harbor Lights".into(),
                artist: "Mara Quinn".into(),
                duration: 200.,
                format: "FLAC".into(),
                ..Default::default()
            })
            .unwrap();
        let player = Player::new(library.clone());
        let secret = remote::new_secret();
        let server = remote::start(player.clone(), library, secret.clone()).unwrap();
        // As the QR code gives it, the secret after the "#".
        let address = server.address();
        let link = format!(
            "127.0.0.1:{}/r/{}",
            server.port,
            address.split_once("/r/").unwrap().1
        );

        let phone = tempfile::tempdir().unwrap();
        let needle = Needle::new(phone.path().to_string_lossy().into()).unwrap();
        assert!(
            needle
                .connect_pc("192.168.1.5:47380/nothing".into())
                .is_err()
        );
        // Without its secret (an address from before 2.1.1), it is refused with a clear line.
        let without = link.split_once('#').unwrap().0.to_string();
        let refused = needle.connect_pc(without).unwrap_err().to_string();
        assert!(refused.contains("QR code"), "{refused}");
        needle.connect_pc(link).unwrap();
        assert!(needle.pc_connected());
        let state = needle.pc_state().unwrap();
        assert!(!state.playing);
        let found = needle.pc_search("harbor".into()).unwrap();
        assert_eq!(found[0].title, "Harbor Lights");
        assert_eq!(found[0].format, "FLAC");
        assert_eq!(streamed(&found[0]).format, "FLAC");
        let track = streamed(&found[0]);
        assert_eq!(needle.pc_search(handoff_query(&track)).unwrap()[0].id, "t1");
        // A computer song streams through this phone's own proxy: whole, or a part of it.
        let url = stream_link("t1").unwrap();
        assert!(url.starts_with("http://127.0.0.1:"));
        let http = needle_core::tls::client();
        let bytes = http.get(&url).send().unwrap().bytes().unwrap();
        assert_eq!(&bytes[..], b"fLaC the music itself");
        let part = http.get(&url).header("Range", "bytes=5-7").send().unwrap();
        assert_eq!(part.status(), 206);
        assert_eq!(part.headers()["content-range"], "bytes 5-7/21");
        assert_eq!(&part.bytes().unwrap()[..], b"the");
        let rest = http.get(&url).header("Range", "bytes=9-").send().unwrap();
        assert_eq!(&rest.bytes().unwrap()[..], b"music itself");
        // The proxy's token guards it.
        let guessed = url.replacen("/audio/", "/x/", 1);
        assert_eq!(http.get(guessed).send().unwrap().status(), 404);
        let port = url.split(':').nth(2).unwrap().split('/').next().unwrap();
        let no_token = format!("http://127.0.0.1:{port}/audio/t1");
        assert_eq!(http.get(no_token).send().unwrap().status(), 404);
        needle.pc_volume(0.4).unwrap();
        let start = std::time::Instant::now();
        while (player.state().volume - 0.4).abs() > 1e-6 && start.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!((player.state().volume - 0.4).abs() < 1e-6);
        needle.disconnect_pc();
        assert!(!needle.pc_connected());
        player.shutdown();
        needle.shutdown();
    }
}
