//! A sign-in stays under a service's limits: a made-up account of 30 playlists of 200 songs
//! (pages of 100), the playlists listed at once and their songs read one at a time; the
//! listener's reads first; background work within its half of the minute; a rest kept and
//! honoured by every caller. Pretend service on this computer, made-up cookies.
use super::*;
use crate::web_sign_in;
use std::sync::atomic::{AtomicBool, Ordering};

const JS: &str = r#"
function account() { return secret("cookies"); }
function catalogue() {
  return {
    name: "Pretend Burst",
    capabilities: ["home", "song", "library", "playlist", "playlists"],
    stream_only: true,
    sign_in: "web",
    signed_in: !!account(),
    web_sign_in: { start_url: "https://accounts.example.com/", done_url: "https://127.0.0.1/", cookie_site: "https://127.0.0.1" },
  };
}
function sign_in(fields) { set_secret("cookies", fields.cookies); }
function sign_out() { delete_secret("cookies"); }
function get(path) {
  const a = http_request({ url: setting("base") + path, headers: account() ? { Cookie: account() } : {} });
  return JSON.parse(a.body);
}
function library(page, kinds) { return get("/library?page=" + page + "&kinds=" + (kinds || []).join(",")); }
function playlist(id, page) { return get("/playlist?id=" + id + "&page=" + page); }
function home() { return get("/home"); }
function song(id) { return { id: id, title: "Song " + id, artist: "Band" }; }
"#;

fn toml(id: &str) -> String {
    format!(
        "id = \"{id}\"\nname = \"Pretend Burst\"\nversion = \"1.0.0\"\nentry = \"main.js\"\npermissions = [\"network\"]\nweb_sign_in = \"https://127.0.0.1\"\n"
    )
}

/// The pretend service: 30 playlists of 200 songs; `rest` makes the next playlist page a
/// "try again in 1 s".
fn service(rest: Arc<AtomicBool>) -> (String, Arc<Mutex<Vec<Hit>>>) {
    let base_cell: Arc<Mutex<String>> = Arc::default();
    let base_for = base_cell.clone();
    let (base, hits) = serve(Arc::new(move |hit: &Hit| {
        let base = base_for.lock().unwrap().clone();
        let route = hit.path.split('?').next().unwrap_or_default().to_string();
        let q = |key: &str| {
            hit.path
                .split_once('?')
                .map(|(_, q)| q)
                .unwrap_or_default()
                .split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
                .unwrap_or_default()
                .to_string()
        };
        match route.as_str() {
            "/library" => Reply::json(json!({
                "playlists": (0..30).map(|n| json!({
                    "id": format!("PL{n}"), "title": format!("List {n}"), "count": 200,
                    "can": ["rename", "delete", "add", "remove", "reorder"],
                })).collect::<Vec<_>>(),
                "more": false,
            })),
            "/playlist" if rest.swap(false, Ordering::SeqCst) => {
                Reply::json(json!({ "error": "Slow down", "retry_after": 1 }))
            }
            "/playlist" => {
                let (id, page) = (q("id"), q("page").parse::<usize>().unwrap_or(0));
                Reply::json(json!({
                    "playlist": { "id": id, "title": "List", "can": ["rename", "delete", "add", "remove", "reorder"] },
                    "songs": (0..100).map(|i| {
                        let n = page * 100 + i;
                        // Covers on the first few rows only: the line is tested, not the network.
                        let cover = if n < 3 { format!("{base}/cover/{id}-{n}.jpg") } else { String::new() };
                        json!({ "id": format!("{id}-s{n}"), "title": format!("Song {n}"), "artist": "Band",
                                "set_video_id": format!("{id}-e{n}"), "cover": cover })
                    }).collect::<Vec<_>>(),
                    "more": page == 0,
                }))
            }
            "/home" => Reply::json(json!([{ "title": "Mix", "songs": [] }])),
            _ if route.starts_with("/cover/") => Reply::bytes(vec![0xff; 100]),
            _ => Reply::status(404),
        }
    }));
    *base_cell.lock().unwrap() = base.clone();
    (base, hits)
}

