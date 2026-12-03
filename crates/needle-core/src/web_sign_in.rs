//! A catalogue plugin's sign-in through the service's own web page.
//!
//! The listener signs in on the service's page in a web window of the app; the app gives the
//! window's cookies of the plugin's site to the plugin, which keeps them and signs its requests
//! as a browser does. The listener never sees or types a cookie.
//!
//! # The permission
//!
//! A web sign-in is a permission, as `network` is: `web_sign_in = "https://<host>"` in its
//! plugin.toml (and the same in a link's list file). The listener reads it before the yes
//! ([`permission_text`]); an update that adds or changes it waits for a yes again. The core
//! takes a `catalogue()`'s `web_sign_in` only when its `cookie_site` is that site (a plugin
//! from a link: the site the listener said yes to; one put in the plugins folder by hand: the
//! site its plugin.toml names), and never a site of a sign-in or mail service ([`blocked`]).
//! A plugin with a web sign-in sends `Cookie` and `Authorization` only to that site's host:
//! to any other host they are left out of the request, and the log says so (without them).
//! The app reads the cookies of that one site only.
//!
//! # What the plugin does
//!
//! - `catalogue()` gives `sign_in: "web"`, `signed_in` (true while it has an account), and
//!   `web_sign_in: { start_url, done_url, cookie_site, done_cookie }`: the page to open, the
//!   page that says the sign-in is done, the site whose cookies it needs (`https://<host>`, no
//!   path), and (optional) the name of a cookie that must be on that site before the sign-in
//!   counts as done (the service's own session cookie; a plain cookie name, at most 64).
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

/// Sites of sign-in and mail services: never a plugin's cookie site, for a site or any host
/// under it. Their session is the listener's whole account.
pub const BLOCKED_DOMAINS: &[&str] = &[
    "google.com",
    "gmail.com",
    "googlemail.com",
    "apple.com",
    "icloud.com",
    "live.com",
    "outlook.com",
    "hotmail.com",
    "microsoftonline.com",
    "microsoft.com",
    "yahoo.com",
    "proton.me",
    "protonmail.com",
];

/// Whether a host is a sign-in or mail service's ([`BLOCKED_DOMAINS`]).
pub fn blocked(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    BLOCKED_DOMAINS.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|under| under.ends_with('.'))
    })
}

/// The host of a web sign-in's site as a plugin.toml or a list file names it
/// (`https://<host>`, no path, port, query or name), or why it cannot be one.
pub fn site_host(site: &str) -> Result<String, String> {
    let url = https(site).ok_or("A web sign-in's site must be an https link")?;
    let bare = url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none();
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if !bare || host.is_empty() {
        return Err("A web sign-in's site is https://<host>, with nothing after the host".into());
    }
    if blocked(&host) {
        return Err(format!(
            "The plugin asks to sign in to {host}, a sign-in or mail service. Needle never allows that."
        ));
    }
    Ok(host)
}

/// The permission as the listener reads it, before the yes.
pub fn permission_text(host: &str) -> String {
    format!("Can sign in to {host} with your account and act for you there")
}

/// The site a plugin may sign in to (its host): the one the listener said yes to for a plugin
/// from a link (its record), else the one its plugin.toml names; none for a blocked or bad site.
pub fn permitted(manifest: &crate::plugins::Manifest, folder: &std::path::Path) -> Option<String> {
    let site = match crate::plugin_link::record(folder) {
        Some(record) => record.web_sign_in,
        None => manifest.web_sign_in.clone(),
    }?;
    // What the plugin says now must be what was said yes to.
    if manifest.web_sign_in.as_deref() != Some(site.as_str()) {
        return None;
    }
    site_host(&site).ok()
}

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
    /// A cookie that must be on `cookie_site` before the sign-in counts as done (the service's
    /// own session cookie): the window waits at `done_url` until it is there. "" when the
    /// plugin names none: the address alone says done.
    pub done_cookie: String,
    /// Values the done page holds that the sign-in needs beside the cookies (an account's
    /// chosen channel): each field's dotted path of `window` properties (`yt.config_.X`). The
    /// app reads them there and sends them as fields beside `cookies`; the plugin gets each as
    /// `fields.<field>` (see [`check_cookies`]). At most [`MOST_PAGE_VALUES`].
    pub page_values: std::collections::BTreeMap<String, String>,
}

