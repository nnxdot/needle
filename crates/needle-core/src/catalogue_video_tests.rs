//! Music videos from a JavaScript catalogue source, end to end: video items on search and on an
//! artist, a song list that never holds a video, `video(id)` with its sound and picture links,
//! the sound through the link path, the picture renewed, a page's own error sentence, and the
//! source's ids kept on an added row. The pretend server serves a dummy "picture" (never
//! decoded: the core does not decode pictures) and WAV sound (never played).
use super::*;
use crate::{model::Track, video};
use std::sync::atomic::{AtomicUsize, Ordering};

const VIDEO_TOML: &str = r#"id = "test-videos"
name = "Test videos"
version = "1.0.0"
entry = "main.js"
permissions = ["network"]
"#;

const VIDEO_JS: &str = r#"
// A catalogue source with music videos, for Needle's tests.
function catalogue() {
  // It does not say "video": defining video(id) is enough.
  return { name: "Test videos", capabilities: ["search", "album", "artist", "song"], stream_only: true };
}
function get(path) {
  const answer = http_request({ url: setting("base") + path });
  if (answer.status !== 200) throw new Error("The test server answered " + answer.status);
  return JSON.parse(answer.body);
}
function find(query, kinds, page) { return get("/search?kinds=" + kinds.join(",")); }
function artist(id) { return get("/artist/" + id); }
function album(id) {
  if (id === "gone") return { error: "This album is not on the service any more." };
  return get("/album/" + id);
}
function song(id) { return get("/song/" + id); }
function stream(id) { return { url: setting("base") + "/audio/" + id, format: "wav" }; }
function video(id) { return get("/video/" + id); }
"#;

struct Videos {
    base: String,
    hits: Arc<Mutex<Vec<Hit>>>,
    /// How many times the video's links were given.
    given: Arc<AtomicUsize>,
    sound: Vec<u8>,
}

fn video_server() -> Videos {
    let sound = wav(1.0);
    let given = Arc::new(AtomicUsize::new(0));
    let base: Arc<Mutex<String>> = Arc::default();
    let (data, count, at) = (sound.clone(), given.clone(), base.clone());
    let (address, hits) = serve(Arc::new(move |hit: &Hit| {
        let base = at.lock().unwrap().clone();
        let path = hit.path.as_str();
        let song = json!({ "id": "s1", "title": "Girls", "artist": "Band", "artist_id": "r1",
                           "album": "First", "album_id": "a1", "duration": 1.0, "video_id": "v1" });
        let video = json!({ "id": "v1", "title": "Girls (Official Video)", "artist": "Band",
                            "artist_id": "r1", "duration": 1.0, "type": "omv", "song_id": "s1",
                            "thumbnail": "https://pictures.example/v1-wide.jpg" });
        // A music video a source put among its songs: it must not stay there.
        let stray = json!({ "id": "v2", "title": "Live at the hall", "artist": "Band",
                            "type": "uvc", "duration": 300 });
        match path {
            p if p.starts_with("/search") => Reply::json(json!({
                "songs": [song, stray], "videos": [video], "albums": [], "artists": [], "playlists": [],
            })),
            "/artist/r1" => Reply::json(json!({
                "id": "r1", "name": "Band", "songs": [song], "albums": [], "videos": [video],
            })),
            "/video/v1" => {
                let n = count.fetch_add(1, Ordering::SeqCst);
                Reply::json(json!({
                    "id": "v1",
                    "expires_at": chrono::Utc::now().timestamp() + 3600,
                    "headers": { "X-Video": "yes" },
                    "picture": { "url": format!("{base}/picture/v1?n={n}"), "codec": "avc1.4d401f",
                                 "mime": "video/mp4", "width": 1280, "height": 720, "fps": 30,
                                 "bitrate": 900000, "size": 4096 },
                    "sound": { "url": format!("{base}/sound/v1"), "format": "wav",
                               "bitrate": 131687 },
                    "muxed": null,
                }))
            }
            p if p.starts_with("/sound/") || p.starts_with("/audio/") => Reply::audio(&data, hit),
            // Not a real video: the core never decodes the picture.
            p if p.starts_with("/picture/") => Reply {
                status: 200,
                headers: vec![("Content-Type".into(), "video/mp4".into())],
                body: vec![0u8; 4096],
                cut_after: None,
            },
            _ => Reply::status(404),
        }
    }));
    *base.lock().unwrap() = address.clone();
    Videos {
        base: address,
        hits,
        given,
        sound,
    }
}