fn count(hits: &Mutex<Vec<Hit>>, route: &str) -> usize {
    hits.lock()
        .unwrap()
        .iter()
        .filter(|h| {
            h.path.split('?').next() == Some(route)
                || (route == "/cover/" && h.path.starts_with("/cover/"))
        })
        .count()
}

fn signed_in_host(
    id: &str,
    base: &str,
) -> (
    tempfile::TempDir,
    Library,
    PluginHost,
    Arc<Mutex<Vec<String>>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, id, &toml(id), "main.js", JS);
    library
        .set_json(&format!("plugin:{id}"), &json!({ "base": base }))
        .unwrap();
    let (host, said) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == id)
            .then_some(())
    });
    host.send(PluginEvent::Enable(id.into(), true));
    wait(|| web_sign_in::account(id).web_sign_in.is_some().then_some(()));
    host.send(PluginEvent::SourceSignIn {
        plugin: id.into(),
        fields: [(
            web_sign_in::COOKIES.to_string(),
            "SAPISID=FAKEburst000111".to_string(),
        )]
        .into(),
    });
    (dir, library, host, said)
}

fn account_playlists(library: &Library, id: &str) -> Vec<crate::model::Playlist> {
    library
        .playlists()
        .unwrap()
        .into_iter()
        .filter(|p| p.server.as_ref().is_some_and(|s| s.plugin == id))
        .collect()
}

fn waiting(p: &crate::model::Playlist) -> bool {
    p.server.as_ref().is_some_and(|s| s.songs_waiting)
}

/// The sign-in lists the playlists (one request, playlists only) and shows them at once, songs
/// waiting; the listener's playlist is read first and at once; the background reads stay in
/// their half of the minute, so the listener's own calls always go; covers come a few at a time;
/// a sign-out stops the reading.
#[test]
fn a_sign_in_lists_first_and_reads_the_songs_one_playlist_at_a_time() {
    const ID: &str = "burst-list";
    let (base, hits) = service(Arc::new(AtomicBool::new(false)));
    let (_dir, library, host, said) = signed_in_host(ID, &base);
    let all = wait(|| {
        let all = account_playlists(&library, ID);
        (all.len() == 30).then_some(all)
    });
    // At once: names and counts, no songs read for most of them yet.
    let library_hits: Vec<String> = hits
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.path.starts_with("/library"))
        .map(|h| h.path.clone())
        .collect();
    assert_eq!(library_hits.len(), 1, "{library_hits:?}");
    assert!(
        library_hits[0].contains("kinds=playlists"),
        "{library_hits:?}"
    );
    let still: Vec<_> = all.iter().filter(|p| waiting(p)).collect();
    assert!(still.len() >= 28, "listed first: {} wait", still.len());
    let one = still[0].server.as_ref().unwrap();
    assert_eq!(one.listed_count, 200);
    assert!(one.name.starts_with("List "), "the list's name");
    // A waiting playlist cannot change yet.
    let mut edited = still[0].clone();
    edited.name = "Mine".into();
    let refused = library.save_playlist(&edited).unwrap_err().to_string();
    assert!(refused.contains("still loading its songs"), "{refused}");

    // The listener opens one: read now, first, all its songs.
    let asked = crate::server_playlists::playlist_id(ID, "PL29");
    host.read_playlist_now(&library, &asked).unwrap();
    let opened = library.playlist_by_id(&asked).unwrap().unwrap();
    assert!(!waiting(&opened));
    assert_eq!(opened.track_ids.len(), 200);
    // Reading it again asks nothing about it.
    let its = |hits: &Mutex<Vec<Hit>>| {
        hits.lock()
            .unwrap()
            .iter()
            .filter(|h| h.path.starts_with("/playlist?id=PL29&"))
            .count()
    };
    let before = its(&hits);
    host.read_playlist_now(&library, &asked).unwrap();
    assert_eq!(its(&hits), before);

    // The background stops at its half of the minute (30 requests); the listener's own still go.
    wait(|| {
        crate::logfile::tapped()
            .iter()
            .any(|l| l.contains(ID) || l.contains("too many requests to Pretend Burst"))
            .then_some(())
    });
    std::thread::sleep(Duration::from_millis(800));
    let background = count(&hits, "/playlist");
    assert!(
        background <= 2 + 30 + 2,
        "{background} playlist pages in the first minute"
    );
    let shelves = host.catalogue_call(ID, "home", vec![]).unwrap();
    assert_eq!(shelves[0]["title"], "Mix", "the listener's Home goes");
    let other = account_playlists(&library, ID)
        .into_iter()
        .find(waiting)
        .expect("some still wait");
    host.read_playlist_now(&library, &other.id).unwrap();
    assert!(
        !said.lock().unwrap().iter().any(|s| s.contains("too many")),
        "{:?}",
        said.lock().unwrap()
    );

    // Covers: through the line, the listener's playlist's first.
    let first: Vec<String> = hits
        .lock()
        .unwrap()
        .iter()
        .filter(|h| h.path.starts_with("/cover/"))
        .map(|h| h.path.clone())
        .collect();
    assert!(first.len() <= 90, "{} covers", first.len());
    wait(|| {
        hits.lock()
            .unwrap()
            .iter()
            .any(|h| h.path.starts_with("/cover/PL29-"))
            .then_some(())
    });

    // The facts tell the sync: 30 listed, and the reads since.
    let facts = crate::plugin_calls::facts_text();
    assert!(
        facts.contains("Account playlists: the last sync"),
        "{facts}"
    );
    // A sign-out stops the reading at once.
    host.send(PluginEvent::SourceSignOut(ID.into()));
    wait(|| (!web_sign_in::account(ID).signed_in).then_some(()));
    let after = count(&hits, "/playlist");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(
        count(&hits, "/playlist"),
        after,
        "no reading after the sign-out"
    );
}

