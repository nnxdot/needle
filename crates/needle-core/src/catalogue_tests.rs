//! End-to-end tests of catalogue sources, JavaScript plugins, the request budget, and plugins
//! from a link: a tiny JavaScript catalogue source talks to a pretend catalogue server on this
//! computer (songs are short generated WAV data, never played aloud). No real network.
use crate::{
    catalogue::{self, CatalogueSong, Kind},
    database::Library,
    plugin_link,
    plugins::{HostAction, PluginEvent, PluginHost},
    sources,
};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// One request the pretend server got.
#[derive(Clone, Debug, Default)]
struct Hit {
    path: String,
    headers: Vec<(String, String)>,
    /// What a POST sent.
    body: String,
}

impl Hit {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// What the pretend server answers.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Send only this much of the body, then close (a dropped connection).
    cut_after: Option<usize>,
}

impl Reply {
    fn json(value: Value) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: value.to_string().into_bytes(),
            cut_after: None,
        }
    }
    fn bytes(bytes: Vec<u8>) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".into(), "application/octet-stream".into())],
            body: bytes,
            cut_after: None,
        }
    }
    fn status(status: u16) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "text/plain".into())],
            body: b"no".to_vec(),
            cut_after: None,
        }
    }
    /// Audio, or the part a `Range` header asks for (`bytes=a-` or `bytes=a-b`).
    fn audio(data: &[u8], hit: &Hit) -> Self {
        let mut reply = Self {
            status: 200,
            headers: vec![("Content-Type".into(), "audio/wav".into())],
            body: data.to_vec(),
            cut_after: None,
        };
        if let Some(start) = range_start(hit) {
            let start = start.min(data.len());
            let end = hit
                .header("range")
                .and_then(|r| r.split('-').nth(1))
                .and_then(|e| e.trim().parse::<usize>().ok())
                .map_or(data.len(), |e| (e + 1).min(data.len()));
            reply.status = 206;
            reply.body = data[start..end].to_vec();
            reply.headers.push((
                "Content-Range".into(),
                format!("bytes {start}-{}/{}", end - 1, data.len()),
            ));
        }
        reply
    }
}

/// Where a `Range` header starts.
fn range_start(hit: &Hit) -> Option<usize> {
    hit.header("range")
        .and_then(|r| r.strip_prefix("bytes="))
        .and_then(|r| r.split('-').next())
        .and_then(|r| r.trim().parse::<usize>().ok())
}

type Handler = Arc<dyn Fn(&Hit) -> Reply + Send + Sync>;

/// A pretend web server on this computer: it records every request and answers with
/// `handler`. Returns its address (`http://127.0.0.1:<port>`) and the record.
fn serve(handler: Handler) -> (String, Arc<Mutex<Vec<Hit>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits: Arc<Mutex<Vec<Hit>>> = Arc::default();
    let record = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (handler, record) = (handler.clone(), record.clone());
            std::thread::spawn(move || answer(stream, &handler, &record));
        }
    });
    (base, hits)
}

