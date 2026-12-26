//! Plugin catalogue page fallback with an in-process plugin and a loopback HTTP server.
use super::*;

#[test]
fn page_fallback_is_live_first_scoped_and_never_replays_marks_or_streams() {
    const ID: &str = "pages-fallback-test";
    const JS: &str = r#"
function catalogue() {
  return {name:"Pretend", capabilities:["home","search","album","playlist","library"],
          sign_in:"web", signed_in:true, stream_only:true};
}
function get(path) {
  const reply = http_request({url:setting("base") + path});
  if (reply.status !== 200) throw new Error("The server answered " + reply.status);
  return JSON.parse(reply.body);
}
function home() { return get("/home"); }
function find(query, kinds, page) { return get("/find"); }
function album(id) { return get("/album"); }
function playlist(id, page) { return get("/playlist"); }
function library(page) { return get("/library"); }
function stream(id) { return get("/stream"); }
"#;
    let answer = Arc::new(Mutex::new(200));
    let status = answer.clone();
    let (base, hits) = serve(Arc::new(move |hit| {
        let code = *status.lock().unwrap();
        match code {
            0 => {
                return Reply {
                    cut_after: Some(1),
                    ..Reply::json(json!({"cut":true}))
                };
            }
            429 => return Reply::json(json!({"error":"Rest.", "retry_after":300})),
            200 | 201 => {}
            _ => return Reply::status(code),
        }
        let page = json!({"id":"list","title":format!("Mix {code}"),"more":true,
            "songs":[{"id":"a","title":"One","liked":true},{"id":"b","title":"Two","type":"video"}]});
        Reply::json(match hit.path.as_str() {
            "/home" => json!([page]),
            "/stream" => json!({"url":"http://127.0.0.1/unused"}),
            _ => page,
        })
    }));
    let profile = || {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let toml = CATALOGUE_TOML.replace("test-catalogue", ID);
        install_plugin(&library, ID, &toml, "main.js", JS);
        library
            .set_json(&format!("plugin:{ID}"), &json!({"base":base}))
            .unwrap();
        let (host, _) = start(&library);
        wait(|| {
            host.plugins()
                .iter()
                .any(|p| p.manifest.id == ID)
                .then_some(())
        });
        host.send(PluginEvent::Enable(ID.into(), true));
        let source = wait(|| catalogue::source(&host, ID));
        (dir, host, source)
    };
    let (_dir, host, source) = profile();
    assert_eq!(source.home().unwrap().shelves[0].title, "Mix 200");
    *answer.lock().unwrap() = 201;
    let home = source.home().unwrap();
    assert_eq!(home.shelves[0].title, "Mix 201");
    let search = source.search("words", &[Kind::Song], 0).unwrap();
    let list = source.playlist("list", 1).unwrap();
    let album = source.album("list").unwrap();
    let saved = source.library(1).unwrap();
    assert!(source.stream("a", None).is_ok());
    crate::web_sign_in::note_liked(ID, "a", false);

    // A dropped HTTP body from this plugin, after the pages were actually read.
    *answer.lock().unwrap() = 0;
    let source = catalogue::source(&host, ID).unwrap();
    assert_eq!(source.home().unwrap(), home);
    assert_eq!(source.search("words", &[Kind::Song], 0).unwrap(), search);
    assert!(source.search("other", &[Kind::Song], 0).is_err());
    assert!(source.search("words", &[Kind::Artist], 0).is_err());
    assert!(source.search("words", &[Kind::Song], 1).is_err());
    assert_eq!(source.playlist("list", 1).unwrap(), list);
    assert!(source.playlist("list", 2).is_err());
    assert_eq!(source.album("list").unwrap(), album);
    assert_eq!(source.library(1).unwrap(), saved);
    assert!(source.stream("a", None).is_err());
    assert_eq!(crate::web_sign_in::liked(ID, "a"), Some(false));

    // The same plugin id in another library cannot use this profile's pages.
    let (_dir2, _host2, other) = profile();
    assert!(other.home().is_err());
    assert!(other.library(1).is_err());
    assert_eq!(source.library(1).unwrap(), saved);

    *answer.lock().unwrap() = 403;
    assert!(source.album("list").is_err());
    *answer.lock().unwrap() = 503;
    assert!(
        source.album("list").is_err(),
        "refusal evicted the old answer"
    );
    assert_eq!(source.home().unwrap(), home);
    *answer.lock().unwrap() = 429;
    assert_eq!(source.home().unwrap_err().to_string(), "Rest.");
    let calls = hits.lock().unwrap().len();
    assert!(source.home().is_err());
    assert_eq!(
        hits.lock().unwrap().len(),
        calls,
        "no call during Retry-After"
    );

    // A different account, still signed in. The old plugin handle must see the change too.
    crate::web_sign_in::changed(ID);
    *answer.lock().unwrap() = 503;
    assert!(source.home().is_err());
    assert!(source.playlist("list", 1).is_err());
    assert!(source.library(1).is_err());
}