/// A source that asks Needle to wait is not asked by anyone until the rest ends: the reader
/// waits and goes on, a page gives the plain line at once, a listener's read too; the playlist
/// is never taken as refused.
#[test]
fn a_rest_is_kept_and_every_caller_waits() {
    const ID: &str = "burst-rest";
    let rest = Arc::new(AtomicBool::new(true));
    let (base, hits) = service(rest.clone());
    let (_dir, library, host, _) = signed_in_host(ID, &base);
    wait(|| crate::sources::resting(ID).map(|_| ()));
    let homes = count(&hits, "/home");
    // Through the catalogue (as the apps ask) and the host's own call (a like, a new
    // playlist): the line, and no request.
    let line = crate::catalogue::source(&host, ID)
        .unwrap()
        .home()
        .unwrap_err()
        .to_string();
    assert!(
        line.starts_with("Pretend Burst asked Needle to wait: Slow down. Try again in"),
        "{line}"
    );
    let direct = host
        .catalogue_call(ID, "home", vec![])
        .unwrap_err()
        .to_string();
    assert!(direct.contains("asked Needle to wait"), "{direct}");
    assert_eq!(count(&hits, "/home"), homes, "not asked while it rests");
    let waiting_one = wait(|| account_playlists(&library, ID).into_iter().find(waiting));
    let refused = host
        .read_playlist_now(&library, &waiting_one.id)
        .unwrap_err()
        .to_string();
    assert!(refused.contains("asked Needle to wait"), "{refused}");
    // After the rest: the listener's read goes, the background reads on, none is refused, none
    // kept as a copy.
    wait(|| crate::sources::resting(ID).is_none().then_some(()));
    let pages = count(&hits, "/playlist");
    host.read_playlist_now(&library, &waiting_one.id).unwrap();
    assert!(!waiting(
        &library.playlist_by_id(&waiting_one.id).unwrap().unwrap()
    ));
    wait(|| (count(&hits, "/playlist") > pages + 2).then_some(()));
    assert!(
        !library
            .playlists()
            .unwrap()
            .iter()
            .any(|p| p.name.contains("Needle copy")),
        "a rest is no refusal"
    );
    host.send(PluginEvent::SourceSignOut(ID.into()));
}