fn answer(mut stream: TcpStream, handler: &Handler, record: &Mutex<Vec<Hit>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut head = vec![];
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        match stream.read(&mut byte) {
            Ok(1) => head.push(byte[0]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let mut lines = text.lines();
    let path = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let mut hit = Hit {
        path,
        headers,
        body: String::new(),
    };
    // A body (a POST) is read and kept.
    if let Some(length) = hit
        .header("content-length")
        .and_then(|l| l.parse::<usize>().ok())
    {
        let mut body = vec![0; length];
        let _ = stream.read_exact(&mut body);
        hit.body = String::from_utf8_lossy(&body).to_string();
    }
    record.lock().unwrap().push(hit.clone());
    let reply = handler(&hit);
    let mut out = format!(
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.body.len()
    );
    for (key, value) in &reply.headers {
        out += &format!("{key}: {value}\r\n");
    }
    out += "\r\n";
    let _ = stream.write_all(out.as_bytes());
    let body = match reply.cut_after {
        Some(cut) => &reply.body[..cut.min(reply.body.len())],
        None => &reply.body[..],
    };
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// A short song: a quiet tone as 16-bit WAV, never played.
fn wav(seconds: f32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 22_050,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut out, spec).unwrap();
    for i in 0..(22_050.0 * seconds) as usize {
        let sample = ((i as f32 * 0.05).sin() * 1000.0) as i16;
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
    out.into_inner()
}

fn wait<T>(what: impl Fn() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = what() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The test catalogue source: JavaScript, talking to the pretend server at `setting("base")`.
const CATALOGUE_TOML: &str = r#"id = "test-catalogue"
name = "Test catalogue"
version = "1.0.0"
entry = "main.js"
permissions = ["network"]
mark = "M2 2h12v12H2z"
"#;

const CATALOGUE_JS: &str = r#"
// A catalogue source for Needle's tests. It asks the pretend server with http_request.
function catalogue() {
  return {
    name: "Test catalogue",
    capabilities: ["search", "album", "song"],
    stream_only: true,
    sign_in: "none",
  };
}

function get(path) {
  const answer = http_request({ url: setting("base") + path, headers: { "X-Test": "yes" } });
  if (answer.status !== 200) throw new Error("The test server answered " + answer.status);
  return JSON.parse(answer.body);
}

function find(query, kinds, page) {
  return get("/search?q=" + url_encode(query) + "&kinds=" + kinds.join(","));
}

const album = (id) => get("/album/" + id);

function song(id) {
  return get("/song/" + id);
}

let failed = [];
function stream_failed(id, status) {
  failed.push(id + ":" + status);
  cache_set("failed", failed, 600);
}

function stream(id) {
  const link = get("/link/" + id);
  if (link.outside) return { outside: link.outside, id: id };
  return { url: link.url, expires_at: link.expires_at, format: "wav", headers: { "X-Song": id } };
}
"#;

/// The pretend catalogue server: search, an album, links that expire or die, and audio.
struct Catalogue1 {
    base: String,
    hits: Arc<Mutex<Vec<Hit>>>,
    song: Vec<u8>,
}

fn catalogue_server() -> Catalogue1 {
    let song = wav(3.0);
    let data = song.clone();
    let link_calls: Arc<Mutex<std::collections::HashMap<String, usize>>> = Arc::default();
    let base: Arc<Mutex<String>> = Arc::default();
    let base_inside = base.clone();
    let (address, hits) = serve(Arc::new(move |hit: &Hit| {
        let base = base_inside.lock().unwrap().clone();
        let now = chrono::Utc::now().timestamp();
        let path = hit.path.as_str();
        let song_json = |id: &str, title: &str| {
            json!({ "id": id, "title": title, "artist": "Tester", "album": "Tests",
                    "album_id": "a1", "duration": 3, "format": "wav", "track": 1 })
        };
        if path.starts_with("/search") {
            return Reply::json(json!({
                "songs": [song_json("s1", "First"), song_json("s2", "Second")],
                "albums": [{ "id": "a1", "title": "Tests", "artist": "Tester", "count": 2 }],
                "artists": [{ "id": "r1", "name": "Tester" }],
                "more": false,
            }));
        }
        if path == "/album/a1" {
            return Reply::json(json!({
                "id": "a1", "title": "Tests", "artist": "Tester",
                "songs": [song_json("s1", "First"), song_json("s2", "Second")],
            }));
        }
        if let Some(id) = path.strip_prefix("/song/") {
            return Reply::json(song_json(id, "One song"));
        }
        if let Some(id) = path.strip_prefix("/link/") {
            let mut calls = link_calls.lock().unwrap();
            let n = calls.entry(id.to_string()).or_default();
            *n += 1;
            let first = *n == 1;
            return Reply::json(match (id, first) {
                // Past its end at once: Needle must ask again before using it.
                ("s1", true) => {
                    json!({ "url": format!("{base}/audio/s1?token=old"), "expires_at": now - 10 })
                }
                // Works for a while, then the server stops it (403).
                ("s2", true) => {
                    json!({ "url": format!("{base}/audio/s2?token=dying"), "expires_at": now + 3600 })
                }
                // Always dies: the second failure is shown.
                ("s4", _) => {
                    json!({ "url": format!("{base}/audio/s4?token=dead"), "expires_at": now + 3600 })
                }
                ("s3", _) => json!({ "outside": "test-player" }),
                (id, _) => {
                    json!({ "url": format!("{base}/audio/{id}?token=fresh"), "expires_at": now + 3600 })
                }
            });
        }
        if let Some(rest) = path.strip_prefix("/audio/") {
            let token = rest.split("token=").nth(1).unwrap_or_default();
            return match token {
                "fresh" => Reply::audio(&data, hit),
                // The first answer stops part way; asked again, it is refused.
                "dying" if range_start(hit).unwrap_or(0) == 0 => Reply {
                    cut_after: Some(64 * 1024),
                    ..Reply::audio(&data, hit)
                },
                _ => Reply::status(403),
            };
        }
        Reply::status(404)
    }));
    *base.lock().unwrap() = address.clone();
    Catalogue1 {
        base: address,
        hits,
        song,
    }
}

fn install_plugin(library: &Library, id: &str, toml: &str, file: &str, script: &str) {
    let dir = library.directory.join("plugins").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.toml"), toml).unwrap();
    std::fs::write(dir.join(file), script).unwrap();
}

fn start(library: &Library) -> (PluginHost, Arc<Mutex<Vec<String>>>) {
    let said: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = said.clone();
    let host = PluginHost::start(library.clone(), Default::default(), move |action| {
        if let HostAction::Notify(text) = action {
            sink.lock().unwrap().push(text);
        }
    });
    (host, said)
}

fn decoded_samples(source: Box<dyn rodio::Source + Send>) -> usize {
    source.count()
}

#[test]
fn a_javascript_catalogue_source_searches_streams_and_stays_stream_only() {
    let server = catalogue_server();
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(
        &library,
        "test-catalogue",
        CATALOGUE_TOML,
        "main.js",
        CATALOGUE_JS,
    );
    library
        .set_json("plugin:test-catalogue", &json!({ "base": server.base }))
        .unwrap();
    let (host, _) = start(&library);
    // Off until turned on, as every plugin: nothing ran.
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == "test-catalogue")
            .then_some(())
    });
    assert!(host.catalogues().is_empty());
    assert!(server.hits.lock().unwrap().is_empty());
    host.send(PluginEvent::Enable("test-catalogue".into(), true));
    let info = wait(|| host.catalogues().into_iter().next());
    assert_eq!(info.name, "Test catalogue");
    assert!(info.stream_only && info.capabilities.search && !info.capabilities.home);

    // Search, one group per source.
    let found = catalogue::search_all(&host, "first song", &Kind::ALL, 0);
    assert_eq!(found.len(), 1);
    let results = found[0].results.as_ref().unwrap();
    assert_eq!(results.songs.len(), 2);
    assert_eq!(results.albums[0].id, "a1");
    // Every item says where it is from, with the plugin's mark.
    let origin = &results.songs[0].source;
    assert_eq!(
        (
            origin.id.as_str(),
            origin.name.as_str(),
            origin.mark.as_deref(),
            origin.kind
        ),
        (
            "test-catalogue",
            "Test catalogue",
            Some("M2 2h12v12H2z"),
            catalogue::SourceKind::Catalogue
        )
    );
    assert!(results.albums.iter().all(|a| a.source == *origin));
    assert!(results.artists.iter().all(|a| a.source == *origin));
    let asked = server.hits.lock().unwrap()[0].clone();
    assert!(asked.path.contains("q=first%20song"), "{asked:?}");
    assert!(asked.path.contains("kinds=song,album,artist,playlist"));
    assert_eq!(
        asked.header("x-test"),
        Some("yes"),
        "the plugin's headers went"
    );

    // An album page; what it did not say it can do is refused.
    let source = catalogue::source(&host, "test-catalogue").unwrap();
    let album = source.album("a1").unwrap();
    assert_eq!(
        (album.album.title.as_str(), album.songs.len()),
        ("Tests", 2)
    );
    assert!(
        source
            .home()
            .unwrap_err()
            .to_string()
            .contains("cannot do that")
    );
    assert_eq!(source.song("s9").unwrap().title, "One song");

    // Add to library: rows as a music server's songs, ids from <source>:<id>.
    let ids = catalogue::add_to_library(&library, &results.songs).unwrap();
    let track = library.track(&ids[0]).unwrap().unwrap();
    assert_eq!(track.source(), Some(("test-catalogue", "s1".to_string())));
    // The added row says where it is from too (as the queue and the playing song do).
    assert_eq!(catalogue::source_of(&track).as_ref(), Some(origin));
    let file = crate::model::Track {
        path: "C:/Music/x.flac".into(),
        ..Default::default()
    };
    assert_eq!(catalogue::source_of(&file), None);
    // A playlist that lives on a server holds only that server's songs.
    library
        .upsert(&crate::model::Track {
            id: "file-1".into(),
            path: "C:/Music/x.flac".into(),
            title: "A file".into(),
            ..Default::default()
        })
        .unwrap();
    let on_server = crate::model::Playlist {
        id: "srv-1".into(),
        name: "Road trip".into(),
        server: Some(crate::model::ServerPlaylist {
            plugin: "subsonic".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let refused = catalogue::may_add_to_playlist(&library, &on_server, &ids[..1])
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("Road trip") && refused.contains("Make a Needle playlist"),
        "{refused}"
    );
    assert!(catalogue::may_add_to_playlist(&library, &on_server, &["file-1".to_string()]).is_err());
    let own = crate::model::Playlist {
        name: "Mine".into(),
        ..Default::default()
    };
    assert!(
        catalogue::may_add_to_playlist(&library, &own, &ids).is_ok(),
        "Needle playlists mix"
    );
    library.rate(&ids[0], 4).unwrap();
    catalogue::add_to_library(&library, &results.songs[..1]).unwrap();
    assert_eq!(
        library.track(&ids[0]).unwrap().unwrap().rating,
        4,
        "added again: kept"
    );

    // Stream-only: no Keep, no Save, no export, each in plain words.
    assert!(sources::is_stream_only(&track));
    let kept = sources::keep(&track).unwrap_err().to_string();
    assert!(
        kept.contains("can only be streamed") && kept.contains("kept"),
        "{kept}"
    );
    let saved = sources::save_to(&track, dir.path())
        .unwrap_err()
        .to_string();
    assert!(saved.contains("saved as a file"), "{saved}");
    assert!(sources::may_export(&track).is_err());
    let local = crate::model::Track {
        path: "C:/song.flac".into(),
        ..Default::default()
    };
    assert!(sources::may_export(&local).is_ok());

    let cache = dir.path().join("cache");
    let plain = |_: &str, _: &str| -> anyhow::Result<String> { anyhow::bail!("not a server song") };
    let links: Arc<sources::LinkResolver> = {
        let host = host.clone();
        Arc::new(move |source, id, failed| catalogue::resolve(&host, source, id, failed))
    };
    let song_samples = (server.song.len() - 44) / 2;

    // A link already past its end: the source is asked again before it is used.
    let first = catalogue::song_track(&results.songs[0]);
    let samples =
        decoded_samples(sources::open_with_links(&first, &cache, &plain, Some(&links)).unwrap());
    assert_eq!(samples, song_samples);
    let audio: Vec<Hit> = server
        .hits
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.path.starts_with("/audio/s1"))
        .cloned()
        .collect();
    assert!(
        audio.iter().all(|h| h.path.ends_with("token=fresh")),
        "{audio:?}"
    );
    assert!(
        audio.iter().all(|h| h.header("x-song") == Some("s1")),
        "the link's headers went"
    );

    // A link that stops working while playing (403): asked again once, and the song goes on
    // from the same place.
    let second = catalogue::song_track(&results.songs[1]);
    let samples =
        decoded_samples(sources::open_with_links(&second, &cache, &plain, Some(&links)).unwrap());
    assert_eq!(samples, song_samples, "the whole song, without a gap");
    let audio: Vec<Hit> = server
        .hits
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.path.starts_with("/audio/s2"))
        .cloned()
        .collect();
    let fresh = audio
        .iter()
        .find(|h| h.path.ends_with("token=fresh"))
        .expect("a new link was used");
    let from = range_start(fresh).expect("asked from where it stopped");
    // The first part came whole; the next part, from the dying link, was refused.
    assert!(from >= sources::CHUNK as usize, "went on from {from}");
    let told = wait(|| {
        crate::plugin_net::cache_get(
            &library.directory.join("plugins/test-catalogue"),
            "failed",
            chrono::Utc::now().timestamp(),
        )
    });
    assert_eq!(
        told,
        json!(["s2:403"]),
        "the plugin was told the link failed"
    );

    // A link that stays refused: a fresh link for the refusal, and one more; two fresh links
    // refused at once in a row are the end (DESIGN part 18), and the failure is shown.
    let dead = CatalogueSong {
        source: origin.clone(),
        id: "s4".into(),
        title: "Dead".into(),
        format: "wav".into(),
        ..Default::default()
    };
    let error =
        sources::open_with_links(&catalogue::song_track(&dead), &cache, &plain, Some(&links))
            .err()
            .expect("a dead link fails")
            .to_string();
    assert!(error.contains("403"), "{error}");
    let tries = server
        .hits
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.path == "/link/s4")
        .count();
    assert_eq!(tries, 3, "two fresh links, not again and again");

    // A song only an outside player can play: a clear result, no decoding.
    let outside = CatalogueSong {
        source: origin.clone(),
        id: "s3".into(),
        title: "Elsewhere".into(),
        ..Default::default()
    };
    let error = sources::open_with_links(
        &catalogue::song_track(&outside),
        &cache,
        &plain,
        Some(&links),
    )
    .err()
    .expect("not played here");
    let needs = sources::outside_player(&error).expect("an outside song");
    assert_eq!(
        (needs.player.as_str(), needs.id.as_str()),
        ("test-player", "s3")
    );
    assert!(error.to_string().contains("needs an outside player"));

    // Turned off: the source is gone, and its songs stay stream-only.
    host.send(PluginEvent::Enable("test-catalogue".into(), false));
    wait(|| host.catalogues().is_empty().then_some(()));
    assert!(sources::is_stream_only(&track));
    assert!(catalogue::source(&host, "test-catalogue").is_none());
    host.send(PluginEvent::Shutdown);
}

