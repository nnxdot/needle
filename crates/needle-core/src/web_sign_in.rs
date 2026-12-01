//! A catalogue plugin's sign-in through the service's own web page.
//!
//! The listener signs in on the service's page in a web window of the app; the app gives the
//! window's cookies of the plugin's site to the plugin, which keeps them and signs its requests
//! as a browser does. The listener never sees or types a cookie.
//!
//! # What the plugin does
//!
//! - `catalogue()` gives `sign_in: "web"`, `signed_in` (true while it has an account), and
//!   `web_sign_in: { start_url, done_url, cookie_site }`: the page to open, the page that
//!   says the sign-in is done, and the site whose cookies it needs (`https://<host>`, no path).
//!   Only https; `done_url` is on the cookie site. Without a good `web_sign_in`, nothing here
//!   applies (the apps show no web sign-in).
//! - `sign_in(fields)`: `fields.cookies` is the `Cookie:` header text of the cookie site
//!   (`name=value; name=value`), and `fields.auth_user` the account's number when the app knew
//!   it (digits; often missing: then the first account). The plugin checks them (it throws when
//!   it cannot use them) and keeps them with `set_secret`.
//! - `sign_out()`: it deletes what it kept (`delete_secret`).
//! - `answers_changed()` (a host function): its answers are not what they were (the session
//!   ended: the service no longer takes the cookies). The plugin deletes them first and goes on
//!   without an account; it never stops working. The core reads `catalogue()` again.
//! - It sends the `Cookie` and `Authorization` headers itself with `http_request(s)`;
//!   `sha1(text)` (a host function) gives the hex hash a signature needs; `low_data()` (a host
//!   function) says whether Low data mode is on now (then it picks no large formats).
//! - With the account it may say more of its answers: `liked` (true or false) on a song, and
//!   `subscribed` on an artist page (the core keeps both apart from the songs and artists, as
//!   [`liked`] and [`subscribed`], and forgets them when the account changes); `artists` in
//!   `library(page)`; and `history()`, the account's recently played songs (a list of songs).
//! - What it can write to the account, in `catalogue()`'s `capabilities`: "history" (it has
//!   `history()`), "like" (`like_song(id, liked)`: Needle's heart on its songs, see
//!   [`crate::likes`]) and "playlists" (the account's playlists in Needle, read and written:
//!   see [`crate::plugin_playlists`]).
//!
//! # What the core does
//!
//! - It reads `signed_in` and `web_sign_in` from `catalogue()` each time it reads that, and
//!   keeps them with a sign-in error and a count of account changes ([`account`]).
//! - A sign-in (`PluginEvent::SourceSignIn` with the field [`COOKIES`]): it checks the text
//!   ([`check_cookies`]), hides it in every log ([`crate::logfile::hide_secret`]), calls the
//!   plugin's `sign_in`, reads `catalogue()` again, and keeps the result: no error when
//!   `signed_in` became true, else the plugin's sentence or "Signing in did not work".
//! - A sign-out (`PluginEvent::SourceSignOut`): it calls the plugin's `sign_out` and reads
//!   `catalogue()` again. The source's songs in the library stay.
//! - After a sign-in, a sign-out or `answers_changed()`: what it kept of the source's answers
//!   goes ([`forget_answers`]: links got ready, a rest the source asked for, the plugin's own
//!   cache), and the count goes up, so the apps load Home and the source's pages again.
//! - A session that ended (signed in before, not now, and the listener did not sign out): the
//!   error is "Signed out of <source>. Sign in again.", and the apps get it as a message too.
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    sync::{LazyLock, Mutex},
};

/// The field of a web sign-in: the `Cookie:` header text of the plugin's cookie site.
pub const COOKIES: &str = "cookies";
/// An optional field of a web sign-in: the account's number on the service, when the done page
/// says it (its link's `authuser`, as "1"); digits only, else left out.
pub const AUTH_USER: &str = "auth_user";
/// The longest cookie text taken.
pub const MOST_COOKIE_TEXT: usize = 16 * 1024;
/// The longest link of a web sign-in.
const MOST_LINK: usize = 2000;

