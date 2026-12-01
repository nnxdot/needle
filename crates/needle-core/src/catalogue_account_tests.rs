//! A signed-in catalogue plugin's account, end to end: its reads (history, library artists,
//! liked, subscribed, Low data mode), its likes, and its playlists in Needle, read and written,
//! against a pretend service on this computer that keeps them. Made-up cookies; no real service.
use super::*;
use crate::web_sign_in;
use std::sync::atomic::{AtomicBool, Ordering};

const ID: &str = "account-test";
const TOML: &str = r#"id = "account-test"
name = "Pretend Account"
version = "1.0.0"
entry = "main.js"
permissions = ["network"]
web_sign_in = "https://127.0.0.1"
"#;
const JS: &str = r#"
function account() { return secret("cookies"); }
function catalogue() {
  return {
    name: "Pretend Account",
    capabilities: ["song", "library", "playlist", "artist", "history", "like", "playlists"],
    stream_only: true,
    sign_in: "web",
    signed_in: !!account(),
    web_sign_in: {
      start_url: "https://accounts.example.com/sign-in",
      done_url: "https://127.0.0.1/",
      cookie_site: "https://127.0.0.1",
    },
  };
}
function sign_in(fields) {
  set_secret("cookies", fields.cookies);
  if (fields.auth_user) set_secret("auth_user", fields.auth_user);
}
function sign_out() { delete_secret("cookies"); }
function headers() {
  const h = { "X-Low-Data": low_data() ? "1" : "0" };
  if (account()) h["Cookie"] = account();
  return h;
}
function ask(method, path, body) {
  const request = { method: method, url: setting("base") + path, headers: headers() };
  if (body !== undefined) request.body = JSON.stringify(body);
  const answer = http_request(request);
  if (answer.status === 401 && account()) {
    // The session ended: never written again without the account.
    delete_secret("cookies");
    answers_changed();
    throw new Error("Signed out");
  }
  if (answer.status >= 400) throw new Error("The service answered " + answer.status);
  return JSON.parse(answer.body);
}
function song(id) { return { id: id, title: "Song " + id, artist: "Band" }; }
function library(page) { return ask("GET", "/library?page=" + page); }
function playlist(id, page) { return ask("GET", "/playlist?id=" + id + "&page=" + page); }
function artist(id) { return ask("GET", "/artist?id=" + id); }
function history() { return ask("GET", "/history"); }
function like_song(id, liked) { ask("POST", "/like", { id: id, liked: liked }); return {}; }
function create_playlist(title, ids) { return ask("POST", "/create", { title: title, ids: ids }); }
function edit_playlist(id, actions) { return ask("POST", "/edit", { id: id, actions: actions }); }
function delete_playlist(id) { ask("POST", "/delete", { id: id }); return {}; }
"#;

/// Made up: no real account has these.
const COOKIES: &str = "SAPISID=FAKEacct0123456789; SID=FAKEacctsid987654";

