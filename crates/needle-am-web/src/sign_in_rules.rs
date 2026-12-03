//! The sign-in window's rules that do not depend on the system (a catalogue plugin's web
//! sign-in, see `needle_core::web_sign_in`): what to open, what the window says, the done page,
//! the account number, the trusted popups, the safe page values and the small scripts. The
//! Windows window (`sign_in`, WebView2) and the Linux helper (`needle-web-sign-in`, WebKitGTK)
//! both use these, so they act the same.
//!
//! Also the Linux helper's messages ([`Ask`], [`Says`]): JSON lines on its stdin and stdout.
//! The cookie text is only ever in [`Says::Done`].

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// A test page (test builds): what an https address of the test site answers.
#[derive(Clone, Debug, Default)]
pub struct TestPage {
    pub status: u16,
    /// Headers, such as `Set-Cookie` (several) and `Location`.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Test builds: pages of a made-up site `https://<name>.localhost`, answered here (no request
/// leaves the computer). The function gets the path and query. Windows only: the Linux helper
/// is tested with a local https site.
pub type TestPages = (String, Arc<dyn Fn(&str) -> TestPage + Send + Sync>);

/// What to open.
#[derive(Clone)]
pub struct SignInOptions {
    /// A folder for this window only (the web view's own data): emptied before and after.
    pub data_dir: PathBuf,
    /// The window's title ("Sign in to music.youtube.com").
    pub title: String,
    pub start_url: String,
    /// The window is done at this page: the same scheme and host, a path that starts with its.
    pub done_url: String,
    /// `https://<host>`: the one site whose cookies are read.
    pub cookie_site: String,
    pub test_pages: Option<TestPages>,
    /// The cookie that says the account is in (the core's `done_cookie`; "" = none): the
    /// window is done only on the done page with this cookie for the cookie site. Without
    /// it there, the window stays, with `waiting_line` on the page.
    pub done_cookie: String,
    pub waiting_line: String,
    /// Values the page sets for the account (the core's `page_values`): (field, dotted name in
    /// `window`), read on the done page and given in [`SignInEvent::Done`].
    pub page_values: Vec<(String, String)>,
    /// Test copies: the window is made off the screens and never comes to the front.
    pub off_screen: bool,
}

/// What the window says.
pub enum SignInEvent {
    /// It is on the screen.
    Shown,
    /// It reached the done page: the cookie site's cookies (`name=value; …`) and the account's
    /// number from the done link's `authuser`, when there.
    Done {
        cookies: String,
        auth_user: Option<String>,
        /// The page values found: (field, value).
        page_values: Vec<(String, String)>,
    },
    /// The listener closed it before the done page.
    Closed,
    /// Google refused the window ("This browser or app may not be secure").
    Refused,
    /// The system has no web view for it (Linux: WebKitGTK is not installed).
    NoWebView,
    /// It could not open or stopped (no cookie text in it).
    Failed(String),
}

impl std::fmt::Debug for SignInEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shown => write!(f, "Shown"),
            // Never the text.
            Self::Done { page_values, .. } => {
                let fields: Vec<&str> = page_values.iter().map(|(f, _)| f.as_str()).collect();
                write!(f, "Done(page values {fields:?})")
            }
            Self::Closed => write!(f, "Closed"),
            Self::Refused => write!(f, "Refused"),
            Self::NoWebView => write!(f, "NoWebView"),
            Self::Failed(e) => write!(f, "Failed({e})"),
        }
    }
}

/// Needle to the Linux helper: the first line is [`Ask::Open`]; later lines close it. The end
/// of its input (Needle gone) closes it too.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
    Open {
        title: String,
        start_url: String,
        done_url: String,
        cookie_site: String,
        done_cookie: String,
        waiting_line: String,
        page_values: Vec<(String, String)>,
        off_screen: bool,
    },
    /// Close it (no last event: Needle stopped waiting).
    Close,
    /// As the listener's press on the window's Close (tests): it closes and says `Closed`.
    PressClose,
}

