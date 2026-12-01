//! A catalogue plugin's sign-in on the service's own web page (`crate::web_sign_in`), end to
//! end: a JavaScript plugin with a made-up cookie text, talking to the pretend server on this
//! computer. No real service is asked.
use super::*;
use crate::web_sign_in;
use std::sync::atomic::{AtomicBool, Ordering};

const ID: &str = "web-sign-in-test";
const TOML: &str = r#"id = "web-sign-in-test"
name = "Pretend Tube"
version = "1.0.0"
entry = "main.js"
permissions = ["network"]
web_sign_in = "https://127.0.0.1"
"#;
/// The plugin: it keeps the cookie text, signs its requests as a browser does, and works on
/// without the account when the server no longer takes it.
const JS: &str = r#"
const ORIGIN = "https://music.example.com";
function account() { return secret("cookies"); }
function catalogue() {
  return {
    name: "Pretend Tube",
    capabilities: ["home", "song", "radio"],
    stream_only: true,
    sign_in: "web",
    signed_in: !!account(),
    web_sign_in: {
      start_url: "https://accounts.example.com/sign-in?next=music",
      done_url: "https://127.0.0.1/",
      cookie_site: "https://127.0.0.1",
      done_cookie: "SAPISID",
    },
  };
}
function sign_in(fields) {
  const text = fields.cookies || "";
  if (text.indexOf("SAPISID=") < 0) throw new Error("These cookies have no account in them");
  set_secret("cookies", text);
}
function sign_out() { delete_secret("cookies"); }
function signed(headers) {
  const text = account();
  if (!text) return headers;
  const sapisid = text.split("; ").map(p => p.split("=")).find(p => p[0] === "SAPISID")[1];
  const time = 1800000000;
  headers["Cookie"] = text;
  headers["Authorization"] = "SAPISIDHASH " + time + "_" + sha1(time + " " + sapisid + " " + ORIGIN);
  headers["X-Origin"] = ORIGIN;
  return headers;
}
function ask(path) {
  return http_request({ url: setting("base") + path, headers: signed({}) });
}
function home() {
  let answer = ask("/home");
  if (answer.status === 401 && account()) {
    // The session ended: on without the account.
    delete_secret("cookies");
    answers_changed();
    answer = ask("/home");
  }
  const page = JSON.parse(answer.body);
  if (account()) cache_set("home", page, 3600);
  log("home asked with " + JSON.stringify(signed({})));
  return [{ title: page.title, songs: [{ id: "s1", title: "Song", artist: "Band" }] }];
}
// The account's headers to another host of the same pretend server: they must not go.
function radio(seed) {
  const elsewhere = setting("base").replace("127.0.0.1", "localhost") + "/elsewhere";
  http_request({ url: elsewhere, headers: signed({}) });
  return [];
}
function song(id) {
  throw new Error("No song for " + account() + " with " + signed({}).Authorization);
}
"#;

/// Made up: no real account has these.
const COOKIES: &str =
    "SAPISID=FAKEsapisid0123456789; SID=FAKEsid9876543210abc; HSID=FAKEhsid55555xyz";

fn account() -> web_sign_in::Account {
    web_sign_in::account(ID)
}

/// Send a sign-in and wait for its end (the count goes up).
fn sign_in(host: &PluginHost, text: &str) -> web_sign_in::Account {
    let before = account().changes;
    host.send(PluginEvent::SourceSignIn {
        plugin: ID.into(),
        fields: [(web_sign_in::COOKIES.to_string(), text.to_string())].into(),
    });
    wait(|| (account().changes > before).then_some(()));
    account()
}

fn home_title(host: &PluginHost) -> String {
    let shelves = host.catalogue_call(ID, "home", vec![]).unwrap();
    shelves[0]["title"].as_str().unwrap().to_string()
}