/// Where a plugin signs in on the web (see the module notes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebSignIn {
    /// The page the web window opens first.
    pub start_url: String,
    /// The window is done when it reaches this page (the same scheme and host, a path that
    /// starts with this one's).
    pub done_url: String,
    /// The site whose cookies the app reads: `https://<host>`.
    pub cookie_site: String,
}

fn https(link: &str) -> Option<reqwest::Url> {
    let link = link.trim();
    if link.len() > MOST_LINK {
        return None;
    }
    let url = reqwest::Url::parse(link).ok()?;
    (url.scheme() == "https" && url.host_str().is_some_and(|h| !h.is_empty())).then_some(url)
}

impl WebSignIn {
    /// Read `catalogue()`'s `web_sign_in`. `None` when a link is missing or not https, the
    /// cookie site has a path, a query or a name before its host, or `done_url` is on another
    /// host.
    pub fn from_value(value: &Value) -> Option<Self> {
        let text = |key: &str| value[key].as_str().map(str::trim).unwrap_or_default();
        let start = https(text("start_url"))?;
        let done = https(text("done_url"))?;
        let site = https(text("cookie_site"))?;
        let bare = site.path() == "/"
            && site.query().is_none()
            && site.fragment().is_none()
            && site.username().is_empty()
            && site.password().is_none()
            && site.port().is_none();
        if !bare || done.host_str() != site.host_str() || done.port() != site.port() {
            return None;
        }
        Some(Self {
            start_url: start.to_string(),
            done_url: done.to_string(),
            cookie_site: format!("https://{}", site.host_str()?),
        })
    }
}

/// A catalogue source's account, as the apps show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// It has an account now (its `catalogue()` said `signed_in`).
    pub signed_in: bool,
    /// Its web sign-in, when it has one.
    pub web_sign_in: Option<WebSignIn>,
    /// Why the last sign-in did not work, or "Signed out of <source>. Sign in again." after
    /// its session ended. `None` after a sign-in that worked and after the listener's sign-out.
    pub sign_in_error: Option<String>,
    /// How often its answers changed in this run (a sign-in, a sign-out, a session that ended):
    /// when it is not the number an app saw, its Home, pages and results are old.
    pub changes: u64,
    /// What it said it can do with an account (its `capabilities`): `history()`, likes, the
    /// account's playlists. Only while `signed_in` (see [`Account::can`]).
    pub declared: Abilities,
}

/// What a source can do with the listener's account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    /// `history()`: the account's recently played songs.
    pub history: bool,
    /// `like_song(id, liked)`: Needle's heart on its songs.
    pub like: bool,
    /// `create_playlist`, `edit_playlist`, `delete_playlist`: the account's playlists in Needle.
    pub playlists: bool,
}

impl Account {
    /// What it can do now: what it said, while it is signed in.
    pub fn can(&self) -> Abilities {
        if self.signed_in {
            self.declared
        } else {
            Abilities::default()
        }
    }
}

static ACCOUNTS: LazyLock<Mutex<HashMap<String, Account>>> = LazyLock::new(Default::default);

fn accounts() -> std::sync::MutexGuard<'static, HashMap<String, Account>> {
    ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A source's account (all empty for a source that has none).
pub fn account(source: &str) -> Account {
    accounts().get(source).cloned().unwrap_or_default()
}

