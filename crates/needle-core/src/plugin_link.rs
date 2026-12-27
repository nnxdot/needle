//! A plugin from a link: a small list file names the plugin and each of its files with a
//! SHA-256. Needle fetches the list and every file, checks each hash, and shows what would be
//! installed ([`Offer`]: the name, where it comes from, the version, what it may do). Nothing
//! is written or run before the listener says yes ([`install`]); the plugin starts turned
//! off, as every plugin does. The same link is checked for a newer version at most once a
//! day, and on "Update now" ([`check_updates`]); a newer version that asks for more
//! permissions waits for a yes again.
//!
//! The list file (JSON):
//!
//! ```json
//! {
//!   "needle_plugin": 1,
//!   "id": "example-catalogue",
//!   "name": "Example catalogue",
//!   "version": "1.2.0",
//!   "release_notes": "Faster searches.",
//!   "description": "What it does",
//!   "author": "Who made it",
//!   "permissions": ["network"],
//!   "heavy": false,
//!   "web_sign_in": "https://music.example.com",
//!   "files": [
//!     { "path": "plugin.toml", "sha256": "<64 hex digits>" },
//!     { "path": "main.js", "url": "https://example.org/v1.2.0/main.js", "sha256": "…" }
//!   ]
//! }
//! ```
//!
//! `url` is optional: without it the file is `path` next to the list file. The list's id,
//! version, permissions, heavy and web_sign_in must be those in its plugin.toml.
//! `web_sign_in` (optional) is the site it may sign in to (see [`crate::web_sign_in`]): a
//! permission; an update that adds or changes it waits for a yes.
use crate::plugins::{Manifest, Permission};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap},
    io::Read,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};

/// The list file's format number this build reads.
pub const FORMAT: u64 = 1;
/// The biggest list file.
pub const MAX_LIST: usize = 1 << 20;
/// The biggest file of a plugin.
pub const MAX_FILE: usize = 8 << 20;
/// The most all of a plugin's files may hold.
pub const MAX_TOTAL: usize = 32 << 20;
/// The most files a plugin may have.
pub const MAX_FILES: usize = 64;
/// A plugin's link is checked for updates at most this often (seconds), unless asked.
pub const CHECK_EVERY: i64 = 24 * 60 * 60;
/// What Needle keeps in a plugin's folder about where it came from.
pub const RECORD: &str = ".link.json";
/// Needle's own site: a plugin from a link there (over https) is verified.
pub const NEEDLE_HOST: &str = "needle.nnx.fyi";

/// Whether a plugin's link is on Needle's own site, over https.
pub fn from_needle_site(link: &str) -> bool {
    reqwest::Url::parse(link.trim())
        .is_ok_and(|url| url.scheme() == "https" && url.host_str() == Some(NEEDLE_HOST))
}

/// Whether the plugin in `dir` came from Needle's own site (its kept record, no network), with
/// its files as they came (the hashes kept since this version; a record from before has none,
/// and its link alone decides).
pub fn verified(dir: &Path) -> bool {
    record(dir).is_some_and(|r| {
        from_needle_site(&r.link)
            && r.sha256.iter().all(|(path, hash)| {
                crate::plugin_api::inside(dir, path)
                    .ok()
                    .and_then(|file| std::fs::read(file).ok())
                    .is_some_and(|bytes| sha256(&bytes) == *hash)
            })
    })
}

#[derive(Clone, Debug, Deserialize)]
struct ListFile {
    needle_plugin: u64,
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: String,
    // Optional plain text. Other metadata types used by older publishers are ignored.
    #[serde(default)]
    release_notes: serde_json::Value,
    #[serde(default)]
    author: String,
    #[serde(default)]
    permissions: BTreeSet<Permission>,
    #[serde(default)]
    heavy: bool,
    #[serde(default)]
    web_sign_in: Option<String>,
    files: Vec<ListedFile>,
}

#[derive(Clone, Debug, Deserialize)]
struct ListedFile {
    path: String,
    #[serde(default)]
    url: Option<String>,
    sha256: String,
}