/// The sign-in end to end: the plugin gets the cookie text, signs its requests with it, and its
/// Home is the account's; a bad text is refused; nothing written anywhere holds the cookies,
/// the `SAPISID` value or the signature; a session that ended says so and the plugin works on
/// without the account; a sign-out takes the account away. Each time, what was kept goes and
/// the count goes up.
#[test]
fn a_web_sign_in_signs_the_plugins_requests_and_never_shows_its_cookies() {
    let ended = Arc::new(AtomicBool::new(false));
    let session = ended.clone();
    let (base, hits) = serve(Arc::new(move |hit: &Hit| {
        let cookie = hit.header("cookie").unwrap_or_default();
        match hit.path.as_str() {
            "/home" if cookie.contains("SAPISID=") && session.load(Ordering::SeqCst) => {
                Reply::status(401)
            }
            "/home" if cookie.contains("SAPISID=") => Reply::json(json!({ "title": "Your mix" })),
            "/home" => Reply::json(json!({ "title": "Picks for everyone" })),
            _ => Reply::status(404),
        }
    }));
    let last_home = || {
        hits.lock()
            .unwrap()
            .iter()
            .rev()
            .find(|h| h.path == "/home")
            .cloned()
            .unwrap()
    };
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

    // What the apps get: the three links, no account.
    let web = account().web_sign_in.unwrap();
    assert_eq!(
        web.start_url,
        "https://accounts.example.com/sign-in?next=music"
    );
    assert_eq!(web.done_url, "https://127.0.0.1/");
    assert_eq!(web.cookie_site, "https://127.0.0.1");
    assert_eq!(web.done_cookie, "SAPISID");
    assert!(!account().signed_in);
    assert_eq!(home_title(&host), "Picks for everyone");
    assert!(last_home().header("cookie").is_none());

    // A text that is not one line never reaches the plugin; one the plugin cannot use says why.
    let a = sign_in(&host, "SAPISID=FAKEbad000\r\nX-Other: 1");
    assert!(!a.signed_in);
    assert_eq!(a.sign_in_error.as_deref(), Some("Signing in did not work"));
    let a = sign_in(&host, "NID=FAKEvisitor000111");
    assert!(!a.signed_in);
    assert!(a.sign_in_error.unwrap().contains("no account"));

    // The sign-in. A rest the source asked for before goes with it.
    crate::sources::rest_for_tests(ID, 300);
    let a = sign_in(&host, COOKIES);
    assert!(a.signed_in && a.sign_in_error.is_none(), "{a:?}");
    assert!(crate::sources::resting(ID).is_none());
    // The account's Home, asked as a browser asks.
    assert_eq!(home_title(&host), "Your mix");
    let hit = last_home();
    assert_eq!(hit.header("cookie"), Some(COOKIES));
    let hash = sha1_smol::Sha1::from("1800000000 FAKEsapisid0123456789 https://music.example.com")
        .digest()
        .to_string();
    let signature = format!("SAPISIDHASH 1800000000_{hash}");
    assert_eq!(hit.header("authorization"), Some(signature.as_str()));
    // To another host the account's headers never go; the log says so, without them.
    host.catalogue_call(ID, "radio", vec![json!({ "kind": "song", "id": "s1" })])
        .unwrap();
    let elsewhere = hits
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|h| h.path == "/elsewhere")
        .cloned()
        .unwrap();
    assert!(elsewhere.header("cookie").is_none() && elsewhere.header("authorization").is_none());
    assert!(
        elsewhere.header("x-origin").is_some(),
        "the rest of the request went"
    );
    assert!(
        crate::logfile::tapped()
            .iter()
            .any(|l| l.contains("refused: only 127.0.0.1 gets them")),
        "the log says so"
    );
    let cache = library.directory.join("plugins").join(ID).join(".cache");
    assert!(cache.is_dir(), "the plugin kept the account's Home");

    // Nothing written holds them: the log (the plugin's own line too), an error message, the
    // plugin call facts ("Video facts" shows these), a crash report, the error report.
    let error = host
        .catalogue_call(ID, "song", vec!["s1".into()])
        .unwrap_err()
        .to_string();
    let never = |what: &str, text: &str| {
        for secret in [
            "FAKEsapisid0123456789",
            "FAKEsid9876543210abc",
            "FAKEhsid55555xyz",
            hash.as_str(),
        ] {
            assert!(!text.contains(secret), "{what}: {secret} in {text}");
        }
    };
    assert!(error.contains("No song for"), "{error}");
    never("the error", &error);
    never("the call facts", &crate::plugin_calls::facts_text());
    let log = crate::logfile::tapped().join("\n");
    assert!(
        log.contains("home asked with"),
        "the plugin's line is there"
    );
    assert!(log.contains("No song for"), "the failed call is there");
    never("the log", &log);
    never(
        "a crash report",
        &crate::logfile::prepare(&format!("Panic: {COOKIES} Authorization: {signature}")),
    );
    never(
        "a free text",
        &crate::logfile::hide_secrets(&format!("sent {signature} and {COOKIES}")),
    );

    // The session ends: the plugin works on without the account, and the listener is told.
    ended.store(true, Ordering::SeqCst);
    let before = account().changes;
    assert_eq!(home_title(&host), "Picks for everyone");
    wait(|| (account().changes > before).then_some(()));
    let a = account();
    assert!(!a.signed_in);
    let sentence = "Signed out of Pretend Tube. Sign in again.";
    assert_eq!(a.sign_in_error.as_deref(), Some(sentence));
    wait(|| {
        said.lock()
            .unwrap()
            .iter()
            .any(|s| s == sentence)
            .then_some(())
    });
    assert!(
        cache.exists(),
        "the plugin's own cache is the plugin's: it keeps the account's apart"
    );

    // In again, then out: the plain Home at once, no cookie sent, no error shown.
    ended.store(false, Ordering::SeqCst);
    assert!(sign_in(&host, COOKIES).signed_in);
    assert_eq!(home_title(&host), "Your mix");
    let before = account().changes;
    host.send(PluginEvent::SourceSignOut(ID.into()));
    wait(|| (account().changes > before).then_some(()));
    let a = account();
    assert!(!a.signed_in && a.sign_in_error.is_none(), "{a:?}");
    assert!(cache.exists());
    assert_eq!(home_title(&host), "Picks for everyone");
    assert!(last_home().header("cookie").is_none());
    never("the log", &crate::logfile::tapped().join("\n"));
}