/// The most `page_values` a web sign-in may name.
pub const MOST_PAGE_VALUES: usize = 4;
/// The longest field name of a page value.
const MOST_FIELD_NAME: usize = 32;
/// The most parts a page value's path may have.
const MOST_PATH_PARTS: usize = 8;
/// The longest page value an app may send.
pub const MOST_PAGE_VALUE: usize = 256;

/// A page value's field: 1 to 32 letters, digits or `_`; never `cookies`.
fn field_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MOST_FIELD_NAME
        && name != COOKIES
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A page value's path: 1 to 8 identifier parts (letters, digits, `_`, `$`; not starting with a
/// digit) joined by `.`. Never a call, an index or anything else.
fn value_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('.').collect();
    parts.len() <= MOST_PATH_PARTS
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.as_bytes()[0].is_ascii_digit()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
        })
}

/// A value an app read from the done page: at most 256 letters, digits and `-_|.:`.
fn page_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MOST_PAGE_VALUE
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_|.:".contains(&b))
}

/// `catalogue()`'s `page_values`: the good entries (a bad field or path is left out, the rest
/// stays), at most [`MOST_PAGE_VALUES`] (the first in name order).
fn page_values_of(value: &Value) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for (field, path) in value.as_object().into_iter().flatten() {
        let Some(path) = path.as_str().map(str::trim) else {
            continue;
        };
        if field_name(field) && value_path(path) && out.len() < MOST_PAGE_VALUES {
            out.insert(field.clone(), path.to_string());
        }
    }
    out
}

/// The longest cookie name a `done_cookie` may be.
const MOST_COOKIE_NAME: usize = 64;