/// Where an installed plugin came from, kept in its folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub link: String,
    pub version: String,
    pub files: Vec<String>,
    /// What the listener said yes to.
    pub permissions: BTreeSet<Permission>,
    pub heavy: bool,
    /// When the link was last looked at (Unix seconds).
    pub checked_at: i64,
    /// Each file's SHA-256 as it was installed (empty in a record from before 2.1).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sha256: std::collections::BTreeMap<String, String>,
    /// The site the listener said yes to signing in to (see `crate::web_sign_in`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_sign_in: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<VersionChange>,
}

/// The most recent successful version changes, newest first. No links or account data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VersionChange {
    pub previous: String,
    pub version: String,
    pub installed_at: i64,
    pub notes: String,
}

pub fn update_history(folder: &Path, id: &str) -> Vec<VersionChange> {
    if !valid_id(id) {
        return vec![];
    }
    record(&folder.join(id))
        .map(|r| r.history)
        .unwrap_or_default()
}

fn change_log(old: Option<&Record>, version: &str, notes: &str, now: i64) -> Vec<VersionChange> {
    let Some(old) = old else {
        return vec![];
    };
    let mut history = old.history.clone();
    if old.version != version {
        history.insert(
            0,
            VersionChange {
                previous: old.version.chars().take(96).collect(),
                version: version.chars().take(96).collect(),
                installed_at: now,
                notes: notes
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(512)
                    .collect(),
            },
        );
    }
    history.truncate(12);
    history
}

/// What would be installed, for the apps to show before the listener says yes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    /// Give it back to [`install`].
    pub token: String,
    pub link: String,
    /// Where it comes from: the link's host, such as "plugins.example.org".
    pub from: String,
    /// The link and every file came over https.
    pub secure: bool,
    /// From Needle's own site over https (see `plugins::plugin_verified`); else show
    /// `plugins::UNVERIFIED_TITLE` and `plugins::UNVERIFIED_TEXT` before Add.
    pub verified: bool,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(skip_serializing)]
    pub release_notes: String,
    pub author: String,
    pub permissions: Vec<Permission>,
    /// What it may do, as the listener reads it.
    pub permission_texts: Vec<String>,
    /// It may do heavy work ([`crate::plugins::HEAVY_DESCRIPTION`]).
    pub heavy: bool,
    /// The version installed now, for an update.
    pub installed_version: Option<String>,
    /// What an update may do that the installed version may not, as the listener reads it.
    pub new_permissions: Vec<String>,
    /// It needs the listener's yes: a new plugin, or an update that may do more.
    pub needs_yes: bool,
    /// Its mark (SVG path data), when it brings a valid one.
    pub mark: Option<String>,
    /// The site it may sign in to on the web (`https://<host>`), when it asks: its permission
    /// text is in `permission_texts` (and in `new_permissions` when it is new or changed).
    pub web_sign_in: Option<String>,
}

/// A plugin's files: (path in its folder, contents).
type Files = Vec<(String, Vec<u8>)>;

/// Offers looked at and not installed yet, with their checked files.
static PENDING: LazyLock<Mutex<HashMap<String, (Offer, Files)>>> = LazyLock::new(Default::default);

fn fetch(url: &reqwest::Url, limit: usize) -> Result<Vec<u8>> {
    let response = crate::integrations::client()?
        .get(url.clone())
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|e| anyhow::anyhow!(crate::sources::http_error(&e)))?;
    let status = response.status();
    if !status.is_success() {
        bail!(
            "{} answered {status}",
            url.host_str().unwrap_or("The server")
        );
    }
    let mut bytes = vec![];
    response
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .context("The download stopped")?;
    if bytes.len() > limit {
        bail!(
            "{} is over {} MB, too big for a plugin",
            url.path().rsplit('/').next().unwrap_or("A file"),
            limit >> 20
        );
    }
    Ok(bytes)
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The ids of the plugins that come with Needle: a link may never use one.
pub fn bundled(id: &str) -> bool {
    id == crate::subsonic::ID
        || crate::plugins::EXAMPLES
            .iter()
            .any(|(name, ..)| *name == id)
}

/// What is installed from a link in `dir`, if it was.
pub fn record(dir: &Path) -> Option<Record> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(RECORD)).ok()?).ok()
}

fn write_record(dir: &Path, record: &Record) -> Result<()> {
    std::fs::write(dir.join(RECORD), serde_json::to_string_pretty(record)?)?;
    Ok(())
}