/// The Linux helper to Needle, one JSON line each. The last one is `Done`, `Closed`, `Refused`
/// or `Failed`; the helper has cleared every cookie and all storage before it.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "says", rename_all = "snake_case")]
pub enum Says {
    Shown,
    /// Every cookie and all data deleted; how many cookies were left after (0), for tests.
    Cleared { cookies_left: usize },
    Done {
        cookies: String,
        auth_user: Option<String>,
        page_values: Vec<(String, String)>,
    },
    Closed,
    Refused,
    Failed { error: String },
}

impl std::fmt::Debug for Says {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shown => write!(f, "Shown"),
            Self::Cleared { cookies_left } => write!(f, "Cleared({cookies_left} left)"),
            // Never the text.
            Self::Done { page_values, .. } => {
                let fields: Vec<&str> = page_values.iter().map(|(f, _)| f.as_str()).collect();
                write!(f, "Done(page values {fields:?})")
            }
            Self::Closed => write!(f, "Closed"),
            Self::Refused => write!(f, "Refused"),
            Self::Failed { error } => write!(f, "Failed({error})"),
        }
    }
}

/// Whether `url` is the done page: the same scheme and host (and port) as `done`, and a path
/// that starts with its.
pub fn is_done_page(url: &str, done: &str) -> bool {
    let parts = |link: &str| -> Option<(String, String, String)> {
        let (scheme, rest) = link.split_once("://")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (host, tail) = rest.split_at(end);
        let path = tail.split(['?', '#']).next().unwrap_or("");
        let path = if path.is_empty() { "/" } else { path };
        Some((
            scheme.to_ascii_lowercase(),
            host.to_ascii_lowercase(),
            path.to_string(),
        ))
    };
    match (parts(url), parts(done)) {
        (Some((s, h, p)), Some((ds, dh, dp))) => s == ds && h == dh && p.starts_with(&dp),
        _ => false,
    }
}

/// The account's number from a link's `authuser=<n>` (digits only).
pub fn auth_user_of(url: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next()?;
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == "authuser")
        .map(|(_, v)| v.to_string())
        .filter(|v| !v.is_empty() && v.len() <= 3 && v.bytes().all(|b| b.is_ascii_digit()))
}

/// Google's refusal of a window it does not trust.
pub fn refused_page(url: &str) -> bool {
    url.contains("/signin/rejected") || url.contains("disallowed_useragent")
}

/// A page of Google's (where the "may not be secure" refusal is looked for).
pub fn google(url: &str) -> bool {
    let host = url
        .strip_prefix("https://")
        .and_then(|r| r.split(['/', '?', '#', ':']).next())
        .unwrap_or("")
        .to_ascii_lowercase();
    host == "google.com" || host.ends_with(".google.com")
}

/// The script that finds Google's "may not be secure" page: 1 when it is there.
pub const INSECURE_SCRIPT: &str =
    "(document.body && document.body.innerText.indexOf('may not be secure') >= 0) ? 1 : 0";