#[test]
fn music_videos_from_a_catalogue_source() {
    let server = video_server();
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, "test-videos", VIDEO_TOML, "main.js", VIDEO_JS);
    library
        .set_json("plugin:test-videos", &json!({ "base": server.base }))
        .unwrap();
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == "test-videos")
            .then_some(())
    });
    host.send(PluginEvent::Enable("test-videos".into(), true));
    let info = wait(|| host.catalogues().into_iter().next());
    assert!(info.capabilities.video, "video(id) defined: it has videos");
    let source = catalogue::source(&host, "test-videos").unwrap();

    // Search: videos are their own group, a song list holds songs only, the pair knows itself.
    let found = source.search("girls", &Kind::ALL, 0).unwrap();
    assert!(
        server.hits.lock().unwrap()[0].path.contains("video"),
        "videos are asked for"
    );
    assert_eq!(found.songs.len(), 1);
    assert_eq!(found.songs[0].id, "s1");
    assert_eq!(found.songs[0].video_id, "v1");
    assert_eq!(found.songs[0].video_duration, 1.0);
    let ids: Vec<&str> = found.videos.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, ["v2", "v1"], "the stray video went with the videos");
    let v1 = found.videos.iter().find(|v| v.id == "v1").unwrap().clone();
    assert_eq!(v1.song_id, "s1");
    assert_eq!(v1.cover, "https://pictures.example/v1-wide.jpg");
    assert_eq!(v1.kind, "omv");

    // An artist's videos shelf.
    let artist = source.artist("r1").unwrap();
    assert_eq!(artist.videos.len(), 1);
    assert!(artist.songs.iter().all(|s| s.id != "v1"));

    // A page the source cannot show says its own sentence.
    let error = source.album("gone").unwrap_err();
    assert_eq!(
        error.to_string(),
        "This album is not on the service any more."
    );
    assert!(sources::source_error(&error).is_some());

    // video(id): its sound and its picture.
    let links = source.video("v1").unwrap();
    let picture = links.picture.clone().unwrap();
    assert_eq!((picture.width, picture.height), (1280, 720));
    assert_eq!(picture.codec, "avc1.4d401f");
    assert!(
        picture
            .headers
            .iter()
            .any(|(k, v)| k == "X-Video" && v == "yes")
    );
    assert!(links.sound.is_some());

    // The video's sound plays through the link path, whole; a video only streams.
    let track = catalogue::video_track(&v1);
    assert!(video::is_video(&track));
    assert!(sources::is_stream_only(&track));
    assert_ne!(track.id, catalogue::song_track(&found.songs[0]).id);
    let cache = dir.path().join("cache");
    let plain = |_: &str, _: &str| -> anyhow::Result<String> { anyhow::bail!("not a server song") };
    let links: Arc<sources::LinkResolver> = {
        let host = host.clone();
        Arc::new(move |source, id, failed| catalogue::resolve(&host, source, id, failed))
    };
    let samples =
        decoded_samples(sources::open_with_links(&track, &cache, &plain, Some(&links)).unwrap());
    assert_eq!(samples, (server.sound.len() - 44) / 2);
    assert!(
        server
            .hits
            .lock()
            .unwrap()
            .iter()
            .any(|h| h.path == "/sound/v1"),
        "the video's own sound"
    );
    // Its sound part's bitrate (bits per second) is the kbps beside the format while it plays.
    assert_eq!(sources::link_bitrate(&track.id), Some(132));
    assert_eq!(crate::audio::playing_bitrate(&track, false), Some(132));

    // The picture is handed over (in an app that shows pictures), and renewed: on expiry, and
    // after a refusal; a fresh link refused at once two times in a row is the end, in plain
    // words.
    video::set_picture_gap_for_tests(std::time::Duration::from_millis(100));
    let _shape = video::shape_lock();
    video::set_shape(video::Shape::None);
    assert!(
        video::picture_for(&track).is_none(),
        "no video part: no picture"
    );
    video::set_shape(video::Shape::Apart);
    let first = video::picture_for(&track).unwrap();
    let expired = video::fresh_picture(&*source, &track, false).unwrap();
    assert_ne!(expired.url, first.url, "a fresh link");
    let after_refusal = video::fresh_picture(&*source, &track, true).unwrap();
    assert_ne!(after_refusal.url, expired.url);
    assert_eq!(video::picture_for(&track).unwrap().url, after_refusal.url);
    // That fresh link refused at once too: two in a row, the end.
    let again = video::fresh_picture(&*source, &track, true).unwrap_err();
    assert!(again.to_string().contains("sound plays on"), "{again}");
    let given = server.given.load(Ordering::SeqCst);
    video::set_shape(video::Shape::None);

    // A song added from the source keeps its artist, album and video ids.
    let added = catalogue::add_to_library(&library, &found.songs[..1]).unwrap();
    let row: Track = library.track(&added[0]).unwrap().unwrap();
    let ids = row.catalogue.unwrap();
    assert_eq!(
        (
            ids.artist_id.as_str(),
            ids.album_id.as_str(),
            ids.video_id.as_str()
        ),
        ("r1", "a1", "v1")
    );
    assert!(given >= 3);
}