/// Fetch the list file at `link` and every file it names, check each hash, and say what would
/// be installed in `folder` (the plugins folder). Nothing is written.
pub fn look(folder: &Path, link: &str) -> Result<Offer> {
    let (list_url, text) = download(link)?;
    inspect(folder, link, list_url, &text, None)
}

pub mod repositories;

fn download(link: &str) -> Result<(reqwest::Url, Vec<u8>)> {
    let list_url = reqwest::Url::parse(link.trim()).context("That is not a web address")?;
    if !matches!(list_url.scheme(), "http" | "https") {
        bail!("A plugin's link must start with https:// (or http://)");
    }
    let text = fetch(&list_url, MAX_LIST)?;
    Ok((list_url, text))
}

fn inspect(
    folder: &Path,
    link: &str,
    list_url: reqwest::Url,
    text: &[u8],
    expected: Option<&str>,
) -> Result<Offer> {
    let list: ListFile =
        serde_json::from_slice(text).context("Expected a Needle plugin or repository")?;
    if expected.is_some_and(|id| id != list.id) {
        bail!("This link returned a different plugin")
    }
    if list.needle_plugin != FORMAT {
        bail!("This plugin list is for a newer version of Needle");
    }
    if !valid_id(&list.id) {
        bail!("The plugin id must use only letters, digits, - and _");
    }
    if bundled(&list.id) {
        bail!(
            "\"{}\" is the id of a plugin that comes with Needle; a link cannot replace it",
            list.id
        );
    }
    if list.files.is_empty() || list.files.len() > MAX_FILES {
        bail!("A plugin has between 1 and {MAX_FILES} files");
    }
    let dir = folder.join(&list.id);
    let installed = record(&dir);
    if dir.exists() && installed.as_ref().is_none_or(|r| r.link != link.trim()) {
        bail!(
            "A plugin with the id \"{}\" is already installed, and it did not come from this link",
            list.id
        );
    }
    let mut secure = list_url.scheme() == "https";
    let mut files = vec![];
    let mut total = 0;
    let mut seen = BTreeSet::new();
    for file in &list.files {
        crate::plugin_api::inside(Path::new("x"), &file.path)
            .map_err(|_| anyhow::anyhow!("The list names a file outside the plugin's folder"))?;
        if file.path.starts_with('.') || !seen.insert(file.path.clone()) {
            bail!("The list names the file {} badly or twice", file.path);
        }
        let wanted = file.sha256.trim().to_ascii_lowercase();
        if wanted.len() != 64 || !wanted.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!("The list gives no SHA-256 for {}", file.path);
        }
        let url = list_url
            .join(file.url.as_deref().unwrap_or(&file.path))
            .context("The list names a file by a link that does not work")?;
        if !matches!(url.scheme(), "http" | "https") {
            bail!("The list names a file that is not on the web");
        }
        secure &= url.scheme() == "https";
        let bytes = fetch(&url, MAX_FILE)?;
        total += bytes.len();
        if total > MAX_TOTAL {
            bail!("The plugin's files are over {} MB in all", MAX_TOTAL >> 20);
        }
        if sha256(&bytes) != wanted {
            bail!(
                "The file {} is not the one the list names (its SHA-256 is different), so nothing was installed",
                file.path
            );
        }
        files.push((file.path.clone(), bytes));
    }
    // The manifest must say what the list says, so what is shown is what it may do.
    let manifest_bytes = files
        .iter()
        .find(|(path, _)| path == "plugin.toml")
        .map(|(_, bytes)| bytes)
        .context("The list has no plugin.toml")?;
    let manifest: Manifest = toml::from_str(&String::from_utf8_lossy(manifest_bytes))
        .context("The plugin's plugin.toml is not valid")?;
    if manifest.id != list.id
        || manifest.version != list.version
        || manifest.permissions != list.permissions
        || manifest.heavy != list.heavy
        || manifest.web_sign_in != list.web_sign_in
    {
        bail!("The plugin's plugin.toml does not say what its list says");
    }
    // A web sign-in only to a good site, never a sign-in or mail service.
    let web_host = match &list.web_sign_in {
        Some(site) => Some(crate::web_sign_in::site_host(site).map_err(anyhow::Error::msg)?),
        None => None,
    };
    let has_themes = files.iter().any(|(path, _)| path.starts_with("themes/"));
    if !files.iter().any(|(path, _)| *path == manifest.entry) && !has_themes {
        bail!(
            "The list does not have the plugin's script, {}",
            manifest.entry
        );
    }
    let granted = installed
        .as_ref()
        .map(|r| r.permissions.clone())
        .unwrap_or_default();
    let mut new_permissions: Vec<String> = list
        .permissions
        .iter()
        .filter(|p| !granted.contains(p))
        .map(|p| p.describe().to_string())
        .collect();
    if list.heavy && installed.as_ref().is_some_and(|r| !r.heavy) {
        new_permissions.push(crate::plugins::HEAVY_DESCRIPTION.to_string());
    }
    // A web sign-in added or to another site: asked again.
    if let Some(host) = &web_host
        && installed
            .as_ref()
            .is_some_and(|r| r.web_sign_in != list.web_sign_in)
    {
        new_permissions.push(crate::web_sign_in::permission_text(host));
    }
    let mut permission_texts: Vec<String> = list
        .permissions
        .iter()
        .map(|p| p.describe().to_string())
        .collect();
    if let Some(host) = &web_host {
        permission_texts.push(crate::web_sign_in::permission_text(host));
    }
    let offer = Offer {
        token: uuid::Uuid::new_v4().to_string(),
        link: link.trim().to_string(),
        from: list_url.host_str().unwrap_or_default().to_string(),
        verified: secure && from_needle_site(link),
        secure,
        id: list.id.clone(),
        name: list.name.clone(),
        version: list.version.clone(),
        description: list.description.clone(),
        release_notes: list
            .release_notes
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(1024)
            .collect(),
        author: list.author.clone(),
        permissions: list.permissions.iter().copied().collect(),
        permission_texts,
        heavy: list.heavy,
        installed_version: installed.as_ref().map(|r| r.version.clone()),
        needs_yes: installed.is_none() || !new_permissions.is_empty(),
        mark: manifest
            .mark
            .clone()
            .filter(|m| crate::catalogue::valid_mark(m).is_ok()),
        new_permissions,
        web_sign_in: list.web_sign_in.clone(),
    };
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(offer.token.clone(), (offer.clone(), files));
    Ok(offer)
}

