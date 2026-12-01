//! The host functions a plugin may call, for both languages: Rhai scripts (`plugins.rs`
//! registers each one under its name) and JavaScript (`js.rs` calls [`HostApi::call_json`]
//! with the same names). Every permission check is here, once, so the two languages can never
//! differ in what they may do.
use crate::{
    database::Library,
    model::{Listen, Playlist, Track},
    plugins::{HostAction, Manifest, Permission, Question},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// Everything a plugin's host functions need: who it is, what it may do, and the app.
pub(crate) struct HostApi {
    pub id: String,
    pub name: String,
    pub permissions: BTreeSet<Permission>,
    /// It asked for heavy work (`heavy = true` in plugin.toml).
    pub heavy: bool,
    /// The host of the site it may sign in to on the web (see `crate::web_sign_in`): its
    /// `Cookie` and `Authorization` headers go only there.
    pub web_site: Option<String>,
    pub folder: PathBuf,
    pub library: Library,
    pub actions: Arc<dyn Fn(HostAction) + Send + Sync>,
    pub now_playing: Arc<Mutex<Option<Track>>>,
    /// Every web request counts against the request budget: true for JavaScript plugins and
    /// catalogue sources. (`http_request` counts for every plugin.) Today's Rhai plugins keep
    /// their old behaviour: a music server with thousands of pages still syncs.
    pub budget_all: AtomicBool,
}

/// What a plugin is told about a track (the same fields in both languages).
pub(crate) fn track_json(track: &Track) -> Value {
    let mut map = json!({
        "id": track.id,
        "title": track.title,
        "artist": track.artist,
        "album": track.album,
        "album_artist": track.album_artist,
        "genre": track.genre,
        "year": track.year,
        "duration": track.duration,
        "rating": track.rating,
        "play_count": track.play_count,
        "format": track.format,
        "path": track.path.trim_start_matches("\\\\?\\"),
    });
    if let Some((source, id)) = track.source() {
        map["source"] = json!(source);
        map["source_id"] = json!(id);
    }
    map
}

pub(crate) fn listen_json(listen: &Listen) -> Value {
    json!({
        "track_id": listen.track_id,
        "title": listen.title,
        "artist": listen.artist,
        "album": listen.album,
        "started_at": listen.started_at,
        "seconds": listen.listened_seconds,
        "qualified": listen.qualified,
    })
}

/// The functions both languages have, by name (`parse_json` too: JavaScript has `JSON`, but
/// the same name works in both).
pub const FUNCTIONS: &[&str] = &[
    "notify",
    "log",
    "now",
    "now_playing",
    "library_search",
    "recent_listens",
    "set_rating",
    "save_playlist",
    "play",
    "enqueue",
    "play_next",
    "toggle_playback",
    "next_track",
    "previous_track",
    "set_effect",
    "effect_on",
    "http_get",
    "http_post_json",
    "http_request",
    "http_requests",
    "ask_text",
    "pick_file",
    "md5",
    "sha1",
    "random_text",
    "url_encode",
    "same_title",
    "same_artist",
    "secret",
    "set_secret",
    "delete_secret",
    "parse_json",
    "read_file",
    "write_file",
    "setting",
    "set_setting",
    "cache_get",
    "cache_set",
    "run_heavy",
    "answers_changed",
    "low_data",
];

impl HostApi {
    pub fn new(
        manifest: &Manifest,
        folder: &Path,
        library: Library,
        actions: Arc<dyn Fn(HostAction) + Send + Sync>,
        now_playing: Arc<Mutex<Option<Track>>>,
        budget_all: bool,
    ) -> Self {
        Self {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            permissions: manifest.permissions.clone(),
            heavy: manifest.heavy,
            web_site: crate::web_sign_in::permitted(manifest, folder),
            folder: folder.to_path_buf(),
            library,
            actions,
            now_playing,
            budget_all: AtomicBool::new(budget_all),
        }
    }

    pub fn allowed(&self, p: Permission) -> Result<(), String> {
        if self.permissions.contains(&p) {
            Ok(())
        } else {
            Err(format!(
                "{} did not ask for permission to {}",
                self.name,
                p.describe().to_lowercase()
            ))
        }
    }

    pub fn notify(&self, text: &str) {
        let text = crate::logfile::hide_secrets(text);
        (self.actions)(HostAction::Notify(format!("{}: {text}", self.name)))
    }

    pub fn log(&self, text: &str) {
        crate::logfile::info(format!("[plugin {}] {text}", self.id))
    }

    pub fn now_playing(&self) -> Option<Track> {
        self.now_playing
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn library_search(&self, rule: &str) -> Result<Vec<Track>, String> {
        self.allowed(Permission::LibraryRead)?;
        let mut tracks = self.library.search(rule).map_err(|e| format!("{e:#}"))?;
        tracks.truncate(10_000);
        Ok(tracks)
    }

    pub fn recent_listens(&self, count: i64) -> Result<Vec<Listen>, String> {
        self.allowed(Permission::LibraryRead)?;
        self.library
            .history(count.clamp(1, 1000) as usize)
            .map_err(|e| format!("{e:#}"))
    }

    pub fn set_rating(&self, track: &str, stars: i64) -> Result<(), String> {
        self.allowed(Permission::LibraryWrite)?;
        self.library
            .rate(track, stars.clamp(0, 5))
            .map_err(|e| format!("{e:#}"))?;
        (self.actions)(HostAction::LibraryChanged);
        Ok(())
    }

    pub fn save_playlist(&self, name: &str, tracks: Vec<String>) -> Result<(), String> {
        self.allowed(Permission::LibraryWrite)?;
        // One playlist per plugin and name, so running a command again updates it.
        let id = format!(
            "plugin-{}-{}",
            self.id,
            &blake3::hash(name.as_bytes()).to_hex()[..12]
        );
        self.library
            .save_playlist(&Playlist {
                id,
                name: name.to_string(),
                query: None,
                track_ids: tracks,
                updated_at: chrono::Utc::now().timestamp(),
                ..Default::default()
            })
            .map_err(|e| format!("{e:#}"))?;
        (self.actions)(HostAction::LibraryChanged);
        Ok(())
    }

    /// `play`, `enqueue`, `play_next`, `toggle_playback`, `next_track`, `previous_track`.
    pub fn playback(&self, action: HostAction) -> Result<(), String> {
        self.allowed(Permission::Playback)?;
        (self.actions)(action);
        Ok(())
    }

    pub fn set_effect(&self, effect: &str, param: &str, value: f64) -> Result<(), String> {
        self.allowed(Permission::Audio)?;
        if !value.is_finite() {
            return Err("The value must be a number".into());
        }
        (self.actions)(HostAction::EffectParam {
            plugin: self.id.clone(),
            effect: effect.into(),
            param: param.into(),
            value: value as f32,
        });
        Ok(())
    }

    pub fn effect_on(&self, effect: &str, on: bool) -> Result<(), String> {
        self.allowed(Permission::Audio)?;
        (self.actions)(HostAction::EffectOn {
            plugin: self.id.clone(),
            effect: effect.into(),
            on,
        });
        Ok(())
    }

    fn spend(&self, always: bool) -> Result<(), String> {
        if always || self.budget_all.load(Ordering::Relaxed) {
            crate::plugin_net::spend(&self.id, &self.name)?;
        }
        Ok(())
    }

    pub fn http_get(&self, url: &str) -> Result<String, String> {
        self.allowed(Permission::Network)?;
        self.spend(false)?;
        web(crate::integrations::client()
            .map_err(|e| e.to_string())?
            .get(url))
    }

    pub fn http_post_json(&self, url: &str, json: String) -> Result<String, String> {
        self.allowed(Permission::Network)?;
        self.spend(false)?;
        web(crate::integrations::client()
            .map_err(|e| e.to_string())?
            .post(url)
            .header("Content-Type", "application/json")
            .body(json))
    }

    /// A plugin with a web sign-in sends its `Cookie` and `Authorization` headers only to that
    /// site's host: to any other they are left out, and the log says so (without them).
    fn guard(&self, request: &mut crate::plugin_net::Request) {
        let Some(site) = &self.web_site else {
            return;
        };
        let host = reqwest::Url::parse(&request.url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()));
        // Over https; plain http only to this computer (a test's pretend server).
        let loopback = matches!(site.as_str(), "127.0.0.1" | "localhost" | "[::1]");
        let secure = request.url.to_ascii_lowercase().starts_with("https://") || loopback;
        let to_site = host.as_deref() == Some(site.as_str()) && secure;
        if to_site {
            return;
        }
        let before = request.headers.len();
        request.headers.retain(|(key, _)| {
            !key.eq_ignore_ascii_case("cookie") && !key.eq_ignore_ascii_case("authorization")
        });
        if request.headers.len() != before {
            crate::logfile::warn(format!(
                "[plugin {}] A Cookie or Authorization header to another site was refused: only {site} gets them",
                self.id
            ));
        }
    }

    pub fn http_request(&self, request: &Value) -> Result<Value, String> {
        self.allowed(Permission::Network)?;
        let mut request = crate::plugin_net::Request::from_value(request)?;
        self.guard(&mut request);
        crate::plugin_net::reachable(&request.url)?;
        self.spend(true)?;
        crate::plugin_net::send(&request).map(|r| r.to_value())
    }

    /// Several requests side by side: the answers in the same order, each as `http_request`
    /// gives it, or `{ error }` for one that could not be sent (a bad request, an address a
    /// plugin may not reach, over the budget, no connection). Each counts in the budget, as one
    /// `http_request`. At most [`crate::plugin_net::TOGETHER`] run at once (the rest wait for a
    /// free place), and a call takes at most [`crate::plugin_net::MOST_IN_ONE`].
    pub fn http_requests(&self, requests: &Value) -> Result<Value, String> {
        self.allowed(Permission::Network)?;
        let list = requests
            .as_array()
            .ok_or("http_requests takes a list of requests")?;
        if list.len() > crate::plugin_net::MOST_IN_ONE {
            return Err(format!(
                "http_requests takes at most {} requests",
                crate::plugin_net::MOST_IN_ONE
            ));
        }
        // Each checked and counted before it goes; one that cannot go has its error.
        let ready: Vec<Result<crate::plugin_net::Request, String>> = list
            .iter()
            .map(|value| {
                let mut request = crate::plugin_net::Request::from_value(value)?;
                self.guard(&mut request);
                crate::plugin_net::reachable(&request.url)?;
                self.spend(true)?;
                Ok(request)
            })
            .collect();
        Ok(Value::Array(crate::plugin_net::send_together(ready)))
    }

    pub fn ask_text(
        &self,
        title: &str,
        prompt: &str,
        default: &str,
    ) -> Result<Option<String>, String> {
        self.allowed(Permission::Ask)?;
        let question = Question::Text {
            title: title.into(),
            prompt: prompt.into(),
            default: default.into(),
        };
        Ok(crate::plugins::ask(&self.actions, &self.name, question)
            .and_then(|v| v.as_str().map(String::from)))
    }

    pub fn pick_file(&self, title: &str, extensions: Vec<String>) -> Result<Option<Value>, String> {
        self.allowed(Permission::Ask)?;
        let extensions = extensions
            .into_iter()
            .map(|e| e.trim_start_matches('.').to_lowercase())
            .collect();
        let question = Question::File {
            title: title.into(),
            extensions,
        };
        Ok(crate::plugins::ask(&self.actions, &self.name, question))
    }

    /// A secret read is hidden from the logs from now on, as one kept is.
    pub fn secret(&self, key: &str) -> Result<Option<String>, String> {
        let value = crate::secrets::plugin::get(&self.id, key).map_err(|e| format!("{e:#}"))?;
        if let Some(value) = &value {
            crate::logfile::hide_secret(value);
        }
        Ok(value)
    }

    pub fn set_secret(&self, key: &str, value: &str) -> Result<(), String> {
        crate::logfile::hide_secret(value);
        crate::web_sign_in::note_secret_key(&self.library, &self.id, key);
        crate::secrets::plugin::set(&self.id, key, value).map_err(|e| format!("{e:#}"))
    }

    /// The plugin's answers are not what they were (its session ended: see
    /// `crate::web_sign_in`): the core reads its `catalogue()` again after this call.
    pub fn answers_changed(&self) {
        crate::web_sign_in::said_changed(&self.id);
    }

    pub fn delete_secret(&self, key: &str) -> Result<(), String> {
        crate::secrets::plugin::delete(&self.id, key).map_err(|e| format!("{e:#}"))
    }

    pub fn read_file(&self, name: &str) -> Result<String, String> {
        self.allowed(Permission::Files)?;
        std::fs::read_to_string(inside(&self.folder, name)?).map_err(|e| e.to_string())
    }

    pub fn write_file(&self, name: &str, text: &str) -> Result<(), String> {
        self.allowed(Permission::Files)?;
        let path = inside(&self.folder, name)?;
        // A folder inside the plugin's own (such as "themes") is made when needed.
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    fn settings_key(&self) -> String {
        format!("plugin:{}", self.id)
    }

    pub fn setting(&self, key: &str) -> Option<Value> {
        let all: HashMap<String, Value> = self
            .library
            .get_json(&self.settings_key())
            .ok()
            .flatten()
            .unwrap_or_default();
        all.get(key).cloned()
    }

    pub fn set_setting(&self, key: &str, value: Value) -> Result<(), String> {
        let storage = self.settings_key();
        let mut all: HashMap<String, Value> = self
            .library
            .get_json(&storage)
            .ok()
            .flatten()
            .unwrap_or_default();
        all.insert(key.into(), value);
        self.library
            .set_json(&storage, &all)
            .map_err(|e| format!("{e:#}"))
    }

    /// The cache needs no permission: it is the host's, inside the plugin's own folder
    /// (`.cache`), with a size limit, and nobody else reads it.
    pub fn cache_get(&self, key: &str) -> Option<Value> {
        crate::plugin_net::cache_get(&self.folder, key, chrono::Utc::now().timestamp())
    }

    pub fn cache_set(&self, key: &str, value: &Value, max_age: i64) -> Result<(), String> {
        crate::plugin_net::cache_set(
            &self.folder,
            key,
            value,
            max_age,
            chrono::Utc::now().timestamp(),
        )
    }

    /// Run `code` in a short-lived, larger JavaScript context (see `js::run_heavy`).
    pub fn run_heavy(&self, code: &str, input: &Value) -> Result<Value, String> {
        if !self.heavy {
            return Err(format!(
                "{} did not ask for heavy work (heavy = true in plugin.toml)",
                self.name
            ));
        }
        let began = std::time::Instant::now();
        let out = crate::js::run_heavy(&self.name, code, input);
        crate::plugin_calls::note_heavy(began.elapsed().as_millis() as u64);
        out
    }

    /// Call a host function by name with JSON arguments (for JavaScript).
    pub fn call_json(&self, function: &str, args: &[Value]) -> Result<Value, String> {
        let text = |i: usize| -> Result<String, String> {
            match args.get(i) {
                Some(Value::String(s)) => Ok(s.clone()),
                Some(Value::Number(n)) => Ok(n.to_string()),
                Some(Value::Bool(b)) => Ok(b.to_string()),
                _ => Err(format!("{function}: give text as argument {}", i + 1)),
            }
        };
        let optional_text = |i: usize| -> Result<String, String> {
            match args.get(i) {
                None | Some(Value::Null) => Ok(String::new()),
                _ => text(i),
            }
        };
        let number = |i: usize| -> Result<f64, String> {
            args.get(i)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{function}: give a number as argument {}", i + 1))
        };
        let list = |i: usize| -> Result<Vec<String>, String> {
            match args.get(i) {
                Some(Value::Array(list)) => Ok(list
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()),
                _ => Err(format!("{function}: give a list as argument {}", i + 1)),
            }
        };
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
        let unit = |r: Result<(), String>| r.map(|()| Value::Null);
        let some = |v: Option<Value>| v.unwrap_or(Value::Null);
        match function {
            "notify" => {
                self.notify(&text(0)?);
                Ok(Value::Null)
            }
            "log" => {
                self.log(&text(0)?);
                Ok(Value::Null)
            }
            "now" => Ok(json!(chrono::Utc::now().timestamp())),
            "now_playing" => Ok(some(self.now_playing().map(|t| track_json(&t)))),
            "library_search" => Ok(Value::Array(
                self.library_search(&text(0)?)?
                    .iter()
                    .map(track_json)
                    .collect(),
            )),
            "recent_listens" => Ok(Value::Array(
                self.recent_listens(number(0)? as i64)?
                    .iter()
                    .map(listen_json)
                    .collect(),
            )),
            "set_rating" => unit(self.set_rating(&text(0)?, number(1)? as i64)),
            "save_playlist" => unit(self.save_playlist(&text(0)?, list(1)?)),
            "play" => unit(self.playback(HostAction::Play(list(0)?))),
            "enqueue" => unit(self.playback(HostAction::Enqueue(list(0)?))),
            "play_next" => unit(self.playback(HostAction::PlayNext(list(0)?))),
            "toggle_playback" => unit(self.playback(HostAction::Toggle)),
            "next_track" => unit(self.playback(HostAction::Next)),
            "previous_track" => unit(self.playback(HostAction::Previous)),
            "set_effect" => unit(self.set_effect(&text(0)?, &text(1)?, number(2)?)),
            "effect_on" => unit(self.effect_on(&text(0)?, arg(1).as_bool().unwrap_or(false))),
            "http_get" => self.http_get(&text(0)?).map(Value::String),
            "http_post_json" => self
                .http_post_json(&text(0)?, arg(1).to_string())
                .map(Value::String),
            "http_request" => self.http_request(&arg(0)),
            "http_requests" => self.http_requests(&arg(0)),
            "ask_text" => Ok(some(
                self.ask_text(&text(0)?, &text(1)?, &optional_text(2)?)?
                    .map(Value::String),
            )),
            "pick_file" => Ok(some(
                self.pick_file(&text(0)?, list(1).unwrap_or_default())?,
            )),
            "md5" => Ok(json!(md5_text(&text(0)?))),
            "sha1" => Ok(json!(sha1_text(&text(0)?))),
            "random_text" => Ok(json!(random_text(number(0)? as i64))),
            "url_encode" => Ok(json!(url_encode(&text(0)?))),
            "same_title" => Ok(json!(crate::lyrics_match::same_title(&text(0)?, &text(1)?))),
            "same_artist" => Ok(json!(crate::lyrics_match::same_artist(
                &text(0)?,
                &text(1)?
            ))),
            "secret" => Ok(some(self.secret(&text(0)?)?.map(Value::String))),
            "set_secret" => unit(self.set_secret(&text(0)?, &text(1)?)),
            "delete_secret" => unit(self.delete_secret(&text(0)?)),
            "parse_json" => serde_json::from_str(&text(0)?).map_err(|e| format!("Not JSON: {e}")),
            "read_file" => self.read_file(&text(0)?).map(Value::String),
            "write_file" => unit(self.write_file(&text(0)?, &text(1)?)),
            "setting" => Ok(some(self.setting(&text(0)?))),
            "set_setting" => unit(self.set_setting(&text(0)?, arg(1))),
            "cache_get" => Ok(some(self.cache_get(&text(0)?))),
            "cache_set" => unit(self.cache_set(&text(0)?, &arg(1), number(2)? as i64)),
            "run_heavy" => self.run_heavy(&text(0)?, &arg(1)),
            "answers_changed" => {
                self.answers_changed();
                Ok(Value::Null)
            }
            "low_data" => Ok(json!(crate::video_quality::low_data())),
            other => Err(format!("There is no host function {other}")),
        }
    }
}

pub(crate) fn md5_text(text: &str) -> String {
    format!("{:x}", md5::compute(text.as_bytes()))
}

/// The SHA-1 hash of a text, in hex (a web sign-in's signature needs it).
pub(crate) fn sha1_text(text: &str) -> String {
    sha1_smol::Sha1::from(text).digest().to_string()
}

pub(crate) fn random_text(length: i64) -> String {
    use rand::Rng;
    rand::thread_rng()
        .sample_iter(&rand::distributions::Alphanumeric)
        .take(length.clamp(1, 256) as usize)
        .map(char::from)
        .collect::<String>()
}

pub(crate) fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

fn web(request: reqwest::blocking::RequestBuilder) -> Result<String, String> {
    let response = request
        .timeout(Duration::from_secs(15))
        .send()
        .map_err(|e| crate::sources::http_error(&e))?;
    let status = response.status();
    let text = response
        .text()
        .map_err(|e| crate::sources::http_error(&e))?;
    if !status.is_success() {
        return Err(format!("The server answered {status}"));
    }
    Ok(text.chars().take(1 << 20).collect())
}

pub(crate) fn inside(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let path = Path::new(name);
    // `\` and `:` are refused everywhere, so a plugin names the same files on every system.
    if name.is_empty()
        || name.contains(['\\', ':'])
        || path.is_absolute()
        || path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(
            "Plugins can only use files inside their own folder, such as \"notes.txt\" or \"themes/dark.toml\"".into(),
        );
    }
    Ok(folder.join(path))
}