/// A playlist page is one list in the playlist's order, songs and videos, with how many items
/// cannot play.
#[test]
fn a_playlist_page_is_one_list_in_its_order() {
    let source = catalogue::ItemSource::plain("burst-page");
    let page = catalogue::parse_playlist(
        &source,
        &json!({
            "id": "PL", "title": "Mixed",
            "songs": [
                { "id": "s1", "title": "One" },
                { "id": "v1", "title": "Two (Official Video)", "type": "omv" },
                { "id": "s2", "title": "Three" },
                { "id": "u1", "title": "Upload", "type": "ugc" },
            ],
            "more": false,
            "unavailable": 2,
        }),
    )
    .unwrap();
    let order: Vec<String> = page
        .rows
        .iter()
        .map(|r| match r {
            catalogue::PlaylistRow::Song(s) => format!("song {}", s.id),
            catalogue::PlaylistRow::Video(v) => format!("video {}", v.id),
        })
        .collect();
    assert_eq!(order, ["song s1", "video v1", "song s2", "video u1"]);
    assert_eq!(page.unavailable, 2);
    assert_eq!(page.songs.len(), 2);
    assert_eq!(page.videos.len(), 2);
}

/// A small pretend account: 3 playlists of 5 songs. Its listing fails while `fail` is above 0
/// (each failure counts down), lists none while `empty`, and takes `slow` ms.
struct Small {
    fail: std::sync::atomic::AtomicUsize,
    empty: AtomicBool,
    slow: std::sync::atomic::AtomicU64,
}

fn small_service(state: Arc<Small>) -> (String, Arc<Mutex<Vec<Hit>>>) {
    serve(Arc::new(move |hit: &Hit| {
        let route = hit.path.split('?').next().unwrap_or_default().to_string();
        match route.as_str() {
            "/library" => {
                std::thread::sleep(Duration::from_millis(state.slow.load(Ordering::SeqCst)));
                // Fails while `fail` is above 0, one less each time.
                if state.fail.load(Ordering::SeqCst) > 0 {
                    state.fail.fetch_sub(1, Ordering::SeqCst);
                    return Reply::status(503);
                }
                let count = if state.empty.swap(false, Ordering::SeqCst) {
                    0
                } else {
                    3
                };
                Reply::json(json!({
                    "playlists": (0..count).map(|n| json!({
                        "id": format!("PL{n}"), "title": format!("List {n}"), "count": 5,
                        "can": ["rename", "delete", "add", "remove", "reorder"],
                    })).collect::<Vec<_>>(),
                    "more": false,
                }))
            }
            "/playlist" => {
                let id = hit
                    .path
                    .split("id=")
                    .nth(1)
                    .unwrap_or_default()
                    .split('&')
                    .next()
                    .unwrap_or_default()
                    .to_string();
                Reply::json(json!({
                    "playlist": { "id": id, "title": "List", "can": ["rename", "delete", "add", "remove", "reorder"] },
                    "songs": (0..5).map(|n| json!({ "id": format!("{id}-s{n}"), "title": format!("Song {n}"),
                        "artist": "Band", "set_video_id": format!("{id}-e{n}") })).collect::<Vec<_>>(),
                    "more": false,
                }))
            }
            "/home" => Reply::json(json!([{ "title": "Mix", "songs": [] }])),
            _ => Reply::status(404),
        }
    }))
}

fn small() -> Arc<Small> {
    Arc::new(Small {
        fail: Default::default(),
        empty: AtomicBool::new(false),
        slow: Default::default(),
    })
}

