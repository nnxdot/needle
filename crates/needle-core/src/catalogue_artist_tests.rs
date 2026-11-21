//! An artist's page from a JavaScript catalogue source, end to end: its words, its wide
//! picture, the albums it appears on, each album's kind of release, a song not out yet, and all
//! its songs read from its `songs_playlist` page by page (one request a page).
use super::*;

const ARTIST_TOML: &str = r#"id = "test-artists"
name = "Test artists"
version = "1.0.0"
entry = "main.js"
permissions = ["network"]
"#;

const ARTIST_JS: &str = r#"
// A catalogue source with artist pages, for Needle's tests.
function catalogue() {
  return { name: "Test artists", capabilities: ["artist", "playlist"], stream_only: true };
}
function get(path) {
  const answer = http_request({ url: setting("base") + path });
  if (answer.status !== 200) throw new Error("The test server answered " + answer.status);
  return JSON.parse(answer.body);
}
function artist(id) { return get("/artist/" + id); }
function playlist(id, page) { return get("/playlist/" + id + "/" + page); }
function stream(id) { return { url: setting("base") + "/audio/" + id, format: "wav" }; }
"#;

fn artist_server() -> (String, Arc<Mutex<Vec<Hit>>>) {
    serve(Arc::new(move |hit: &Hit| {
        let song = |n: u32| json!({ "id": format!("s{n}"), "title": format!("Song {n}"), "artist": "Band" });
        match hit.path.as_str() {
            "/artist/r1" => Reply::json(json!({
                "id": "r1", "name": "Band",
                "banner": "https://pictures.example/r1-wide.jpg",
                "description": "A band from somewhere.",
                "songs": [song(1), { "id": "s9", "title": "Not out yet", "playable": false }],
                "albums": [
                    { "id": "a1", "title": "First", "release": "album" },
                    { "id": "a2", "title": "Second", "release": "EP" },
                ],
                "singles": [{ "id": "a3", "title": "One", "single": true }],
                "featured_on": [{ "id": "a4", "title": "Friends", "artist": "Others" }],
                "songs_playlist": { "id": "PL1", "title": "Band: songs", "owner": "Band" },
            })),
            // Three pages; a song shows twice (kept once).
            "/playlist/PL1/0" => Reply::json(json!({
                "id": "PL1", "title": "Band: songs", "songs": [song(1), song(2)], "more": true,
            })),
            "/playlist/PL1/1" => Reply::json(json!({
                "id": "PL1", "title": "Band: songs", "songs": [song(2), song(3)], "more": true,
            })),
            "/playlist/PL1/2" => Reply::json(json!({
                "id": "PL1", "title": "Band: songs", "songs": [song(4)], "more": false,
            })),
            // An artist with no songs playlist.
            "/artist/r2" => Reply::json(json!({ "id": "r2", "name": "Solo", "songs": [song(7)] })),
            _ => Reply::status(404),
        }
    }))
}

#[test]
fn an_artist_page_and_all_its_songs() {
    let (base, hits) = artist_server();
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, "test-artists", ARTIST_TOML, "main.js", ARTIST_JS);
    library
        .set_json("plugin:test-artists", &json!({ "base": base }))
        .unwrap();
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == "test-artists")
            .then_some(())
    });
    host.send(PluginEvent::Enable("test-artists".into(), true));
    wait(|| host.catalogues().into_iter().next());
    let source = catalogue::source(&host, "test-artists").unwrap();

    let page = source.artist("r1").unwrap();
    assert_eq!(page.description, "A band from somewhere.");
    assert_eq!(page.banner, "https://pictures.example/r1-wide.jpg");
    assert_eq!(page.songs_playlist.as_ref().unwrap().id, "PL1");
    let releases: Vec<&str> = page
        .albums
        .iter()
        .chain(&page.singles)
        .map(|a| a.release.as_str())
        .collect();
    assert_eq!(releases, ["album", "ep", "single"]);
    assert_eq!(page.appears_on.len(), 1);
    assert_eq!(page.appears_on[0].artist, "Others");
    // A song not out yet stays in the list, marked.
    assert!(page.songs[0].playable);
    assert!(!page.songs[1].playable);

    // All its songs: the songs playlist, page by page, each song once.
    let before = hits.lock().unwrap().len();
    let all = source.artist_songs("r1").unwrap();
    let ids: Vec<&str> = all.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["s1", "s2", "s3", "s4"]);
    let asked: Vec<String> = hits.lock().unwrap()[before..]
        .iter()
        .map(|h| h.path.clone())
        .collect();
    assert_eq!(
        asked,
        [
            "/artist/r1",
            "/playlist/PL1/0",
            "/playlist/PL1/1",
            "/playlist/PL1/2"
        ],
        "one request a page, stopping at the last"
    );
    // No songs playlist: the page's top songs.
    let solo = source.artist_songs("r2").unwrap();
    assert_eq!(solo.len(), 1);
    assert_eq!(solo[0].id, "s7");
    // An app that hands a song back without `playable` (older JSON): it plays.
    let mut older = serde_json::to_value(CatalogueSong::default()).unwrap();
    older.as_object_mut().unwrap().remove("playable");
    let old: CatalogueSong = serde_json::from_value(older).unwrap();
    assert!(old.playable);
}