/// A plugin whose web sign-in is not good (an http link) has none: a sign-in sent to it does
/// nothing, and its `sign_in` is never called.
#[test]
fn a_plugin_without_a_good_web_sign_in_is_left_alone() {
    const OTHER: &str = "web-sign-in-plain";
    let toml = TOML
        .replace(ID, OTHER)
        .replace("Pretend Tube", "Pretend Plain");
    let js = JS.replace(
        "start_url: \"https://accounts.example.com",
        "start_url: \"http://accounts.example.com",
    );
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, OTHER, &toml, "main.js", &js);
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == OTHER)
            .then_some(())
    });
    host.send(PluginEvent::Enable(OTHER.into(), true));
    wait(|| (!host.catalogues().is_empty()).then_some(()));
    assert_eq!(web_sign_in::account(OTHER).web_sign_in, None);
    host.send(PluginEvent::SourceSignIn {
        plugin: OTHER.into(),
        fields: [(web_sign_in::COOKIES.to_string(), COOKIES.to_string())].into(),
    });
    // A call in the same line as the sign-in: it is answered after it.
    crate::plugin_calls::as_why(crate::plugin_calls::Why::Pair, || {
        let _ = host.catalogue_call(OTHER, "song", vec!["s1".into()]);
    });
    let other = web_sign_in::account(OTHER);
    assert_eq!(other.changes, 0);
    assert!(!other.signed_in, "its sign_in was not called");
}

/// Start a plugin from these files (installed by hand) and give its account once it is read.
fn account_of(id: &str, toml: &str, js: &str) -> web_sign_in::Account {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, id, toml, "main.js", js);
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == id)
            .then_some(())
    });
    host.send(PluginEvent::Enable(id.into(), true));
    wait(|| (!host.catalogues().is_empty()).then_some(()));
    let account = web_sign_in::account(id);
    host.send(PluginEvent::Shutdown);
    account
}

/// A web sign-in only to the site the plugin may sign in to: not one its plugin.toml does not
/// name, not another site than the one it names, and never a sign-in or mail service.
#[test]
fn a_web_sign_in_only_to_its_permitted_site() {
    let toml = |id: &str, site: Option<&str>| {
        let mut t = TOML
            .replace(ID, id)
            .replace("web_sign_in = \"https://127.0.0.1\"\n", "");
        if let Some(site) = site {
            t.push_str(&format!("web_sign_in = \"{site}\"\n"));
        }
        t
    };
    let asking = |cookie_site: &str| {
        let host = cookie_site.trim_start_matches("https://");
        JS.replace("https://127.0.0.1/\"", &format!("https://{host}/\""))
            .replace(
                "cookie_site: \"https://127.0.0.1\"",
                &format!("cookie_site: \"{cookie_site}\""),
            )
    };
    // No permission in plugin.toml: none.
    let a = account_of("guard-none", &toml("guard-none", None), JS);
    assert!(a.web_sign_in.is_none() && a.site.is_none());
    // Another site than the one it may sign in to: none.
    let a = account_of(
        "guard-other",
        &toml("guard-other", Some("https://music.example.com")),
        &asking("https://other.example.com"),
    );
    assert!(a.web_sign_in.is_none());
    assert_eq!(a.site.as_deref(), Some("music.example.com"));
    // Its own site: taken.
    let a = account_of(
        "guard-own",
        &toml("guard-own", Some("https://music.example.com")),
        &asking("https://music.example.com"),
    );
    assert_eq!(
        a.web_sign_in.unwrap().cookie_site,
        "https://music.example.com"
    );
    // A mail service, even when its plugin.toml names it: none.
    let a = account_of(
        "guard-mail",
        &toml("guard-mail", Some("https://mail.google.com")),
        &asking("https://mail.google.com"),
    );
    assert!(a.web_sign_in.is_none() && a.site.is_none());
}

