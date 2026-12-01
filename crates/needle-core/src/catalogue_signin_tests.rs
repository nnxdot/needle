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
"#;
/// The plugin: it keeps the cookie text, signs its requests as a browser does, and works on
/// without the account when the server no longer takes it.
const JS: &str = r#"
const ORIGIN = "https://music.example.com";
function account() { return secret("cookies"); }
function catalogue() {
  return {
    name: "Pretend Tube",
    capabilities: ["home", "song"],
    stream_only: true,
    sign_in: "web",
    signed_in: !!account(),
    web_sign_in: {
      start_url: "https://accounts.example.com/sign-in?next=music",
      done_url: "https://music.example.com/",
      cookie_site: "https://music.example.com",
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
    assert_eq!(web.done_url, "https://music.example.com/");
    assert_eq!(web.cookie_site, "https://music.example.com");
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
    assert!(!cache.exists(), "the account's answers went");

    // In again, then out: the plain Home at once, no cookie sent, no error shown.
    ended.store(false, Ordering::SeqCst);
    assert!(sign_in(&host, COOKIES).signed_in);
    assert_eq!(home_title(&host), "Your mix");
    let before = account().changes;
    host.send(PluginEvent::SourceSignOut(ID.into()));
    wait(|| (account().changes > before).then_some(()));
    let a = account();
    assert!(!a.signed_in && a.sign_in_error.is_none(), "{a:?}");
    assert!(!cache.exists());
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