fn status(library: &Library, id: &str) -> String {
    crate::account_sync::status_line(
        library,
        id,
        crate::plugins::playlists_syncing(id),
        chrono::Utc::now().timestamp(),
    )
}

/// A listing that fails is tried again later (once, by one timer), and the account's status
/// says so; the try that works brings the playlists in, and the status says that.
#[test]
fn a_failed_full_sync_is_tried_again_and_says_why() {
    const ID: &str = "retry-failed";
    let state = small();
    state.fail.store(1, Ordering::SeqCst);
    let (base, hits) = small_service(state.clone());
    let (_dir, library, _host, _) = signed_in_host(ID, &base);
    wait(|| {
        let s = crate::account_sync::state(&library, ID);
        (s.at > 0 && !s.ok).then_some(())
    });
    let line = status(&library, ID);
    assert!(
        line.starts_with("Playlist sync failed: ") && line.contains("Needle tries again in 1 min."),
        "{line}"
    );
    // Tried again by itself: the playlists come in.
    wait(|| (account_playlists(&library, ID).len() == 3).then_some(()));
    wait(|| {
        account_playlists(&library, ID)
            .iter()
            .all(|p| !waiting(p))
            .then_some(())
    });
    let line = status(&library, ID);
    assert!(
        line.starts_with("Playlists synced just now · 3 playlists"),
        "{line}"
    );
    assert_eq!(
        count(&hits, "/library"),
        2,
        "one failed try and one that worked"
    );
    let kept = crate::account_sync::state(&library, ID);
    assert!(
        kept.ok && kept.listed == 3 && kept.failures == 0 && kept.next_at == 0,
        "{kept:?}"
    );
}

/// A listing with no playlist (an account always lists its own liked songs) is a failure,
/// logged without ids, and tried again.
#[test]
fn a_listing_with_no_playlist_is_tried_again() {
    const ID: &str = "retry-empty";
    let state = small();
    state.empty.store(true, Ordering::SeqCst);
    let (base, _hits) = small_service(state);
    let (_dir, library, _host, _) = signed_in_host(ID, &base);
    wait(|| {
        crate::logfile::tapped()
            .iter()
            .any(|l| l.contains("listed no playlists"))
            .then_some(())
    });
    wait(|| (account_playlists(&library, ID).len() == 3).then_some(()));
    wait(|| crate::account_sync::state(&library, ID).ok.then_some(()));
}

/// "Sync now": one at a time, refused plainly while one runs and while the source rests.
#[test]
fn sync_now_runs_once_at_a_time_and_not_during_a_rest() {
    const ID: &str = "retry-now";
    let state = small();
    let (base, hits) = small_service(state.clone());
    let (_dir, library, host, _) = signed_in_host(ID, &base);
    wait(|| crate::account_sync::state(&library, ID).ok.then_some(()));
    wait(|| (!crate::plugins::playlists_syncing(ID)).then_some(()));
    state.slow.store(800, Ordering::SeqCst);
    let before = count(&hits, "/library");
    host.sync_playlists_now(ID).unwrap();
    wait(|| crate::plugins::playlists_syncing(ID).then_some(()));
    let again = host.sync_playlists_now(ID).unwrap_err().to_string();
    assert_eq!(again, "The playlists of Pretend Burst are syncing now.");
    assert_eq!(status(&library, ID), "Syncing playlists…");
    wait(|| (!crate::plugins::playlists_syncing(ID)).then_some(()));
    assert_eq!(count(&hits, "/library"), before + 1, "one listing");
    // While it rests: the plain line with the seconds left; nothing asked.
    crate::sources::rest_for_tests(ID, 30);
    let resting = host.sync_playlists_now(ID).unwrap_err().to_string();
    assert!(
        resting.contains("asked Needle to wait") && resting.contains("Try again in"),
        "{resting}"
    );
    assert_eq!(count(&hits, "/library"), before + 1);
}