/// A link's list file for a plugin with a web sign-in to `site` (none: no web sign-in).
fn signin_link_files(version: &str, site: Option<&str>) -> Vec<(String, Vec<u8>)> {
    use sha2::{Digest, Sha256};
    let mut toml = format!(
        "id = \"guarded\"\nname = \"Guarded\"\nversion = \"{version}\"\nentry = \"main.js\"\npermissions = [\"network\"]\n"
    );
    if let Some(site) = site {
        toml.push_str(&format!("web_sign_in = \"{site}\"\n"));
    }
    let script = "function a() {}";
    let hash = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let mut list = json!({
        "needle_plugin": 1,
        "id": "guarded",
        "name": "Guarded",
        "version": version,
        "permissions": ["network"],
        "files": [
            { "path": "plugin.toml", "sha256": hash(toml.as_bytes()) },
            { "path": "main.js", "sha256": hash(script.as_bytes()) },
        ],
    });
    if let Some(site) = site {
        list["web_sign_in"] = json!(site);
    }
    vec![
        ("/list.json".into(), list.to_string().into_bytes()),
        ("/plugin.toml".into(), toml.into_bytes()),
        ("/main.js".into(), script.as_bytes().to_vec()),
    ]
}

/// From a link: the web sign-in is a permission the offer shows; an update to the same site
/// goes in by itself, one to another site (or one that adds it) waits for a yes; a sign-in or
/// mail service is refused; a plugin.toml changed by hand to another site is not taken.
#[test]
fn a_web_sign_in_from_a_link_is_a_permission() {
    type Served = Arc<Mutex<Vec<(String, Vec<u8>)>>>;
    let files: Served = Arc::new(Mutex::new(signin_link_files("1.0.0", None)));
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
    let folder = dir.path().join("plugins");
    std::fs::create_dir_all(&folder).unwrap();
    let text = "Can sign in to music.example.com with your account and act for you there";

    // A mail service: refused, nothing offered.
    *files.lock().unwrap() = signin_link_files("1.0.0", Some("https://accounts.google.com"));
    let error = plugin_link::look(&folder, &link).unwrap_err().to_string();
    assert!(error.contains("Needle never allows that"), "{error}");

    // Installed without a web sign-in.
    *files.lock().unwrap() = signin_link_files("1.0.0", None);
    let offer = plugin_link::look(&folder, &link).unwrap();
    plugin_link::install(&folder, &offer.token).unwrap();

    // An update that adds it waits for a yes, and says why.
    *files.lock().unwrap() = signin_link_files("1.1.0", Some("https://music.example.com"));
    let updates = plugin_link::check_updates(&folder, true, chrono::Utc::now().timestamp());
    assert!(updates.applied.is_empty(), "{updates:?}");
    let waiting = updates.waiting.iter().find(|o| o.id == "guarded").unwrap();
    assert!(waiting.needs_yes);
    assert_eq!(waiting.new_permissions, [text]);
    assert!(waiting.permission_texts.iter().any(|t| t == text));
    assert_eq!(
        waiting.web_sign_in.as_deref(),
        Some("https://music.example.com")
    );
    plugin_link::install(&folder, &waiting.token).unwrap();
    let record = plugin_link::record(&folder.join("guarded")).unwrap();
    assert_eq!(
        record.web_sign_in.as_deref(),
        Some("https://music.example.com")
    );

    // An update to the same site goes in by itself.
    *files.lock().unwrap() = signin_link_files("1.1.1", Some("https://music.example.com"));
    let updates = plugin_link::check_updates(&folder, true, chrono::Utc::now().timestamp());
    assert_eq!(updates.applied.len(), 1, "{updates:?}");

    // One to another site waits; the installed version stays.
    *files.lock().unwrap() = signin_link_files("1.2.0", Some("https://other.example.com"));
    let updates = plugin_link::check_updates(&folder, true, chrono::Utc::now().timestamp());
    assert!(updates.applied.is_empty());
    let waiting = updates.waiting.iter().find(|o| o.id == "guarded").unwrap();
    assert_eq!(
        waiting.new_permissions,
        ["Can sign in to other.example.com with your account and act for you there"]
    );
    assert_eq!(
        plugin_link::record(&folder.join("guarded"))
            .unwrap()
            .version,
        "1.1.1"
    );

    // Its plugin.toml changed by hand to another site: what was said yes to counts, so none.
    let manifest_path = folder.join("guarded/plugin.toml");
    let changed = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .replace("music.example.com", "other.example.com");
    std::fs::write(&manifest_path, changed).unwrap();
    let manifest: crate::plugins::Manifest =
        toml::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    assert_eq!(
        web_sign_in::permitted(&manifest, &folder.join("guarded")),
        None
    );
}