/// What `catalogue()` said now (`about` is its answer).
pub(crate) fn read(source: &str, about: &Value, web_sign_in: Option<WebSignIn>) {
    let names: Vec<&str> = about["capabilities"]
        .as_array()
        .map(|all| all.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let has = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
    let mut all = accounts();
    let account = all.entry(source.to_string()).or_default();
    account.signed_in = about["signed_in"].as_bool().unwrap_or(false);
    account.web_sign_in = web_sign_in;
    account.declared = Abilities {
        history: has("history"),
        like: has("like"),
        playlists: has("playlists"),
    };
}

/// The sources signed in now (their playlist changes that wait try again on a network back).
pub(crate) fn signed_in_sources() -> Vec<String> {
    accounts()
        .iter()
        .filter(|(_, a)| a.signed_in)
        .map(|(id, _)| id.clone())
        .collect()
}

// ---- The account's own marks -----------------------------------------------------------------

/// The account's marks on items, kept apart from the items (which are the same for every
/// account): a song liked or not, an artist subscribed or not. By source and the item's id.
type Marks = LazyLock<Mutex<HashMap<(String, String), bool>>>;
static LIKED: Marks = LazyLock::new(Default::default);
static SUBSCRIBED: Marks = LazyLock::new(Default::default);
/// The most marks kept for each kind; past it, all go (they come again with the next answers).
const MOST_MARKS: usize = 20_000;

fn mark(marks: &Marks, source: &str, id: &str, on: bool) {
    let mut all = marks.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= MOST_MARKS {
        all.clear();
    }
    all.insert((source.to_string(), id.to_string()), on);
}

fn marked(marks: &Marks, source: &str, id: &str) -> Option<bool> {
    marks
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(source.to_string(), id.to_string()))
        .copied()
}

/// A source's answer, or the listener's like, said whether the account likes a song.
pub fn note_liked(source: &str, song: &str, liked: bool) {
    mark(&LIKED, source, song, liked);
}

/// Whether the account likes a song of the source, as its answers (or the listener's last like)
/// said; `None` while not known.
pub fn liked(source: &str, song: &str) -> Option<bool> {
    marked(&LIKED, source, song)
}

pub(crate) fn note_subscribed(source: &str, artist: &str, subscribed: bool) {
    mark(&SUBSCRIBED, source, artist, subscribed);
}

/// Whether the account follows an artist of the source, as its artist page said.
pub fn subscribed(source: &str, artist: &str) -> Option<bool> {
    marked(&SUBSCRIBED, source, artist)
}

fn forget_marks(source: &str) {
    for marks in [&LIKED, &SUBSCRIBED] {
        marks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(s, _), _| s != source);
    }
}

pub(crate) fn set_error(source: &str, error: Option<String>) {
    accounts()
        .entry(source.to_string())
        .or_default()
        .sign_in_error = error;
}

/// The source's answers changed: what was kept of them goes, and the count goes up.
pub(crate) fn changed(source: &str) {
    forget_answers(source);
    accounts().entry(source.to_string()).or_default().changes += 1;
}

/// What the core keeps of a source's answers that may differ with its account: the links got
/// ready ahead, a rest it asked for, and the account's marks (liked, subscribed). (The plugin's
/// own cache goes at the plugin thread; the account's playlists leave Needle at a sign-out.)
/// Song facts that are the same for every account stay: a song's pair, its "no video", its
/// pictures, its sound's shape, the sound kept on this device.
pub(crate) fn forget_answers(source: &str) {
    crate::sources::forget_answers(source);
    forget_marks(source);
}

/// Plugins that called `answers_changed()`, not yet handled.
static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The plugin `plugin` called `answers_changed()`.
pub(crate) fn said_changed(plugin: &str) {
    SAID.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(plugin.to_string());
}

/// The plugins that called `answers_changed()` since the last time.
pub(crate) fn take_said() -> Vec<String> {
    std::mem::take(&mut *SAID.lock().unwrap_or_else(|e| e.into_inner()))
        .into_iter()
        .collect()
}

/// A sign-in or sign-out handles the plugin's changes itself.
pub(crate) fn forget_said(plugin: &str) {
    SAID.lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(plugin);
}