/// One of the pretend account's playlists: its id, title, rights, and entries (song, entry id).
type AccountPlaylist = (String, String, Vec<&'static str>, Vec<(String, String)>);

/// The pretend service: the account's playlists (id, title, rights, entries of song and entry
/// id) and liked songs.
#[derive(Default)]
struct Service {
    playlists: Vec<AccountPlaylist>,
    liked: std::collections::HashSet<String>,
    next: u32,
}

fn query(path: &str, key: &str) -> String {
    path.split_once('?')
        .map(|(_, q)| q)
        .unwrap_or_default()
        .split('&')
        .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
        .unwrap_or_default()
        .to_string()
}

fn serve_account(
    service: Arc<Mutex<Service>>,
    session: Arc<AtomicBool>,
    down: Arc<AtomicBool>,
) -> (String, Arc<Mutex<Vec<Hit>>>) {
    serve(Arc::new(move |hit: &Hit| {
        let signed = hit.header("cookie") == Some(COOKIES);
        let route = hit.path.split('?').next().unwrap_or_default().to_string();
        let write = matches!(route.as_str(), "/like" | "/create" | "/edit" | "/delete");
        if down.load(Ordering::SeqCst) && write {
            return Reply::status(503);
        }
        if signed && session.load(Ordering::SeqCst) {
            return Reply::status(401);
        }
        if write && !signed {
            return Reply::status(401);
        }
        let body: Value = serde_json::from_str(&hit.body).unwrap_or_default();
        let mut s = service.lock().unwrap();
        // An id that starts with "mv" is a music video on the pretend service.
        let row = |id: &str, entry: &str, liked: bool| {
            let mut row = json!({ "id": id, "title": format!("Song {id}"), "artist": "Band",
                    "set_video_id": entry, "liked": liked });
            if id.starts_with("mv") {
                row["type"] = json!("omv");
                row["thumbnail"] = json!(format!("https://pictures.example/{id}.jpg"));
            }
            row
        };
        match route.as_str() {
            "/library" if signed => Reply::json(json!({
                "playlists": s.playlists.iter().map(|(id, title, can, entries)| json!({
                    "id": id, "title": title, "count": entries.len(), "can": can,
                })).collect::<Vec<_>>(),
                "artists": [{ "id": "a1", "name": "Band" }],
                "more": false,
            })),
            "/library" => Reply::json(json!({ "more": false })),
            "/playlist" => {
                let id = query(&hit.path, "id");
                let Some((_, title, can, entries)) = s.playlists.iter().find(|p| p.0 == id) else {
                    return Reply::status(404);
                };
                Reply::json(json!({
                    "playlist": { "id": id, "title": title, "can": can },
                    "songs": entries.iter().map(|(song, entry)| row(song, entry, s.liked.contains(song))).collect::<Vec<_>>(),
                    "more": false,
                }))
            }
            "/history" if signed => Reply::json(json!([row("h1", "", true)])),
            "/history" => Reply::json(json!([])),
            "/artist" => Reply::json(json!({
                "id": "a1", "name": "Band", "subscribed": signed, "songs": [],
            })),
            "/like" => {
                let id = body["id"].as_str().unwrap_or_default().to_string();
                if body["liked"].as_bool() == Some(true) {
                    s.liked.insert(id);
                } else {
                    s.liked.remove(&id);
                }
                Reply::json(json!({}))
            }
            "/create" => {
                s.next += 1;
                let id = format!("PLnew{}", s.next);
                let mut entries = vec![];
                for song in body["ids"].as_array().into_iter().flatten() {
                    s.next += 1;
                    entries.push((song.as_str().unwrap().to_string(), format!("e{}", s.next)));
                }
                let title = body["title"].as_str().unwrap_or_default().to_string();
                s.playlists.push((
                    id.clone(),
                    title,
                    vec!["rename", "delete", "add", "remove", "reorder"],
                    entries,
                ));
                Reply::json(json!({ "id": id }))
            }
            "/edit" => {
                let id = body["id"].as_str().unwrap_or_default().to_string();
                let mut next = s.next;
                let mut added = vec![];
                let Some(p) = s.playlists.iter_mut().find(|p| p.0 == id) else {
                    return Reply::status(404);
                };
                for a in body["actions"].as_array().into_iter().flatten() {
                    let entry = a["set_video_id"].as_str().unwrap_or_default();
                    match a["action"].as_str().unwrap_or_default() {
                        "rename" => p.1 = a["title"].as_str().unwrap_or_default().to_string(),
                        "remove" => p.3.retain(|(_, e)| e != entry),
                        "add" => {
                            next += 1;
                            let song = a["id"].as_str().unwrap_or_default().to_string();
                            added.push(json!({ "id": song, "set_video_id": format!("e{next}") }));
                            p.3.push((song, format!("e{next}")));
                        }
                        "move" => {
                            let at = p.3.iter().position(|(_, e)| e == entry).unwrap();
                            let item = p.3.remove(at);
                            match a["before"].as_str().unwrap_or_default() {
                                "" => p.3.push(item),
                                before => {
                                    let to = p.3.iter().position(|(_, e)| e == before).unwrap();
                                    p.3.insert(to, item);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                s.next = next;
                Reply::json(json!({ "added": added }))
            }
            "/delete" => {
                let id = body["id"].as_str().unwrap_or_default().to_string();
                s.playlists.retain(|p| p.0 != id);
                Reply::json(json!({}))
            }
            _ => Reply::status(404),
        }
    }))
}

fn account() -> web_sign_in::Account {
    web_sign_in::account(ID)
}

fn writes(hits: &Mutex<Vec<Hit>>, route: &str) -> usize {
    hits.lock()
        .unwrap()
        .iter()
        .filter(|h| h.path.split('?').next() == Some(route))
        .count()
}

fn songs_of(service: &Mutex<Service>, id: &str) -> Vec<String> {
    service
        .lock()
        .unwrap()
        .playlists
        .iter()
        .find(|p| p.0 == id)
        .map(|p| p.3.iter().map(|(s, _)| s.clone()).collect())
        .unwrap_or_default()
}

/// Needle's playlist for one of the account's, once the sync brought it in.
fn needle_playlist(library: &Library, id: &str) -> Option<crate::model::Playlist> {
    let needle = crate::server_playlists::playlist_id(ID, id);
    library
        .playlists()
        .unwrap()
        .into_iter()
        .find(|p| p.id == needle)
}

/// The account's songs as library rows (their service ids), as an app adds them.
fn rows(library: &Library, ids: &[&str]) -> Vec<String> {
    let source = catalogue::known_source(ID).unwrap();
    let songs: Vec<CatalogueSong> = ids
        .iter()
        .map(|id| CatalogueSong {
            source: source.clone(),
            id: id.to_string(),
            title: format!("Song {id}"),
            artist: "Band".into(),
            ..Default::default()
        })
        .collect();
    catalogue::add_to_library(library, &songs).unwrap()
}

/// Save a playlist as an app does, then send its changes (a test does not wait for the edit
/// hook: other tests' hosts may hold it).
fn save(
    host: &PluginHost,
    library: &Library,
    playlist: &crate::model::Playlist,
) -> anyhow::Result<()> {
    library.save_playlist(playlist)?;
    host.send(PluginEvent::SourcePlaylists {
        plugin: ID.into(),
        only_edited: true,
    });
    Ok(())
}

/// The account's reads, its likes and its playlists: each write is one request, made only on
/// the listener's action; a change the service does not allow is refused in Needle; a write
/// with no network waits and goes later; with the session ended, nothing is written without the
/// account and the account's playlists leave Needle (a change not sent stays as the listener's
/// own); a sign-out takes them out too.
#[test]
fn the_accounts_likes_and_playlists_go_to_the_service_one_request_each() {
    let service = Arc::new(Mutex::new(Service {
        playlists: vec![
            (
                "PL1".into(),
                "Road trip".into(),
                vec!["rename", "delete", "add", "remove", "reorder"],
                vec![
                    ("s1".into(), "e1".into()),
                    ("s2".into(), "e2".into()),
                    ("s3".into(), "e3".into()),
                ],
            ),
            (
                "LM".into(),
                "Liked music".into(),
                vec!["add", "remove"],
                vec![("s1".into(), "e9".into())],
            ),
        ],
        next: 100,
        ..Default::default()
    }));
    let (session, down) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (base, hits) = serve_account(service.clone(), session.clone(), down.clone());
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, ID, TOML, "main.js", JS);
    library
        .set_json(&format!("plugin:{ID}"), &json!({ "base": base }))
        .unwrap();
    let (host, said) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == ID)
            .then_some(())
    });
    host.send(PluginEvent::Enable(ID.into(), true));
    wait(|| account().web_sign_in.is_some().then_some(()));
    assert_eq!(
        account().can(),
        web_sign_in::Abilities::default(),
        "nothing before a sign-in"
    );

    // The sign-in brings the account's playlists in, with what each allows.
    host.send(PluginEvent::SourceSignIn {
        plugin: ID.into(),
        fields: [
            (web_sign_in::COOKIES.to_string(), COOKIES.to_string()),
            ("auth_user".to_string(), "0".to_string()),
        ]
        .into(),
    });
    wait(|| account().signed_in.then_some(()));
    let can = account().can();
    assert!(can.history && can.like && can.playlists, "{can:?}");
    // Listed at once; their songs come one playlist at a time.
    let read = |id: &str| {
        needle_playlist(&library, id)
            .filter(|p| p.server.as_ref().is_some_and(|s| !s.songs_waiting))
    };
    let trip = wait(|| read("PL1"));
    let liked_list = wait(|| read("LM"));
    assert_eq!(trip.track_ids.len(), 3);
    let lm = liked_list.server.as_ref().unwrap().rights.unwrap();
    assert!(
        lm.add && lm.remove && !lm.rename && !lm.delete && !lm.reorder,
        "{lm:?}"
    );
    assert_eq!(
        writes(&hits, "/edit") + writes(&hits, "/like") + writes(&hits, "/create"),
        0,
        "reading writes nothing"
    );

    // The reads with the account: history, followed artists, liked, subscribed, Low data mode.
    let source = catalogue::source(&host, ID).unwrap();
    let history = source.history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(web_sign_in::liked(ID, "h1"), Some(true));
    assert_eq!(source.library(0).unwrap().artists.len(), 1);
    source.artist("a1").unwrap();
    assert_eq!(web_sign_in::subscribed(ID, "a1"), Some(true));
    let low = hits
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .header("x-low-data")
        .map(String::from);
    assert_eq!(
        low.as_deref(),
        Some(if crate::video_quality::low_data() {
            "1"
        } else {
            "0"
        })
    );

    // A like: one request; the heart's state is the service's.
    let song = |id: &str| {
        catalogue::song_track(&CatalogueSong {
            source: catalogue::known_source(ID).unwrap(),
            id: id.into(),
            title: format!("Song {id}"),
            ..Default::default()
        })
    };
    crate::likes::like(&host, &song("s2"), true).unwrap();
    assert_eq!(writes(&hits, "/like"), 1);
    assert!(service.lock().unwrap().liked.contains("s2"));
    assert_eq!(crate::likes::liked(&song("s2")), Some(true));
    // One the service does not take: the plain line, and the state stays.
    down.store(true, Ordering::SeqCst);
    let error = crate::likes::like(&host, &song("s2"), false)
        .unwrap_err()
        .to_string();
    down.store(false, Ordering::SeqCst);
    assert_eq!(error, "Pretend Account did not take the like.");
    assert_eq!(crate::likes::liked(&song("s2")), Some(true));
    assert_eq!(writes(&hits, "/like"), 2, "asked once, not again");

    // Two songs added in Needle: one request with two actions.
    let added = rows(&library, &["s4", "s5"]);
    let mut changed = needle_playlist(&library, "PL1").unwrap();
    changed.track_ids.extend(added.iter().cloned());
    save(&host, &library, &changed).unwrap();
    wait(|| (songs_of(&service, "PL1") == ["s1", "s2", "s3", "s4", "s5"]).then_some(()));
    assert_eq!(writes(&hits, "/edit"), 1);
    // One out, the rest in a new order, and a new name: one request.
    let mut changed = wait(|| {
        needle_playlist(&library, "PL1").filter(|p| p.track_ids.len() == 5 && !p.edited_here())
    });
    let ids = changed.track_ids.clone();
    changed.track_ids = vec![
        ids[2].clone(),
        ids[0].clone(),
        ids[3].clone(),
        ids[4].clone(),
    ];
    changed.name = "Long road".into();
    save(&host, &library, &changed).unwrap();
    wait(|| (songs_of(&service, "PL1") == ["s3", "s1", "s4", "s5"]).then_some(()));
    assert_eq!(writes(&hits, "/edit"), 2);
    wait(|| (service.lock().unwrap().playlists[0].1 == "Long road").then_some(()));

    // "Liked music" takes songs and lets them go, but is never renamed, reordered or deleted.
    let mut renamed = needle_playlist(&library, "LM").unwrap();
    renamed.name = "Mine now".into();
    let refused = save(&host, &library, &renamed).unwrap_err().to_string();
    assert!(refused.contains("does not let Needle rename"), "{refused}");
    let refused = library
        .delete_playlist(&crate::server_playlists::playlist_id(ID, "LM"))
        .unwrap_err()
        .to_string();
    assert!(refused.contains("does not let Needle delete"), "{refused}");

    // A change with no network waits, and goes when asked again.
    down.store(true, Ordering::SeqCst);
    let mut changed = wait(|| needle_playlist(&library, "PL1").filter(|p| !p.edited_here()));
    changed.track_ids.pop();
    save(&host, &library, &changed).unwrap();
    wait(|| (writes(&hits, "/edit") == 3).then_some(()));
    assert!(crate::server_playlists::pending(&library, ID).unwrap());
    down.store(false, Ordering::SeqCst);
    host.send(PluginEvent::SourcePlaylists {
        plugin: ID.into(),
        only_edited: true,
    });
    wait(|| (songs_of(&service, "PL1") == ["s3", "s1", "s4"]).then_some(()));
    assert_eq!(writes(&hits, "/edit"), 4);

    // A playlist made on the account: one request; it comes into Needle.
    let made = crate::plugin_playlists::create(&host, ID, "New mix", &["s1".into()]).unwrap();
    assert_eq!(writes(&hits, "/create"), 1);
    wait(|| {
        library
            .playlists()
            .unwrap()
            .into_iter()
            .any(|p| p.id == made)
            .then_some(())
    });

    // The session ends during a write: no write without the account, the listener is told, and
    // the account's playlists leave Needle; the change not sent stays as the listener's own.
    wait(|| {
        needle_playlist(&library, "PL1")
            .filter(|p| !p.edited_here() && p.server.as_ref().is_some_and(|s| !s.songs_waiting))
    });
    session.store(true, Ordering::SeqCst);
    let mut changed = needle_playlist(&library, "PL1").unwrap();
    changed.track_ids.pop();
    save(&host, &library, &changed).unwrap();
    wait(|| (!account().signed_in).then_some(()));
    let edits = writes(&hits, "/edit");
    wait(|| {
        said.lock()
            .unwrap()
            .iter()
            .any(|s| s == "Signed out of Pretend Account. Sign in again.")
            .then_some(())
    });
    // The account's playlists go; the edited one stays as the listener's own.
    wait(|| needle_playlist(&library, "PL1").is_none().then_some(()));
    assert!(needle_playlist(&library, "LM").is_none());
    assert!(
        library
            .playlists()
            .unwrap()
            .iter()
            .any(|p| p.name == "Long road" && p.server.is_none()),
        "the change not sent stays"
    );
    host.send(PluginEvent::SourcePlaylists {
        plugin: ID.into(),
        only_edited: true,
    });
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        writes(&hits, "/edit"),
        edits,
        "nothing written without the account"
    );
    assert!(
        hits.lock()
            .unwrap()
            .iter()
            .filter(|h| matches!(h.path.as_str(), "/edit" | "/like" | "/create" | "/delete"))
            .all(|h| h.header("cookie") == Some(COOKIES)),
        "every write had the account"
    );
    assert_eq!(account().can(), web_sign_in::Abilities::default());
    assert_eq!(
        web_sign_in::liked(ID, "s2"),
        None,
        "the account's marks went"
    );

    // In again, then a sign-out: the playlists leave Needle; on the service they stay.
    session.store(false, Ordering::SeqCst);
    host.send(PluginEvent::SourceSignIn {
        plugin: ID.into(),
        fields: [(web_sign_in::COOKIES.to_string(), COOKIES.to_string())].into(),
    });
    wait(|| needle_playlist(&library, "LM"));
    host.send(PluginEvent::SourceSignOut(ID.into()));
    wait(|| (!account().signed_in).then_some(()));
    wait(|| needle_playlist(&library, "LM").is_none().then_some(()));
    assert_eq!(service.lock().unwrap().playlists.len(), 3);
    // Nothing written holds the cookies.
    let log = crate::logfile::tapped().join("\n");
    for secret in ["FAKEacct0123456789", "FAKEacctsid987654"] {
        assert!(!log.contains(secret), "{secret} in the log");
        assert!(!crate::plugin_calls::facts_text().contains(secret));
    }
}

/// A playlist of the account with music videos among its songs: one list in its order in Needle,
/// a video there as a video item (never a library song), and a video moved, added and taken out
/// as a song is, each with its own entry id.
#[test]
fn an_account_playlist_holds_its_videos_in_order() {
    const VIDEOS: &str = "account-video-test";
    let service = Arc::new(Mutex::new(Service {
        playlists: vec![(
            "PL2".into(),
            "Mixed".into(),
            vec!["rename", "delete", "add", "remove", "reorder"],
            vec![
                ("s1".into(), "e1".into()),
                ("mv1".into(), "e2".into()),
                ("s2".into(), "e3".into()),
            ],
        )],
        next: 100,
        ..Default::default()
    }));
    let (session, down) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (base, hits) = serve_account(service.clone(), session, down);
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let toml = TOML.replace(ID, VIDEOS);
    install_plugin(&library, VIDEOS, &toml, "main.js", JS);
    library
        .set_json(&format!("plugin:{VIDEOS}"), &json!({ "base": base }))
        .unwrap();
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == VIDEOS)
            .then_some(())
    });
    host.send(PluginEvent::Enable(VIDEOS.into(), true));
    wait(|| {
        web_sign_in::account(VIDEOS)
            .web_sign_in
            .is_some()
            .then_some(())
    });
    host.send(PluginEvent::SourceSignIn {
        plugin: VIDEOS.into(),
        fields: [(web_sign_in::COOKIES.to_string(), COOKIES.to_string())].into(),
    });
    let needle = crate::server_playlists::playlist_id(VIDEOS, "PL2");
    let mixed = || {
        library.playlists().unwrap().into_iter().find(|p| {
            p.id == needle
                && !p.edited_here()
                && p.server.as_ref().is_some_and(|s| !s.songs_waiting)
        })
    };
    let list = wait(mixed);
    // One list in the service's order; the video is a video item, not a library song.
    let items = library.tracks_by_ids(&list.track_ids).unwrap();
    let kinds: Vec<bool> = items.iter().map(crate::video::is_video).collect();
    assert_eq!(kinds, [false, true, false]);
    let video = &items[1];
    assert_eq!(crate::video::video_of(video).unwrap().1, "mv1");
    assert!(
        library.track(&video.id).unwrap().is_none(),
        "never a library song"
    );
    assert_eq!(
        video.catalogue.as_ref().unwrap().picture,
        "https://pictures.example/mv1.jpg"
    );
    let save = |playlist: &crate::model::Playlist| {
        library.save_playlist(playlist).unwrap();
        host.send(PluginEvent::SourcePlaylists {
            plugin: VIDEOS.into(),
            only_edited: true,
        });
    };
    // The first song out, the video to the end: one request.
    let mut changed = list.clone();
    changed.track_ids = vec![list.track_ids[2].clone(), list.track_ids[1].clone()];
    save(&changed);
    wait(|| (songs_of(&service, "PL2") == ["s2", "mv1"]).then_some(()));
    assert_eq!(writes(&hits, "/edit"), 1);
    // A new video added (kept for playlists first, as an app does): one request.
    let new = catalogue::video_track(&catalogue::CatalogueVideo {
        source: catalogue::known_source(VIDEOS).unwrap(),
        id: "mv2".into(),
        title: "Girls (Official Video)".into(),
        duration: 200.,
        ..Default::default()
    });
    library.keep_playlist_video(&new).unwrap();
    let mut changed = wait(mixed);
    changed.track_ids.push(new.id.clone());
    save(&changed);
    wait(|| (songs_of(&service, "PL2") == ["s2", "mv1", "mv2"]).then_some(()));
    assert_eq!(writes(&hits, "/edit"), 2);
    let sent: Value = {
        let all = hits.lock().unwrap();
        let edit = all.iter().rev().find(|h| h.path == "/edit").unwrap();
        serde_json::from_str(&edit.body).unwrap()
    };
    assert_eq!(
        sent["actions"],
        json!([{ "action": "add", "id": "mv2", "video": true }])
    );
    // A video taken out by its own entry id.
    let mut changed = wait(|| mixed().filter(|p| p.track_ids.len() == 3));
    changed.track_ids.remove(1);
    save(&changed);
    wait(|| (songs_of(&service, "PL2") == ["s2", "mv2"]).then_some(()));
    assert_eq!(writes(&hits, "/edit"), 3);
}