/// At a start: a signed-in account whose last full sync failed, or is older than a day, is
/// synced after the first pages; one synced lately is not.
#[test]
fn a_start_syncs_an_account_whose_last_sync_failed_or_is_old() {
    type Started = (tempfile::TempDir, Library, PluginHost, Arc<Mutex<Vec<Hit>>>);
    let begin = |id: &str, kept: Result<(usize, usize, usize), String>, at: i64| -> Started {
        let (base, hits) = small_service(small());
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        // Signed in at the start (this pretend plugin keeps it in a setting).
        let js = JS.replace(
            "signed_in: !!account(),",
            "signed_in: !!account() || !!setting(\"signed\"),",
        );
        install_plugin(&library, id, &toml(id), "main.js", &js);
        library
            .set_json(
                &format!("plugin:{id}"),
                &json!({ "base": base, "signed": true }),
            )
            .unwrap();
        crate::account_sync::note_end(&library, id, &kept, None, at);
        let (host, _) = start(&library);
        wait(|| {
            host.plugins()
                .iter()
                .any(|p| p.manifest.id == id)
                .then_some(())
        });
        host.send(PluginEvent::Enable(id.into(), true));
        (dir, library, host, hits)
    };
    let now = chrono::Utc::now().timestamp();
    let failed = begin(
        "start-failed",
        Err("The service answered 503".into()),
        now - 60,
    );
    let old = begin(
        "start-old",
        Ok((3, 3, 0)),
        now - crate::account_sync::STALE_AFTER - 60,
    );
    let fresh = begin("start-fresh", Ok((3, 3, 0)), now - 60);
    wait(|| (account_playlists(&failed.1, "start-failed").len() == 3).then_some(()));
    wait(|| (account_playlists(&old.1, "start-old").len() == 3).then_some(()));
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(
        count(&fresh.3, "/library"),
        0,
        "synced lately: not again at the start"
    );
}

/// A playlist page's rows play in their order: a song as a song, a video as a video item.
#[test]
fn rows_play_in_their_order_videos_as_videos() {
    let source = catalogue::ItemSource::plain("rows-play");
    let page = catalogue::parse_playlist(
        &source,
        &json!({
            "id": "PL", "title": "Mixed",
            "songs": [
                { "id": "s1", "title": "One" },
                { "id": "v1", "title": "Two (Official Video)", "type": "omv" },
                { "id": "s2", "title": "Three" },
            ],
        }),
    )
    .unwrap();
    let items = catalogue::row_items(&page.rows, "From a music source");
    let kinds: Vec<bool> = items
        .iter()
        .map(|i| crate::video::is_video(&i.track))
        .collect();
    assert_eq!(kinds, [false, true, false]);
    assert_eq!(
        items[1].track.id,
        catalogue::video_track(&page.videos[0]).id
    );
    assert_eq!(items[0].track.id, catalogue::song_track(&page.songs[0]).id);
    assert!(items.iter().all(|i| i.reason == "From a music source"));
}

/// Playing a waiting account playlist from anywhere reads it first: its songs, then play.
#[test]
fn playing_a_waiting_playlist_reads_it_first() {
    const ID: &str = "play-waiting";
    let (base, _hits) = service(Arc::new(AtomicBool::new(false)));
    let (_dir, library, host, _) = signed_in_host(ID, &base);
    let one = wait(|| {
        account_playlists(&library, ID)
            .into_iter()
            .rev()
            .find(waiting)
    });
    let tracks = host.playlist_tracks_now(&library, &one.id).unwrap();
    assert_eq!(tracks.len(), 200);
    assert!(!waiting(&library.playlist_by_id(&one.id).unwrap().unwrap()));
    // One not waiting: its songs at once, nothing read.
    let again = host.playlist_tracks_now(&library, &one.id).unwrap();
    assert_eq!(again.len(), 200);
    assert!(host.playlist_tracks_now(&library, "gone").is_err());
    host.send(PluginEvent::SourceSignOut(ID.into()));
}