/// A plain cookie name: 1 to 64 token characters (letters, digits, and !#$%&'*+-.^_`|~).
fn cookie_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MOST_COOKIE_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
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
    /// Read `catalogue()`'s `web_sign_in` for a plugin that may sign in to `site` (a host):
    /// `None` when its cookie site is not that site, or the links are not good (see
    /// [`WebSignIn::from_value`]).
    pub fn permitted(value: &Value, site: Option<&str>) -> Option<Self> {
        let web = Self::from_value(value)?;
        let host = web.cookie_site.trim_start_matches("https://");
        (Some(host) == site && !blocked(host)).then_some(web)
    }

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
        // A named cookie must be a plain cookie name; a bad one is no web sign-in.
        let done_cookie = match &value["done_cookie"] {
            Value::Null => String::new(),
            Value::String(name) if cookie_name(name.trim()) => name.trim().to_string(),
            _ => return None,
        };
        Some(Self {
            start_url: start.to_string(),
            done_url: done.to_string(),
            cookie_site: format!("https://{}", site.host_str()?),
            done_cookie,
            page_values: page_values_of(&value["page_values"]),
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
    /// The host of the site it may sign in to (see [`permitted`]): its `web_sign_in` must be
    /// that site.
    pub site: Option<String>,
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

/// What `catalogue()` said now (`about` is its answer), for a plugin that may sign in to `site`.
pub(crate) fn read(
    source: &str,
    about: &Value,
    web_sign_in: Option<WebSignIn>,
    site: Option<String>,
) {
    let names: Vec<&str> = about["capabilities"]
        .as_array()
        .map(|all| all.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let has = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
    let mut all = accounts();
    let account = all.entry(source.to_string()).or_default();
    account.signed_in = about["signed_in"].as_bool().unwrap_or(false);
    account.web_sign_in = web_sign_in;
    account.site = site;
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

/// The plugins that called `answers_changed()` since the last time, of those `mine` says are
/// this plugin host's (another host's stay for it).
pub(crate) fn take_said(mine: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all = SAID.lock().unwrap_or_else(|e| e.into_inner());
    let taken: Vec<String> = all.iter().filter(|id| mine(id)).cloned().collect();
    for id in &taken {
        all.remove(id);
    }
    taken
}

/// A sign-in or sign-out handles the plugin's changes itself.
pub(crate) fn forget_said(plugin: &str) {
    SAID.lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(plugin);
}

/// Check a web sign-in's fields: the cookie text there, one line, at most
/// [`MOST_COOKIE_TEXT`]; `auth_user` digits only; each of the plugin's `page_values` (named in
/// `page_fields`) a good page value. A bad one, and a field of no such name, is left out. Every
/// field is hidden from the logs from now on.
pub(crate) fn check_cookies(
    fields: &mut std::collections::BTreeMap<String, String>,
    page_fields: &[String],
) -> Result<(), String> {
    for value in fields.values() {
        crate::logfile::hide_secret(value);
    }
    fields.retain(|key, value| {
        let value = value.trim();
        if key == COOKIES {
            true
        } else if key == AUTH_USER {
            !value.is_empty() && value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit())
        } else {
            page_fields.contains(key) && page_value(value)
        }
    });
    for value in fields.values_mut() {
        let trimmed = value.trim();
        if trimmed.len() != value.len() {
            *value = trimmed.to_string();
        }
    }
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

// ---- A site that changed -----------------------------------------------------------------------

/// Where the site a plugin's account belongs to is kept: the host it was signed in to.
fn site_key(plugin: &str) -> String {
    format!("web-sign-in-site:{plugin}")
}

/// Where the names of a plugin's secrets are kept (so the core can delete them all itself).
fn keys_key(plugin: &str) -> String {
    format!("plugin-secret-keys:{plugin}")
}

/// Names a web sign-in plugin may keep its account under, deleted even when not noted (a
/// plugin that kept them before the names were noted).
const USUAL_KEYS: &[&str] = &["account", "cookies", "auth_user"];

/// A plugin kept a secret under `key`.
pub(crate) fn note_secret_key(library: &crate::database::Library, plugin: &str, key: &str) {
    let mut keys: BTreeSet<String> = library
        .get_json(&keys_key(plugin))
        .ok()
        .flatten()
        .unwrap_or_default();
    if keys.insert(key.to_string()) {
        let _ = library.set_json(&keys_key(plugin), &keys);
    }
}

/// The plugin's account is signed in to `site` (a host): kept, to see a change of site later.
pub(crate) fn note_signed_in(library: &crate::database::Library, plugin: &str, site: &str) {
    let kept: Option<String> = library.get_json(&site_key(plugin)).ok().flatten();
    if kept.as_deref() != Some(site) {
        let _ = library.set_json(&site_key(plugin), &site);
    }
}

/// The plugin has no account any more.
pub(crate) fn note_signed_out(library: &crate::database::Library, plugin: &str) {
    let _ = library.delete_json(&site_key(plugin));
}

/// The site the plugin's account belongs to, when it is not `now` (the site it may sign in to
/// now): an update changed it or took it away, or its record and plugin.toml no longer agree.
pub(crate) fn site_changed(
    library: &crate::database::Library,
    plugin: &str,
    now: Option<&str>,
) -> Option<String> {
    let kept: Option<String> = library.get_json(&site_key(plugin)).ok().flatten();
    kept.filter(|old| Some(old.as_str()) != now)
}

/// Delete every secret the plugin kept (the names it used, and the usual ones), whatever the
/// plugin does itself.
pub(crate) fn forget_secrets(library: &crate::database::Library, plugin: &str) {
    let mut keys: BTreeSet<String> = library
        .get_json(&keys_key(plugin))
        .ok()
        .flatten()
        .unwrap_or_default();
    keys.extend(USUAL_KEYS.iter().map(|k| k.to_string()));
    for key in &keys {
        if let Err(error) = crate::secrets::plugin::delete(plugin, key) {
            crate::logfile::warn(format!(
                "[plugin {plugin}] A secret could not be deleted: {error:#}"
            ));
        }
    }
    let _ = library.delete_json(&keys_key(plugin));
}

/// The sentence after a site change signed a plugin out.
pub(crate) fn site_changed_sentence(name: &str, now: Option<&str>) -> String {
    match now {
        Some(host) => format!("Signed out of {name}: it now signs in to {host}. Sign in again."),
        None => format!("Signed out of {name}: it no longer signs in."),
    }
}

/// Messages for the listener from the plugin thread's reads (sent after the event).
static NOTICES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// A sentence for the listener about the plugin `plugin`.
pub(crate) fn tell(plugin: &str, sentence: String) {
    NOTICES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((plugin.to_string(), sentence));
}

/// The sentences about the plugins `mine` says are this plugin host's.
pub(crate) fn take_notices(mine: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all = NOTICES.lock().unwrap_or_else(|e| e.into_inner());
    let (taken, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut *all)
        .into_iter()
        .partition(|(plugin, _)| mine(plugin));
    *all = kept;
    taken.into_iter().map(|(_, sentence)| sentence).collect()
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
            None,
        );
        let a = account("marks-test");
        assert!(a.declared.like && a.declared.history && !a.declared.playlists);
        assert_eq!(a.can(), Abilities::default());
        read(
            "marks-test",
            &json!({ "capabilities": ["like"], "signed_in": true }),
            None,
            None,
        );
        assert!(account("marks-test").can().like);
    }

    #[test]
    fn a_cookie_text_is_one_line_with_values() {
        let fields = |text: &str| std::collections::BTreeMap::from([(COOKIES.into(), text.into())]);
        assert!(check_cookies(&mut fields("A=1; B=2"), &[]).is_ok());
        assert!(check_cookies(&mut fields(""), &[]).is_err());
        assert!(check_cookies(&mut fields("A=1\r\nX-Other: 2"), &[]).is_err());
        assert!(check_cookies(&mut fields("no value"), &[]).is_err());
        assert!(check_cookies(&mut fields(&"A=1;".repeat(5000)), &[]).is_err());
        assert!(check_cookies(&mut Default::default(), &[]).is_err());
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
            check_cookies(&mut f, &[]).unwrap();
            assert_eq!(f.contains_key(AUTH_USER), kept, "{given}");
        }
    }

    #[test]
    fn sign_in_and_mail_services_are_never_a_cookie_site() {
        for host in [
            "accounts.google.com",
            "myaccount.google.com",
            "mail.google.com",
            "google.com",
            "www.google.com",
            "appleid.apple.com",
            "icloud.com",
            "www.icloud.com",
            "login.microsoftonline.com",
            "login.live.com",
            "outlook.live.com",
            "account.microsoft.com",
            "ACCOUNTS.GOOGLE.COM.",
        ] {
            assert!(blocked(host), "{host}");
            assert!(site_host(&format!("https://{host}")).is_err(), "{host}");
        }
        for host in [
            "music.example.com",
            "music.example.com",
            "notgoogle.com",
            "google.com.example.org",
        ] {
            assert!(!blocked(host), "{host}");
        }
        assert_eq!(
            site_host("https://music.example.com").unwrap(),
            "music.example.com"
        );
        assert!(site_host("https://music.example.com/path").is_err());
        assert!(site_host("http://music.example.com").is_err());
        assert!(site_host("https://music.example.com:8443").is_err());
        // Only the permitted site's sign-in is taken.
        let value = json!({
            "start_url": "https://accounts.google.com/ServiceLogin",
            "done_url": "https://music.example.com/",
            "cookie_site": "https://music.example.com",
        });
        assert!(WebSignIn::permitted(&value, Some("music.example.com")).is_some());
        assert!(WebSignIn::permitted(&value, Some("other.example.com")).is_none());
        assert!(WebSignIn::permitted(&value, None).is_none());
        let mail = json!({
            "start_url": "https://accounts.google.com/",
            "done_url": "https://mail.google.com/",
            "cookie_site": "https://mail.google.com",
        });
        assert!(WebSignIn::permitted(&mail, Some("mail.google.com")).is_none());
    }

    #[test]
    fn a_done_cookie_is_a_plain_cookie_name() {
        let with = |name: Value| {
            WebSignIn::from_value(&json!({
                "start_url": "https://accounts.example.com/sign-in",
                "done_url": "https://music.example.com/",
                "cookie_site": "https://music.example.com",
                "done_cookie": name,
            }))
        };
        assert_eq!(
            with(Value::Null).unwrap().done_cookie,
            "",
            "none: the address alone"
        );
        assert_eq!(with(json!("SAPISID")).unwrap().done_cookie, "SAPISID");
        assert_eq!(
            with(json!("__Secure-3PAPISID")).unwrap().done_cookie,
            "__Secure-3PAPISID"
        );
        for bad in [
            json!(""),
            json!("A=B"),
            json!("A B"),
            json!("a;b"),
            json!("é"),
            json!(7),
            json!("x".repeat(65)),
        ] {
            assert!(with(bad.clone()).is_none(), "{bad}");
        }
    }

    #[test]
    fn page_values_are_plain_names_and_paths_and_their_values_plain_text() {
        let read = |values: Value| {
            WebSignIn::from_value(&json!({
                "start_url": "https://accounts.example.com/sign-in",
                "done_url": "https://music.example.com/",
                "cookie_site": "https://music.example.com",
                "page_values": values,
            }))
            .unwrap()
            .page_values
        };
        let good = read(json!({
            "data_sync_id": "yt.config_.DATASYNC_ID",
            "auth_user": "yt.config_.SESSION_INDEX",
            "bad name": "a.b",
            "cookies": "a.b",
            "call": "a.b()",
            "index": "a[0]",
            "digit": "a.1b",
            "deep": "a.b.c.d.e.f.g.h.i",
            "money": "$app._x",
        }));
        assert_eq!(
            good.into_iter().collect::<Vec<_>>(),
            [
                (
                    "auth_user".to_string(),
                    "yt.config_.SESSION_INDEX".to_string()
                ),
                (
                    "data_sync_id".to_string(),
                    "yt.config_.DATASYNC_ID".to_string()
                ),
                ("money".to_string(), "$app._x".to_string()),
            ]
        );
        // At most four; none given: none.
        let many: serde_json::Map<String, Value> =
            (0..6).map(|n| (format!("f{n}"), json!("a.b"))).collect();
        assert_eq!(read(Value::Object(many)).len(), MOST_PAGE_VALUES);
        assert!(read(Value::Null).is_empty());
        // The values an app sends: plain ones go to the plugin, the rest are left out.
        let fields = |text: &str| {
            std::collections::BTreeMap::from([(COOKIES.to_string(), text.to_string())])
        };
        let page_fields = vec!["data_sync_id".to_string(), "page".to_string()];
        let mut f = fields("A=1");
        f.insert(
            "data_sync_id".into(),
            "FAKE1234567890||FAKE0987654321".into(),
        );
        f.insert("page".into(), "<script>".into());
        f.insert("other".into(), "plain".into());
        f.insert(AUTH_USER.into(), " 1 ".into());
        check_cookies(&mut f, &page_fields).unwrap();
        assert_eq!(
            f.get("data_sync_id").unwrap(),
            "FAKE1234567890||FAKE0987654321"
        );
        assert!(!f.contains_key("page"), "not plain text");
        assert!(!f.contains_key("other"), "not one of its page values");
        assert_eq!(f.get(AUTH_USER).unwrap(), "1");
        assert!(
            !crate::logfile::hide_secrets("id FAKE1234567890||FAKE0987654321")
                .contains("FAKE1234567890")
        );
        let mut long = fields("A=1");
        long.insert("data_sync_id".into(), "a".repeat(257));
        check_cookies(&mut long, &page_fields).unwrap();
        assert!(!long.contains_key("data_sync_id"));
    }
}