#[test]
fn the_request_budget_and_limits_hold_inside_the_host() {
    let (base, hits) = serve(Arc::new(|_: &Hit| Reply::bytes(b"pong".to_vec())));
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    // A Rhai plugin: http_request counts against the budget, as in JavaScript.
    install_plugin(
        &library,
        "test-budget",
        "id = \"test-budget\"\nname = \"Test budget\"\npermissions = [\"network\"]\n",
        "main.rhai",
        r#"
fn commands() { [ #{ id: "burst", title: "Burst", scope: "global" }, #{ id: "old", title: "Old", scope: "global" } ] }
fn run(command, ids) {
    let base = setting("base");
    if command == "burst" {
        for i in 0..61 { http_request(#{ url: base + "/ping" }); }
    } else {
        // Today's http_get of a plugin that is not a catalogue source keeps its old way.
        notify("old " + http_get(base + "/ping"));
    }
}
"#,
    );
    // A JavaScript plugin that runs into each limit.
    install_plugin(
        &library,
        "test-limits",
        "id = \"test-limits\"\nname = \"Test limits\"\nentry = \"main.js\"\n",
        "main.js",
        r#"
function commands() {
  return ["spin", "grow", "deep", "hello"].map(id => ({ id, title: id, scope: "global" }));
}
function deep(n) { return deep(n + 1) + 1; }
function run(command, ids) {
  if (command === "spin") for (;;) {}
  if (command === "grow") { const a = []; for (;;) a.push(new Array(100000).fill(1)); }
  if (command === "deep") deep(0);
  notify("still here");
}
"#,
    );
    library
        .set_json("plugin:test-budget", &json!({ "base": base }))
        .unwrap();
    let (host, said) = start(&library);
    host.send(PluginEvent::Enable("test-budget".into(), true));
    host.send(PluginEvent::Enable("test-limits".into(), true));
    wait(|| (host.commands().len() == 6).then_some(()));
    let run = |plugin: &str, command: &str| {
        host.send(PluginEvent::Run {
            plugin: plugin.into(),
            command: command.into(),
            track_ids: vec![],
        })
    };
    run("test-budget", "burst");
    let refused = wait(|| {
        said.lock()
            .unwrap()
            .iter()
            .find(|t| t.contains("too many"))
            .cloned()
    });
    assert!(
        refused.contains("too many requests to") && refused.contains("in a minute"),
        "{refused}"
    );
    assert_eq!(
        hits.lock().unwrap().len(),
        60,
        "the 61st request was never sent"
    );
    run("test-budget", "old");
    wait(|| {
        said.lock()
            .unwrap()
            .iter()
            .any(|t| t == "Test budget: old pong")
            .then_some(())
    });

    let started = Instant::now();
    for command in ["spin", "grow", "deep", "hello"] {
        run("test-limits", command);
    }
    let messages = wait(|| {
        let said = said.lock().unwrap();
        let mine: Vec<String> = said
            .iter()
            .filter(|t| t.starts_with("Test limits"))
            .cloned()
            .collect();
        (mine.len() == 4).then_some(mine)
    });
    assert!(messages[0].contains("more than 5 seconds"), "{messages:?}");
    assert!(messages[1].contains("more than 64 MB"), "{messages:?}");
    assert!(messages[2].contains("too deeply"), "{messages:?}");
    assert_eq!(
        messages[3], "Test limits: still here",
        "the host stays healthy"
    );
    assert!(started.elapsed() < Duration::from_secs(15));
    host.send(PluginEvent::Shutdown);
}

/// The files of a plugin offered from a link, and its list file.
fn link_files(
    version: &str,
    permissions: &str,
    script: &str,
    bad_hash: bool,
) -> Vec<(String, Vec<u8>)> {
    use sha2::{Digest, Sha256};
    let toml = format!(
        "id = \"linked\"\nname = \"Linked plugin\"\nversion = \"{version}\"\nentry = \"main.js\"\npermissions = [{permissions}]\n"
    );
    let hash = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let script_hash = if bad_hash {
        hash(b"something else")
    } else {
        hash(script.as_bytes())
    };
    let list = json!({
        "needle_plugin": 1,
        "id": "linked",
        "name": "Linked plugin",
        "version": version,
        "description": "Comes from a link",
        "author": "Tests",
        "permissions": serde_json::from_str::<Value>(&format!("[{permissions}]")).unwrap(),
        "files": [
            { "path": "plugin.toml", "sha256": hash(toml.as_bytes()) },
            { "path": "main.js", "url": "files/main.js", "sha256": script_hash },
        ],
    });
    vec![
        ("/list.json".into(), list.to_string().into_bytes()),
        ("/plugin.toml".into(), toml.into_bytes()),
        ("/files/main.js".into(), script.as_bytes().to_vec()),
    ]
}

#[test]
fn repository_indexes_are_passive_and_direct_links_keep_their_identity() {
    use plugin_link::repositories as repos;
    let files = link_files("1.0.0", "\"network\"", "function a() {}", false);
    let mut index = json!({
        "needle_repository":1, "name":"Samples",
        "plugins":[{"id":"linked","name":"Linked","url":"list.json","version":"1.0.0"},
                   {"id":"another","name":"Another","url":"other.json","version":"2"}]
    });
    let active = Arc::new(Mutex::new(index.clone()));
    let served = active.clone();
    let (base, hits) = serve(Arc::new(move |hit: &Hit| {
        if hit.path.starts_with("/repo") {
            return Reply::bytes(served.lock().unwrap().to_string().into_bytes());
        }
        match files.iter().find(|(path, _)| *path == hit.path) {
            Some((_, bytes)) => Reply::bytes(bytes.clone()),
            None => Reply::status(404),
        }
    }));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let one = format!("{base}/repo1");
    let two = format!("{base}/repo2");
    for url in [&one, &two] {
        assert!(repos::open(root, url, None, false).unwrap().is_none());
    }
    assert_eq!(hits.lock().unwrap().len(), 2);
    let saved = repos::list(root);
    assert_eq!(saved.len(), 2);
    let entry = &saved[0].plugins[0];
    assert_eq!(entry.url, format!("{base}/list.json"));
    assert!(entry.installed.is_none());
    assert!(repos::open(root, &entry.url, Some("wrong"), false).is_err());
    assert!(repos::open(root, &one, Some("linked"), false).is_err());
    assert!(repos::open(root, &entry.url, None, true).is_err());
    let offer = repos::open(root, &entry.url, Some(&entry.id), false)
        .unwrap()
        .unwrap();
    assert!(offer.needs_yes && !offer.verified);
    assert_eq!(offer.permission_texts, ["Use the internet"]);
    assert!(!root.join("linked").exists());
    plugin_link::install(root, &offer.token).unwrap();
    std::fs::write(root.join("linked/preferences"), "keep").unwrap();
    let direct = repos::open(root, &entry.url, None, false).unwrap().unwrap();
    assert_eq!(direct.installed_version.as_deref(), Some("1.0.0"));
    plugin_link::forget(&direct.token);
    index["plugins"][0]["url"] = json!("file:///bad");
    *active.lock().unwrap() = index.clone();
    assert!(repos::open(root, &one, None, true).is_err());
    assert_eq!(repos::list(root)[1].plugins[0].url, entry.url);
    index["plugins"][0]["url"] = json!("list.json");
    index["plugins"][1]["id"] = json!("linked");
    *active.lock().unwrap() = index.clone();
    assert!(repos::open(root, &one, None, true).is_err());
    index["plugins"][1]["id"] = json!("new");
    *active.lock().unwrap() = index;
    repos::open(root, &one, None, true).unwrap();
    assert_eq!(repos::list(root)[1].plugins[1].id, "new");
    repos::remove(root, &two).unwrap();
    repos::remove(root, &one).unwrap();
    assert_eq!(repos::list(root).len(), 1);
    assert_eq!(
        std::fs::read_to_string(root.join("linked/preferences")).unwrap(),
        "keep"
    );
    assert!(repos::uninstall(root, "../linked", &entry.url).is_err());
    assert!(repos::uninstall(root, "linked", &one).is_err());
    repos::uninstall(root, "linked", &entry.url).unwrap();
    assert!(repos::list(root).is_empty());
}

#[test]
fn a_plugin_from_a_link_is_shown_installed_after_a_yes_and_updated() {
    type Served = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
    let files: Served = Arc::new(Mutex::new(link_files(
        "1.0.0",
        "\"network\"",
        "function a() {}",
        false,
    )));
    let served = files.clone();
    let (base, _) = serve(Arc::new(move |hit: &Hit| {
        match served
            .lock()
            .unwrap()
            .iter()
            .find(|(path, _)| *path == hit.path)
        {
            Some((_, bytes)) => Reply::bytes(bytes.clone()),
            None => Reply::status(404),
        }
    }));
    let link = format!("{base}/list.json");
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let folder = library.directory.join("plugins");
    std::fs::create_dir_all(&folder).unwrap();

    // Looking writes nothing; the offer says what it is and what it may do.
    let offer = plugin_link::look(&folder, &link).unwrap();
    assert_eq!(
        (
            offer.name.as_str(),
            offer.version.as_str(),
            offer.from.as_str()
        ),
        ("Linked plugin", "1.0.0", "127.0.0.1")
    );
    assert_eq!(offer.permission_texts, ["Use the internet"]);
    assert!(offer.needs_yes && !offer.secure && offer.installed_version.is_none());
    assert!(!offer.verified, "a link on another host than Needle's");
    assert!(!folder.join("linked").exists(), "nothing before the yes");
    // No: nothing is installed.
    plugin_link::forget(&offer.token);
    assert!(plugin_link::install(&folder, &offer.token).is_err());

    // A wrong hash is refused, and nothing is written.
    *files.lock().unwrap() = link_files("1.0.0", "\"network\"", "function a() {}", true);
    let error = plugin_link::look(&folder, &link).unwrap_err().to_string();
    assert!(error.contains("SHA-256 is different"), "{error}");
    assert!(!folder.join("linked").exists());

    // Yes: installed, and turned off.
    *files.lock().unwrap() = link_files("1.0.0", "\"network\"", "function a() {}", false);
    let offer = plugin_link::look(&folder, &link).unwrap();
    assert_eq!(
        plugin_link::install(&folder, &offer.token).unwrap(),
        "linked"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("linked/main.js")).unwrap(),
        "function a() {}"
    );
    let (host, _) = start(&library);
    let linked = wait(|| {
        host.plugins()
            .into_iter()
            .find(|p| p.manifest.id == "linked")
    });
    assert!(!linked.enabled && linked.error.is_none(), "{linked:?}");
    assert!(!linked.verified);
    host.send(PluginEvent::Shutdown);

    // At most once a day: a check right away looks at nothing.
    let now = chrono::Utc::now().timestamp();
    *files.lock().unwrap() = link_files("1.1.0", "\"network\"", "function b() {}", false);
    {
        let mut files = files.lock().unwrap();
        let list = &mut files.iter_mut().find(|(p, _)| p == "/list.json").unwrap().1;
        let mut body: serde_json::Value = serde_json::from_slice(list).unwrap();
        body["release_notes"] = serde_json::json!("Less waiting.\nBetter search.");
        *list = serde_json::to_vec(&body).unwrap();
    }
    assert!(plugin_link::update_history(&folder, "linked").is_empty());
    let updates = plugin_link::check_updates(&folder, false, now);
    assert!(updates.applied.is_empty() && updates.waiting.is_empty());
    // A day later (or "Update now"), a version that may do nothing more is installed.
    let updates = plugin_link::check_updates(&folder, false, now + plugin_link::CHECK_EVERY + 1);
    assert_eq!(
        updates.applied,
        [("Linked plugin".to_string(), "1.1.0".to_string())]
    );
    let history = plugin_link::update_history(&folder, "linked");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].previous, "1.0.0");
    assert_eq!(history[0].version, "1.1.0");
    assert_eq!(history[0].notes, "Less waiting. Better search.");
    // Reinstalling the same files must not invent another version change.
    let same = plugin_link::look(&folder, &link).unwrap();
    plugin_link::install(&folder, &same.token).unwrap();
    assert_eq!(plugin_link::update_history(&folder, "linked"), history);
    assert_eq!(
        std::fs::read_to_string(folder.join("linked/main.js")).unwrap(),
        "function b() {}"
    );

    // A version that may do more waits for a yes.
    *files.lock().unwrap() =
        link_files("1.2.0", "\"network\", \"files\"", "function c() {}", false);
    let updates = plugin_link::check_updates(&folder, true, now);
    assert!(updates.applied.is_empty());
    let waiting = &updates.waiting[0];
    assert!(waiting.needs_yes);
    assert_eq!(waiting.new_permissions, ["Use files in its own folder"]);
    assert_eq!(waiting.installed_version.as_deref(), Some("1.1.0"));
    assert_eq!(plugin_link::waiting_updates().len(), 1);
    assert_eq!(
        std::fs::read_to_string(folder.join("linked/main.js")).unwrap(),
        "function b() {}",
        "not before the yes"
    );
    let repeated = plugin_link::check_updates(&folder, true, now);
    assert_eq!(repeated.waiting[0].token, waiting.token);
    *files.lock().unwrap() = link_files(
        "1.2.0",
        "\"network\", \"files\"",
        "function revised() {}",
        false,
    );
    let replacement = plugin_link::check_updates(&folder, true, now);
    assert_eq!(plugin_link::update_history(&folder, "linked"), history);
    assert!(plugin_link::install(&folder, &waiting.token).is_err());
    plugin_link::install(&folder, &replacement.waiting[0].token).unwrap();
    let history = plugin_link::update_history(&folder, "linked");
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].version, "1.2.0");
    assert!(history[0].notes.is_empty());
    assert_eq!(
        std::fs::read_to_string(folder.join("linked/main.js")).unwrap(),
        "function revised() {}"
    );
    assert!(plugin_link::waiting_updates().is_empty());

    // A plugin that comes with Needle cannot come from a link.
    let bundled = link_files("9.0.0", "", "x", false)
        .into_iter()
        .map(|(path, bytes)| {
            let text = String::from_utf8(bytes)
                .unwrap()
                .replace("linked", "skip-intros");
            (path, text.into_bytes())
        })
        .collect();
    *files.lock().unwrap() = bundled;
    let error = plugin_link::look(&folder, &link).unwrap_err().to_string();
    assert!(error.contains("comes with Needle"), "{error}");
}