/// A plugin whose sign-in site changes (an update the listener said yes to, or one that takes
/// the sign-in away) is signed out before it is asked anything: the core deletes every secret
/// it kept itself (this plugin's own `sign_out()` keeps them), and the listener is told.
#[test]
fn a_changed_sign_in_site_signs_the_plugin_out_first() {
    const MOVED: &str = "web-sign-in-moved";
    let toml = |site: Option<&str>| {
        let mut t = TOML
            .replace(ID, MOVED)
            .replace("web_sign_in = \"https://127.0.0.1\"\n", "");
        if let Some(site) = site {
            t.push_str(&format!("web_sign_in = \"{site}\"\n"));
        }
        t
    };
    // A plugin that keeps two secrets and deletes none at its sign-out; `album` shows them.
    let js = |host: &str| {
        JS.replace(
            "function sign_out() { delete_secret(\"cookies\"); }",
            "function sign_out() {}",
        )
        .replace(
            "  set_secret(\"cookies\", text);",
            "  set_secret(\"cookies\", text);\n  set_secret(\"other\", \"FAKEother000111\");",
        )
        .replace(
            "capabilities: [\"home\", \"song\", \"radio\"]",
            "capabilities: [\"home\", \"song\", \"radio\", \"album\"]",
        )
        .replace("https://127.0.0.1/\"", &format!("https://{host}/\""))
        .replace(
            "cookie_site: \"https://127.0.0.1\"",
            &format!("cookie_site: \"https://{host}\""),
        ) + "\nfunction album(id) { return { id: id, title: JSON.stringify([secret(\"cookies\"), secret(\"other\")]), songs: [] }; }\n"
    };
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let plugin_dir = library.directory.join("plugins").join(MOVED);
    install_plugin(
        &library,
        MOVED,
        &toml(Some("https://127.0.0.1")),
        "main.js",
        &js("127.0.0.1"),
    );
    let (host, said) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == MOVED)
            .then_some(())
    });
    host.send(PluginEvent::Enable(MOVED.into(), true));
    let account = || web_sign_in::account(MOVED);
    wait(|| account().web_sign_in.is_some().then_some(()));
    let sign_in = || {
        let before = account().changes;
        host.send(PluginEvent::SourceSignIn {
            plugin: MOVED.into(),
            fields: [(web_sign_in::COOKIES.to_string(), COOKIES.to_string())].into(),
        });
        wait(|| (account().changes > before).then_some(()));
        assert!(account().signed_in);
    };
    let kept = || {
        host.catalogue_call(MOVED, "album", vec!["a1".into()])
            .unwrap()["title"]
            .as_str()
            .unwrap()
            .to_string()
    };
    sign_in();
    assert!(kept().contains("FAKEother000111") && kept().contains("FAKEsapisid"));

    // An update to another site (the listener said yes): signed out before it runs.
    std::fs::write(
        plugin_dir.join("plugin.toml"),
        toml(Some("https://localhost")),
    )
    .unwrap();
    std::fs::write(plugin_dir.join("main.js"), js("localhost")).unwrap();
    let before = account().changes;
    host.send(PluginEvent::Reload);
    let sentence = "Signed out of Pretend Tube: it now signs in to localhost. Sign in again.";
    wait(|| (account().sign_in_error.as_deref() == Some(sentence)).then_some(()));
    let a = account();
    assert!(!a.signed_in && a.changes > before, "{a:?}");
    assert_eq!(a.web_sign_in.unwrap().cookie_site, "https://localhost");
    assert_eq!(
        kept(),
        "[null,null]",
        "every secret went, also the one it kept itself"
    );
    wait(|| {
        said.lock()
            .unwrap()
            .iter()
            .any(|s| s == sentence)
            .then_some(())
    });

    // Signed in to the new site, then an update without a sign-in: signed out again.
    sign_in();
    assert!(kept().contains("FAKEother000111"));
    std::fs::write(plugin_dir.join("plugin.toml"), toml(None)).unwrap();
    host.send(PluginEvent::Reload);
    let sentence = "Signed out of Pretend Tube: it no longer signs in.";
    wait(|| (account().sign_in_error.as_deref() == Some(sentence)).then_some(()));
    assert!(account().web_sign_in.is_none() && !account().signed_in);
    assert_eq!(kept(), "[null,null]");

    // A reload with nothing changed signs nobody out.
    std::fs::write(
        plugin_dir.join("plugin.toml"),
        toml(Some("https://localhost")),
    )
    .unwrap();
    host.send(PluginEvent::Reload);
    wait(|| account().web_sign_in.is_some().then_some(()));
    sign_in();
    let before = account().changes;
    host.send(PluginEvent::Reload);
    std::thread::sleep(Duration::from_millis(500));
    wait(|| account().web_sign_in.is_some().then_some(()));
    assert!(account().signed_in && account().changes == before);
    assert!(kept().contains("FAKEother000111"));
}