/// The listener said no: forget what was fetched.
pub fn forget(token: &str) {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(token);
}

/// Install what [`look`] fetched, after the listener said yes. A new plugin starts turned off;
/// an update keeps whether it was on. Files the old version had and this one does not go;
/// the plugin's cache and its other files stay. Returns the plugin's id.
pub fn install(folder: &Path, token: &str) -> Result<String> {
    let (offer, files) = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(token)
        .context("That plugin was not looked at, or was already installed")?;
    write(folder, &offer, &files)?;
    clear_waiting(&offer.id);
    Ok(offer.id)
}

static FILES_LOCK: Mutex<()> = Mutex::new(());

fn write(folder: &Path, offer: &Offer, files: &Files) -> Result<()> {
    let _lock = FILES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder.join(&offer.id);
    let old = record(&dir);
    if offer.installed_version.is_some() && old.is_none() {
        bail!("This plugin was removed")
    }
    if dir.exists() && old.as_ref().is_none_or(|r| r.link != offer.link) {
        bail!(
            "A plugin with the id \"{}\" is already installed, and it did not come from this link",
            offer.id
        );
    }
    std::fs::create_dir_all(&dir)?;
    for (path, bytes) in files {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Written beside and then moved, so a half-written file never runs.
        let part = target.with_extension("part-new");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, &target)?;
    }
    if let Some(old) = &old {
        for path in old
            .files
            .iter()
            .filter(|p| !files.iter().any(|(f, _)| f == *p))
        {
            if let Ok(target) = crate::plugin_api::inside(&dir, path) {
                let _ = std::fs::remove_file(target);
            }
        }
    }
    let now = chrono::Utc::now().timestamp();
    write_record(
        &dir,
        &Record {
            history: change_log(old.as_ref(), &offer.version, &offer.release_notes, now),
            link: offer.link.clone(),
            version: offer.version.clone(),
            files: files.iter().map(|(path, _)| path.clone()).collect(),
            permissions: offer.permissions.iter().copied().collect(),
            heavy: offer.heavy,
            checked_at: now,
            sha256: files
                .iter()
                .map(|(path, bytes)| (path.clone(), sha256(bytes)))
                .collect(),
            web_sign_in: offer.web_sign_in.clone(),
        },
    )
}