/// A link's host, in small letters.
pub fn host_of(link: &str) -> Option<String> {
    let rest = link.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// A host's registrable domain: its last two labels (three for a country's second level, as
/// `co.uk`). Enough for the services' own sites (`google.com`, `youtube.com`).
pub fn registrable(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    let take = if n >= 3 && labels[n - 1].len() == 2 && labels[n - 2].len() <= 3 {
        3
    } else {
        2
    };
    labels[n.saturating_sub(take)..].join(".")
}

/// `host` is `domain` or one of its subdomains.
pub fn under(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// The service's own sites (the registrable domains of the start page and the cookie site):
/// their popups load in the sign-in window; any other new window is refused.
pub fn trusted_sites(start_url: &str, cookie_site: &str) -> Vec<String> {
    [start_url, cookie_site]
        .iter()
        .filter_map(|link| host_of(link).map(|h| registrable(&h)))
        .collect()
}

/// A new window's link loads in the sign-in window: https, on one of the trusted sites.
pub fn trusted_popup(url: &str, trusted: &[String]) -> bool {
    url.starts_with("https://") && host_of(url).is_some_and(|h| trusted.iter().any(|d| under(&h, d)))
}

/// The window opens only these: https pages (and the empty page).
pub fn allowed_page(url: &str) -> bool {
    url.starts_with("https://") || url == "about:blank"
}

/// The page is on the cookie site's own site (the done page may be loaded from there).
pub fn next_to_done(current: &str, cookie_site: &str) -> bool {
    host_of(current)
        .is_some_and(|h| host_of(cookie_site).is_some_and(|c| under(&h, &registrable(&c))))
}

/// The page values a plugin may ask for (the core checks them too): at most 4; a field is a
/// plain name; a path is up to 8 identifier parts joined by dots (never a call).
pub fn safe_page_values(asked: &[(String, String)]) -> Vec<(String, String)> {
    let field_ok = |f: &str| {
        !f.is_empty() && f.len() <= 32 && f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    let part_ok = |p: &str| {
        !p.is_empty()
            && !p.as_bytes()[0].is_ascii_digit()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
    };
    asked
        .iter()
        .filter(|(f, p)| field_ok(f) && p.split('.').count() <= 8 && p.split('.').all(part_ok))
        .take(4)
        .cloned()
        .collect()
}

/// One small script that only reads those dotted names from `window`, and gives the strings
/// and numbers it found as a JSON text.
pub fn values_script(paths: &[(String, String)]) -> String {
    let map: serde_json::Map<String, serde_json::Value> = paths
        .iter()
        .map(|(f, p)| (f.clone(), serde_json::Value::from(p.as_str())))
        .collect();
    let paths = serde_json::Value::Object(map).to_string();
    format!(
        "(function(){{var p={paths},o={{}};for(var k in p){{var v=window,a=p[k].split('.');\
         for(var i=0;i<a.length&&v!==null&&v!==undefined;i++){{v=v[a[i]];}}\
         if(typeof v==='string'||typeof v==='number'){{o[k]=String(v);}}}}return JSON.stringify(o);}})()"
    )
}

/// The script's answer (the web view gives the JSON of its result: a JSON text in a string).
pub fn read_values(answer: &str) -> Vec<(String, String)> {
    let text: String = serde_json::from_str(answer).unwrap_or_default();
    let map: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&text).unwrap_or_default();
    map.into_iter().filter(|(_, v)| !v.is_empty()).collect()
}

/// Whether a `name=value; …` text holds a cookie of this name.
pub fn has_cookie(text: &str, name: &str) -> bool {
    text.split(';')
        .filter_map(|part| part.trim().split_once('='))
        .any(|(n, _)| n == name)
}

/// What the bar's "Finish sign-in" sends.
pub const FINISH_MESSAGE: &str = "needle-finish-sign-in";

/// A bar on top of the page: a plain line (the done page while the account is not in yet),
/// or "Finish sign-in" (the account is in on the service's pages: it loads the done page).
pub fn bar_script(line: Option<&str>, button: bool) -> String {
    let text = serde_json::to_string(line.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let message = serde_json::to_string(FINISH_MESSAGE).unwrap_or_default();
    format!(
        "(function(){{var d=document.getElementById('needle-bar');if(!d){{d=document.createElement('div');d.id='needle-bar';\
         d.style.cssText='position:fixed;left:0;right:0;top:0;z-index:2147483647;padding:10px 16px;font:15px system-ui,sans-serif;background:#1f1f1f;color:#fff;display:flex;gap:12px;align-items:center;justify-content:center';\
         (document.body||document.documentElement).appendChild(d);}}d.textContent={text};\
         if({button}){{var b=document.createElement('button');b.textContent='Finish sign-in';\
         b.style.cssText='font:15px system-ui,sans-serif;padding:6px 14px;border-radius:16px;border:0;background:#fff;color:#111;cursor:pointer';\
         b.onclick=function(){{window.ipc.postMessage({message});}};d.appendChild(b);}}}})();"
    )
}

/// The account's number for the done event: the page's own (`auth_user` page value) wins over
/// the done link's `authuser`.
pub fn auth_user_for(page_values: &[(String, String)], current: &str) -> Option<String> {
    page_values
        .iter()
        .find(|(f, _)| f == "auth_user")
        .map(|(_, v)| v.clone())
        .or_else(|| auth_user_of(current))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_done_page_and_its_account() {
        let done = "https://music.youtube.com/";
        assert!(is_done_page("https://music.youtube.com/", done));
        assert!(is_done_page("https://music.youtube.com/?authuser=1", done));
        assert!(is_done_page("https://MUSIC.youtube.com/library", done));
        assert!(!is_done_page("http://music.youtube.com/", done));
        assert!(!is_done_page(
            "https://music.youtube.com.evil.example/",
            done
        ));
        assert!(!is_done_page("https://accounts.google.com/", done));
        assert!(is_done_page(
            "https://site.localhost/done?x=1",
            "https://site.localhost/done"
        ));
        assert!(!is_done_page(
            "https://site.localhost/start",
            "https://site.localhost/done"
        ));
        assert_eq!(
            auth_user_of("https://music.youtube.com/?authuser=2").as_deref(),
            Some("2")
        );
        assert_eq!(
            auth_user_of("https://music.youtube.com/?a=1&authuser=x"),
            None
        );
        assert_eq!(auth_user_of("https://music.youtube.com/"), None);
        assert!(has_cookie("A=1; SAPISID=x; B=2", "SAPISID"));
        assert!(!has_cookie("A=1; XSAPISID=x", "SAPISID"));
        assert!(!has_cookie("", "SAPISID"));
        let got = vec![("auth_user".to_string(), "3".to_string())];
        assert_eq!(
            auth_user_for(&got, "https://x.example/?authuser=1").as_deref(),
            Some("3")
        );
        assert_eq!(
            auth_user_for(&[], "https://x.example/?authuser=1").as_deref(),
            Some("1")
        );
    }

    #[test]
    fn trusted_popups_and_page_values() {
        let h = host_of("https://accounts.google.com/signin?x=1").unwrap();
        assert_eq!(registrable(&h), "google.com");
        assert_eq!(registrable("music.youtube.com"), "youtube.com");
        assert_eq!(registrable("www.example.co.uk"), "example.co.uk");
        assert!(under("www.youtube.com", "youtube.com") && under("youtube.com", "youtube.com"));
        assert!(!under("evilyoutube.com", "youtube.com"));
        let trusted = trusted_sites(
            "https://accounts.google.com/ServiceLogin",
            "https://music.youtube.com",
        );
        assert_eq!(trusted, vec!["google.com", "youtube.com"]);
        assert!(trusted_popup("https://www.youtube.com/x", &trusted));
        assert!(!trusted_popup("http://www.youtube.com/x", &trusted));
        assert!(!trusted_popup("https://evil.example/x", &trusted));
        assert!(allowed_page("https://a.example/") && allowed_page("about:blank"));
        assert!(!allowed_page("http://a.example/") && !allowed_page("file:///etc/passwd"));
        assert!(next_to_done("https://www.youtube.com/", "https://music.youtube.com"));
        assert!(!next_to_done("https://accounts.google.com/", "https://music.youtube.com"));
        let asked = vec![
            (
                "data_sync_id".to_string(),
                "yt.config_.DATASYNC_ID".to_string(),
            ),
            (
                "auth_user".to_string(),
                "yt.config_.SESSION_INDEX".to_string(),
            ),
            ("bad".to_string(), "alert(1)".to_string()),
            ("bad2".to_string(), "a.b.c.d.e.f.g.h.i".to_string()),
        ];
        let safe = safe_page_values(&asked);
        assert_eq!(safe.len(), 2);
        let answer =
            serde_json::to_string(r#"{"data_sync_id":"123||456","auth_user":"1"}"#).unwrap();
        assert_eq!(
            read_values(&answer),
            vec![
                ("auth_user".to_string(), "1".to_string()),
                ("data_sync_id".to_string(), "123||456".to_string())
            ]
        );
    }

    #[test]
    fn the_helper_messages_never_print_the_cookies() {
        let done = Says::Done {
            cookies: "SID=secret-value".into(),
            auth_user: Some("1".into()),
            page_values: vec![("data_sync_id".into(), "x".into())],
        };
        assert!(!format!("{done:?}").contains("secret-value"));
        let line = serde_json::to_string(&done).unwrap();
        assert_eq!(serde_json::from_str::<Says>(&line).unwrap(), done);
        let ask: Ask = serde_json::from_str(r#"{"ask":"close"}"#).unwrap();
        assert_eq!(ask, Ask::Close);
        let event = SignInEvent::Done {
            cookies: "SID=secret-value".into(),
            auth_user: None,
            page_values: vec![],
        };
        assert!(!format!("{event:?}").contains("secret-value"));
    }
}