/// The values a sign-in reads on the done page (`page_values`): the apps get the plugin's paths,
/// and the plugin's `sign_in` gets the good values as fields beside the cookies, and nothing
/// else; the values are hidden in the log.
#[test]
fn page_values_reach_the_plugins_sign_in() {
    const PAGE: &str = "web-sign-in-page";
    let toml = TOML.replace(ID, PAGE);
    let js = JS
        .replace(
            "      done_cookie: \"SAPISID\",",
            "      done_cookie: \"SAPISID\",\n      page_values: { data_sync_id: \"yt.config_.DATASYNC_ID\", auth_user: \"yt.config_.SESSION_INDEX\" },",
        )
        .replace(
            "  set_secret(\"cookies\", text);",
            "  set_secret(\"cookies\", text);\n  set_secret(\"seen\", JSON.stringify(fields));\n  log(\"channel \" + fields.data_sync_id);",
        )
        .replace(
            "capabilities: [\"home\", \"song\", \"radio\"]",
            "capabilities: [\"home\", \"song\", \"radio\", \"album\"]",
        )
        + "\nfunction album(id) { return { id: id, title: secret(\"seen\") || \"\", songs: [] }; }\n";
    assert!(
        js.contains("page_values"),
        "the test plugin names its page values"
    );
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    install_plugin(&library, PAGE, &toml, "main.js", &js);
    let (host, _) = start(&library);
    wait(|| {
        host.plugins()
            .iter()
            .any(|p| p.manifest.id == PAGE)
            .then_some(())
    });
    host.send(PluginEvent::Enable(PAGE.into(), true));
    let account = || web_sign_in::account(PAGE);
    let web = wait(|| account().web_sign_in);
    assert_eq!(
        web.page_values.get("data_sync_id").map(String::as_str),
        Some("yt.config_.DATASYNC_ID")
    );
    let before = account().changes;
    host.send(PluginEvent::SourceSignIn {
        plugin: PAGE.into(),
        fields: [
            (web_sign_in::COOKIES.to_string(), COOKIES.to_string()),
            (
                "data_sync_id".to_string(),
                "FAKEpage1111||FAKEsession2222".to_string(),
            ),
            ("auth_user".to_string(), "2".to_string()),
            ("other".to_string(), "FAKEnotasked3333".to_string()),
        ]
        .into(),
    });
    wait(|| (account().changes > before).then_some(()));
    assert!(account().signed_in);
    let seen: Value = serde_json::from_str(
        host.catalogue_call(PAGE, "album", vec!["a".into()])
            .unwrap()["title"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(seen["data_sync_id"], "FAKEpage1111||FAKEsession2222");
    assert_eq!(seen["auth_user"], "2");
    assert!(
        seen.get("other").is_none(),
        "only its own page values: {seen}"
    );
    let log = crate::logfile::tapped().join("\n");
    assert!(log.contains("channel"), "the plugin's line is there");
    assert!(!log.contains("FAKEpage1111"), "the value is hidden");
}