/// Updates that wait for the listener's yes (they may do more than the installed version).
static WAITING: LazyLock<Mutex<Vec<Offer>>> = LazyLock::new(Default::default);

// An update awaiting consent owns the actual plugin files in PENDING. Repeated
// background checks must release those bytes when superseding the old offer.
fn discard_waiting(waiting: &mut Vec<Offer>, id: &str) {
    waiting.retain(|offer| {
        if offer.id != id {
            return true;
        }
        forget(&offer.token);
        false
    });
}

fn clear_waiting(id: &str) {
    discard_waiting(&mut WAITING.lock().unwrap_or_else(|e| e.into_inner()), id);
}

/// A second check of an identical update should leave an open permission prompt valid.
/// Compare the verified bytes too, since publishers sometimes reuse a version number.
fn await_consent(mut incoming: Offer) -> Offer {
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(current) = waiting.iter().find(|o| o.id == incoming.id) {
        let token = std::mem::replace(&mut incoming.token, current.token.clone());
        if current == &incoming {
            let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
            if let (Some((_, a)), Some((_, b))) = (pending.get(&current.token), pending.get(&token))
                && a == b
            {
                pending.remove(&token);
                return current.clone();
            }
        }
        incoming.token = token;
    }
    discard_waiting(&mut waiting, &incoming.id);
    waiting.push(incoming.clone());
    incoming
}

/// Updates that wait for the listener's yes: install one with [`install`] and its token.
pub fn waiting_updates() -> Vec<Offer> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What a check for updates did.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Updates {
    /// Updated without asking (they may do nothing more): (name, version).
    pub applied: Vec<(String, String)>,
    /// Waiting for a yes (also in [`waiting_updates`]).
    pub waiting: Vec<Offer>,
    /// Links that could not be checked: (id, what went wrong).
    pub failed: Vec<(String, String)>,
}

/// The plugins in `folder` that came from a link, with where from.
pub fn linked(folder: &Path) -> Vec<(PathBuf, Record)> {
    let mut found: Vec<(PathBuf, Record)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter_map(|dir| record(&dir).map(|r| (dir, r)))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Whether some plugin's link is due a check at `now`.
pub fn due(folder: &Path, now: i64) -> bool {
    linked(folder)
        .iter()
        .any(|(_, r)| r.checked_at > now || now - r.checked_at >= CHECK_EVERY)
}

/// Look at each plugin's link for a newer version: all of them with `asked` ("Update now"),
/// else only those not looked at for a day (by `now`). A newer version that may do nothing
/// more is installed at once; one that may do more waits for a yes. Every file's hash is
/// checked either way.
pub fn check_updates(folder: &Path, asked: bool, now: i64) -> Updates {
    let mut updates = Updates::default();
    for (dir, mut record) in linked(folder) {
        let id = dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let due = record.checked_at > now || now - record.checked_at >= CHECK_EVERY;
        if !asked && !due {
            continue;
        }
        {
            // Do not overwrite a newer install (or its history) with a stale scan.
            let _guard = FILES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if self::record(&dir).as_ref() != Some(&record) {
                continue;
            }
            record.checked_at = now;
            let _ = write_record(&dir, &record);
        }
        let offer = match download(&record.link)
            .and_then(|(url, bytes)| inspect(folder, &record.link, url, &bytes, Some(&id)))
        {
            Ok(offer) => offer,
            Err(error) => {
                updates.failed.push((id, format!("{error:#}")));
                continue;
            }
        };
        if !crate::plugins::newer_version(&offer.version, &record.version) {
            forget(&offer.token);
            continue;
        }
        if offer.needs_yes {
            updates.waiting.push(await_consent(offer));
            continue;
        }
        match install(folder, &offer.token) {
            Ok(_) => updates.applied.push((offer.name, offer.version)),
            Err(error) => updates.failed.push((id, format!("{error:#}"))),
        }
    }
    updates
}