#[path = "catalogue_video_tests.rs"]
mod video_tests;

#[path = "catalogue_artist_tests.rs"]
mod artist_tests;

#[path = "catalogue_signin_tests.rs"]
mod signin_tests;

#[path = "catalogue_account_tests.rs"]
mod account_tests;

#[path = "catalogue_burst_tests.rs"]
mod burst_tests;

#[path = "catalogue_page_tests.rs"]
mod page_tests;

/// The listener's call (a search typed, a song pressed) goes before background calls that wait
/// (pair lookups, links ahead): it waits only for the one under way, not for every slow call
/// before it; and the facts say so.
#[test]
fn a_listeners_call_does_not_wait_behind_background_ones() {
    const TOML: &str = r#"id = "test-lane"
name = "Test lane"
version = "1.0.0"
entry = "main.js"
permissions = ["network"]
"#;
    const JS: &str = r#"
function catalogue() {
  return { name: "Test lane", capabilities: ["search", "song"], stream_only: true, sign_in: "none" };
}
function find(query, kinds, page) {
  const until = Date.now() + 400;
  while (Date.now() < until) {}
  return { songs: [] };
}
function song(id) {
  return { id: id, title: "Song", artist: "Band", video_id: "v1" };
}
"#;
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, "test-lane", TOML, "main.js", JS);
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == "test-lane")
            .then_some(())
    });
    host.send(PluginEvent::Enable("test-lane".into(), true));
    wait(|| {
        let info = host
            .plugins()
            .into_iter()
            .find(|p| p.manifest.id == "test-lane")?;
        assert!(info.error.is_none(), "{:?}", info.error);
        (!host.catalogues().is_empty()).then_some(())
    });
    // Five slow calls: two seconds of work in the plugin's line.
    let slow: Vec<_> = (0..5)
        .map(|_| {
            let host = host.clone();
            std::thread::spawn(move || {
                crate::plugin_calls::as_why(crate::plugin_calls::Why::Pair, || {
                    host.catalogue_call("test-lane", "find", vec!["x".into(), json!([]), 0.into()])
                })
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(100));
    let began = Instant::now();
    let answer = host
        .catalogue_call("test-lane", "song", vec!["s1".into()])
        .unwrap();
    let waited = began.elapsed();
    // The facts, read at once (other tests' calls fill the last 40 too).
    let facts = crate::plugin_calls::facts_text();
    let song = facts
        .lines()
        .rev()
        .find(|l| l.contains(" song ") && l.contains("listener"))
        .unwrap_or_else(|| panic!("{facts}"));
    assert!(song.contains(" ok"), "{song}");
    assert_eq!(answer["video_id"], "v1");
    assert!(waited < Duration::from_millis(1200), "waited {waited:?}");
    for call in slow {
        call.join().unwrap().unwrap();
    }
}