/// Check a web sign-in's fields: the cookie text there, one line, at most
/// [`MOST_COOKIE_TEXT`]. Every field is hidden from the logs from now on.
pub(crate) fn check_cookies(
    fields: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    for value in fields.values() {
        crate::logfile::hide_secret(value);
    }
    fields.retain(|key, value| {
        key != AUTH_USER
            || (!value.is_empty() && value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit()))
    });
    let cookies = fields.get(COOKIES).map(|c| c.trim()).unwrap_or_default();
    if cookies.is_empty()
        || cookies.len() > MOST_COOKIE_TEXT
        || cookies.chars().any(|c| c.is_control())
        || !cookies.contains('=')
    {
        return Err("Signing in did not work".into());
    }
    Ok(())
}

/// The sentence after a session ended.
pub(crate) fn signed_out_sentence(name: &str) -> String {
    format!("Signed out of {name}. Sign in again.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_web_sign_in_takes_https_links_on_its_cookie_site_only() {
        let good = json!({
            "start_url": "https://accounts.example.com/sign-in?next=music",
            "done_url": "https://music.example.com/",
            "cookie_site": "https://music.example.com",
        });
        let read = WebSignIn::from_value(&good).unwrap();
        assert_eq!(read.cookie_site, "https://music.example.com");
        assert_eq!(read.done_url, "https://music.example.com/");
        let with = |key: &str, value: &str| {
            let mut v = good.clone();
            v[key] = json!(value);
            WebSignIn::from_value(&v)
        };
        assert!(with("start_url", "http://accounts.example.com/").is_none());
        assert!(with("done_url", "https://other.example.com/").is_none());
        assert!(with("cookie_site", "https://music.example.com/path").is_none());
        assert!(with("cookie_site", "https://user@music.example.com").is_none());
        assert!(with("cookie_site", "file:///etc").is_none());
        assert!(with("start_url", "").is_none());
        assert!(WebSignIn::from_value(&Value::Null).is_none());
    }

    #[test]
    fn the_accounts_marks_go_with_its_answers() {
        note_liked("marks-test", "s1", true);
        note_subscribed("marks-test", "a1", true);
        note_liked("marks-other", "s1", false);
        assert_eq!(liked("marks-test", "s1"), Some(true));
        assert_eq!(subscribed("marks-test", "a1"), Some(true));
        changed("marks-test");
        assert_eq!(liked("marks-test", "s1"), None);
        assert_eq!(subscribed("marks-test", "a1"), None);
        assert_eq!(
            liked("marks-other", "s1"),
            Some(false),
            "another source's stay"
        );
        // What it said it can do counts only while signed in.
        read(
            "marks-test",
            &json!({ "capabilities": ["like", "History"], "signed_in": false }),
            None,
        );
        let a = account("marks-test");
        assert!(a.declared.like && a.declared.history && !a.declared.playlists);
        assert_eq!(a.can(), Abilities::default());
        read(
            "marks-test",
            &json!({ "capabilities": ["like"], "signed_in": true }),
            None,
        );
        assert!(account("marks-test").can().like);
    }

    #[test]
    fn a_cookie_text_is_one_line_with_values() {
        let fields = |text: &str| std::collections::BTreeMap::from([(COOKIES.into(), text.into())]);
        assert!(check_cookies(&mut fields("A=1; B=2")).is_ok());
        assert!(check_cookies(&mut fields("")).is_err());
        assert!(check_cookies(&mut fields("A=1\r\nX-Other: 2")).is_err());
        assert!(check_cookies(&mut fields("no value")).is_err());
        assert!(check_cookies(&mut fields(&"A=1;".repeat(5000))).is_err());
        assert!(check_cookies(&mut Default::default()).is_err());
        // The account's number: digits only, else left out.
        for (given, kept) in [
            ("1", true),
            ("12", true),
            ("x", false),
            ("1; A=2", false),
            ("", false),
        ] {
            let mut f = fields("A=1");
            f.insert(AUTH_USER.into(), given.into());
            check_cookies(&mut f).unwrap();
            assert_eq!(f.contains_key(AUTH_USER), kept, "{given}");
        }
    }
}
