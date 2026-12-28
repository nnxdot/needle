//! Plugins: small Rhai scripts that react to playback, add commands, and use a
//! permission-checked host API.
//!
//! A plugin is a folder in `<library>/plugins/` holding `plugin.toml` and a script:
//!
//! ```toml
//! id = "now-playing-file"
//! name = "Now playing to a file"
//! version = "1.0.0"
//! description = "Writes the current song to now-playing.txt"
//! author = "nnx"
//! entry = "main.rhai"
//! permissions = ["files"]
//! ```
//!
//! The script is Rhai (`entry = "main.rhai"`) or JavaScript (`entry = "main.js"`, see
//! [`crate::js`]); both get the same host functions ([`crate::plugin_api`]).
//!
//! Scripts may define `on_load()`, `on_track_start(track)`, `on_listen(listen)`,
//! `on_pause()`, `on_resume()`, `commands()` (an array of `#{ id, title, scope }` where scope
//! is "track" or "global"), `run(command, track_ids)`, and `effects()` (sound effects, see
//! [`crate::effects`]). Plugins start disabled; enabling one grants the permissions it declares.
//! Every call is bounded in operations, depth, and size, and runs on the plugin thread, never
//! the interface or audio threads. Effects run on the audio thread as native blocks or as
//! sandboxed WebAssembly, never as script.
use crate::{
    database::Library,
    js::JsPlugin,
    model::{Listen, Track},
    plugin_api::HostApi,
};
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender};
use rhai::{AST, Array, Dynamic, Engine, EvalAltResult, Map, Scope};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Search and read tracks, playlists, and listening history.
    #[serde(rename = "library.read")]
    LibraryRead,
    /// Change ratings and create or edit playlists.
    #[serde(rename = "library.write")]
    LibraryWrite,
    /// Start, pause, skip, and queue music.
    Playback,
    /// Make web requests.
    Network,
    /// Read and write files inside the plugin's own folder.
    Files,
    /// Change its effects' sliders and turn its effects on or off.
    Audio,
    /// Ask you to choose a file, or to type something.
    Ask,
}

impl Permission {
    pub fn describe(self) -> &'static str {
        match self {
            Self::LibraryRead => "Read your library and history",
            Self::LibraryWrite => "Change ratings and playlists",
            Self::Playback => "Control playback",
            Self::Network => "Use the internet",
            Self::Files => "Use files in its own folder",
            Self::Audio => "Change its sound effects",
            Self::Ask => "Ask you to choose a file or type something",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default)]
    pub permissions: BTreeSet<Permission>,
    /// File types (extensions, such as "json" or "lrc") it opens when they are dropped on
    /// Needle's window. It gets them through `on_file_dropped(file)`.
    #[serde(default)]
    pub opens: Vec<String>,
    /// It may do heavy work: a short-lived JavaScript context of up to 256 MB for up to
    /// 15 s (`run_heavy`). Shown to the listener when they turn the plugin on.
    #[serde(default)]
    pub heavy: bool,
    /// The plugin's mark, shown beside its songs, albums and playlists: one-colour SVG path
    /// data (see [`crate::catalogue::valid_mark`]). A mark that is not valid is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// The site it may sign in to on the web (`https://<host>`): a permission, shown before
    /// the yes (see [`crate::web_sign_in`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_sign_in: Option<String>,
}

impl Manifest {
    /// What it may do, as the listener reads it: its permissions, and its web sign-in.
    pub fn permission_texts(&self) -> Vec<String> {
        let mut texts: Vec<String> = self
            .permissions
            .iter()
            .map(|p| p.describe().to_string())
            .collect();
        if let Some(host) = self
            .web_sign_in
            .as_deref()
            .and_then(|s| crate::web_sign_in::site_host(s).ok())
        {
            texts.push(crate::web_sign_in::permission_text(&host));
        }
        texts
    }
}

/// What `heavy = true` lets a plugin do, as the listener reads it.
pub const HEAVY_DESCRIPTION: &str = "Use up to 256 MB of memory for a few seconds at a time";

fn default_entry() -> String {
    "main.rhai".into()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Command {
    pub plugin: String,
    pub id: String,
    pub title: String,
    /// True when the command acts on selected tracks.
    pub for_tracks: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginInfo {
    pub manifest: Manifest,
    pub folder: PathBuf,
    pub enabled: bool,
    pub error: Option<String>,
    pub commands: Vec<Command>,
    /// Names of the sound effects it adds.
    pub effects: Vec<String>,
    /// Set when the plugin is a music source (it defines `source()`).
    pub source: Option<SourceInfo>,
    /// The plugin finds lyrics (it defines `lyrics(song)`).
    pub lyrics: bool,
    /// The plugin translates lyrics (it defines `translate(lines, language)`).
    pub translates: bool,
    /// A bundled plugin someone changed: the newer version this build of Needle has.
    pub update: Option<String>,
    /// One of the plugins that come with Needle (in its own folder, under its own id).
    pub official: bool,
    /// Verified (`plugin_verified`): it ships inside Needle and its files are as Needle has
    /// them, or it came from Needle's own site. Else the apps show `UNVERIFIED_LABEL` beside
    /// its name. Nothing is blocked either way.
    pub verified: bool,
    /// Part of Needle, not a script (Navidrome / Subsonic): always on, with no folder.
    /// Settings show it with the music servers, not in the plugin list.
    pub builtin: bool,
    /// Set when the plugin is a catalogue source (it defines `catalogue()`, see
    /// [`crate::catalogue`]) and is turned on.
    pub catalogue: Option<crate::catalogue::CatalogueInfo>,
}

/// A music source a plugin brings: what to ask for to sign in, and how it is doing.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SourceInfo {
    /// The name people see, such as "Navidrome".
    pub name: String,
    pub fields: Vec<SourceField>,
    /// Options it offers as switches (stored with its settings).
    pub switches: Vec<SourceSwitch>,
    pub signed_in: bool,
    /// Songs from it in the library.
    pub songs: usize,
    /// When it was last synced (Unix seconds).
    pub synced_at: Option<i64>,
    pub syncing: bool,
    /// Songs received so far while it syncs, so views can count them in.
    pub received: usize,
    /// What went wrong signing in or syncing.
    pub error: Option<String>,
    /// The server's address, for Needle's own music servers ("" for a plugin's): the apps
    /// show how its connection is encrypted (`crate::tls::line_for_url`).
    pub address: String,
}

/// One switch a source offers, such as searching the server as you type. The plugin reads
/// it with `setting(id)`, which is `true` while it is on.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SourceSwitch {
    pub id: String,
    pub label: String,
    /// A line under the label, saying what it does.
    pub detail: String,
    pub on: bool,
}

/// One box of a source's sign-in form.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SourceField {
    pub id: String,
    pub label: String,
    pub placeholder: String,
    /// Typed text is hidden, and the plugin should keep it with `set_secret`.
    pub secret: bool,
}

/// What a plugin asks the application to do.
#[derive(Clone, Debug, PartialEq)]
pub enum HostAction {
    Notify(String),
    Play(Vec<String>),
    Enqueue(Vec<String>),
    PlayNext(Vec<String>),
    Toggle,
    Next,
    Previous,
    /// Ratings or playlists changed; refresh views.
    LibraryChanged,
    /// Songs the music servers found for a search (`SourceSearch`), not in the library.
    ServerSongs {
        generation: u64,
        tracks: Vec<crate::model::Track>,
    },
    /// Set a slider of one of the plugin's effects, wherever it is in the listener's chain.
    EffectParam {
        plugin: String,
        effect: String,
        param: String,
        value: f32,
    },
    /// Turn one of the plugin's effects on (adding it to the chain if needed) or off.
    EffectOn {
        plugin: String,
        effect: String,
        on: bool,
    },
    /// Ask the person something for a plugin; give the reply with `answer(id, …)`.
    Ask {
        id: u64,
        /// The plugin's name, to show who is asking.
        plugin: String,
        question: Question,
    },
}

/// What a plugin asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Type something: a title, what to ask, and the text already in the box.
    Text {
        title: String,
        prompt: String,
        default: String,
    },
    /// Choose a file, of one of these types (none: any).
    File {
        title: String,
        extensions: Vec<String>,
    },
}

/// The most text a plugin gets from a chosen or dropped file.
pub const MAX_FILE_BYTES: u64 = 1 << 20;

/// Questions waiting for the person's reply, by id.
static ASKED: std::sync::LazyLock<
    Mutex<HashMap<u64, crossbeam_channel::Sender<Option<serde_json::Value>>>>,
> = std::sync::LazyLock::new(Default::default);
static NEXT_QUESTION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The person's reply to a plugin's question (`None`: cancelled). For a file, the reply is a
/// map from `file_map`.
pub fn answer(id: u64, reply: Option<serde_json::Value>) {
    if let Some(waiting) = ASKED.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
        let _ = waiting.send(reply);
    }
}

/// A file as a plugin gets it: its name, type, and text. Files over `MAX_FILE_BYTES` are
/// refused, and text that is not UTF-8 is read as well as it can be.
pub fn file_map(path: &Path) -> Result<serde_json::Value> {
    use std::io::Read;
    let mut bytes = vec![];
    std::fs::File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        bail!("{} is over 1 MB, too big for a plugin", path.display());
    }
    Ok(serde_json::json!({
        "name": path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
        "extension": path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
        "text": String::from_utf8_lossy(&bytes),
    }))
}

/// Ask the person and wait for the reply (at most ten minutes).
pub(crate) fn ask(
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
    plugin: &str,
    question: Question,
) -> Option<serde_json::Value> {
    let id = NEXT_QUESTION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (tx, rx) = crossbeam_channel::bounded(1);
    ASKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, tx);
    actions(HostAction::Ask {
        id,
        plugin: plugin.into(),
        question,
    });
    let reply = rx.recv_timeout(Duration::from_secs(600)).ok().flatten();
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
    reply
}

pub enum PluginEvent {
    TrackStarted(Box<Track>),
    Listen(Listen),
    Paused,
    Resumed,
    Run {
        plugin: String,
        command: String,
        track_ids: Vec<String>,
    },
    Enable(String, bool),
    Reload,
    Shutdown,
    /// Sign in to a source with what was typed in its form.
    SourceSignIn {
        plugin: String,
        fields: std::collections::BTreeMap<String, String>,
    },
    SourceSignOut(String),
    /// The rest of signing out, once the source's playlist changes went to the server (sent
    /// by the plugin thread to itself).
    SourceSignedOut(String),
    /// Turn one of a source's switches on or off.
    SourceSwitch {
        plugin: String,
        id: String,
        on: bool,
    },
    /// Ask the sources that search their server (`search(query)`) for songs; the answer
    /// comes back as `HostAction::ServerSongs` with the same generation.
    SourceSearch {
        query: String,
        generation: u64,
    },
    /// Fetch a source's whole list of songs again.
    SourceSync(String),
    /// Read the songs of a source's account playlists that wait (see
    /// `server_playlists::Server::songs_later`), one at a time beside the plugin thread.
    ReadPlaylists(String),
    /// Refresh everything: the whole list, every cover again, and songs no longer on the
    /// server leave the library (see `sources::apply_with`).
    SourceRefresh(String),
    /// Bring a source's playlists in step with the server's (see `server_playlists`); with
    /// `only_edited`, only send the changes made in Needle.
    SourcePlaylists {
        plugin: String,
        only_edited: bool,
    },
    /// One page of a sync (sent by the plugin thread to itself, so streams are not held up).
    SourceSyncPage {
        plugin: String,
        page: i64,
    },
    /// A link to stream one of a source's songs.
    Stream {
        plugin: String,
        id: String,
        reply: Sender<Result<String, String>>,
    },
    /// A source's own lyrics for one of its songs (its `song_lyrics(id)`).
    SourceLyrics {
        plugin: String,
        id: String,
        reply: Sender<Result<Option<PluginLyrics>, String>>,
    },
    /// Replace a changed bundled plugin with this build's version (the changes are kept as
    /// `.mine` files).
    TakeUpdate(String),
    /// Keep a changed bundled plugin, and stop offering this version.
    KeepChanged(String),
    /// A file of a type the plugin opens was dropped on the window: `file_map` of it.
    FileDropped {
        plugin: String,
        file: serde_json::Value,
    },
    /// A song was rated in Needle.
    Rated {
        track_id: String,
        stars: i64,
    },
    /// Ask the plugins that translate for these lines in `language` (a language code, "de").
    Translate {
        lines: Vec<String>,
        language: String,
        reply: Sender<Result<Option<Vec<String>>, String>>,
    },
    /// Ask a catalogue source (see [`crate::catalogue`]) one of its functions: `find`,
    /// `album`, `artist`, `playlist`, `home`, `radio`, `song`, `stream`, `stream_failed`,
    /// `library`.
    Catalogue {
        plugin: String,
        function: String,
        args: Vec<serde_json::Value>,
        reply: Sender<Result<serde_json::Value, String>>,
        /// Why it is asked (its place in the line, and the facts), and when.
        why: crate::plugin_calls::Why,
        asked_at: std::time::Instant,
    },
    /// Ask the plugins that find lyrics for a song's.
    Lyrics {
        song: Box<Track>,
        /// `Err` when a plugin failed and none had lyrics: then "no lyrics" is not known.
        reply: Sender<Result<Option<PluginLyrics>, String>>,
    },
}

/// Lyrics a plugin found.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginLyrics {
    /// The plugin's name, to say where they came from.
    pub provider: String,
    /// LRC (timed) or plain text; empty for an instrumental.
    pub text: String,
    pub timed: bool,
    pub instrumental: bool,
    /// The title and the artist of what the plugin found, when it says them (`title`,
    /// `artist`): the core checks them against the song asked.
    pub found_title: Option<String>,
    pub found_artist: Option<String>,
}

impl PluginLyrics {
    /// Whether these lyrics are for `song`: what the plugin says it found has the same title
    /// and (when both say one) the same artist. A plugin that says nothing is taken as before.
    pub fn fits(&self, song: &Track) -> bool {
        if let Some(title) = &self.found_title
            && !crate::lyrics_match::same_title(&song.title, title)
        {
            return false;
        }
        if let Some(artist) = self.found_artist.as_ref().filter(|a| !a.trim().is_empty())
            && !song.artist.trim().is_empty()
            && !crate::lyrics_match::same_artist(&song.artist, artist)
        {
            return false;
        }
        true
    }
}

/// What a plugin's `lyrics(song)` returned: `#{ synced: "[00:01.00]…" }`, `#{ plain: "…" }`,
/// `#{ instrumental: true }`, or a string (LRC or plain); anything else means none. A map may
/// also say what it found (`title`, `artist`), which the core checks.
fn read_lyrics(value: &Dynamic, provider: &str) -> Option<PluginLyrics> {
    let found = |text: String, instrumental: bool| {
        let timed = !crate::media::parse_lrc(&text).is_empty();
        (instrumental || !text.trim().is_empty()).then(|| PluginLyrics {
            provider: provider.to_string(),
            text,
            timed,
            instrumental,
            found_title: None,
            found_artist: None,
        })
    };
    if let Some(text) = value.clone().try_cast::<String>() {
        return found(text, false);
    }
    let map = value.clone().try_cast::<Map>()?;
    let text = |key: &str| {
        map.get(key)
            .and_then(|v| v.clone().try_cast::<String>())
            .filter(|t| !t.trim().is_empty())
    };
    let said = |mut lyrics: PluginLyrics| {
        lyrics.found_title = text("title");
        lyrics.found_artist = text("artist");
        lyrics
    };
    if map
        .get("instrumental")
        .and_then(|v| v.as_bool().ok())
        .unwrap_or(false)
    {
        return found(String::new(), true).map(said);
    }
    text("synced")
        .or_else(|| text("plain"))
        .and_then(|t| found(t, false))
        .map(said)
}

/// What a lyrics plugin is told about a song: enough to find it, nothing about the files.
fn lyrics_song_map(track: &Track) -> Map {
    let mut map = Map::new();
    map.insert("title".into(), track.title.clone().into());
    map.insert("artist".into(), track.display_artist().to_string().into());
    map.insert("album".into(), track.album.clone().into());
    map.insert("album_artist".into(), track.album_artist.clone().into());
    map.insert("duration".into(), track.duration.into());
    map
}

/// A source's list stops after this many pages, and nothing is changed: only a plugin
/// that keeps sending the same page gets there.
const MAX_SYNC_PAGES: i64 = 100_000;
/// The most songs one source's list may hold (far past any real library), so a runaway
/// plugin cannot fill the memory.
const MAX_SYNC_SONGS: usize = 2_000_000;

/// Sources are synced again on start when their last sync is older than this. A sync of a
/// large server takes a while (about 40 s for 7,000 songs on Navidrome, most of it the
/// server answering), so it is not done on every start; Sync in Settings does it at once.
const RESYNC_AFTER: i64 = 6 * 60 * 60;

/// How long after start a due sync waits, so it does not compete with Needle starting.
const SYNC_AFTER_START: Duration = Duration::from_secs(20);

const ENABLED_KEY: &str = "plugins_enabled";
/// Catalogue sources whose songs only stream, kept so their songs stay so while the plugin
/// is off (Keep and Save are refused all the same).
const STREAM_ONLY_KEY: &str = "catalogue_stream_only";
/// How long a catalogue source may take to answer.
const CATALOGUE_WAIT: Duration = Duration::from_secs(45);
/// The functions a catalogue source may be asked, and the capability each needs ("" for
/// none).
const CATALOGUE_FUNCTIONS: &[(&str, &str)] = &[
    ("find", "search"),
    ("album", "album"),
    ("artist", "artist"),
    ("playlist", "playlist"),
    ("home", "home"),
    ("radio", "radio"),
    ("song", "song"),
    ("library", "library"),
    ("video", "video"),
    ("stream", ""),
    ("stream_failed", ""),
    ("history", "account:history"),
    ("like_song", "account:like"),
    ("create_playlist", "account:playlists"),
    ("edit_playlist", "account:playlists"),
    ("delete_playlist", "account:playlists"),
];

struct Loaded {
    info: PluginInfo,
    engine: Engine,
    ast: Option<AST>,
    /// A JavaScript plugin's script (`ast` is then empty).
    js: Option<JsPlugin>,
    scope: Scope<'static>,
    effects: Vec<Arc<crate::effects::EffectDef>>,
    /// A source built into Needle, called in place of a script.
    native: Option<crate::subsonic::Subsonic>,
}

/// Runs plugins on their own thread. Clone freely; all clones talk to the same thread.
#[derive(Clone)]
pub struct PluginHost {
    tx: Sender<PluginEvent>,
    /// The listener's calls: before the others that wait (see `plugin_calls::Why`).
    first: Sender<PluginEvent>,
    infos: Arc<Mutex<Vec<PluginInfo>>>,
    folder: PathBuf,
}

impl PluginHost {
    pub fn start(
        library: Library,
        effects: Arc<crate::effects::Registry>,
        actions: impl Fn(HostAction) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let (first, first_rx) = crossbeam_channel::unbounded();
        let infos = Arc::new(Mutex::new(vec![]));
        let folder = library.directory.join("plugins");
        let host = Self {
            tx,
            first,
            infos: infos.clone(),
            folder,
        };
        let actions: Arc<dyn Fn(HostAction) + Send + Sync> = Arc::new(actions);
        crate::sources::set_cache_dir(library.directory.join("stream-cache"));
        {
            let host = host.clone();
            crate::sources::set_resolver(move |plugin, id| host.stream_link(plugin, id));
        }
        {
            // Catalogue sources give links with headers and an end, or outside songs.
            let host_for_links = host.clone();
            crate::sources::set_link_resolver(move |source, id, failed| {
                crate::catalogue::resolve(&host_for_links, source, id, failed)
            });
            // One song's own data, for the switch from a video to its song.
            let host_for_songs = host.clone();
            // Only a source with music videos is asked (a song's video is what is looked for).
            crate::catalogue::set_song_finder(move |source, id| {
                let source = crate::catalogue::source(&host_for_songs, source)?;
                if !source.info().capabilities.video {
                    return None;
                }
                source.song(id).ok()
            });
            let stream_only: BTreeSet<String> = library
                .get_json(STREAM_ONLY_KEY)
                .ok()
                .flatten()
                .unwrap_or_default();
            for source in stream_only {
                crate::sources::set_stream_only(&source, true);
            }
        }
        {
            let tx = host.tx.clone();
            crate::server_playlists::set_edit_hook(move |plugin| {
                let _ = tx.send(PluginEvent::SourcePlaylists {
                    plugin: plugin.into(),
                    only_edited: true,
                });
            });
        }
        {
            // A network back (or free again): playlist changes waiting for the server try
            // again, at most once a minute (a phone tells of its network often).
            let tx = host.tx.clone();
            let last: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            crate::network::on_change(move || {
                let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
                if last.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
                    return;
                }
                *last = Some(std::time::Instant::now());
                let _ = tx.send(PluginEvent::SourcePlaylists {
                    plugin: crate::subsonic::ID.into(),
                    only_edited: true,
                });
                for plugin in crate::web_sign_in::signed_in_sources() {
                    let _ = tx.send(PluginEvent::SourcePlaylists {
                        plugin,
                        only_edited: true,
                    });
                }
            });
        }
        let own = (host.tx.clone(), host.first.clone());
        std::thread::Builder::new()
            .name("needle-plugins".into())
            // JavaScript checks its stack limit against this thread's stack (see `js`).
            .stack_size(crate::js::THREAD_STACK)
            .spawn(move || run(library, (first_rx, rx), own, infos, effects, actions))
            .expect("start plugin thread");
        let _ = host.tx.send(PluginEvent::Reload);
        host
    }
    pub fn send(&self, event: PluginEvent) {
        let _ = self.tx.send(event);
    }
    /// Ask the plugins that find lyrics (the turned-on ones, in order) for a song's: the first
    /// timed lyrics, or else the first plain ones. `None` at once when no plugin finds lyrics.
    ///
    /// `Err` when the plugins could not be asked, took too long, or failed without any of them
    /// finding lyrics: then it is not known that the song has none.
    pub fn lyrics(&self, track: &Track) -> Result<Option<PluginLyrics>> {
        if !self.plugins().iter().any(|p| p.enabled && p.lyrics) {
            return Ok(None);
        }
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.tx
            .send(PluginEvent::Lyrics {
                song: Box::new(track.clone()),
                reply,
            })
            .map_err(|_| anyhow::anyhow!("Plugins are not running"))?;
        match answer.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(found)) => Ok(found),
            Ok(Err(problem)) => bail!("{problem}"),
            Err(_) => bail!("The lyrics plugins did not answer in time"),
        }
    }
    /// Whether a turned-on plugin translates lyrics.
    pub fn translates(&self) -> bool {
        self.plugins().iter().any(|p| p.enabled && p.translates)
    }
    /// Lines translated into `language` (a code such as "de") by the first turned-on plugin
    /// that translates and gives one line for each; `None` when no plugin does.
    pub fn translate(&self, lines: &[String], language: &str) -> Result<Option<Vec<String>>> {
        if !self.translates() {
            return Ok(None);
        }
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.tx
            .send(PluginEvent::Translate {
                lines: lines.to_vec(),
                language: language.to_string(),
                reply,
            })
            .map_err(|_| anyhow::anyhow!("Plugins are not running"))?;
        match answer.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(found)) => Ok(found),
            Ok(Err(problem)) => bail!("{problem}"),
            Err(_) => bail!("The translating plugin did not answer in time"),
        }
    }
    /// The turned-on plugins that find lyrics, as "id@version": the key lyrics are kept under
    /// (a new version of a plugin asks again; its old answers are not used).
    pub fn lyrics_plugin_versions(&self) -> Vec<String> {
        self.plugins()
            .into_iter()
            .filter(|p| p.enabled && p.lyrics)
            .map(|p| format!("{}@{}", p.manifest.id, p.manifest.version))
            .collect()
    }
    /// The turned-on plugins that find lyrics, by id.
    pub fn lyrics_plugins(&self) -> Vec<String> {
        self.plugins()
            .into_iter()
            .filter(|p| p.enabled && p.lyrics)
            .map(|p| p.manifest.id)
            .collect()
    }
    /// Ask a source plugin for its own lyrics for one of its songs: a music server reads them
    /// from its files. `None` when it has none, or the plugin cannot give lyrics.
    pub fn source_lyrics(&self, plugin: &str, id: &str) -> Result<Option<PluginLyrics>> {
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.tx
            .send(PluginEvent::SourceLyrics {
                plugin: plugin.into(),
                id: id.into(),
                reply,
            })
            .map_err(|_| anyhow::anyhow!("Plugins are not running"))?;
        match answer.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(found)) => Ok(found),
            Ok(Err(error)) => bail!("{error}"),
            Err(_) => bail!("The music source did not answer in time"),
        }
    }
    /// Ask a source plugin for a link to stream one of its songs.
    pub fn stream_link(&self, plugin: &str, id: &str) -> Result<String> {
        let (reply, answer) = crossbeam_channel::bounded(1);
        self.tx
            .send(PluginEvent::Stream {
                plugin: plugin.into(),
                id: id.into(),
                reply,
            })
            .map_err(|_| anyhow::anyhow!("Plugins are not running"))?;
        // Syncs go a page at a time, so a stream waits at most for one page.
        match answer.recv_timeout(Duration::from_secs(45)) {
            Ok(Ok(link)) => Ok(link),
            Ok(Err(error)) => bail!("{error}"),
            Err(_) => bail!("The music source did not answer in time"),
        }
    }
    /// Read the songs of an account playlist that wait (see
    /// `server_playlists::Server::songs_later`) now: it goes first, in the listener's line; one
    /// read already under way is not read twice. Returns when its songs are there; `Err` with a
    /// plain line when they cannot be read now (the source rests, no network). A playlist not
    /// waiting returns at once. Waits up to a minute: call off the interface's thread.
    pub fn read_playlist_now(&self, library: &Library, playlist_id: &str) -> Result<()> {
        let waiting = |library: &Library| {
            library
                .playlist_by_id(playlist_id)
                .ok()
                .flatten()
                .and_then(|p| p.server)
                .filter(|s| s.songs_waiting)
        };
        let Some(link) = waiting(library) else {
            return Ok(());
        };
        if let Some(rest) = crate::sources::rest_line(&link.plugin) {
            bail!(rest.message);
        }
        let key = (link.plugin.clone(), link.id.clone());
        {
            let mut r = reading();
            r.failed.remove(&key);
            if r.now.as_ref() != Some(&key) && !r.asked.contains(&key) {
                r.asked.push(key.clone());
            }
        }
        wake_readers();
        let _ = self
            .tx
            .send(PluginEvent::ReadPlaylists(link.plugin.clone()));
        let until = std::time::Instant::now() + READ_WAIT;
        let mut r = reading();
        loop {
            if let Some(why) = r.failed.remove(&key) {
                bail!(why);
            }
            drop(r);
            if waiting(library).is_none() {
                return Ok(());
            }
            r = reading();
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                bail!("Its songs could not be read now. Try again in a moment.");
            }
            r = READING
                .1
                .wait_timeout(r, left.min(Duration::from_millis(500)))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// A Needle playlist's songs to play (missing ones left out), in its order: an account
    /// playlist whose songs wait is read first, in the listener's line (see
    /// [`PluginHost::read_playlist_now`]). `Err` with a plain line when they cannot be read now.
    /// Waits up to a minute for a waiting one: call off the interface's thread.
    pub fn playlist_tracks_now(&self, library: &Library, playlist_id: &str) -> Result<Vec<Track>> {
        let Some(playlist) = library.playlist_by_id(playlist_id)? else {
            bail!("That playlist is not there any more");
        };
        if playlist.server.as_ref().is_some_and(|s| s.songs_waiting) {
            self.read_playlist_now(library, playlist_id)?;
        }
        let playlist = library.playlist_by_id(playlist_id)?.unwrap_or(playlist);
        Ok(library
            .playlist_tracks(&playlist)?
            .into_iter()
            .filter(|t| !t.missing)
            .collect())
    }

    /// A full sync of a source's account playlists now (it lists them; their songs then come
    /// one playlist at a time), in the listener's line. `Err` with a plain line while one is
    /// under way, while the source rests (with the seconds left), or while it is signed out.
    pub fn sync_playlists_now(&self, plugin: &str) -> Result<()> {
        let name = crate::catalogue::source_name(plugin).unwrap_or_else(|| plugin.to_string());
        if !crate::web_sign_in::account(plugin).can().playlists {
            bail!("Sign in to {name} to sync its playlists.");
        }
        if let Some(rest) = crate::sources::rest_line(plugin) {
            bail!(rest.message);
        }
        if playlists_syncing(plugin) {
            bail!("The playlists of {name} are syncing now.");
        }
        SYNC_ASKED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(plugin.to_string());
        self.send(PluginEvent::SourcePlaylists {
            plugin: plugin.to_string(),
            only_edited: false,
        });
        Ok(())
    }

    pub fn plugins(&self) -> Vec<PluginInfo> {
        self.infos.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    /// The turned-on plugins that are catalogue sources.
    pub fn catalogues(&self) -> Vec<crate::catalogue::CatalogueInfo> {
        self.infos
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter(|p| p.enabled)
            .filter_map(|p| p.catalogue.clone())
            .collect()
    }
    /// Ask a catalogue source plugin one of its functions (see [`PluginEvent::Catalogue`]).
    pub fn catalogue_call(
        &self,
        plugin: &str,
        function: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<serde_json::Value> {
        // While the source rests (it asked Needle to wait), it is not asked: its line at once.
        if let Some(rest) = crate::sources::rest_line(plugin) {
            return Err(rest.into());
        }
        let (reply, answer) = crossbeam_channel::bounded(1);
        // What the listener pressed, typed or opened goes before the others that wait (the
        // one under way ends first: a plugin does one thing at a time); work ahead and pair
        // lookups go after it.
        let why = crate::plugin_calls::why_now();
        let line = if why.background() {
            &self.tx
        } else {
            &self.first
        };
        line.send(PluginEvent::Catalogue {
            plugin: plugin.into(),
            function: function.into(),
            args,
            reply,
            why,
            asked_at: std::time::Instant::now(),
        })
        .map_err(|_| anyhow::anyhow!("Plugins are not running"))?;
        if !why.background() {
            crate::plugin_calls::listener_sent();
        }
        match answer.recv_timeout(CATALOGUE_WAIT) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => bail!("{}", crate::logfile::hide_secrets(&error)),
            Err(_) => bail!("The music source did not answer in time"),
        }
    }
    pub fn commands(&self) -> Vec<Command> {
        self.plugins()
            .into_iter()
            .filter(|p| p.enabled)
            .flat_map(|p| p.commands)
            .collect()
    }
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

fn run(
    library: Library,
    (first_rx, rx): (Receiver<PluginEvent>, Receiver<PluginEvent>),
    (tx, first_tx): (Sender<PluginEvent>, Sender<PluginEvent>),
    infos: Arc<Mutex<Vec<PluginInfo>>>,
    effects: Arc<crate::effects::Registry>,
    actions: Arc<dyn Fn(HostAction) + Send + Sync>,
) {
    let now_playing: Arc<Mutex<Option<Track>>> = Arc::default();
    let mut loaded: Vec<Loaded> = vec![];
    // Songs of syncs under way, by plugin.
    let mut syncing: HashMap<String, Vec<crate::sources::Song>> = HashMap::new();
    // Syncs asked for as Refresh everything.
    let mut refreshing: std::collections::HashSet<String> = Default::default();
    // After loading: read each source's state, and sync the ones not synced lately.
    let start_sources =
        |loaded: &mut Vec<Loaded>, syncing: &HashMap<String, Vec<crate::sources::Song>>| {
            let now = chrono::Utc::now().timestamp();
            for plugin in loaded.iter_mut() {
                refresh_source(plugin, &library);
                refresh_catalogue(plugin, &library);
                let id = plugin.info.manifest.id.clone();
                // A signed-in account whose last full playlist sync failed, never ran, or is
                // older than a day: synced after the first pages, once a run.
                let web = plugin
                    .info
                    .catalogue
                    .as_ref()
                    .is_some_and(|c| c.sign_in == crate::catalogue::SignIn::WebPage);
                if web && crate::web_sign_in::account(&id).can().playlists {
                    crate::account_sync::restore_facts(&library, std::iter::once(id.as_str()));
                    if crate::account_sync::due_at_start(&library, &id, now)
                        && START_SYNCS
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(id.clone())
                    {
                        let (tx, id) = (tx.clone(), id.clone());
                        std::thread::spawn(move || {
                            std::thread::sleep(ACCOUNT_SYNC_AFTER_START);
                            let _ = tx.send(PluginEvent::SourcePlaylists {
                                plugin: id,
                                only_edited: false,
                            });
                        });
                    }
                }
                let keeps_playlists = plugin.native.is_some();
                if let Some(source) = &mut plugin.info.source {
                    // Playlist changes made in Needle that wait for the server (also ones made
                    // before the source was loaded) go now.
                    if source.signed_in
                        && keeps_playlists
                        && crate::server_playlists::pending(&library, &id).unwrap_or(false)
                    {
                        let _ = tx.send(PluginEvent::SourcePlaylists {
                            plugin: id.clone(),
                            only_edited: true,
                        });
                    }
                    source.syncing = syncing.contains_key(&id);
                    if source.signed_in
                        && !source.syncing
                        // A time in the future (the clock went back) counts as stale too.
                        && source
                            .synced_at
                            .is_none_or(|at| at > now || now - at > RESYNC_AFTER)
                    {
                        let tx = tx.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(SYNC_AFTER_START);
                            let _ = tx.send(PluginEvent::SourceSync(id));
                        });
                    }
                }
            }
        };
    let publish = |loaded: &Vec<Loaded>| {
        crate::catalogue::describe_sources(loaded.iter().filter_map(item_source));
        crate::catalogue::set_source_versions(
            loaded
                .iter()
                .map(|l| (l.info.manifest.id.clone(), l.info.manifest.version.clone())),
        );
        *infos.lock().unwrap_or_else(|p| p.into_inner()) =
            loaded.iter().map(|l| l.info.clone()).collect();
    };
    let offer = |loaded: &Vec<Loaded>| {
        effects.set(
            loaded
                .iter()
                .filter(|l| l.info.enabled)
                .flat_map(|l| l.effects.iter().cloned())
                .collect(),
        );
    };
    loop {
        // Calls made first in line go before the others that wait; while the listener's call is
        // about to come, no background call starts (it would hold the listener up to its end).
        let event = match first_rx.try_recv() {
            Ok(event) => event,
            Err(_) if let Some(wait) = crate::plugin_calls::background_held() => {
                match first_rx.recv_timeout(wait) {
                    Ok(event) => event,
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
            }
            Err(_) => crossbeam_channel::select! {
                recv(first_rx) -> event => match event {
                    Ok(event) => event,
                    Err(_) => break,
                },
                recv(rx) -> event => match event {
                    Ok(event) => event,
                    Err(_) => break,
                },
                default(Duration::from_secs(60)) => {
                    rest_contexts(&mut loaded);
                    check_links(&library, &tx, &actions);
                    continue;
                }
            },
        };
        rest_contexts(&mut loaded);
        match event {
            PluginEvent::Shutdown => break,
            PluginEvent::Reload => {
                loaded = load_all(&library, &actions, &now_playing);
                start_sources(&mut loaded, &syncing);
                publish(&loaded);
                offer(&loaded);
                check_links(&library, &tx, &actions);
            }
            PluginEvent::Enable(id, on) => {
                let mut enabled: BTreeSet<String> = library
                    .get_json(ENABLED_KEY)
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                if on {
                    enabled.insert(id);
                } else {
                    enabled.remove(&id);
                }
                let _ = library.set_json(ENABLED_KEY, &enabled);
                loaded = load_all(&library, &actions, &now_playing);
                start_sources(&mut loaded, &syncing);
                publish(&loaded);
                offer(&loaded);
            }
            PluginEvent::TrackStarted(track) => {
                *now_playing.lock().unwrap_or_else(|p| p.into_inner()) = Some((*track).clone());
                let value = track_map(&track);
                for plugin in loaded.iter_mut() {
                    let _ = call(plugin, "on_track_start", vec![value.clone().into()]);
                }
                // Tell a source's server what is playing.
                if let Some((owner, id)) = track.source()
                    && let Some(plugin) = source_plugin(&mut loaded, owner)
                {
                    let _ = call_source(plugin, "playing", vec![id.into()]);
                }
                publish(&loaded);
            }
            PluginEvent::Listen(listen) => {
                let value = listen_map(&listen);
                for plugin in loaded.iter_mut() {
                    let _ = call(plugin, "on_listen", vec![value.clone().into()]);
                }
                // A played song from a source counts on its server too.
                if listen.qualified
                    && let Ok(Some(track)) = library.track(&listen.track_id)
                    && let Some((owner, id)) = track.source()
                    && let Some(plugin) = source_plugin(&mut loaded, owner)
                {
                    let _ =
                        call_source(plugin, "played", vec![id.into(), listen.started_at.into()]);
                }
                publish(&loaded);
            }
            PluginEvent::TakeUpdate(ref id) | PluginEvent::KeepChanged(ref id) => {
                let take = matches!(event, PluginEvent::TakeUpdate(_));
                if let Some(plugin) = loaded.iter().find(|p| p.info.manifest.id == *id) {
                    let dir = plugin.info.folder.clone();
                    let result = if take {
                        take_bundled_update(&dir, id)
                    } else {
                        keep_changed_plugin(&dir, id)
                    };
                    match result {
                        Ok(()) if take => actions(HostAction::Notify(format!(
                            "Updated {}. Your changes are kept next to it as .mine files.",
                            plugin.info.manifest.name
                        ))),
                        Ok(()) => {}
                        Err(error) => actions(HostAction::Notify(format!("{error:#}"))),
                    }
                }
                loaded = load_all(&library, &actions, &now_playing);
                start_sources(&mut loaded, &syncing);
                publish(&loaded);
                offer(&loaded);
            }
            PluginEvent::FileDropped { plugin, file } => {
                if let Some(target) = loaded
                    .iter_mut()
                    .find(|p| p.info.manifest.id == plugin && p.info.enabled)
                    && let Ok(file) = rhai::serde::to_dynamic(&file)
                    && let Err(error) = call(target, "on_file_dropped", vec![file])
                {
                    actions(HostAction::Notify(format!(
                        "{}: {error}",
                        target.info.manifest.name
                    )));
                }
                publish(&loaded);
            }
            PluginEvent::Translate {
                lines,
                language,
                reply,
            } => {
                let mut failed = None;
                let mut found = None;
                let list: rhai::Array = lines.iter().map(|l| Dynamic::from(l.clone())).collect();
                for plugin in loaded
                    .iter_mut()
                    .filter(|p| p.info.enabled && p.info.translates)
                {
                    let name = plugin.info.manifest.name.clone();
                    match call_source(
                        plugin,
                        "translate",
                        vec![list.clone().into(), language.clone().into()],
                    ) {
                        Ok(value) => {
                            let out: Option<Vec<String>> =
                                value.try_cast::<rhai::Array>().map(|a| {
                                    a.into_iter()
                                        .map(|v| v.into_string().unwrap_or_default())
                                        .collect()
                                });
                            // One line for each, or it is not used.
                            if let Some(out) = out.filter(|o| o.len() == lines.len()) {
                                found = Some(out);
                                break;
                            }
                            failed.get_or_insert(format!(
                                "{name}: translate() gave a different number of lines"
                            ));
                        }
                        Err(problem) => {
                            failed.get_or_insert(format!("{name}: {problem}"));
                        }
                    }
                }
                let _ = reply.send(match (found, failed) {
                    (Some(found), _) => Ok(Some(found)),
                    (None, Some(problem)) => Err(problem),
                    (None, None) => Ok(None),
                });
            }
            PluginEvent::Lyrics { song, reply } => {
                let map = lyrics_song_map(&song);
                let mut plain = None;
                let mut timed = None;
                let mut failed = None;
                for plugin in loaded
                    .iter_mut()
                    .filter(|p| p.info.enabled && p.info.lyrics)
                {
                    let name = plugin.info.manifest.name.clone();
                    let value = match call_source(plugin, "lyrics", vec![map.clone().into()]) {
                        Ok(value) => value,
                        Err(problem) => {
                            failed.get_or_insert(format!("{name}: {problem}"));
                            continue;
                        }
                    };
                    match read_lyrics(&value, &name) {
                        // Lyrics of another song (another title, another artist): none. Wrong
                        // lyrics are worse than none.
                        Some(found) if !found.fits(&song) => {
                            crate::logfile::warn(format!(
                                "{name} gave lyrics of {:?} by {:?} for {:?}: not taken",
                                found.found_title, found.found_artist, song.title
                            ));
                        }
                        Some(found) if found.timed || found.instrumental => {
                            timed = Some(found);
                            break;
                        }
                        Some(found) => {
                            plain.get_or_insert(found);
                        }
                        None => {}
                    }
                }
                let _ = reply.send(match (timed.or(plain), failed) {
                    (Some(found), _) => Ok(Some(found)),
                    (None, Some(problem)) => Err(problem),
                    (None, None) => Ok(None),
                });
            }
            PluginEvent::Rated { track_id, stars } => {
                if let Ok(Some(track)) = library.track(&track_id)
                    && let Some((owner, id)) = track.source()
                    && let Some(plugin) = source_plugin(&mut loaded, owner)
                    && let Err(error) = call_source(plugin, "rate", vec![id.into(), stars.into()])
                {
                    actions(HostAction::Notify(format!(
                        "{}: the rating was not saved on the server: {error}",
                        plugin.info.manifest.name
                    )));
                }
            }
            PluginEvent::Stream { plugin, id, reply } => {
                let answer = match source_plugin(&mut loaded, &plugin) {
                    None => Err(format!(
                        "Turn on the plugin {plugin} in Settings › Plugins to play this song"
                    )),
                    Some(target) => match call_source(target, "stream", vec![id.into()]) {
                        Ok(link) => link
                            .into_string()
                            .map_err(|_| "The plugin gave no stream link".to_string()),
                        Err(error) => Err(error),
                    },
                };
                let _ = reply.send(answer);
            }
            PluginEvent::Catalogue {
                plugin,
                function,
                args,
                reply,
                why,
                asked_at,
            } => {
                let target = loaded
                    .iter_mut()
                    .find(|p| p.info.manifest.id == plugin && p.info.enabled);
                let started = crate::plugin_calls::begin();
                let answer = match target {
                    None => Err(format!(
                        "Turn on the plugin {plugin} in Settings › Plugins to use it"
                    )),
                    Some(target) => crate::plugin_calls::as_why(why, || {
                        catalogue_answer(target, &function, args)
                    }),
                };
                crate::plugin_calls::end(&function, why, asked_at, started, &answer);
                let _ = reply.send(answer);
            }
            PluginEvent::SourceLyrics { plugin, id, reply } => {
                let answer = match source_plugin(&mut loaded, &plugin) {
                    None => Ok(None),
                    Some(target) => {
                        let name = target.info.manifest.name.clone();
                        call_source(target, "song_lyrics", vec![id.into()])
                            .map(|value| read_lyrics(&value, &name))
                    }
                };
                let _ = reply.send(answer);
            }
            PluginEvent::SourceSignIn { plugin, fields } => {
                if let Some(target) = source_plugin(&mut loaded, &plugin) {
                    let map: Map = fields
                        .into_iter()
                        .map(|(k, v)| (k.into(), Dynamic::from(v)))
                        .collect();
                    let result = call_source(target, "sign_in", vec![map.into()]);
                    refresh_source(target, &library);
                    if let Some(source) = &mut target.info.source {
                        match result {
                            Ok(_) if source.signed_in => {
                                source.error = None;
                                let _ = tx.send(PluginEvent::SourceSync(plugin.clone()));
                            }
                            Ok(_) => source.error = Some("Signing in did not work".into()),
                            Err(error) => source.error = Some(crate::logfile::hide_secrets(&error)),
                        }
                    }
                } else if let Some(target) = web_plugin(&mut loaded, &plugin) {
                    sign_in_on_web(target, fields, &library);
                    if crate::web_sign_in::account(&plugin).can().playlists {
                        let _ = tx.send(PluginEvent::SourcePlaylists {
                            plugin: plugin.clone(),
                            only_edited: false,
                        });
                    }
                }
                publish(&loaded);
            }
            PluginEvent::SourceSignOut(plugin) => {
                if let Some(target) = source_plugin(&mut loaded, &plugin) {
                    // Changes to its playlists made in Needle go to the server first; its
                    // playlists then leave Needle (not the server). Off this thread: a slow
                    // server or a sync under way must not hold up streams and other sources.
                    let flush = target.native.as_ref().is_some_and(|n| n.signed_in());
                    crate::server_playlists::signing_out(&library, &plugin, true);
                    let (library, tx) = (library.clone(), tx.clone());
                    std::thread::spawn(move || {
                        if flush {
                            let server = crate::subsonic::Subsonic::new(library.clone());
                            let _ = crate::server_playlists::sync(&library, &plugin, &server, true);
                        }
                        let _ = crate::server_playlists::forget(&library, &plugin);
                        let _ = tx.send(PluginEvent::SourceSignedOut(plugin));
                    });
                } else if let Some(target) = web_plugin(&mut loaded, &plugin) {
                    if crate::web_sign_in::account(&plugin).can().playlists {
                        // As for a music server: changes made in Needle go first (beside the
                        // plugin thread, which answers the calls), then the playlists leave
                        // Needle (not the service), then the plugin signs out.
                        crate::server_playlists::signing_out(&library, &plugin, true);
                        wake_readers();
                        let (library, tx, first) = (library.clone(), tx.clone(), first_tx.clone());
                        std::thread::spawn(move || {
                            // The listener's sign-out: in the listener's line.
                            let server = crate::plugin_playlists::PluginPlaylists::new(
                                &plugin,
                                plugin_call(tx.clone(), Some(first), plugin.clone()),
                            );
                            let _ = crate::server_playlists::sync(&library, &plugin, &server, true);
                            let _ = crate::server_playlists::forget(&library, &plugin);
                            let _ = tx.send(PluginEvent::SourceSignedOut(plugin));
                        });
                    } else {
                        sign_out_on_web(target, &library);
                        publish(&loaded);
                    }
                }
            }
            PluginEvent::SourceSignedOut(plugin) => {
                if let Some(target) = source_plugin(&mut loaded, &plugin) {
                    let _ = call_source(target, "sign_out", vec![]);
                    let _ = crate::sources::forget(&library, &plugin);
                    refresh_source(target, &library);
                    actions(HostAction::LibraryChanged);
                } else if let Some(target) = web_plugin(&mut loaded, &plugin) {
                    sign_out_on_web(target, &library);
                    actions(HostAction::LibraryChanged);
                }
                crate::server_playlists::signing_out(&library, &plugin, false);
                syncing.remove(&plugin);
                publish(&loaded);
            }
            PluginEvent::SourceSwitch { plugin, id, on } => {
                if let Some(target) = source_plugin(&mut loaded, &plugin) {
                    let storage = format!("plugin:{plugin}");
                    let mut all: HashMap<String, serde_json::Value> = library
                        .get_json(&storage)
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    all.insert(id, serde_json::Value::Bool(on));
                    if let Err(error) = library.set_json(&storage, &all) {
                        crate::logfile::warn(format!(
                            "Could not save a source's switch: {error:#}"
                        ));
                    }
                    refresh_source(target, &library);
                }
                publish(&loaded);
            }
            PluginEvent::SourceSearch { query, generation } => {
                let now = chrono::Utc::now().timestamp();
                let mut tracks = vec![];
                for target in loaded.iter_mut() {
                    let id = target.info.manifest.id.clone();
                    if !target
                        .info
                        .source
                        .as_ref()
                        .is_some_and(|s| s.signed_in && target.info.enabled)
                    {
                        continue;
                    }
                    let Ok(found) = call_source(target, "search", vec![query.clone().into()])
                    else {
                        continue;
                    };
                    let list = serde_json::to_value(&found)
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default();
                    for song in list.iter().filter_map(crate::sources::Song::from_value) {
                        let track = crate::sources::to_track(&id, &song, now);
                        // Songs already in the library show in the list itself.
                        if library
                            .track(&track.id)
                            .ok()
                            .flatten()
                            .is_some_and(|t| !t.missing)
                        {
                            continue;
                        }
                        if !tracks
                            .iter()
                            .any(|t: &crate::model::Track| t.id == track.id)
                        {
                            tracks.push(track);
                        }
                    }
                }
                actions(HostAction::ServerSongs { generation, tracks });
            }
            PluginEvent::SourceRefresh(plugin) => {
                if !syncing.contains_key(&plugin) {
                    refreshing.insert(plugin.clone());
                }
                let _ = tx.send(PluginEvent::SourceSync(plugin));
            }
            PluginEvent::SourceSync(plugin) => {
                if !syncing.contains_key(&plugin)
                    && let Some(target) = source_plugin(&mut loaded, &plugin)
                    && let Some(source) = &mut target.info.source
                    && source.signed_in
                {
                    source.syncing = true;
                    source.error = None;
                    syncing.insert(plugin.clone(), vec![]);
                    let _ = tx.send(PluginEvent::SourceSyncPage { plugin, page: 0 });
                }
                publish(&loaded);
            }
            PluginEvent::SourcePlaylists {
                plugin,
                only_edited,
            } => {
                // Only sources that keep playlists (the built-in Navidrome / Subsonic), signed
                // in. Run beside the plugin thread: a server with many playlists takes a while.
                if source_plugin(&mut loaded, &plugin).is_some_and(|t| {
                    t.native.is_some() && t.info.source.as_ref().is_some_and(|s| s.signed_in)
                }) {
                    let make = {
                        let library = library.clone();
                        move || -> Box<dyn SyncedServer> {
                            Box::new(crate::subsonic::Subsonic::new(library))
                        }
                    };
                    sync_playlists(&library, &actions, &tx, plugin, only_edited, Box::new(make));
                } else if let Some(target) = web_plugin(&mut loaded, &plugin)
                    && crate::web_sign_in::account(&plugin).can().playlists
                {
                    // A plugin source's account playlists (see `crate::plugin_playlists`).
                    let name = target
                        .info
                        .catalogue
                        .as_ref()
                        .map_or_else(|| plugin.clone(), |c| c.name.clone());
                    // Changes made in Needle are the listener's: in the listener's line. A full
                    // sync (a sign-in, Update now) lists in the background line.
                    let asked = SYNC_ASKED
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&plugin);
                    let first = (only_edited || asked).then(|| first_tx.clone());
                    let make = {
                        let (tx, plugin) = (tx.clone(), plugin.clone());
                        move || -> Box<dyn SyncedServer> {
                            Box::new(AccountPlaylists {
                                server: crate::plugin_playlists::PluginPlaylists::new(
                                    &plugin,
                                    plugin_call(tx, first, plugin.clone()),
                                ),
                                plugin,
                                name,
                            })
                        }
                    };
                    // One full sync at a time: one under way takes this one's place.
                    let started = only_edited
                        || FULL_SYNCS
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(plugin.clone());
                    if started {
                        sync_playlists(
                            &library,
                            &actions,
                            &tx,
                            plugin,
                            only_edited,
                            Box::new(make),
                        );
                    }
                }
            }
            PluginEvent::ReadPlaylists(plugin) => {
                if web_plugin(&mut loaded, &plugin).is_some()
                    && crate::web_sign_in::account(&plugin).can().playlists
                {
                    read_waiting(&library, &actions, &tx, &first_tx, plugin);
                }
            }
            PluginEvent::SourceSyncPage { plugin, page } => {
                let Some(target) = source_plugin(&mut loaded, &plugin) else {
                    syncing.remove(&plugin);
                    continue;
                };
                let name = target.info.manifest.name.clone();
                let result = call_source(target, "songs", vec![page.into()]);
                // Only a list counts as a page; anything else (or no songs() at all) is an
                // error, never "the server has no songs".
                let (list, mut error) = match result {
                    Ok(value) => match serde_json::to_value(&value)
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                    {
                        Some(list) => (list, None),
                        None => (
                            vec![],
                            Some("The plugin's songs() did not give a list of songs".to_string()),
                        ),
                    },
                    Err(error) => (vec![], Some(error)),
                };
                let songs = syncing.entry(plugin.clone()).or_default();
                if songs.len() + list.len() > MAX_SYNC_SONGS {
                    error = Some(format!(
                        "The server has more than {MAX_SYNC_SONGS} songs; nothing was changed"
                    ));
                } else {
                    songs.extend(list.iter().filter_map(crate::sources::Song::from_value));
                }
                let received = songs.len();
                if let Some(source) = &mut target.info.source {
                    source.received = received;
                }
                // Pages until an empty one. The limit only stops a plugin that never ends.
                let endless = page >= MAX_SYNC_PAGES;
                if error.is_none() && !list.is_empty() && !endless {
                    let _ = tx.send(PluginEvent::SourceSyncPage {
                        plugin,
                        page: page + 1,
                    });
                    // Shows the count so far.
                    publish(&loaded);
                    continue;
                }
                let songs = syncing.remove(&plugin).unwrap_or_default();
                // A server with no songs is a valid answer: its songs are marked missing (not
                // deleted), and come back with their ratings when it lists them again.
                let outcome = match error {
                    Some(error) => Err(error),
                    None if endless && !list.is_empty() => Err(format!(
                        "The plugin sent more than {MAX_SYNC_PAGES} pages; nothing was changed"
                    )),
                    None => crate::sources::apply_with(
                        &library,
                        &plugin,
                        &songs,
                        refreshing.remove(&plugin),
                    )
                    .map_err(|e| format!("{e:#}")),
                };
                refreshing.remove(&plugin);
                if let Some(source) = &mut target.info.source {
                    source.syncing = false;
                    source.received = 0;
                    source.error = outcome.as_ref().err().cloned();
                }
                refresh_source(target, &library);
                match outcome {
                    Ok(synced) => {
                        if synced.added + synced.gone + synced.removed > 0 {
                            actions(HostAction::Notify(format!(
                                "{name}: {} new songs{}{}.",
                                synced.added,
                                if synced.gone > 0 {
                                    format!(", {} no longer on the server", synced.gone)
                                } else {
                                    String::new()
                                },
                                if synced.removed > 0 {
                                    format!(
                                        ", {} removed as no longer on the server",
                                        synced.removed
                                    )
                                } else {
                                    String::new()
                                }
                            )));
                        }
                        actions(HostAction::LibraryChanged);
                        let _ = tx.send(PluginEvent::SourcePlaylists {
                            plugin: plugin.clone(),
                            only_edited: false,
                        });
                        if !synced.covers.is_empty() {
                            let (library, actions) = (library.clone(), actions.clone());
                            std::thread::spawn(move || {
                                let shown = || actions(HostAction::LibraryChanged);
                                if crate::sources::fetch_covers(&library, &synced.covers, shown) > 0
                                {
                                    actions(HostAction::LibraryChanged);
                                }
                            });
                        }
                    }
                    Err(error) => actions(HostAction::Notify(format!(
                        "{name} could not sync: {error}"
                    ))),
                }
                publish(&loaded);
            }
            PluginEvent::Paused | PluginEvent::Resumed => {
                let name = if matches!(event, PluginEvent::Paused) {
                    "on_pause"
                } else {
                    "on_resume"
                };
                for plugin in loaded.iter_mut() {
                    let _ = call(plugin, name, vec![]);
                }
                publish(&loaded);
            }
            PluginEvent::Run {
                plugin,
                command,
                track_ids,
            } => {
                if let Some(target) = loaded
                    .iter_mut()
                    .find(|p| p.info.manifest.id == plugin && p.info.enabled)
                {
                    let ids: Array = track_ids.into_iter().map(Dynamic::from).collect();
                    if let Err(error) = call(target, "run", vec![command.into(), ids.into()]) {
                        actions(HostAction::Notify(format!(
                            "{}: {error}",
                            target.info.manifest.name
                        )));
                    }
                }
                publish(&loaded);
            }
        }
        // What the plugin thread's reads have to tell the listener (a site that changed).
        let mine = |id: &str| loaded.iter().any(|p| p.info.manifest.id == id);
        for sentence in crate::web_sign_in::take_notices(mine) {
            actions(HostAction::Notify(sentence));
        }
        // Plugins that said their answers changed during this event (a session that ended).
        let said = crate::web_sign_in::take_said(mine);
        if !said.is_empty() {
            for id in said {
                if let Some(target) = loaded
                    .iter_mut()
                    .find(|p| p.info.manifest.id == id && p.info.enabled)
                {
                    web_answers_said(target, &library, &actions);
                }
            }
            publish(&loaded);
        }
    }
}

/// A turned-on catalogue plugin with a sign-in on the service's own web page (see
/// `crate::web_sign_in`).
fn web_plugin<'a>(loaded: &'a mut [Loaded], id: &str) -> Option<&'a mut Loaded> {
    loaded.iter_mut().find(|p| {
        p.info.enabled
            && p.info.manifest.id == id
            && p.info
                .catalogue
                .as_ref()
                .is_some_and(|c| c.sign_in == crate::catalogue::SignIn::WebPage)
            && crate::web_sign_in::account(id).web_sign_in.is_some()
    })
}

/// A plugin's answers changed: what the core kept of them goes; the apps load them again. The
/// plugin's own cache stays: the core cannot tell an account's answers there from the ones that
/// are the same for everyone (a visitor id, a player script), so the plugin keeps the account's
/// apart and deletes them itself.
fn web_answers_changed(plugin: &Loaded) {
    crate::web_sign_in::changed(&plugin.info.manifest.id);
}

/// The site a plugin's account belongs to (`old`) is not the one it may sign in to now: it is
/// signed out before it is asked anything. Its own `sign_out()` when it has one, then the core
/// deletes every secret it kept itself, forgets its account's answers (its cache too) and its
/// account playlists in Needle, and the listener is told.
fn sign_out_for_site(plugin: &mut Loaded, library: &Library, old: &str, now: Option<&str>) {
    let id = plugin.info.manifest.id.clone();
    crate::logfile::warn(format!(
        "[plugin {id}] Signed out: its account was for {old}, it now may sign in to {}",
        now.unwrap_or("no site")
    ));
    if defines(plugin, "sign_out", Some(0)) {
        let _ = call_source(plugin, "sign_out", vec![]);
    }
    crate::web_sign_in::forget_secrets(library, &id);
    crate::web_sign_in::note_signed_out(library, &id);
    crate::web_sign_in::forget_said(&id);
    web_answers_changed(plugin);
    // Beside the plugin thread: a sync under way waits for this thread's answers.
    {
        let (library, id) = (library.clone(), id.clone());
        std::thread::spawn(move || {
            let _ = crate::server_playlists::forget(&library, &id);
        });
    }
    let sentence = crate::web_sign_in::site_changed_sentence(&plugin.info.manifest.name, now);
    crate::web_sign_in::set_error(&id, Some(sentence.clone()));
    crate::web_sign_in::tell(&id, sentence);
}

/// A web sign-in: the plugin's `sign_in` with the cookie text, then its `catalogue()` again.
fn sign_in_on_web(
    target: &mut Loaded,
    mut fields: std::collections::BTreeMap<String, String>,
    library: &Library,
) {
    let id = target.info.manifest.id.clone();
    let page_fields: Vec<String> = crate::web_sign_in::account(&id)
        .web_sign_in
        .map(|web| web.page_values.into_keys().collect())
        .unwrap_or_default();
    let result = crate::web_sign_in::check_cookies(&mut fields, &page_fields).and_then(|()| {
        if !defines(target, "sign_in", Some(1)) {
            return Err(format!(
                "{} has no sign_in(fields)",
                target.info.manifest.name
            ));
        }
        let map: Map = fields
            .into_iter()
            .map(|(k, v)| (k.into(), Dynamic::from(v)))
            .collect();
        call_source(target, "sign_in", vec![map.into()])
    });
    refresh_catalogue(target, library);
    crate::web_sign_in::forget_said(&id);
    let signed_in = crate::web_sign_in::account(&id).signed_in;
    crate::web_sign_in::set_error(
        &id,
        match result {
            Ok(_) if signed_in => None,
            Ok(_) => Some("Signing in did not work".into()),
            Err(error) => Some(crate::logfile::hide_secrets(&error)),
        },
    );
    web_answers_changed(target);
}

/// The listener signed out of a web sign-in: the plugin's `sign_out` (it deletes what it kept),
/// then its `catalogue()` again. The source's songs in the library stay.
fn sign_out_on_web(target: &mut Loaded, library: &Library) {
    let id = target.info.manifest.id.clone();
    let _ = call_source(target, "sign_out", vec![]);
    crate::web_sign_in::note_signed_out(library, &id);
    refresh_catalogue(target, library);
    crate::web_sign_in::forget_said(&id);
    crate::web_sign_in::set_error(&id, None);
    web_answers_changed(target);
}

/// A plugin called `answers_changed()`: its `catalogue()` again. Signed in before and not now
/// (its session ended): the listener is told, and the source says so until a sign-in.
fn web_answers_said(
    target: &mut Loaded,
    library: &Library,
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
) {
    let id = target.info.manifest.id.clone();
    let before = crate::web_sign_in::account(&id).signed_in;
    refresh_catalogue(target, library);
    if before && !crate::web_sign_in::account(&id).signed_in {
        let name = target
            .info
            .catalogue
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| target.info.manifest.name.clone());
        let sentence = crate::web_sign_in::signed_out_sentence(&name);
        crate::web_sign_in::set_error(&id, Some(sentence.clone()));
        crate::web_sign_in::note_signed_out(library, &id);
        actions(HostAction::Notify(sentence));
        // Its account playlists leave Needle; changes not sent stay as the listener's own.
        // Beside the plugin thread: a sync under way waits for this thread's answers.
        if crate::web_sign_in::account(&id).declared.playlists {
            let (library, actions, id) = (library.clone(), actions.clone(), id.clone());
            std::thread::spawn(move || {
                if crate::server_playlists::forget(&library, &id).unwrap_or(0) > 0 {
                    actions(HostAction::LibraryChanged);
                }
            });
        }
    }
    web_answers_changed(target);
}

/// Sources whose changes made in Needle wait a moment to be sent (see `sync_playlists`).
static PLAYLISTS_WAITING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Minutes until playlist changes that found no server try again: after the first failed try,
/// the second, and so on; then every hour.
const RETRY_MINUTES: [u64; 4] = [1, 5, 15, 60];

/// For each source: how many tries in a row found no server, and whether a later try is set.
static RETRIES: Mutex<BTreeMap<String, (usize, bool)>> = Mutex::new(BTreeMap::new());

/// The minutes until the next try after `failed` tries in a row.
fn retry_after(failed: usize) -> u64 {
    RETRY_MINUTES[failed.min(RETRY_MINUTES.len()) - 1]
}

/// Changes still wait: try again later (once; the wait grows with each try that fails).
/// Whether this was the first try that failed.
fn retry_later(plugin: &str, tx: &Sender<PluginEvent>) -> bool {
    let mut retries = RETRIES.lock().unwrap_or_else(|e| e.into_inner());
    let entry = retries.entry(plugin.to_string()).or_default();
    entry.0 += 1;
    let first = entry.0 == 1;
    if !entry.1 {
        entry.1 = true;
        let wait = Duration::from_secs(60 * retry_after(entry.0));
        let (plugin, tx) = (plugin.to_string(), tx.clone());
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            if let Some(entry) = RETRIES
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_mut(&plugin)
            {
                entry.1 = false;
            }
            let _ = tx.send(PluginEvent::SourcePlaylists {
                plugin,
                only_edited: true,
            });
        });
    }
    first
}

/// Nothing waits any more: the next failure starts the waits from the shortest again.
fn retries_done(plugin: &str) {
    if let Some(entry) = RETRIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(plugin)
    {
        entry.0 = 0;
    }
}

/// Bring the built-in server's playlists in step, on a thread of its own. Changes made in
/// Needle wait two seconds first, so a run of quick edits (dragging songs) goes as one. Changes
/// that find no server try again later (see `RETRY_MINUTES`), and when a network comes back.
/// A server whose playlists the sync keeps in step with Needle's: the built-in Navidrome /
/// Subsonic, or a plugin source's account.
trait SyncedServer: crate::server_playlists::Server + Send {
    fn signed_in(&self) -> bool;
    /// Its name, for the listener's notes.
    fn name(&self) -> String;
    /// Its songs' covers come a few at a time (see `crate::cover_line`), not all at once.
    fn covers_later(&self) -> bool {
        false
    }
}

impl SyncedServer for crate::subsonic::Subsonic {
    fn signed_in(&self) -> bool {
        crate::subsonic::Subsonic::signed_in(self)
    }
    fn name(&self) -> String {
        crate::subsonic::NAME.into()
    }
}

/// A plugin source's account playlists, for the sync.
struct AccountPlaylists {
    server: crate::plugin_playlists::PluginPlaylists,
    plugin: String,
    name: String,
}

impl crate::server_playlists::Server for AccountPlaylists {
    fn playlists(
        &self,
    ) -> Result<Vec<crate::server_playlists::Listed>, crate::server_playlists::ServerError> {
        self.server.playlists()
    }
    fn playlist(
        &self,
        id: &str,
    ) -> Result<crate::server_playlists::Remote, crate::server_playlists::ServerError> {
        self.server.playlist(id)
    }
    fn save_playlist(
        &self,
        id: &str,
        name: Option<&str>,
        songs: &[String],
    ) -> Result<(), crate::server_playlists::ServerError> {
        self.server.save_playlist(id, name, songs)
    }
    fn delete_playlist(&self, id: &str) -> Result<(), crate::server_playlists::ServerError> {
        self.server.delete_playlist(id)
    }
    fn account(&self) -> String {
        self.server.account()
    }
    fn songs_later(&self) -> bool {
        self.server.songs_later()
    }
    fn listed_remote(
        &self,
        entry: &crate::server_playlists::Listed,
    ) -> Option<crate::server_playlists::Remote> {
        self.server.listed_remote(entry)
    }
    fn paused(&self) -> bool {
        self.server.paused()
    }
}

impl SyncedServer for AccountPlaylists {
    fn signed_in(&self) -> bool {
        crate::web_sign_in::account(&self.plugin).can().playlists
    }
    fn name(&self) -> String {
        self.name.clone()
    }
    fn covers_later(&self) -> bool {
        true
    }
}

/// Ask a plugin one of its catalogue functions from a thread beside the plugin thread (a
/// playlist sync), in the line of background calls.
fn plugin_call(
    tx: Sender<PluginEvent>,
    first: Option<Sender<PluginEvent>>,
    plugin: String,
) -> crate::plugin_playlists::Call {
    Arc::new(move |function: &str, args: Vec<serde_json::Value>| {
        let (reply, answer) = crossbeam_channel::bounded(1);
        // The listener's read (a playlist opened or played) goes in the listener's line.
        let (line, why) = match &first {
            Some(first) => (first, crate::plugin_calls::Why::Listener),
            None => (&tx, crate::plugin_calls::Why::Ahead),
        };
        line.send(PluginEvent::Catalogue {
            plugin: plugin.clone(),
            function: function.into(),
            args,
            reply,
            why,
            asked_at: std::time::Instant::now(),
        })
        .map_err(|_| "Plugins are not running".to_string())?;
        answer
            .recv_timeout(CATALOGUE_WAIT)
            .map_err(|_| "The music source did not answer in time".to_string())?
    })
}

type MakeServer = Box<dyn FnOnce() -> Box<dyn SyncedServer> + Send>;

// ---- Full syncs of account playlists: one at a time, tried again later ------------------------

/// Sources whose full playlist sync is under way.
static FULL_SYNCS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Sources with a later try of a full sync set (one at a time).
static SYNC_TRIES: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Sources whose next full sync is the listener's own (`PluginHost::sync_playlists_now`).
static SYNC_ASKED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Sources whose full sync at the app's start was set (once a run).
static START_SYNCS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// The wait after a start before its full sync (after Home and the first page).
#[cfg(not(test))]
const ACCOUNT_SYNC_AFTER_START: Duration = Duration::from_secs(20);
#[cfg(test)]
const ACCOUNT_SYNC_AFTER_START: Duration = Duration::from_millis(200);

/// A full sync under way, until dropped.
struct Running(String);

impl Drop for Running {
    fn drop(&mut self) {
        FULL_SYNCS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

/// Whether a full sync of `plugin`'s playlists is under way.
pub fn playlists_syncing(plugin: &str) -> bool {
    FULL_SYNCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(plugin)
}

/// Try a failed full sync of `plugin`'s account playlists once more after `wait`: one try at a
/// time, none after a sign-out.
fn try_sync_again(library: &Library, tx: &Sender<PluginEvent>, plugin: &str, wait: Duration) {
    if !SYNC_TRIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(plugin.to_string())
    {
        return;
    }
    let (library, tx, plugin) = (library.clone(), tx.clone(), plugin.to_string());
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        SYNC_TRIES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&plugin);
        if crate::web_sign_in::account(&plugin).can().playlists
            && !crate::server_playlists::is_signing_out(&library, &plugin)
        {
            let _ = tx.send(PluginEvent::SourcePlaylists {
                plugin,
                only_edited: false,
            });
        } else {
            crate::account_sync::tried(&library, &plugin);
        }
    });
}

// ---- Account playlists whose songs wait ---------------------------------------------------------

/// The gap between two background reads of a source's playlists.
#[cfg(not(test))]
const READ_GAP: Duration = Duration::from_secs(5);
#[cfg(test)]
const READ_GAP: Duration = Duration::from_millis(50);
/// After a pass where some could not be read: the wait before the next (at most three passes).
#[cfg(not(test))]
const READ_AGAIN: Duration = Duration::from_secs(60);
#[cfg(test)]
const READ_AGAIN: Duration = Duration::from_millis(300);
/// How long the listener's read waits for its playlist.
const READ_WAIT: Duration = Duration::from_secs(60);

/// What the readers share: the sources with a reader, the playlists the listener asked for
/// (source, server id), the one being read, and the listener's reads that failed (with why).
#[derive(Default)]
struct Reading {
    running: BTreeSet<String>,
    asked: Vec<(String, String)>,
    now: Option<(String, String)>,
    failed: HashMap<(String, String), String>,
    done: u64,
}

static READING: std::sync::LazyLock<(Mutex<Reading>, std::sync::Condvar)> =
    std::sync::LazyLock::new(Default::default);

fn reading() -> std::sync::MutexGuard<'static, Reading> {
    READING.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Readers and waiters look again (a sign-out, a listener's ask, a read that ended).
fn wake_readers() {
    READING.1.notify_all();
}

/// Wait at most `wait` for a change (a listener's ask for `plugin`, a sign-out).
fn rest_a_while(plugin: &str, wait: Duration) {
    let state = reading();
    let _ = READING
        .1
        .wait_timeout_while(state, wait, |r| !r.asked.iter().any(|(p, _)| p == plugin));
}

/// The next playlist of `plugin` whose songs wait, not among `skip`.
fn next_waiting(
    library: &Library,
    plugin: &str,
    skip: &std::collections::HashSet<String>,
) -> Option<String> {
    library
        .playlists()
        .ok()?
        .into_iter()
        .filter_map(|p| p.server)
        .find(|s| s.plugin == plugin && s.songs_waiting && !skip.contains(&s.id))
        .map(|s| s.id)
}

/// Read the songs of `plugin`'s account playlists that wait, one at a time beside the plugin
/// thread: the listener's (opened or played) first and at once, in the listener's line; the
/// others in the background line, [`READ_GAP`] apart. Stops at a sign-out, while the source
/// rests (and goes on when the rest ends), and when none waits.
fn read_waiting(
    library: &Library,
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
    tx: &Sender<PluginEvent>,
    first: &Sender<PluginEvent>,
    plugin: String,
) {
    if !reading().running.insert(plugin.clone()) {
        wake_readers();
        return;
    }
    let (library, actions, tx, first) =
        (library.clone(), actions.clone(), tx.clone(), first.clone());
    std::thread::spawn(move || {
        let mut failed: std::collections::HashSet<String> = Default::default();
        let mut passes = 0;
        loop {
            if !crate::web_sign_in::account(&plugin).can().playlists
                || crate::server_playlists::is_signing_out(&library, &plugin)
            {
                break;
            }
            if let Some(rest) = crate::sources::resting(&plugin) {
                rest_a_while(&plugin, Duration::from_secs(rest.retry_after.unwrap_or(1)));
                continue;
            }
            let asked = {
                let mut r = reading();
                let at = r.asked.iter().position(|(p, _)| *p == plugin);
                at.map(|at| r.asked.remove(at).1)
            };
            let (id, listener) = match asked {
                Some(id) => (id, true),
                None => match next_waiting(&library, &plugin, &failed) {
                    Some(id) => (id, false),
                    None if failed.is_empty() || passes >= 2 => break,
                    None => {
                        passes += 1;
                        rest_a_while(&plugin, READ_AGAIN);
                        failed.clear();
                        continue;
                    }
                },
            };
            reading().now = Some((plugin.clone(), id.clone()));
            let call = plugin_call(tx.clone(), listener.then(|| first.clone()), plugin.clone());
            let server = crate::plugin_playlists::PluginPlaylists::new(&plugin, call);
            let result = crate::server_playlists::read_one(&library, &plugin, &server, &id);
            let read_ok = library
                .playlist_by_id(&crate::server_playlists::playlist_id(&plugin, &id))
                .ok()
                .flatten()
                .and_then(|p| p.server)
                .is_some_and(|s| !s.songs_waiting);
            crate::account_sync::note_read(&library, &plugin, read_ok);
            let still = library
                .playlist_by_id(&crate::server_playlists::playlist_id(&plugin, &id))
                .ok()
                .flatten()
                .and_then(|p| p.server)
                .is_some_and(|s| s.songs_waiting);
            {
                let mut r = reading();
                r.now = None;
                r.done += 1;
                if still {
                    failed.insert(id.clone());
                    if listener {
                        let why = match &result {
                            Err(error) => format!("{error:#}"),
                            Ok(_) => crate::sources::rest_line(&plugin)
                                .map(|rest| rest.message)
                                .unwrap_or_else(|| {
                                    "Its songs could not be read now. Try again in a moment.".into()
                                }),
                        };
                        r.failed.insert((plugin.clone(), id.clone()), why);
                    }
                }
            }
            wake_readers();
            if let Ok(mut report) = result {
                let told = actions.clone();
                crate::cover_line::add(
                    &library,
                    std::mem::take(&mut report.covers),
                    listener,
                    Arc::new(move || told(HostAction::LibraryChanged)),
                );
                if report.changed() {
                    actions(HostAction::LibraryChanged);
                }
            }
            if !listener {
                rest_a_while(&plugin, READ_GAP);
            }
        }
        reading().running.remove(&plugin);
        wake_readers();
    });
}

fn sync_playlists(
    library: &Library,
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
    tx: &Sender<PluginEvent>,
    plugin: String,
    only_edited: bool,
    make: MakeServer,
) {
    if only_edited
        && !PLAYLISTS_WAITING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(plugin.clone())
    {
        return;
    }
    let (library, actions, tx) = (library.clone(), actions.clone(), tx.clone());
    std::thread::spawn(move || {
        // An account's full sync: "under way" until this thread ends, however it ends.
        let _running = (!only_edited).then(|| Running(plugin.clone()));
        if only_edited {
            std::thread::sleep(Duration::from_secs(2));
            PLAYLISTS_WAITING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&plugin);
        }
        let server = make();
        // Signed out meanwhile, or signing out: nothing to send here, nor to tell.
        let gone =
            || !server.signed_in() || crate::server_playlists::is_signing_out(&library, &plugin);
        if gone() {
            return;
        }
        // Asked again (a network back, a later try) with nothing waiting: the server is not
        // asked anything.
        if only_edited && !crate::server_playlists::pending(&library, &plugin).unwrap_or(true) {
            retries_done(&plugin);
            return;
        }
        let name = server.name();
        let notify = |text: String| actions(HostAction::Notify(format!("{name}: {text}.")));
        let result = crate::server_playlists::sync(&library, &plugin, server.as_ref(), only_edited);
        // A full sync's end, for the facts and the account's status (no names, no ids); an
        // account's that failed is tried again once, later.
        if !only_edited {
            let ended = result
                .as_ref()
                .map(|r| (r.listed, r.added, r.songs_waiting))
                .map_err(|e| format!("{e:#}"));
            if server.songs_later() {
                // An account always lists its own "Liked music": none listed is a failure.
                let ended = match ended {
                    Ok((0, _, _)) => {
                        crate::logfile::warn(
                            "An account playlist sync listed no playlists: it is tried again later",
                        );
                        Err("The service listed no playlists".to_string())
                    }
                    other => other,
                };
                let rest = crate::sources::resting(&plugin).and_then(|r| r.retry_after);
                let now = chrono::Utc::now().timestamp();
                match crate::account_sync::note_end(&library, &plugin, &ended, rest, now) {
                    Some(wait) => try_sync_again(&library, &tx, &plugin, wait),
                    None => crate::account_sync::tried(&library, &plugin),
                }
            } else {
                crate::plugin_calls::note_sync(&ended);
            }
        }
        match result {
            Ok(mut report) => {
                for note in &report.notes {
                    notify(note.clone());
                }
                if report.waiting {
                    // Told at the first try that found no server, not at each try again.
                    if retry_later(&plugin, &tx) {
                        for wait in &report.waits {
                            notify(wait.clone());
                        }
                    }
                } else {
                    retries_done(&plugin);
                }
                if report.changed() {
                    actions(HostAction::LibraryChanged);
                }
                if server.covers_later() {
                    let told = actions.clone();
                    crate::cover_line::add(
                        &library,
                        std::mem::take(&mut report.covers),
                        false,
                        Arc::new(move || told(HostAction::LibraryChanged)),
                    );
                } else if !report.covers.is_empty()
                    && crate::sources::fetch_covers(&library, &report.covers, || {
                        actions(HostAction::LibraryChanged)
                    }) > 0
                {
                    actions(HostAction::LibraryChanged);
                }
                // Playlists whose songs wait: read one at a time, beside.
                if report.songs_waiting > 0 {
                    let _ = tx.send(PluginEvent::ReadPlaylists(plugin.clone()));
                }
            }
            Err(error) => {
                crate::logfile::warn(format!("Server playlists could not sync: {error:#}"));
                if gone() {
                    return;
                }
                if crate::server_playlists::pending(&library, &plugin).unwrap_or(false)
                    && retry_later(&plugin, &tx)
                    && only_edited
                {
                    notify(format!(
                        "your playlist changes wait for the server: {error:#}"
                    ));
                }
            }
        }
    });
}

/// The turned-on plugin with this id, if it is a music source.
fn source_plugin<'a>(loaded: &'a mut [Loaded], id: &str) -> Option<&'a mut Loaded> {
    loaded
        .iter_mut()
        .find(|p| p.info.manifest.id == id && p.info.enabled && p.info.source.is_some())
}

/// Read a source plugin's description and whether it is signed in.
fn refresh_source(plugin: &mut Loaded, library: &Library) {
    plugin.info.lyrics = defines(plugin, "lyrics", Some(1));
    plugin.info.translates = defines(plugin, "translate", Some(2));
    // Needle fetches the links a source gives it, so being one needs the network permission:
    // otherwise a plugin could send library data out inside a link.
    if !plugin.info.enabled
        || !(plugin.native.is_some() || defines(plugin, "source", None))
        || !plugin
            .info
            .manifest
            .permissions
            .contains(&Permission::Network)
    {
        plugin.info.source = None;
        return;
    }
    let previous = plugin.info.source.take().unwrap_or_default();
    let about = call_source(plugin, "source", vec![]).ok();
    let about = about
        .and_then(|d| serde_json::to_value(&d).ok())
        .unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let fields = about["fields"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|f| f["id"].is_string())
                .map(|f| SourceField {
                    id: text(&f["id"]),
                    label: Some(text(&f["label"]))
                        .filter(|l| !l.is_empty())
                        .unwrap_or_else(|| text(&f["id"])),
                    placeholder: text(&f["placeholder"]),
                    secret: f["secret"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();
    let signed_in = call_source(plugin, "signed_in", vec![])
        .ok()
        .and_then(|d| d.as_bool().ok())
        .unwrap_or(false);
    let stored: HashMap<String, serde_json::Value> = library
        .get_json(&format!("plugin:{}", plugin.info.manifest.id))
        .ok()
        .flatten()
        .unwrap_or_default();
    let switches = about["switches"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|s| s["id"].is_string())
                .map(|s| {
                    let id = text(&s["id"]);
                    SourceSwitch {
                        on: stored.get(&id).and_then(|v| v.as_bool()).unwrap_or(false),
                        label: Some(text(&s["label"]))
                            .filter(|l| !l.is_empty())
                            .unwrap_or_else(|| id.clone()),
                        detail: text(&s["detail"]),
                        id,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let (songs, synced_at) = crate::sources::status(library, &plugin.info.manifest.id);
    plugin.info.source = Some(SourceInfo {
        name: Some(text(&about["name"]))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| plugin.info.manifest.name.clone()),
        fields,
        switches,
        signed_in,
        songs,
        synced_at,
        address: text(&about["address"]),
        ..previous
    });
}

/// Where a plugin's songs are from, for the apps' source marks: catalogue sources and music
/// servers (a plugin turned off keeps what it was last seen as).
fn item_source(plugin: &Loaded) -> Option<crate::catalogue::ItemSource> {
    use crate::catalogue::{ItemSource, SourceKind};
    let kind = if plugin.info.catalogue.is_some() {
        SourceKind::Catalogue
    } else if plugin.info.source.is_some() || plugin.info.builtin {
        SourceKind::Server
    } else {
        return None;
    };
    Some(ItemSource {
        id: plugin.info.manifest.id.clone(),
        name: plugin
            .info
            .catalogue
            .as_ref()
            .map(|c| c.name.clone())
            .or_else(|| plugin.info.source.as_ref().map(|s| s.name.clone()))
            .unwrap_or_else(|| plugin.info.manifest.name.clone()),
        mark: plugin.info.manifest.mark.clone(),
        kind,
    })
}

/// Read whether a plugin is a catalogue source (it defines `catalogue()` and may use the
/// network, as a music source must), and what it can do.
fn refresh_catalogue(plugin: &mut Loaded, library: &Library) {
    plugin.info.catalogue = None;
    if !plugin.info.enabled
        || plugin.native.is_some()
        || !plugin
            .info
            .manifest
            .permissions
            .contains(&Permission::Network)
        || !defines(plugin, "catalogue", Some(0))
    {
        return;
    }
    let id = plugin.info.manifest.id.clone();
    // The site it may sign in to changed (an update, or its record and plugin.toml no longer
    // agree): its account goes before it is asked anything (see `crate::web_sign_in`).
    let site = crate::web_sign_in::permitted(&plugin.info.manifest, &plugin.info.folder);
    if let Some(old) = crate::web_sign_in::site_changed(library, &id, site.as_deref()) {
        sign_out_for_site(plugin, library, &old, site.as_deref());
    }
    let about = call_source(plugin, "catalogue", vec![])
        .ok()
        .and_then(|d| serde_json::to_value(&d).ok())
        .unwrap_or_default();
    let mut info =
        crate::catalogue::CatalogueInfo::from_value(&id, &plugin.info.manifest.name, &about);
    info.mark = plugin.info.manifest.mark.clone();
    // Its account, and its sign-in on the service's own web page (see `crate::web_sign_in`):
    // only on the site it may sign in to.
    let asked = (info.sign_in == crate::catalogue::SignIn::WebPage)
        .then(|| crate::web_sign_in::WebSignIn::from_value(&about["web_sign_in"]))
        .flatten();
    let web = asked.as_ref().and_then(|_| {
        crate::web_sign_in::WebSignIn::permitted(&about["web_sign_in"], site.as_deref())
    });
    if let Some(asked) = &asked
        && web.is_none()
    {
        crate::logfile::warn(format!(
            "[plugin {id}] Its web sign-in to {} was refused: it may sign in to {}",
            asked.cookie_site.trim_start_matches("https://"),
            site.as_deref().unwrap_or("no site")
        ));
    }
    // Signed in: the site its account belongs to is kept, to see a change of site later.
    if about["signed_in"].as_bool() == Some(true)
        && let Some(site) = &site
    {
        crate::web_sign_in::note_signed_in(library, &id, site);
    }
    crate::web_sign_in::read(&id, &about, web, site);
    // A source with music videos defines `video(id)` (its list of what it can do may not say).
    info.capabilities.video |= defines(plugin, "video", Some(1));
    // Kept, so its songs stay stream-only while the plugin is off.
    let mut stream_only: BTreeSet<String> = library
        .get_json(STREAM_ONLY_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let changed = if info.stream_only {
        stream_only.insert(id.clone())
    } else {
        stream_only.remove(&id)
    };
    if changed && let Err(error) = library.set_json(STREAM_ONLY_KEY, &stream_only) {
        crate::logfile::warn(format!(
            "Could not save a source's stream-only flag: {error:#}"
        ));
    }
    crate::sources::set_stream_only(&id, info.stream_only);
    plugin.info.catalogue = Some(info);
}

/// A catalogue source's answer to one of its functions, as JSON. Functions it did not say it
/// can do are refused; a function it does not define gives an error, not "nothing".
fn catalogue_answer(
    plugin: &mut Loaded,
    function: &str,
    args: Vec<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let Some(info) = plugin.info.catalogue.clone() else {
        return Err(format!(
            "{} is not a catalogue source",
            plugin.info.manifest.name
        ));
    };
    let Some((_, needs)) = CATALOGUE_FUNCTIONS.iter().find(|(f, _)| *f == function) else {
        return Err(format!("A catalogue source has no function {function}"));
    };
    let can = &info.capabilities;
    let account = crate::web_sign_in::account(&info.id).can();
    let allowed = match *needs {
        "account:history" => account.history,
        "account:like" => account.like,
        "account:playlists" => account.playlists,
        "search" => can.search,
        "album" => can.album,
        "artist" => can.artist,
        "playlist" => can.playlist,
        "home" => can.home,
        "radio" => can.radio,
        "song" => can.song,
        "library" => can.library,
        "video" => can.video,
        _ => true,
    };
    if !allowed {
        return Err(format!("{} cannot do that", info.name));
    }
    if !defines(plugin, function, Some(args.len())) {
        // A notice the plugin does not want is fine.
        if function == "stream_failed" {
            return Ok(serde_json::Value::Null);
        }
        return Err(format!(
            "{} has no {function}() with {} arguments",
            info.name,
            args.len()
        ));
    }
    let args = args
        .into_iter()
        .map(|a| rhai::serde::to_dynamic(a).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let value = call_source(plugin, function, args)?;
    serde_json::to_value(&value).map_err(|e| e.to_string())
}

/// The message a script threw, without the engine's wrapping.
fn plain_error(error: &EvalAltResult) -> String {
    match error {
        EvalAltResult::ErrorRuntime(value, _) => value.to_string(),
        EvalAltResult::ErrorInFunctionCall(_, _, inner, _) => plain_error(inner),
        other => other.to_string(),
    }
}

/// Call a source function: like `call`, but a failure (a wrong password, a server that is
/// down) is returned as its plain message and does not mark the plugin as broken.
fn call_source(plugin: &mut Loaded, name: &str, args: Vec<Dynamic>) -> Result<Dynamic, String> {
    if let Some(native) = &plugin.native {
        return call_native(native, name, &args).inspect_err(|message| {
            crate::logfile::warn(format!(
                "Source {} failed in {name}: {message}",
                plugin.info.manifest.id
            ))
        });
    }
    if let Some(js) = &mut plugin.js {
        if !plugin.info.enabled {
            return Ok(Dynamic::UNIT);
        }
        return call_js(js, name, &args).inspect_err(|message| {
            crate::logfile::warn(format!(
                "Source {} failed in {name}: {message}",
                plugin.info.manifest.id
            ))
        });
    }
    let Some(ast) = &plugin.ast else {
        return Ok(Dynamic::UNIT);
    };
    if !plugin.info.enabled
        || !ast
            .iter_functions()
            .any(|f| f.name == name && f.params.len() == args.len())
    {
        return Ok(Dynamic::UNIT);
    }
    plugin
        .engine
        .call_fn::<Dynamic>(&mut plugin.scope, ast, name, args)
        .map_err(|error| {
            let message = plain_error(&error);
            crate::logfile::warn(format!(
                "Source {} failed in {name}: {message}",
                plugin.info.manifest.id
            ));
            message
        })
}

/// A built-in source's answer to what a source plugin's script is asked.
fn call_native(
    source: &crate::subsonic::Subsonic,
    name: &str,
    args: &[Dynamic],
) -> Result<Dynamic, String> {
    let text = |i: usize| args.get(i).map(|a| a.to_string()).unwrap_or_default();
    let number = |i: usize| args.get(i).and_then(|a| a.as_int().ok()).unwrap_or(0);
    let value = |v: serde_json::Value| rhai::serde::to_dynamic(v).map_err(|e| e.to_string());
    let songs = |list: Vec<serde_json::Value>| value(serde_json::Value::Array(list));
    match name {
        "source" => value(source.about()),
        "signed_in" => Ok(source.signed_in().into()),
        "sign_in" => {
            let fields = args
                .first()
                .and_then(|a| a.read_lock::<Map>().map(|m| m.clone()))
                .unwrap_or_default()
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            source.sign_in(&fields).map(|()| Dynamic::UNIT)
        }
        "sign_out" => {
            source.sign_out();
            Ok(Dynamic::UNIT)
        }
        "songs" => source.songs(number(0)).and_then(songs),
        "search" => source.search(&text(0)).and_then(songs),
        "stream" => source.stream(&text(0)).map(Dynamic::from),
        "playing" => source.playing(&text(0)).map(|()| Dynamic::UNIT),
        "played" => source.played(&text(0), number(1)).map(|()| Dynamic::UNIT),
        "rate" => source.rate(&text(0), number(1)).map(|()| Dynamic::UNIT),
        "song_lyrics" => Ok(match source.lyrics(&text(0)) {
            Some(crate::subsonic::Lyrics::Timed(text)) => {
                Map::from_iter([("synced".into(), text.into())]).into()
            }
            Some(crate::subsonic::Lyrics::Plain(text)) => {
                Map::from_iter([("plain".into(), text.into())]).into()
            }
            None => Dynamic::UNIT,
        }),
        _ => Ok(Dynamic::UNIT),
    }
}

/// Call `name` if the plugin defines it; failures are recorded on the plugin, not raised.
fn call(plugin: &mut Loaded, name: &str, args: Vec<Dynamic>) -> Result<Dynamic, String> {
    if let Some(js) = &mut plugin.js {
        if !plugin.info.enabled {
            return Ok(Dynamic::UNIT);
        }
        return call_js(js, name, &args).inspect_err(|message| {
            crate::logfile::warn(format!(
                "Plugin {} failed in {name}: {message}",
                plugin.info.manifest.id
            ));
            plugin.info.error = Some(format!("{name}: {message}"));
        });
    }
    let Some(ast) = &plugin.ast else {
        return Ok(Dynamic::UNIT);
    };
    if !plugin.info.enabled
        || !ast
            .iter_functions()
            .any(|f| f.name == name && f.params.len() == args.len())
    {
        return Ok(Dynamic::UNIT);
    }
    match plugin
        .engine
        .call_fn::<Dynamic>(&mut plugin.scope, ast, name, args)
    {
        Ok(value) => Ok(value),
        Err(error) => {
            let message = error.to_string();
            crate::logfile::warn(format!(
                "Plugin {} failed in {name}: {message}",
                plugin.info.manifest.id
            ));
            plugin.info.error = Some(format!("{name}: {message}"));
            Err(message)
        }
    }
}

/// Navidrome / Subsonic, built in: always on, so its sign-in shows with the music servers.
fn built_in_subsonic(library: &Library) -> Loaded {
    Loaded {
        info: PluginInfo {
            manifest: Manifest {
                id: crate::subsonic::ID.into(),
                name: crate::subsonic::NAME.into(),
                version: env!("CARGO_PKG_VERSION").into(),
                description: crate::subsonic::DESCRIPTION.into(),
                author: "nnx".into(),
                entry: String::new(),
                permissions: [Permission::Network].into(),
                opens: vec![],
                heavy: false,
                mark: None,
                web_sign_in: None,
            },
            folder: PathBuf::new(),
            enabled: true,
            error: None,
            commands: vec![],
            effects: vec![],
            source: None,
            lyrics: false,
            translates: false,
            update: None,
            official: true,
            verified: true,
            builtin: true,
            catalogue: None,
        },
        engine: Engine::new_raw(),
        ast: None,
        js: None,
        scope: Scope::new(),
        effects: vec![],
        native: Some(crate::subsonic::Subsonic::new(library.clone())),
    }
}

/// Once: say that a Navidrome / Subsonic plugin someone changed or made is no longer used.
/// The one Needle installed, unchanged, goes quietly: Needle does the same itself now.
fn tell_plugin_replaced(
    library: &Library,
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
    dir: &Path,
) {
    const TOLD: &str = "subsonic_plugin_replaced";
    let unchanged = dir.file_name() == Some(std::ffi::OsStr::new(crate::subsonic::ID))
        && read_record(dir).is_none_or(|record| {
            // Records from before they listed files: the plugin had these two.
            let mut files: Vec<&str> = record.files.iter().map(String::as_str).collect();
            if files.is_empty() {
                files = vec!["plugin.toml", "main.rhai"];
            }
            fingerprint_files(dir, &files) == record.hash
        });
    if unchanged || library.get_json::<bool>(TOLD).ok().flatten() == Some(true) {
        return;
    }
    let _ = library.set_json(TOLD, &true);
    actions(HostAction::Notify(format!(
        "Navidrome / Subsonic is built into Needle now, so your plugin in {} is no longer used.",
        dir.display()
    )));
}

/// Find, read, and (for enabled plugins) start every plugin folder.
fn load_all(
    library: &Library,
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
    now_playing: &Arc<Mutex<Option<Track>>>,
) -> Vec<Loaded> {
    let folder = library.directory.join("plugins");
    let _ = std::fs::create_dir_all(&folder);
    update_examples(&folder);
    let enabled: BTreeSet<String> = library
        .get_json(ENABLED_KEY)
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.join("plugin.toml").is_file())
                .collect()
        })
        .unwrap_or_default();
    folders.sort();
    // The sources built into Needle come first, and take their ids: a plugin folder with the
    // same id (the Navidrome / Subsonic plugin they replace) is left on disk, unused, so an
    // earlier version of Needle still finds it.
    let mut loaded = vec![built_in_subsonic(library)];
    let mut seen: BTreeSet<String> = loaded.iter().map(|l| l.info.manifest.id.clone()).collect();
    for dir in folders {
        let manifest = match read_manifest(&dir) {
            Ok(m) => m,
            Err(error) => {
                let name = dir
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                loaded.push(Loaded {
                    info: PluginInfo {
                        manifest: Manifest {
                            id: name.clone(),
                            name,
                            version: String::new(),
                            description: String::new(),
                            author: String::new(),
                            entry: default_entry(),
                            permissions: BTreeSet::new(),
                            opens: vec![],
                            heavy: false,
                            mark: None,
                            web_sign_in: None,
                        },
                        folder: dir,
                        enabled: false,
                        error: Some(format!("{error:#}")),
                        commands: vec![],
                        effects: vec![],
                        source: None,
                        lyrics: false,
                        translates: false,
                        update: None,
                        official: false,
                        verified: false,
                        builtin: false,
                        catalogue: None,
                    },
                    engine: Engine::new_raw(),
                    ast: None,
                    js: None,
                    scope: Scope::new(),
                    effects: vec![],
                    native: None,
                });
                continue;
            }
        };
        if !seen.insert(manifest.id.clone()) {
            if manifest.id == crate::subsonic::ID {
                tell_plugin_replaced(library, actions, &dir);
            }
            continue;
        }
        let is_enabled = enabled.contains(&manifest.id);
        let javascript = is_javascript(&manifest);
        let api = Arc::new(HostApi::new(
            &manifest,
            &dir,
            library.clone(),
            actions.clone(),
            now_playing.clone(),
            javascript,
        ));
        let engine = if javascript {
            Engine::new_raw()
        } else {
            engine_for(api.clone())
        };
        let mut plugin = Loaded {
            info: PluginInfo {
                manifest: manifest.clone(),
                folder: dir.clone(),
                enabled: is_enabled,
                error: None,
                commands: vec![],
                effects: vec![],
                source: None,
                lyrics: false,
                translates: false,
                update: bundled_update(&dir, &manifest.id),
                official: is_official(&dir, &manifest.id),
                verified: plugin_verified(&dir, &manifest.id),
                builtin: false,
                catalogue: None,
            },
            engine,
            ast: None,
            js: None,
            scope: Scope::new(),
            effects: vec![],
            native: None,
        };
        // A plugin that only brings themes (a `themes` folder) needs no script.
        if !dir.join(&manifest.entry).exists() && dir.join("themes").is_dir() {
            loaded.push(plugin);
            continue;
        }
        let source =
            std::fs::read_to_string(dir.join(&manifest.entry)).context("Cannot read the script");
        let compiled = if javascript {
            // Nothing runs before the plugin is turned on: its script starts then.
            source.map(|source| {
                plugin.js = Some(JsPlugin::new(api.clone(), &manifest.entry, source));
            })
        } else {
            source
                .and_then(|source| {
                    plugin
                        .engine
                        .compile(&source)
                        .map_err(|e| anyhow::anyhow!("{e}"))
                })
                .map(|ast| {
                    // A catalogue source's requests all count against its budget.
                    if ast.iter_functions().any(|f| f.name == "catalogue") {
                        api.budget_all
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    plugin.ast = Some(ast);
                })
        };
        match compiled {
            Ok(()) => {
                if is_enabled {
                    if let Some(ast) = &plugin.ast
                        && let Err(error) = plugin.engine.run_ast_with_scope(&mut plugin.scope, ast)
                    {
                        plugin.info.error = Some(error.to_string());
                    }
                    if let Some(js) = &mut plugin.js
                        && let Err(error) = js.start()
                    {
                        plugin.info.error = Some(error);
                    }
                    let _ = call(&mut plugin, "on_load", vec![]);
                    if let Ok(list) = call(&mut plugin, "commands", vec![]) {
                        plugin.info.commands = commands_from(&manifest.id, list);
                    }
                    if let Ok(list) = call(&mut plugin, "effects", vec![])
                        && !list.is_unit()
                    {
                        let effects = serde_json::to_value(&list)
                            .map_err(anyhow::Error::from)
                            .and_then(|value| {
                                crate::effects::load(&manifest.id, &manifest.name, &dir, value)
                            });
                        match effects {
                            Ok(effects) => {
                                plugin.info.effects =
                                    effects.iter().map(|e| e.name.clone()).collect();
                                plugin.effects = effects.into_iter().map(Arc::new).collect();
                            }
                            Err(error) => {
                                plugin.info.error = Some(format!("effects: {error:#}"));
                            }
                        }
                    }
                }
            }
            Err(error) => plugin.info.error = Some(format!("{error:#}")),
        }
        loaded.push(plugin);
    }
    loaded
}

/// Whether a plugin's script is JavaScript.
fn is_javascript(manifest: &Manifest) -> bool {
    Path::new(&manifest.entry)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("js") || e.eq_ignore_ascii_case("mjs"))
}

/// Whether the plugin defines `name` (with `params` parameters, for Rhai; JavaScript does not
/// count them).
fn defines(plugin: &mut Loaded, name: &str, params: Option<usize>) -> bool {
    if let Some(js) = &mut plugin.js {
        return plugin.info.enabled && js.defines(name);
    }
    plugin.ast.as_ref().is_some_and(|ast| {
        ast.iter_functions()
            .any(|f| f.name == name && params.is_none_or(|n| f.params.len() == n))
    })
}

/// Call a JavaScript plugin's function with Rhai's values (as JSON both ways).
fn call_js(js: &mut JsPlugin, name: &str, args: &[Dynamic]) -> Result<Dynamic, String> {
    let args: Vec<serde_json::Value> = args
        .iter()
        .map(|a| serde_json::to_value(a).unwrap_or(serde_json::Value::Null))
        .collect();
    let value = js.call(name, &args)?;
    rhai::serde::to_dynamic(value).map_err(|e| e.to_string())
}

/// A check of the plugins' links for updates is under way.
static CHECKING_LINKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Once a day: look at the links plugins came from for newer versions, beside the plugin
/// thread. Updates that may do nothing more are installed (and the plugins load again);
/// ones that may do more wait for the listener (see `plugin_link::waiting_updates`).
fn check_links(
    library: &Library,
    tx: &Sender<PluginEvent>,
    actions: &Arc<dyn Fn(HostAction) + Send + Sync>,
) {
    use std::sync::atomic::Ordering;
    let folder = library.directory.join("plugins");
    let now = chrono::Utc::now().timestamp();
    if !crate::plugin_link::due(&folder, now) || CHECKING_LINKS.swap(true, Ordering::SeqCst) {
        return;
    }
    let (tx, actions) = (tx.clone(), actions.clone());
    std::thread::spawn(move || {
        let updates = crate::plugin_link::check_updates(&folder, false, now);
        for (name, version) in &updates.applied {
            actions(HostAction::Notify(format!("Updated {name} to {version}.")));
        }
        for offer in &updates.waiting {
            actions(HostAction::Notify(format!(
                "{} {} asks to do more than before. Open Settings › Plugins to look.",
                offer.name, offer.version
            )));
        }
        for (id, error) in &updates.failed {
            crate::logfile::warn(format!(
                "Could not check the plugin {id} for updates: {error}"
            ));
        }
        if !updates.applied.is_empty() {
            let _ = tx.send(PluginEvent::Reload);
        }
        CHECKING_LINKS.store(false, Ordering::SeqCst);
    });
}

/// Let the JavaScript contexts that rested for ten minutes go.
fn rest_contexts(loaded: &mut [Loaded]) {
    let now = std::time::Instant::now();
    for plugin in loaded {
        if let Some(js) = &mut plugin.js
            && js.rest(now)
        {
            crate::logfile::info(format!(
                "Plugin {} rested; its JavaScript stopped until it is needed",
                plugin.info.manifest.id
            ));
        }
    }
}

pub fn read_manifest(dir: &Path) -> Result<Manifest> {
    let text =
        std::fs::read_to_string(dir.join("plugin.toml")).context("Cannot read plugin.toml")?;
    let manifest: Manifest = toml::from_str(&text).context("plugin.toml is not valid")?;
    if manifest.id.is_empty()
        || !manifest
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("The plugin id must use only letters, digits, - and _");
    }
    if manifest.entry.contains("..") || Path::new(&manifest.entry).is_absolute() {
        bail!("The entry script must be inside the plugin folder");
    }
    let mut manifest = manifest;
    if let Some(mark) = &manifest.mark
        && let Err(why) = crate::catalogue::valid_mark(mark)
    {
        crate::logfile::warn(format!(
            "Plugin {}: its mark is left out: {why}",
            manifest.id
        ));
        manifest.mark = None;
    }
    Ok(manifest)
}

fn commands_from(plugin: &str, value: Dynamic) -> Vec<Command> {
    let Some(list) = value.try_cast::<Array>() else {
        return vec![];
    };
    list.into_iter()
        .filter_map(|item| {
            let map = item.try_cast::<Map>()?;
            let text = |k: &str| map.get(k).and_then(|v| v.clone().into_string().ok());
            Some(Command {
                plugin: plugin.into(),
                id: text("id")?,
                title: text("title")?,
                for_tracks: text("scope").as_deref() != Some("global"),
            })
        })
        .take(32)
        .collect()
}

fn track_map(track: &Track) -> Map {
    let mut map = Map::new();
    map.insert("id".into(), track.id.clone().into());
    map.insert("title".into(), track.title.clone().into());
    map.insert("artist".into(), track.artist.clone().into());
    map.insert("album".into(), track.album.clone().into());
    map.insert("album_artist".into(), track.album_artist.clone().into());
    map.insert("genre".into(), track.genre.clone().into());
    map.insert("year".into(), track.year.into());
    map.insert("duration".into(), track.duration.into());
    map.insert("rating".into(), track.rating.into());
    map.insert("play_count".into(), track.play_count.into());
    map.insert("format".into(), track.format.clone().into());
    map.insert(
        "path".into(),
        track.path.trim_start_matches("\\\\?\\").to_string().into(),
    );
    if let Some((source, id)) = track.source() {
        map.insert("source".into(), source.to_string().into());
        map.insert("source_id".into(), id.into());
    }
    map
}
fn listen_map(listen: &Listen) -> Map {
    let mut map = Map::new();
    map.insert("track_id".into(), listen.track_id.clone().into());
    map.insert("title".into(), listen.title.clone().into());
    map.insert("artist".into(), listen.artist.clone().into());
    map.insert("album".into(), listen.album.clone().into());
    map.insert("started_at".into(), listen.started_at.into());
    map.insert("seconds".into(), listen.listened_seconds.into());
    map.insert("qualified".into(), listen.qualified.into());
    map
}

type Fail = Box<EvalAltResult>;
fn fail(message: impl Into<String>) -> Fail {
    message.into().into()
}
fn ids(array: Array) -> Vec<String> {
    array
        .into_iter()
        .filter_map(|v| v.into_string().ok())
        .collect()
}

/// An engine with safety limits and the host functions this plugin's permissions allow.
/// Functions outside its permissions exist but fail with a clear message. The functions
/// themselves (and their checks) are [`HostApi`]'s, shared with JavaScript plugins.
fn engine_for(api: Arc<HostApi>) -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(2_000_000);
    engine.set_max_call_levels(48);
    engine.set_max_expr_depths(64, 32);
    engine.set_max_string_size(1 << 20);
    // Sizes count everything inside a value: a page of songs from a server, each with a few
    // dozen fields, is one value.
    engine.set_max_array_size(50_000);
    engine.set_max_map_size(200_000);
    engine.disable_symbol("eval");
    let json = |value: serde_json::Value| -> Result<Dynamic, Fail> {
        rhai::serde::to_dynamic(value).map_err(|e| fail(e.to_string()))
    };
    let optional = |value: Option<serde_json::Value>| -> Result<Dynamic, Fail> {
        match value {
            Some(value) => rhai::serde::to_dynamic(value).map_err(|e| fail(e.to_string())),
            None => Ok(Dynamic::UNIT),
        }
    };
    let text_or_unit = |value: Option<String>| -> Dynamic {
        match value {
            Some(text) => text.into(),
            None => Dynamic::UNIT,
        }
    };

    {
        let api = api.clone();
        engine.register_fn("notify", move |text: &str| api.notify(text));
    }
    {
        let api = api.clone();
        engine.register_fn("log", move |text: &str| api.log(text));
    }
    engine.register_fn("now", || chrono::Utc::now().timestamp());
    {
        let api = api.clone();
        engine.register_fn("now_playing", move || -> Dynamic {
            match api.now_playing() {
                Some(track) => track_map(&track).into(),
                None => Dynamic::UNIT,
            }
        });
    }
    // Library
    {
        let api = api.clone();
        engine.register_fn("library_search", move |rule: &str| -> Result<Array, Fail> {
            let tracks = api.library_search(rule).map_err(fail)?;
            Ok(tracks.iter().map(|t| Dynamic::from(track_map(t))).collect())
        });
    }
    {
        let api = api.clone();
        engine.register_fn("recent_listens", move |count: i64| -> Result<Array, Fail> {
            let listens = api.recent_listens(count).map_err(fail)?;
            Ok(listens
                .iter()
                .map(|l| Dynamic::from(listen_map(l)))
                .collect())
        });
    }
    {
        let api = api.clone();
        engine.register_fn(
            "set_rating",
            move |track: &str, stars: i64| -> Result<(), Fail> {
                api.set_rating(track, stars).map_err(fail)
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn(
            "save_playlist",
            move |name: &str, tracks: Array| -> Result<(), Fail> {
                api.save_playlist(name, ids(tracks)).map_err(fail)
            },
        );
    }
    // Playback
    for (function, make) in [
        ("play", HostAction::Play as fn(Vec<String>) -> HostAction),
        ("enqueue", HostAction::Enqueue),
        ("play_next", HostAction::PlayNext),
    ] {
        let api = api.clone();
        engine.register_fn(function, move |tracks: Array| -> Result<(), Fail> {
            api.playback(make(ids(tracks))).map_err(fail)
        });
    }
    for (function, action) in [
        ("toggle_playback", HostAction::Toggle),
        ("next_track", HostAction::Next),
        ("previous_track", HostAction::Previous),
    ] {
        let api = api.clone();
        engine.register_fn(function, move || -> Result<(), Fail> {
            api.playback(action.clone()).map_err(fail)
        });
    }
    // Sound effects
    {
        let api = api.clone();
        engine.register_fn(
            "set_effect",
            move |effect: &str, param: &str, value: f64| -> Result<(), Fail> {
                api.set_effect(effect, param, value).map_err(fail)
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn(
            "effect_on",
            move |effect: &str, on: bool| -> Result<(), Fail> {
                api.effect_on(effect, on).map_err(fail)
            },
        );
    }
    // Network
    {
        let api = api.clone();
        engine.register_fn("http_get", move |url: &str| -> Result<String, Fail> {
            api.http_get(url).map_err(fail)
        });
    }
    {
        let api = api.clone();
        engine.register_fn(
            "http_post_json",
            move |url: &str, body: Dynamic| -> Result<String, Fail> {
                let json = serde_json::to_string(&body).map_err(|e| fail(e.to_string()))?;
                api.http_post_json(url, json).map_err(fail)
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn(
            "http_request",
            move |request: Map| -> Result<Dynamic, Fail> {
                let request = serde_json::to_value(Dynamic::from(request))
                    .map_err(|e| fail(e.to_string()))?;
                json(api.http_request(&request).map_err(fail)?)
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn(
            "http_requests",
            move |requests: Array| -> Result<Dynamic, Fail> {
                let requests = serde_json::to_value(Dynamic::from(requests))
                    .map_err(|e| fail(e.to_string()))?;
                json(api.http_requests(&requests).map_err(fail)?)
            },
        );
    }
    // Asking the person: type something, or choose a file.
    {
        let api = api.clone();
        engine.register_fn(
            "ask_text",
            move |title: &str, prompt: &str| -> Result<Dynamic, Fail> {
                Ok(text_or_unit(api.ask_text(title, prompt, "").map_err(fail)?))
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn(
            "ask_text",
            move |title: &str, prompt: &str, default: &str| -> Result<Dynamic, Fail> {
                Ok(text_or_unit(
                    api.ask_text(title, prompt, default).map_err(fail)?,
                ))
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn(
            "pick_file",
            move |title: &str, extensions: Array| -> Result<Dynamic, Fail> {
                optional(api.pick_file(title, ids(extensions)).map_err(fail)?)
            },
        );
    }
    // Helpers for talking to servers (a source's sign-in, for example).
    engine.register_fn("md5", crate::plugin_api::md5_text);
    engine.register_fn("sha1", crate::plugin_api::sha1_text);
    {
        let api = api.clone();
        engine.register_fn("answers_changed", move || api.answers_changed());
    }
    // Whether Low data mode is on now (a source then picks no large formats).
    engine.register_fn("low_data", crate::video_quality::low_data);
    engine.register_fn("random_text", crate::plugin_api::random_text);
    engine.register_fn("url_encode", crate::plugin_api::url_encode);
    // Whether lyrics a service found are for the song asked (see `crate::lyrics_match`).
    engine.register_fn("same_title", |a: &str, b: &str| {
        crate::lyrics_match::same_title(a, b)
    });
    engine.register_fn("same_artist", |a: &str, b: &str| {
        crate::lyrics_match::same_artist(a, b)
    });
    // Secrets (a password), kept in Windows' Credential Manager under the plugin's name.
    {
        let api = api.clone();
        engine.register_fn("secret", move |key: &str| -> Result<Dynamic, Fail> {
            Ok(text_or_unit(api.secret(key).map_err(fail)?))
        });
    }
    {
        let api = api.clone();
        engine.register_fn(
            "set_secret",
            move |key: &str, value: &str| -> Result<(), Fail> {
                api.set_secret(key, value).map_err(fail)
            },
        );
    }
    {
        let api = api.clone();
        engine.register_fn("delete_secret", move |key: &str| -> Result<(), Fail> {
            api.delete_secret(key).map_err(fail)
        });
    }
    engine.register_fn("parse_json", |text: &str| -> Result<Dynamic, Fail> {
        serde_json::from_str::<Dynamic>(text).map_err(|e| fail(format!("Not JSON: {e}")))
    });
    // Files, confined to the plugin folder
    {
        let api = api.clone();
        engine.register_fn("read_file", move |name: &str| -> Result<String, Fail> {
            api.read_file(name).map_err(fail)
        });
    }
    {
        let api = api.clone();
        engine.register_fn(
            "write_file",
            move |name: &str, text: &str| -> Result<(), Fail> {
                api.write_file(name, text).map_err(fail)
            },
        );
    }
    // Per-plugin settings, stored in the library
    {
        let api = api.clone();
        engine.register_fn("setting", move |key: &str| -> Dynamic {
            api.setting(key)
                .and_then(|v| serde_json::from_value::<Dynamic>(v).ok())
                .unwrap_or(Dynamic::UNIT)
        });
    }
    {
        let api = api.clone();
        engine.register_fn(
            "set_setting",
            move |key: &str, value: Dynamic| -> Result<(), Fail> {
                let value = serde_json::to_value(&value).map_err(|e| fail(e.to_string()))?;
                api.set_setting(key, value).map_err(fail)
            },
        );
    }
    // A cache with a maximum age, in the plugin's own folder.
    {
        let api = api.clone();
        engine.register_fn("cache_get", move |key: &str| -> Result<Dynamic, Fail> {
            optional(api.cache_get(key))
        });
    }
    {
        let api = api.clone();
        engine.register_fn(
            "cache_set",
            move |key: &str, value: Dynamic, max_age: i64| -> Result<(), Fail> {
                let value = serde_json::to_value(&value).map_err(|e| fail(e.to_string()))?;
                api.cache_set(key, &value, max_age).map_err(fail)
            },
        );
    }
    // Heavy work in a short-lived JavaScript context (for plugins with heavy = true).
    {
        let api = api.clone();
        engine.register_fn(
            "run_heavy",
            move |code: &str, input: Dynamic| -> Result<Dynamic, Fail> {
                let input = serde_json::to_value(&input).map_err(|e| fail(e.to_string()))?;
                json(api.run_heavy(code, &input).map_err(fail)?)
            },
        );
    }
    engine
}

/// Example plugins shipped with Needle: (folder name, manifest, script).
pub const EXAMPLES: &[(&str, &str, &str)] = &[
    (
        "now-playing-file",
        r#"id = "now-playing-file"
name = "Now playing to a file"
version = "1.0.0"
author = "nnx"
description = "Writes the current song to now-playing.txt in this plugin's folder, for stream overlays."
permissions = ["files"]
"#,
        r#"// Keep now-playing.txt up to date for streaming software such as OBS.
fn on_track_start(track) {
    write_file("now-playing.txt", `${track.artist} — ${track.title}`);
}
fn on_pause() {
    write_file("now-playing.txt", "");
}
"#,
    ),
    (
        "this-week",
        r#"id = "this-week"
name = "This week's favourites"
version = "1.0.0"
author = "nnx"
description = "Adds a command that builds a playlist of your 25 most played songs of the last 7 days."
permissions = ["library.read", "library.write"]
"#,
        r#"fn commands() {
    [ #{ id: "build", title: "Build “This week” playlist", scope: "global" } ]
}
fn run(command, ids) {
    let songs = library_search("played(7d) order by play_count desc limit 25");
    if songs.len() == 0 {
        notify("Nothing played in the last 7 days yet.");
        return;
    }
    save_playlist("This week", songs.map(|t| t.id));
    notify(`Made “This week” with ${songs.len()} songs.`);
}
"#,
    ),
    (
        "skip-intros",
        r#"id = "skip-intros"
name = "Skip very short tracks"
version = "1.0.0"
author = "nnx"
description = "Skips tracks shorter than 30 seconds, such as intros and interludes. Change the limit with the command."
permissions = ["playback"]
"#,
        r#"fn on_track_start(track) {
    let limit = setting("seconds");
    if limit == () { limit = 30; }
    if track.duration > 0.0 && track.duration < limit {
        next_track();
    }
}
fn commands() {
    [ #{ id: "toggle", title: "Skip tracks under 60 seconds instead of 30", scope: "global" } ]
}
fn run(command, ids) {
    let now = setting("seconds");
    let next = if now == 60 { 30 } else { 60 };
    set_setting("seconds", next);
    notify(`Now skipping tracks under ${next} seconds.`);
}
"#,
    ),
    (
        "rate-selection",
        r#"id = "rate-selection"
name = "Quick five stars"
version = "1.0.0"
author = "nnx"
description = "Adds “Rate five stars” to the track menu, for rating many songs at once."
permissions = ["library.write"]
"#,
        r#"fn commands() {
    [ #{ id: "five", title: "Rate five stars", scope: "track" } ]
}
fn run(command, ids) {
    for id in ids { set_rating(id, 5); }
    notify(`Rated ${ids.len()} songs.`);
}
"#,
    ),
    (
        "studio-effects",
        r#"id = "studio-effects"
name = "Studio effects"
version = "1.0.0"
author = "nnx"
description = "Adds Room, Echo, Night mode, and Old radio to Sound › Effects, made from Needle's built-in blocks."
permissions = ["audio"]
"#,
        r#"// Each effect is a chain of built-in blocks. "$name" follows the slider with that id.
fn effects() {
    [
        #{ id: "room", name: "Room", description: "Places the music in a room.",
           params: [ #{ id: "size", name: "Size", min: 0.0, max: 1.0, value: 0.5, unit: "%" },
                     #{ id: "mix", name: "Amount", min: 0.0, max: 0.6, value: 0.2, unit: "%" } ],
           blocks: [ #{ kind: "reverb", size: "$size", mix: "$mix", damping: 0.5 } ] },
        #{ id: "echo", name: "Echo", description: "Repeats the sound after a short time.",
           params: [ #{ id: "time", name: "Time", min: 50.0, max: 1000.0, value: 320.0, unit: "ms" },
                     #{ id: "feedback", name: "Repeats", min: 0.0, max: 0.9, value: 0.35, unit: "%" },
                     #{ id: "mix", name: "Amount", min: 0.0, max: 1.0, value: 0.25, unit: "%" } ],
           blocks: [ #{ kind: "delay", time: "$time", feedback: "$feedback", mix: "$mix" } ] },
        #{ id: "night", name: "Night mode", description: "Makes quiet parts louder and loud parts quieter, for listening at low volume.",
           params: [ #{ id: "ratio", name: "Strength", min: 1.0, max: 10.0, value: 4.0, step: 0.5 } ],
           blocks: [ #{ kind: "compressor", threshold: -30.0, ratio: "$ratio", attack: 5.0, release: 250.0, makeup: 8.0 },
                     #{ kind: "limiter", ceiling: -1.0 } ] },
        #{ id: "radio", name: "Old radio", description: "A small, narrow speaker.",
           blocks: [ #{ kind: "filter", shape: "highpass", frequency: 400.0 },
                     #{ kind: "filter", shape: "lowpass", frequency: 3200.0 },
                     #{ kind: "saturate", drive: 9.0 },
                     #{ kind: "width", amount: 0.0 } ] },
    ]
}

// With the "audio" permission, a script can turn its effects on and move their sliders.
fn commands() {
    [ #{ id: "night", title: "Turn on Night mode", scope: "global" } ]
}
fn run(command, ids) {
    effect_on("night", true);
    notify("Night mode is on. Change it in Sound.");
}
"#,
    ),
    (
        "bitcrusher",
        r#"id = "bitcrusher"
name = "Bitcrusher"
version = "1.0.0"
author = "nnx"
description = "A DSP plugin with its own sound code, in WebAssembly (crush.wat): fewer bits and a lower sample rate, for a lo-fi sound."
"#,
        r#"// The sound code is in crush.wat. Needle runs it in a sandbox, a block of sound at a time.
fn effects() {
    [
        #{ id: "crush", name: "Bitcrusher", description: "Fewer bits and a lower sample rate, for a lo-fi sound.",
           wasm: "crush.wat",
           params: [ #{ id: "bits", name: "Bits", min: 2.0, max: 16.0, value: 8.0, step: 1.0 },
                     #{ id: "hold", name: "Rate divider", min: 1.0, max: 16.0, value: 1.0, step: 1.0 },
                     #{ id: "mix", name: "Amount", min: 0.0, max: 1.0, value: 1.0, unit: "%" } ] },
    ]
}
"#,
    ),
    (
        "netease-lyrics",
        r#"id = "netease-lyrics"
name = "NetEase lyrics"
version = "1.1.0"
author = "nnx"
description = "Finds timed lyrics on NetEase Cloud Music when LRCLIB has none. Good for K-pop, J-pop, C-pop, and much more. Sends only a song's title, artist, and length."
permissions = ["network"]
"#,
        r#"// Lyrics from NetEase Cloud Music (music.163.com), which has timed lyrics for a great many
// songs, Asian music above all. Needle asks it only when a song has no lyrics of its own and
// LRCLIB has no timed ones. This uses NetEase's public web API, which is not official and
// may change.

// Credit lines NetEase puts before the lyrics ("作词 : …" is "lyrics by"), left out.
fn is_credit(line) {
    let words = ["作词", "作曲", "编曲", "制作", "混音", "录音", "母带", "和声", "监制", "出品", "企划", "统筹"];
    if !(line.contains(":") || line.contains("：")) {
        return false;
    }
    for word in words {
        if line.contains(word) {
            return true;
        }
    }
    false
}

// A search result's artists, as one credit ("A, B").
fn credit(candidate) {
    let names = "";
    if candidate.artists != () {
        for artist in candidate.artists {
            if artist.name != () && artist.name != "" {
                if names != "" {
                    names += ", ";
                }
                names += artist.name;
            }
        }
    }
    names
}

// Whether a search result is the song: the same title (its name, or a name NetEase keeps
// beside it: an alias or a translated title) and, when it has artists, the same artist.
// Another song is never taken, however close its length: wrong lyrics are worse than none.
fn fits(candidate, song) {
    let names = [candidate.name];
    if candidate.alias != () {
        for name in candidate.alias {
            names.push(name);
        }
    }
    if candidate.transNames != () {
        for name in candidate.transNames {
            names.push(name);
        }
    }
    let titled = false;
    for name in names {
        if name != () && same_title(song.title, name) {
            titled = true;
        }
    }
    if !titled {
        return false;
    }
    let names = credit(candidate);
    names == "" || song.artist == "" || same_artist(song.artist, names)
}

// The search result for the song: the same title and artist, then the closest length (more
// than eight seconds apart is another recording).
fn closest(candidates, song) {
    let want = song.duration * 1000.0;
    let best = ();
    let best_gap = 0.0;
    for candidate in candidates {
        if candidate.duration == () || candidate.name == () || !fits(candidate, song) {
            continue;
        }
        let gap = candidate.duration.to_float() - want;
        if gap < 0.0 {
            gap = -gap;
        }
        if want > 0.0 && gap > 8000.0 {
            continue;
        }
        if best == () || gap < best_gap {
            best = candidate;
            best_gap = gap;
        }
    }
    best
}

fn lyrics(song) {
    if song.title == "" {
        return ();
    }
    let query = url_encode(song.artist + " " + song.title);
    let found = parse_json(http_get(`https://music.163.com/api/search/get?s=${query}&type=1&limit=10`));
    if found.result == () || found.result.songs == () {
        return ();
    }
    let best = closest(found.result.songs, song);
    if best == () {
        return ();
    }
    let answer = parse_json(http_get(`https://music.163.com/api/song/lyric?id=${best.id}&lv=1&kv=1&tv=-1`));
    if answer.pureMusic == true {
        return #{ instrumental: true };
    }
    if answer.lrc == () || answer.lrc.lyric == () || answer.lrc.lyric == "" {
        return ();
    }
    let kept = [];
    for line in answer.lrc.lyric.split("\n") {
        if !is_credit(line) {
            kept.push(line);
        }
    }
    let text = "";
    for line in kept {
        text += line + "\n";
    }
    // What was found, for Needle to check too.
    #{ synced: text, title: best.name, artist: credit(best) }
}
"#,
    ),
];

/// Extra files for the example plugins: (folder, file name, contents).
pub const EXAMPLE_FILES: &[(&str, &str, &str)] = &[(
    "bitcrusher",
    "crush.wat",
    r#";; A bitcrusher in WebAssembly text. Needle calls:
;;   init(rate, channels, max_frames) -> the address of a buffer of max_frames * channels f32s
;;   param(index, value)              for each slider, in the order effects() lists them
;;   process(frames)                  after filling the buffer; change the samples in place
;;   reset()                          after a seek (optional)
(module
  (memory (export "memory") 1)
  (global $step (mut f32) (f32.const 0.0078125)) ;; 2 / 2^bits
  (global $hold (mut i32) (i32.const 1))
  (global $mix (mut f32) (f32.const 1))
  (global $channels (mut i32) (i32.const 2))
  (global $count (mut i32) (i32.const 0))

  (func (export "init") (param $rate i32) (param $channels i32) (param $max i32) (result i32)
    (global.set $channels (local.get $channels))
    (i32.const 1024))

  (func (export "param") (param $index i32) (param $value f32)
    (if (i32.eqz (local.get $index))
      (then (global.set $step
        (f32.div (f32.const 2)
          (f32.convert_i32_s (i32.shl (i32.const 1) (i32.trunc_f32_s (local.get $value))))))))
    (if (i32.eq (local.get $index) (i32.const 1))
      (then (global.set $hold (i32.trunc_f32_s (local.get $value)))))
    (if (i32.eq (local.get $index) (i32.const 2))
      (then (global.set $mix (local.get $value)))))

  (func (export "reset") (global.set $count (i32.const 0)))

  (func (export "process") (param $frames i32)
    (local $at i32) (local $end i32) (local $c i32) (local $x f32) (local $held i32)
    (local.set $at (i32.const 1024))
    (local.set $end (i32.add (i32.const 1024)
      (i32.shl (i32.mul (local.get $frames) (global.get $channels)) (i32.const 2))))
    (block $done (loop $frame
      (br_if $done (i32.ge_u (local.get $at) (local.get $end)))
      (local.set $c (i32.const 0))
      (block $next (loop $channel
        (br_if $next (i32.ge_u (local.get $c) (global.get $channels)))
        (local.set $x (f32.load (local.get $at)))
        ;; the value held for this channel, at 64 + channel * 4
        (local.set $held (i32.add (i32.const 64)
          (i32.shl (i32.and (local.get $c) (i32.const 7)) (i32.const 2))))
        (if (i32.eqz (global.get $count))
          (then (f32.store (local.get $held)
            (f32.mul (f32.nearest (f32.div (local.get $x) (global.get $step))) (global.get $step)))))
        (f32.store (local.get $at)
          (f32.add (f32.mul (local.get $x) (f32.sub (f32.const 1) (global.get $mix)))
                   (f32.mul (f32.load (local.get $held)) (global.get $mix))))
        (local.set $at (i32.add (local.get $at) (i32.const 4)))
        (local.set $c (i32.add (local.get $c) (i32.const 1)))
        (br $channel)))
      (global.set $count (i32.add (global.get $count) (i32.const 1)))
      (if (i32.ge_s (global.get $count) (global.get $hold))
        (then (global.set $count (i32.const 0))))
      (br $frame))))
)
"#,
)];

/// What Needle installed in a bundled plugin's folder, kept in `.bundled.json`: its
/// version, a fingerprint of its files as written, and a newer version the person chose not
/// to take over their own changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Bundled {
    version: String,
    hash: String,
    #[serde(default)]
    kept: Option<String>,
    /// The files that fingerprint covers (a later version may add files).
    #[serde(default)]
    files: Vec<String>,
}
const BUNDLED_RECORD: &str = ".bundled.json";

/// The files of a bundled plugin, as Needle ships them.
fn bundled_files(name: &str) -> Vec<(&'static str, &'static str)> {
    let Some((_, manifest, script)) = EXAMPLES.iter().find(|(n, ..)| *n == name) else {
        return vec![];
    };
    let mut files = vec![("plugin.toml", *manifest), ("main.rhai", *script)];
    files.extend(
        EXAMPLE_FILES
            .iter()
            .filter(|(n, ..)| *n == name)
            .map(|(_, file, contents)| (*file, *contents)),
    );
    files
}

/// The small label beside an unverified plugin's name.
pub const UNVERIFIED_LABEL: &str = "Unverified";
/// The title of the warning before an unverified plugin is added.
pub const UNVERIFIED_TITLE: &str = "Unverified plugin";
/// The warning's text.
pub const UNVERIFIED_TEXT: &str = "The Needle team did not check this plugin or its developer. It can have content that the Needle team did not approve, and the Needle team is not responsible for it. Add it only if you trust where it came from.";

/// Whether the plugin in `dir` (with this id) is verified, from what is kept (no network):
/// - one that ships inside Needle, in its own folder and as some version of Needle wrote it;
/// - a folder that holds the very same plugin (a bundled id, and its files exactly this
///   build's: a copy from a file);
/// - one from a link on Needle's own site (`plugin_link::verified`).
///
/// Anything else is unverified: any other link, any other folder from a file.
pub fn plugin_verified(dir: &Path, id: &str) -> bool {
    (is_official(dir, id) && unedited_version(dir, id).is_some())
        || same_as_bundled(dir, id)
        || crate::plugin_link::verified(dir)
}

/// Whether the files in `dir` are exactly this build's bundled plugin `id`.
fn same_as_bundled(dir: &Path, id: &str) -> bool {
    let files = bundled_files(id);
    !files.is_empty()
        && fingerprint_on_disk(dir, id)
            == fingerprint(files.iter().map(|(f, c)| (*f, c.as_bytes().to_vec())))
}

/// Whether the plugin in `dir` is one Needle ships: its id is a bundled plugin's, in the
/// folder of that name.
pub fn is_official(dir: &Path, id: &str) -> bool {
    EXAMPLES.iter().any(|(name, ..)| *name == id)
        && dir
            .file_name()
            .is_some_and(|f| f == std::ffi::OsStr::new(id))
}

/// The version a bundled plugin has in this build of Needle.
fn bundled_version(name: &str) -> String {
    bundled_files(name)
        .first()
        .and_then(|(_, manifest)| toml::from_str::<Manifest>(manifest).ok())
        .map(|m| m.version)
        .unwrap_or_default()
}

/// A fingerprint of these files' contents (a missing file counts as empty).
fn fingerprint<'a>(files: impl Iterator<Item = (&'a str, Vec<u8>)>) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for (name, contents) in files {
        hasher.update(name.as_bytes());
        hasher.update((contents.len() as u64).to_le_bytes());
        hasher.update(&contents);
    }
    format!("{:x}", hasher.finalize())
}

/// The fingerprint of a bundled plugin's files as they are on disk now.
fn fingerprint_on_disk(dir: &Path, name: &str) -> String {
    let files: Vec<&str> = bundled_files(name).into_iter().map(|(f, _)| f).collect();
    fingerprint_files(dir, &files)
}

/// The fingerprint of these files in `dir` as they are now.
fn fingerprint_files(dir: &Path, files: &[&str]) -> String {
    fingerprint(
        files
            .iter()
            .map(|file| (*file, std::fs::read(dir.join(file)).unwrap_or_default())),
    )
}

/// A name for a copy of `file` that no earlier copy has, so no copy is ever replaced:
/// `main.rhai.mine`, then `main.rhai.mine-2`, and so on.
fn free_copy_name(dir: &Path, file: &str) -> PathBuf {
    let mut path = dir.join(format!("{file}.mine"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{file}.mine-{n}"));
        n += 1;
    }
    path
}

/// Whether a plugin.toml is the bundled one apart from its version (as in every version of
/// Needle before records were kept).
fn manifest_unchanged(dir: &Path, name: &str) -> bool {
    let bundled = bundled_files(name)
        .first()
        .and_then(|(_, m)| toml::from_str::<Manifest>(m).ok());
    let on_disk = read_manifest(dir).ok();
    match (bundled, on_disk) {
        (Some(mut bundled), Some(on_disk)) => {
            bundled.version = on_disk.version.clone();
            bundled == on_disk
        }
        _ => false,
    }
}

/// "1.2.0" is newer than "1.1.9"; missing parts count as 0.
pub(crate) fn newer_version(candidate: &str, than: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    let (mut a, mut b) = (parts(candidate), parts(than));
    let length = a.len().max(b.len());
    a.resize(length, 0);
    b.resize(length, 0);
    a > b
}

fn read_record(dir: &Path) -> Option<Bundled> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(BUNDLED_RECORD)).ok()?).ok()
}

/// Write this build's version of a bundled plugin into `dir`, and record it. With
/// `keep_copy`, the files it replaces are kept first as `<name>.mine`.
fn write_bundled(dir: &Path, name: &str, keep_copy: bool) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let files = bundled_files(name);
    for (file, contents) in &files {
        let path = dir.join(file);
        if keep_copy && path.is_file() && std::fs::read(&path)? != contents.as_bytes() {
            std::fs::copy(&path, free_copy_name(dir, file))?;
        }
        std::fs::write(path, contents)?;
    }
    let record = Bundled {
        version: bundled_version(name),
        hash: fingerprint(files.iter().map(|(f, c)| (*f, c.as_bytes().to_vec()))),
        kept: None,
        files: files.iter().map(|(f, _)| f.to_string()).collect(),
    };
    std::fs::write(
        dir.join(BUNDLED_RECORD),
        serde_json::to_string_pretty(&record)?,
    )?;
    Ok(())
}

/// Whether a bundled plugin's files on disk are exactly as some version of Needle wrote
/// them, and which version that was.
fn unedited_version(dir: &Path, name: &str) -> Option<String> {
    if let Some(record) = read_record(dir) {
        // Compare the files that were written then; a later version may have more.
        let on_disk = if record.files.is_empty() {
            fingerprint_on_disk(dir, name)
        } else {
            let files: Vec<&str> = record.files.iter().map(String::as_str).collect();
            fingerprint_files(dir, &files)
        };
        return (on_disk == record.hash).then_some(record.version);
    }
    // Installed before records were kept.
    let script = std::fs::read(dir.join("main.rhai")).ok()?;
    if fingerprint_on_disk(dir, name)
        == fingerprint(
            bundled_files(name)
                .iter()
                .map(|(f, c)| (*f, c.as_bytes().to_vec())),
        )
    {
        Some(bundled_version(name))
    } else if bundled_files(name)
        .iter()
        .any(|(file, contents)| *file == "main.rhai" && script == contents.as_bytes())
        // Updating writes plugin.toml too, so it must be unchanged as well.
        && manifest_unchanged(dir, name)
    {
        // This script with an earlier plugin.toml.
        Some("0".into())
    } else {
        None
    }
}

/// Bring bundled plugins up to date: ones nobody edited are replaced by this build's newer
/// version. Edited ones are left alone (see `bundled_update`). Returns how many changed.
pub fn update_examples(folder: &Path) -> usize {
    let mut updated = 0;
    for (name, ..) in EXAMPLES {
        let dir = folder.join(name);
        if !dir.join("plugin.toml").is_file() {
            continue;
        }
        let current = bundled_version(name);
        match unedited_version(&dir, name) {
            Some(version) if newer_version(&current, &version) => {
                if write_bundled(&dir, name, false).is_ok() {
                    crate::logfile::info(format!("Updated the bundled plugin {name} to {current}"));
                    updated += 1;
                }
            }
            // The same version as this build, never edited: make sure it has a record.
            Some(_) if read_record(&dir).is_none() => {
                let _ = write_bundled(&dir, name, false);
            }
            _ => {}
        }
    }
    updated
}

/// For a bundled plugin someone changed: the newer version this build of Needle has, unless
/// they chose to keep theirs over that version.
pub fn bundled_update(dir: &Path, id: &str) -> Option<String> {
    let current = bundled_version(id);
    if current.is_empty() || unedited_version(dir, id).is_some() {
        return None;
    }
    let installed = read_record(dir)
        .map(|r| (r.version, r.kept))
        .or_else(|| read_manifest(dir).ok().map(|m| (m.version, None)))?;
    if installed.1.as_deref() == Some(current.as_str()) {
        return None;
    }
    newer_version(&current, &installed.0).then_some(current)
}

/// Replace a changed bundled plugin with this build's version, keeping the changed files as
/// `<name>.mine`.
pub fn take_bundled_update(dir: &Path, id: &str) -> Result<()> {
    write_bundled(dir, id, true)
}

/// Keep a changed bundled plugin as it is, and stop offering this build's version.
pub fn keep_changed_plugin(dir: &Path, id: &str) -> Result<()> {
    let mut record = read_record(dir).unwrap_or_else(|| Bundled {
        version: read_manifest(dir).map(|m| m.version).unwrap_or_default(),
        ..Default::default()
    });
    record.kept = Some(bundled_version(id));
    std::fs::write(
        dir.join(BUNDLED_RECORD),
        serde_json::to_string_pretty(&record)?,
    )?;
    Ok(())
}

/// Install one bundled plugin, unless its folder is already there. Returns whether it was.
pub fn install_example(library: &Library, name: &str) -> Result<bool> {
    let dir = library.directory.join("plugins").join(name);
    if dir.exists() || bundled_files(name).is_empty() {
        return Ok(false);
    }
    write_bundled(&dir, name, false)?;
    Ok(true)
}

/// Copy the example plugins into the plugin folder, leaving any that already exist.
pub fn install_examples(library: &Library) -> Result<usize> {
    let folder = library.directory.join("plugins");
    let mut installed = 0;
    for (name, ..) in EXAMPLES {
        let dir = folder.join(name);
        if dir.exists() {
            continue;
        }
        write_bundled(&dir, name, false)?;
        installed += 1;
    }
    Ok(installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_api::inside;
    use std::time::Instant;

    /// One rule for "verified", from what is kept (no network): a bundled plugin, and the same
    /// plugin from a file, are; another file, an edited copy, and a link on another host are
    /// not; a link on Needle's own site is (over https, its files as they came).
    #[test]
    fn plugins_are_verified_by_one_rule() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let folder = library.directory.join("plugins");
        let name = EXAMPLES[0].0;
        install_example(&library, name).unwrap();
        assert!(plugin_verified(&folder.join(name), name), "bundled");

        // The same plugin from a file (a folder of another name, no record).
        let copy = folder.join("copied");
        std::fs::create_dir_all(&copy).unwrap();
        for (file, contents) in bundled_files(name) {
            std::fs::write(copy.join(file), contents).unwrap();
        }
        assert!(plugin_verified(&copy, name), "the same plugin from a file");
        std::fs::write(copy.join("main.rhai"), "// changed").unwrap();
        assert!(!plugin_verified(&copy, name), "an edited copy");

        // Another plugin from a file.
        let own = folder.join("my-own");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(
            own.join("plugin.toml"),
            "id = \"my-own\"
name = \"Mine\"
",
        )
        .unwrap();
        std::fs::write(own.join("main.js"), "function a() {}").unwrap();
        assert!(!plugin_verified(&own, "my-own"), "another file");

        // From a link: the kept record decides.
        let record = |link: &str, hashes: &[(&str, &str)]| {
            let record = crate::plugin_link::Record {
                link: link.into(),
                version: "1.0.0".into(),
                files: vec!["plugin.toml".into(), "main.js".into()],
                sha256: hashes
                    .iter()
                    .map(|(p, h)| (p.to_string(), h.to_string()))
                    .collect(),
                ..Default::default()
            };
            std::fs::write(
                own.join(crate::plugin_link::RECORD),
                serde_json::to_string(&record).unwrap(),
            )
            .unwrap();
        };
        use sha2::{Digest, Sha256};
        let script_hash = format!("{:x}", Sha256::digest(b"function a() {}"));
        record("https://plugins.example.org/list.json", &[]);
        assert!(!plugin_verified(&own, "my-own"), "a link on another host");
        record("http://needle.nnx.fyi/plugins/my-own/list.json", &[]);
        assert!(
            !plugin_verified(&own, "my-own"),
            "Needle's host, not over https"
        );
        record("https://needle.nnx.fyi.example.org/list.json", &[]);
        assert!(
            !plugin_verified(&own, "my-own"),
            "a host that only starts the same"
        );
        record(
            "https://needle.nnx.fyi/plugins/my-own/list.json",
            &[("main.js", &script_hash)],
        );
        assert!(plugin_verified(&own, "my-own"), "a link on Needle's host");
        record("https://needle.nnx.fyi/plugins/my-own/list.json", &[]);
        assert!(
            plugin_verified(&own, "my-own"),
            "a record from before the hashes"
        );
        record(
            "https://needle.nnx.fyi/plugins/my-own/list.json",
            &[("main.js", &"0".repeat(64))],
        );
        assert!(!plugin_verified(&own, "my-own"), "its files changed since");
    }

    #[test]
    fn waiting_playlist_changes_try_again_later_and_later() {
        let waits: Vec<u64> = (1..=7).map(retry_after).collect();
        assert_eq!(waits, [1, 5, 15, 60, 60, 60, 60]);
        // One try set at a time; the first failure is the one told.
        let (tx, rx) = crossbeam_channel::unbounded();
        let plugin = "test-retry";
        assert!(retry_later(plugin, &tx));
        assert!(!retry_later(plugin, &tx));
        assert_eq!(RETRIES.lock().unwrap()[plugin], (2, true));
        retries_done(plugin);
        assert_eq!(RETRIES.lock().unwrap()[plugin].0, 0);
        assert!(rx.try_recv().is_err(), "the try waits a minute");
    }

    fn wait<T>(what: impl Fn() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(value) = what() {
                return value;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// The plugins from folders, without the sources built into Needle.
    fn own(host: &PluginHost) -> Vec<PluginInfo> {
        host.plugins().into_iter().filter(|p| !p.builtin).collect()
    }
    fn setup() -> (
        tempfile::TempDir,
        Library,
        PluginHost,
        Arc<Mutex<Vec<HostAction>>>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        library
            .upsert(&Track {
                id: "t1".into(),
                path: "C:/a.flac".into(),
                title: "Interlude".into(),
                artist: "A".into(),
                duration: 12.,
                ..Default::default()
            })
            .unwrap();
        install_examples(&library).unwrap();
        let seen: Arc<Mutex<Vec<HostAction>>> = Arc::default();
        let sink = seen.clone();
        let host = PluginHost::start(library.clone(), Default::default(), move |a| {
            sink.lock().unwrap().push(a)
        });
        (dir, library, host, seen)
    }

    #[test]
    fn examples_load_disabled_then_run_when_enabled() {
        let (_dir, _library, host, seen) = setup();
        let plugins = wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        assert!(
            plugins
                .iter()
                .all(|p| p.builtin == p.enabled && p.error.is_none()),
            "{plugins:?}"
        );
        assert!(
            host.commands().is_empty(),
            "disabled plugins contribute nothing"
        );
        host.send(PluginEvent::Enable("skip-intros".into(), true));
        host.send(PluginEvent::Enable("rate-selection".into(), true));
        let commands = wait(|| Some(host.commands()).filter(|c| c.len() == 2));
        assert!(commands.iter().any(|c| c.id == "five" && c.for_tracks));
        host.send(PluginEvent::TrackStarted(Box::new(Track {
            id: "t1".into(),
            duration: 12.,
            ..Default::default()
        })));
        wait(|| {
            seen.lock()
                .unwrap()
                .contains(&HostAction::Next)
                .then_some(())
        });
        host.send(PluginEvent::Run {
            plugin: "rate-selection".into(),
            command: "five".into(),
            track_ids: vec!["t1".into()],
        });
        wait(|| {
            seen.lock()
                .unwrap()
                .contains(&HostAction::LibraryChanged)
                .then_some(())
        });
    }

    /// A pretend Subsonic server on this computer: it checks the salted password, lists two
    /// songs, streams a WAV, and records every request.
    fn fake_subsonic(password: &str) -> (String, Arc<Mutex<Vec<String>>>) {
        fake_subsonic_with(password, 0, false)
    }

    /// `fake_subsonic`, with `filler` more songs on the first page, each with the many extra
    /// fields a real Navidrome sends.
    /// With `albums_only`, it finds nothing for an empty search (as Ampache does) and lists
    /// its songs through albums instead.
    fn fake_subsonic_with(
        password: &str,
        filler: usize,
        albums_only: bool,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let password = password.to_owned();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = seen.clone();
        let wav = {
            let mut bytes = std::io::Cursor::new(vec![]);
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: 44100,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(&mut bytes, spec).unwrap();
            for i in 0..44100 {
                let v = ((i as f32 * 0.05).sin() * 8000.) as i16;
                writer.write_sample(v).unwrap();
                writer.write_sample(v).unwrap();
            }
            writer.finalize().unwrap();
            bytes.into_inner()
        };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                }
                let target = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string();
                log.lock().unwrap().push(target.clone());
                let (path, query) = target.split_once('?').unwrap_or((&target, ""));
                let param = |key: &str| {
                    query
                        .split('&')
                        .find_map(|kv| kv.strip_prefix(&format!("{key}=")))
                        .unwrap_or_default()
                        .to_string()
                };
                let authorised =
                    param("t") == crate::subsonic::legacy_token(&password, &param("s"));
                let ok = |body: &str| {
                    format!(
                        "{{\"subsonic-response\":{{\"status\":\"ok\",\"version\":\"1.16.1\"{body}}}}}"
                    )
                };
                let status = if path.starts_with("/rest/") {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let (kind, body): (&str, Vec<u8>) = if !authorised {
                    ("application/json", br#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong username or password"}}}"#.to_vec())
                } else if path.ends_with("/stream.view") {
                    ("audio/wav", wav.clone())
                } else if path.ends_with("/getCoverArt.view") {
                    // Song s1's album has a moving cover: the server gives it as it is when
                    // no size is asked for (a smaller copy is a still picture).
                    if param("id") == "1" && param("size").is_empty() {
                        let mut webp = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
                        webp.extend_from_slice(&[10, 0, 0, 0, 0x12, 0, 0, 0]);
                        webp.resize(500, 7);
                        ("image/webp", webp)
                    } else {
                        ("image/png", vec![7u8; 500])
                    }
                } else if path.ends_with("/getLyricsBySongId.view") {
                    // OpenSubsonic: timed lyrics (with an offset) for one song, plain ones
                    // for the other, and none for any else.
                    let body = match param("id").as_str() {
                        "s1" => ok(r#","lyricsList":{"structuredLyrics":[
                            {"kind":"translation","lang":"en","synced":true,"line":[{"start":1000,"value":"Hello"}]},
                            {"lang":"xxx","synced":false,"line":[{"value":"Hey"},{"value":"Hi"}]},
                            {"kind":"main","lang":"xxx","synced":true,"offset":-500,"line":[{"start":1500,"value":"Hey"},{"start":62250,"value":"Hi"}]}
                        ]}"#),
                        "s2" => ok(r#","lyricsList":{"structuredLyrics":[
                            {"kind":"translation","lang":"en","synced":true,"line":[{"start":0,"value":"Sugar"}]},
                            {"lang":"xxx","synced":false,"line":[{"value":"Sweet"},{"value":"Sour"}]}
                        ]}"#),
                        _ => ok(r#","lyricsList":{}"#),
                    };
                    ("application/json", body.into_bytes())
                } else if path.ends_with("/getSong.view") {
                    // Songs s1 and s9 are on album 1 (with a moving cover); others on album 2.
                    let album = if matches!(param("id").as_str(), "s1" | "s9") {
                        "1"
                    } else {
                        "2"
                    };
                    (
                        "application/json",
                        ok(&format!(
                            r#","song":{{"id":"{}","albumId":"{album}"}}"#,
                            param("id")
                        ))
                        .into_bytes(),
                    )
                } else if path.ends_with("/getAlbumList2.view") {
                    let list = if param("offset") == "0" && param("size") == "5" {
                        r#"[{"id":"al-1","name":"WhyKiiiKiii - EP"}]"#
                    } else if param("offset") == "0" && param("size") == "500" {
                        // The albums' own cover ids, as Navidrome gives them (with a part
                        // that changes when the picture does).
                        r#"[{"id":"1","name":"WhyKiiiKiii - EP","coverArt":"al-1_5f2a"}]"#
                    } else {
                        "[]"
                    };
                    (
                        "application/json",
                        ok(&format!(r#","albumList2":{{"album":{list}}}"#)).into_bytes(),
                    )
                } else if path.ends_with("/getAlbum.view") {
                    ("application/json", ok(r#","album":{"id":"al-1","song":[
                        {"id":"s1","title":"Hey Hi","artist":"KiiiKiii","album":"WhyKiiiKiii - EP","albumId":"al-1","suffix":"wav","coverArt":"al-1"},
                        {"id":"s2","title":"Sweet Sour","artist":"KiiiKiii","album":"WhyKiiiKiii - EP","albumId":"al-1","suffix":"wav","coverArt":"al-1"}
                    ]}"#).into_bytes())
                } else if path.ends_with("/search3.view") && !param("query").is_empty() {
                    // A search (as octo-fiesta answers it): a song the library has, and one
                    // from a streaming service.
                    ("application/json", ok(r#","searchResult3":{"song":[
                        {"id":"s1","title":"Hey Hi","artist":"KiiiKiii","album":"WhyKiiiKiii - EP","albumId":"1","suffix":"wav"},
                        {"id":"ext-deezer-9","title":"Octo Song","artist":"Somebody","album":"Elsewhere","duration":200,"suffix":"flac"}
                    ]}"#).into_bytes())
                } else if path.ends_with("/search3.view") && albums_only {
                    (
                        "application/json",
                        ok(r#","searchResult3":{}"#).into_bytes(),
                    )
                } else if path.ends_with("/search3.view") {
                    if param("songOffset") == "0" {
                        let mut songs = vec![
                            r#"{"id":"s1","title":"Hey Hi","artist":"KiiiKiii","album":"WhyKiiiKiii - EP","albumId":"1","year":2026,"track":2,"duration":1,"suffix":"wav","bitRate":1411,"coverArt":"mf-s1"}"#.to_string(),
                            r#"{"id":"s2","title":"Sweet Sour","artist":"KiiiKiii","album":"WhyKiiiKiii - EP","albumId":"1","track":4,"duration":1,"suffix":"wav","coverArt":"mf-s2"}"#.to_string(),
                        ];
                        for n in 0..filler {
                            let extra: Vec<String> = (0..40)
                                .map(|f| format!(r#""extra{f}":"value {f}""#))
                                .collect();
                            songs.push(format!(
                                r#"{{"id":"f{n}","title":"Filler {n}","artist":"A","album":"B","suffix":"flac","genres":[{{"name":"Pop"}}],"artists":[{{"id":"a","name":"A"}}],{}}}"#,
                                extra.join(",")
                            ));
                        }
                        (
                            "application/json",
                            ok(&format!(
                                r#","searchResult3":{{"song":[{}]}}"#,
                                songs.join(",")
                            ))
                            .into_bytes(),
                        )
                    } else {
                        (
                            "application/json",
                            ok(r#","searchResult3":{}"#).into_bytes(),
                        )
                    }
                } else {
                    ("application/json", ok("").into_bytes())
                };
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        (address, seen)
    }

    #[test]
    fn server_search_is_off_until_switched_on_and_finds_only_songs_not_in_the_library() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, _) = fake_subsonic(&password);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        install_examples(&library).unwrap();
        type Answers = Vec<(u64, Vec<crate::model::Track>)>;
        let found: Arc<Mutex<Answers>> = Arc::default();
        let answers = found.clone();
        let host = PluginHost::start(library.clone(), Arc::default(), move |action| {
            if let HostAction::ServerSongs { generation, tracks } = action {
                answers.lock().unwrap().push((generation, tracks));
            }
        });
        wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        let source = || {
            host.plugins()
                .into_iter()
                .find(|p| p.manifest.id == "subsonic")
                .and_then(|p| p.source)
        };
        wait(source);
        host.send(PluginEvent::SourceSignIn {
            plugin: "subsonic".into(),
            fields: [
                ("server".to_string(), format!("{server}/")),
                ("username".to_string(), "willow".to_string()),
                ("password".to_string(), password.clone()),
            ]
            .into(),
        });
        let synced = wait(|| source().filter(|s| s.songs == 2 && !s.syncing));
        // The switch is there, and off.
        let switch = synced
            .switches
            .iter()
            .find(|s| s.id == "search_server")
            .expect("the plugin offers the switch");
        assert!(!switch.on && switch.label.contains("experimental"));
        let answer = |generation: u64| {
            wait(|| {
                found
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(g, _)| *g == generation)
                    .map(|(_, t)| t.clone())
            })
        };
        host.send(PluginEvent::SourceSearch {
            query: "hey".into(),
            generation: 1,
        });
        assert!(answer(1).is_empty(), "off: the server is not searched");

        host.send(PluginEvent::SourceSwitch {
            plugin: "subsonic".into(),
            id: "search_server".into(),
            on: true,
        });
        wait(|| source().filter(|s| s.switches.iter().any(|w| w.id == "search_server" && w.on)));
        host.send(PluginEvent::SourceSearch {
            query: "hey".into(),
            generation: 2,
        });
        let tracks = answer(2);
        // "Hey Hi" is in the library already, so only the streaming service's song is new.
        assert_eq!(tracks.len(), 1, "{tracks:?}");
        assert_eq!(tracks[0].title, "Octo Song");
        assert!(tracks[0].is_streamed());
        assert!(library.track(&tracks[0].id).unwrap().is_none());
    }

    /// A song's cover link uses its album's own cover id (which changes when the album's
    /// picture changes on the server), not the song's, whose small copy the server keeps.
    #[test]
    fn server_covers_follow_the_albums_own_cover_id() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, _) = fake_subsonic(&password);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        library
            .set_json(
                &format!("plugin:{}", crate::subsonic::ID),
                &serde_json::json!({ "server": server, "username": "willow" }),
            )
            .unwrap();
        crate::secrets::plugin::set(crate::subsonic::ID, "password", &password).unwrap();
        let songs = crate::subsonic::Subsonic::new(library).songs(0).unwrap();
        assert_eq!(songs.len(), 2);
        for song in &songs {
            let cover = song["cover"].as_str().unwrap();
            assert!(cover.contains("id=al-1_5f2a"), "{cover}");
        }
    }

    /// A server song's moving cover: the album's cover as the server keeps it, fetched once
    /// and kept when it moves; a still one is remembered as still and not asked for again.
    #[test]
    fn a_server_albums_moving_cover_is_fetched_once() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, requests) = fake_subsonic(&password);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        library
            .set_json(
                &format!("plugin:{}", crate::subsonic::ID),
                &serde_json::json!({ "server": server, "username": "willow" }),
            )
            .unwrap();
        crate::secrets::plugin::set(crate::subsonic::ID, "password", &password).unwrap();
        let song = |id: &str, album: &str| crate::model::Track {
            path: format!("source://subsonic/{id}"),
            album: album.into(),
            album_artist: "Moving Picture".into(),
            ..Default::default()
        };
        let covers = || {
            requests
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.contains("getCoverArt"))
                .count()
        };
        let moving = song("s1", "Sparkle");
        let found = crate::media::fetch_server_moving_cover(&library, &moving).unwrap();
        assert_eq!(found.extension().unwrap(), "webp");
        assert!(crate::media::is_animated_image(&found));
        assert_eq!(
            crate::media::animated_cover(&library, &moving),
            Some(found.clone())
        );
        // Another song of the same album, and the same again: kept, not asked for again.
        assert_eq!(
            crate::media::fetch_server_moving_cover(&library, &song("s9", "Sparkle")),
            Some(found)
        );
        assert_eq!(covers(), 1);
        let still = song("s2", "Plain");
        assert_eq!(
            crate::media::fetch_server_moving_cover(&library, &still),
            None
        );
        assert_eq!(
            crate::media::fetch_server_moving_cover(&library, &still),
            None
        );
        assert_eq!(covers(), 2, "a still cover is asked for once");
        assert_eq!(
            crate::media::server_moving_cover_kept(&library, &still),
            (None, true)
        );
    }

    #[test]
    fn subsonic_songs_sync_stream_and_count_on_the_server() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, requests) = fake_subsonic(&password);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        install_examples(&library).unwrap();
        let host = PluginHost::start(library.clone(), Arc::default(), |_| {});
        wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        let source = || {
            host.plugins()
                .into_iter()
                .find(|p| p.manifest.id == "subsonic")
                .and_then(|p| p.source)
        };
        let info = wait(source);
        assert_eq!(info.name, "Navidrome / Subsonic");
        assert_eq!(info.fields.len(), 3);
        assert!(info.fields[2].secret && !info.signed_in);

        let sign_in = |password: &str| {
            host.send(PluginEvent::SourceSignIn {
                plugin: "subsonic".into(),
                fields: [
                    // Plain http only when typed (the pretend server has no https).
                    ("server".to_string(), format!("{server}/")),
                    ("username".to_string(), "willow".to_string()),
                    ("password".to_string(), password.to_string()),
                ]
                .into(),
            })
        };
        // Without http://, only https is tried, and the message says how to use plain http.
        host.send(PluginEvent::SourceSignIn {
            plugin: "subsonic".into(),
            fields: [
                ("server".to_string(), "127.0.0.1:9".to_string()),
                ("username".to_string(), "willow".to_string()),
                ("password".to_string(), password.clone()),
            ]
            .into(),
        });
        let hint = wait(|| source().and_then(|s| s.error));
        assert!(hint.contains("type http:// in front"), "{hint}");
        assert!(
            requests.lock().unwrap().is_empty(),
            "nothing went over plain http"
        );
        // An address with something else on it (a missing port, usually) says so.
        host.send(PluginEvent::SourceSignIn {
            plugin: "subsonic".into(),
            fields: [
                ("server".to_string(), format!("{server}/other")),
                ("username".to_string(), "willow".to_string()),
                ("password".to_string(), password.clone()),
            ]
            .into(),
        });
        let lost = wait(|| {
            source()
                .and_then(|s| s.error)
                .filter(|e| !e.contains("https"))
        });
        assert!(
            lost.starts_with("No music server at this address"),
            "{lost}"
        );
        sign_in("wrong");
        let refused = wait(|| {
            source()
                .and_then(|s| s.error)
                .filter(|e| !e.starts_with("No music"))
        });
        assert_eq!(refused, "Wrong username or password");
        assert!(!source().unwrap().signed_in);

        sign_in(&password);
        let synced = wait(|| source().filter(|s| s.songs == 2 && !s.syncing));
        assert!(synced.signed_in && synced.error.is_none() && synced.synced_at.is_some());
        let tracks = library.search(&crate::sources::rule("subsonic")).unwrap();
        assert_eq!(tracks.len(), 2);
        let hey = tracks.iter().find(|t| t.title == "Hey Hi").unwrap().clone();
        assert!(hey.is_streamed());
        assert_eq!(
            (hey.artist.as_str(), hey.year, hey.format.as_str()),
            ("KiiiKiii", 2026, "WAV")
        );
        // Both songs share the album's cover, fetched once, though each has its own cover id.
        wait(|| library.track(&hey.id).unwrap().unwrap().artwork);
        let sweet = tracks.iter().find(|t| t.title == "Sweet Sour").unwrap();
        wait(|| library.track(&sweet.id).unwrap().unwrap().artwork);
        let covers = requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.contains("getCoverArt"))
            .count();
        assert_eq!(covers, 1);
        // The password never goes over the network, only a salted hash of it.
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .all(|r| !r.contains(&password))
        );

        // Streaming: samples arrive, and the finished song stays in the cache.
        let cache = dir.path().join("stream-cache");
        let streamer = host.clone();
        let link = move |plugin: &str, id: &str| streamer.stream_link(plugin, id);
        let source_audio = crate::sources::open_with(&hey, &cache, &link).unwrap();
        assert_eq!(source_audio.channels(), 2);
        assert_eq!(source_audio.sample_rate(), 44100);
        let samples: Vec<f32> = source_audio.collect();
        assert_eq!(samples.len(), 44100 * 2);
        assert!(samples.iter().any(|s| s.abs() > 0.1));
        wait(|| {
            walkdir::WalkDir::new(&cache)
                .into_iter()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "wav"))
                .then_some(())
        });
        let streams = || {
            requests
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.contains("stream.view"))
                .count()
        };
        assert_eq!(streams(), 1);
        let again: Vec<f32> = crate::sources::open_with(&hey, &cache, &link)
            .unwrap()
            .collect();
        assert_eq!(again.len(), samples.len());
        assert_eq!(streams(), 1, "played again from the cache");

        // Plays and ratings reach the server.
        host.send(PluginEvent::Listen(Listen {
            album_artist: Default::default(),
            cover: Default::default(),
            id: "l1".into(),
            track_id: hey.id.clone(),
            title: hey.title.clone(),
            artist: hey.artist.clone(),
            album: hey.album.clone(),
            started_at: 1_790_000_000,
            listened_seconds: 1.,
            duration: 1.,
            qualified: true,
        }));
        host.send(PluginEvent::Rated {
            track_id: hey.id.clone(),
            stars: 4,
        });
        wait(|| {
            let seen = requests.lock().unwrap();
            (seen.iter().any(|r| {
                r.contains("scrobble.view")
                    && r.contains("id=s1")
                    && r.contains("submission=true")
                    && r.contains("time=1790000000000")
            }) && seen
                .iter()
                .any(|r| r.contains("setRating.view") && r.contains("rating=4")))
            .then_some(())
        });

        // Signing out keeps the songs (with their ratings) but marks them missing.
        host.send(PluginEvent::SourceSignOut("subsonic".into()));
        wait(|| source().filter(|s| !s.signed_in && s.songs == 0));
        assert!(library.track(&hey.id).unwrap().unwrap().missing);
    }

    /// A server's songs get the server's own lyrics, timed when it has them, even with online
    /// lookups off.
    #[test]
    fn server_songs_have_the_servers_lyrics() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, _) = fake_subsonic_with(&password, 0, false);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        install_examples(&library).unwrap();
        let host = PluginHost::start(library.clone(), Arc::default(), |_| {});
        wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        let source = || {
            host.plugins()
                .into_iter()
                .find(|p| p.manifest.id == "subsonic")
                .and_then(|p| p.source)
        };
        wait(source);
        host.send(PluginEvent::SourceSignIn {
            plugin: "subsonic".into(),
            fields: [
                ("server".to_string(), server),
                ("username".to_string(), "mei".to_string()),
                ("password".to_string(), password.clone()),
            ]
            .into(),
        });
        wait(|| source().filter(|s| s.songs == 2 && !s.syncing));

        let timed = host.source_lyrics("subsonic", "s1").unwrap().unwrap();
        assert!(timed.timed);
        assert_eq!(timed.text, "[00:02.00]Hey\n[01:02.75]Hi\n");
        let plain = host.source_lyrics("subsonic", "s2").unwrap().unwrap();
        assert_eq!((plain.timed, plain.text.as_str()), (false, "Sweet\nSour\n"));
        assert_eq!(host.source_lyrics("subsonic", "s9").unwrap(), None);
        assert_eq!(host.source_lyrics("netease-lyrics", "s1").unwrap(), None);

        let tracks = library.search(&crate::sources::rule("subsonic")).unwrap();
        let hey = tracks.iter().find(|t| t.title == "Hey Hi").unwrap();
        let found = crate::media::lyrics(&library, hey, false, Some(&host))
            .unwrap()
            .unwrap();
        assert_eq!(found.lines.len(), 2);
        assert_eq!(
            (found.lines[1].time, found.lines[1].text.as_str()),
            (62.75, "Hi")
        );
    }

    /// A server that finds nothing for an empty search (Ampache) is listed album by album.
    #[test]
    fn servers_without_an_empty_search_are_read_by_album() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, requests) = fake_subsonic_with(&password, 0, true);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        install_examples(&library).unwrap();
        let host = PluginHost::start(library.clone(), Arc::default(), |_| {});
        wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        let source = || {
            host.plugins()
                .into_iter()
                .find(|p| p.manifest.id == "subsonic")
                .and_then(|p| p.source)
        };
        wait(source);
        host.send(PluginEvent::SourceSignIn {
            plugin: "subsonic".into(),
            fields: [
                ("server".to_string(), server),
                ("username".to_string(), "mei".to_string()),
                ("password".to_string(), password.clone()),
            ]
            .into(),
        });
        let synced = wait(|| source().filter(|s| s.synced_at.is_some() || s.error.is_some()));
        assert_eq!(synced.error, None);
        assert_eq!(synced.songs, 2);
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .any(|r| r.contains("getAlbum.view"))
        );
    }

    /// A full page from a real server (250 songs with dozens of fields each) fits in a plugin.
    #[test]
    fn a_full_page_of_server_songs_fits() {
        let password = uuid::Uuid::new_v4().to_string();
        let (server, _) = fake_subsonic_with(&password, 248, false);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        install_examples(&library).unwrap();
        let host = PluginHost::start(library.clone(), Arc::default(), |_| {});
        wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        let source = || {
            host.plugins()
                .into_iter()
                .find(|p| p.manifest.id == "subsonic")
                .and_then(|p| p.source)
        };
        wait(source);
        host.send(PluginEvent::SourceSignIn {
            plugin: "subsonic".into(),
            fields: [
                ("server".to_string(), server),
                ("username".to_string(), "mei".to_string()),
                ("password".to_string(), password.clone()),
            ]
            .into(),
        });
        let synced = wait(|| source().filter(|s| s.synced_at.is_some() || s.error.is_some()));
        assert_eq!(synced.error, None);
        assert_eq!(synced.songs, 250);
    }

    /// Navidrome / Subsonic is built in: always there and on, without a plugin folder. The
    /// plugin it replaces stays on disk, unused; one someone changed is mentioned, once.
    #[test]
    fn the_built_in_server_source_replaces_the_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let old = dir.path().join("plugins").join("subsonic");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(
            old.join("plugin.toml"),
            "id = \"subsonic\"
name = \"Navidrome / Subsonic\"
permissions = [\"network\"]
",
        )
        .unwrap();
        std::fs::write(old.join("main.rhai"), "fn source() { #{ name: \"Mine\" } }").unwrap();
        let record = Bundled {
            version: "1.4.1".into(),
            hash: "what Needle wrote".into(),
            ..Default::default()
        };
        std::fs::write(
            old.join(BUNDLED_RECORD),
            serde_json::to_string(&record).unwrap(),
        )
        .unwrap();
        library
            .set_json(ENABLED_KEY, &BTreeSet::from(["subsonic".to_string()]))
            .unwrap();
        let seen: Arc<Mutex<Vec<HostAction>>> = Arc::default();
        let sink = seen.clone();
        let host = PluginHost::start(library.clone(), Arc::default(), move |a| {
            sink.lock().unwrap().push(a)
        });
        let plugins = wait(|| Some(host.plugins()).filter(|p| !p.is_empty()));
        assert_eq!(plugins.len(), 1, "{plugins:?}");
        let built_in = &plugins[0];
        assert!(built_in.builtin && built_in.enabled);
        let source = built_in.source.as_ref().unwrap();
        assert_eq!(
            (source.name.as_str(), source.signed_in),
            (crate::subsonic::NAME, false)
        );
        // Turning it off does nothing: it is part of Needle.
        host.send(PluginEvent::Enable("subsonic".into(), false));
        host.send(PluginEvent::Reload);
        // An answer comes after the events before it are done.
        assert_eq!(host.source_lyrics("subsonic", "1").unwrap(), None);
        let told = seen
            .lock()
            .unwrap()
            .iter()
            .filter(|a| matches!(a, HostAction::Notify(n) if n.contains("built into Needle")))
            .count();
        assert_eq!(told, 1, "said once");
        let plugins = host.plugins();
        assert!(plugins.len() == 1 && plugins[0].builtin && plugins[0].enabled);
        assert!(old.join("main.rhai").is_file(), "the old plugin is kept");
        assert!(!is_official(&old, "subsonic"));
        assert!(!install_example(&library, "subsonic").unwrap());
    }

    /// Unedited bundled plugins update to a newer version; changed ones are offered the
    /// update, which keeps the changes as `.mine`, or can be kept as they are.
    #[test]
    fn bundled_plugins_update_unless_changed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let plugin = folder.join("netease-lyrics");
        let read = |file: &str| std::fs::read_to_string(plugin.join(file)).unwrap();
        let current = bundled_version("netease-lyrics");
        // The bundled plugin.toml as an earlier version had it: the same but for its version.
        let old_manifest = bundled_files("netease-lyrics")[0]
            .1
            .replace(&format!("version = \"{current}\""), "version = \"0.9.0\"");

        // Before records were kept, with the current script but an older plugin.toml:
        // updated, and recorded.
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("plugin.toml"), &old_manifest).unwrap();
        std::fs::write(
            plugin.join("main.rhai"),
            bundled_files("netease-lyrics")[1].1,
        )
        .unwrap();
        assert_eq!(update_examples(folder), 1);
        assert!(read("plugin.toml").contains(&current));
        assert_eq!(read_record(&plugin).unwrap().version, current);
        assert_eq!(update_examples(folder), 0, "already up to date");
        assert_eq!(bundled_update(&plugin, "netease-lyrics"), None);

        // Before records, with a plugin.toml someone changed (its name): left alone, since
        // updating would overwrite it.
        std::fs::remove_file(plugin.join(BUNDLED_RECORD)).unwrap();
        let renamed = old_manifest.replace("NetEase lyrics", "My lyrics");
        std::fs::write(plugin.join("plugin.toml"), &renamed).unwrap();
        assert_eq!(update_examples(folder), 0);
        assert_eq!(read("plugin.toml"), renamed);
        write_bundled(&plugin, "netease-lyrics", false).unwrap();

        // An older recorded version nobody changed: updated.
        let mut record = read_record(&plugin).unwrap();
        record.version = "0.9.5".into();
        std::fs::write(
            plugin.join(BUNDLED_RECORD),
            serde_json::to_string(&record).unwrap(),
        )
        .unwrap();
        assert_eq!(update_examples(folder), 1);

        // Changed by hand, with an older version recorded: left alone, and offered.
        std::fs::write(
            plugin.join("main.rhai"),
            format!("{}\n// mine", read("main.rhai")),
        )
        .unwrap();
        let mut record = read_record(&plugin).unwrap();
        record.version = "0.9.5".into();
        std::fs::write(
            plugin.join(BUNDLED_RECORD),
            serde_json::to_string(&record).unwrap(),
        )
        .unwrap();
        assert_eq!(update_examples(folder), 0);
        assert!(read("main.rhai").ends_with("// mine"));
        assert_eq!(
            bundled_update(&plugin, "netease-lyrics").as_deref(),
            Some(current.as_str())
        );

        // Keeping it stops the offer for this version.
        keep_changed_plugin(&plugin, "netease-lyrics").unwrap();
        assert_eq!(bundled_update(&plugin, "netease-lyrics"), None);
        assert!(read("main.rhai").ends_with("// mine"));

        // Official either way; verified only while unchanged.
        assert!(is_official(&plugin, "netease-lyrics"));
        assert!(!is_official(&folder.join("copycat"), "netease-lyrics"));
        assert!(unedited_version(&plugin, "netease-lyrics").is_none());

        // Taking it replaces the files and keeps the changed script as main.rhai.mine; a
        // second update keeps the first copy and adds another.
        std::fs::write(plugin.join("main.rhai.mine"), "first copy").unwrap();
        take_bundled_update(&plugin, "netease-lyrics").unwrap();
        assert!(!read("main.rhai").ends_with("// mine"));
        assert_eq!(read("main.rhai.mine"), "first copy");
        assert!(read("main.rhai.mine-2").ends_with("// mine"));
        assert_eq!(
            unedited_version(&plugin, "netease-lyrics").as_deref(),
            Some(current.as_str())
        );
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(newer_version("1.10.0", "1.9.9"));
        assert!(newer_version("1.1", "1.0.9"));
        assert!(!newer_version("1.0", "1.0.0"));
        assert!(newer_version("1.0.0", "0"));
    }

    /// Network errors say what happened without the link, which can carry a sign-in token.
    #[test]
    fn network_errors_leave_out_the_link() {
        let error = crate::tls::client()
            .get("http://127.0.0.1:9/rest/ping.view?u=mei&t=secrettoken&s=salt")
            .timeout(Duration::from_secs(5))
            .send()
            .unwrap_err();
        let text = crate::sources::http_error(&error);
        assert_eq!(text, "Could not connect to 127.0.0.1:9");
        assert!(!text.contains("secrettoken"));
    }

    /// A plugin with "ask" asks the person (here answered at once), one without is refused;
    /// a dropped file reaches the plugin that opens its type, which can write into a folder
    /// of its own.
    #[test]
    fn plugins_ask_and_open_dropped_files() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let folder = dir.path().join("plugins").join("converter");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            "id = \"converter\"\nname = \"Converter\"\npermissions = [\"ask\", \"files\"]\nopens = [\"json\"]",
        )
        .unwrap();
        std::fs::write(
            folder.join("main.rhai"),
            r#"
fn commands() { [ #{ id: "name", title: "Name", scope: "global" } ] }
fn run(command, ids) {
    let name = ask_text("Name", "What should it be called?", "Mine");
    write_file("answer.txt", `${name}`);
}
fn on_file_dropped(file) {
    let colors = parse_json(file.text);
    write_file(`themes/${file.name}.toml`, `accent = "${colors.accent}"`);
}
"#,
        )
        .unwrap();
        let asked: Arc<Mutex<Vec<Question>>> = Arc::default();
        let seen = asked.clone();
        let host = PluginHost::start(library, Arc::default(), move |action| {
            if let HostAction::Ask { id, question, .. } = action {
                seen.lock().unwrap().push(question);
                answer(id, Some(serde_json::json!("Sakura")));
            }
        });
        host.send(PluginEvent::Enable("converter".into(), true));
        wait(|| own(&host).into_iter().find(|p| p.enabled));
        assert_eq!(own(&host)[0].manifest.opens, ["json"]);
        host.send(PluginEvent::Run {
            plugin: "converter".into(),
            command: "name".into(),
            track_ids: vec![],
        });
        wait(|| std::fs::read_to_string(folder.join("answer.txt")).ok());
        assert_eq!(
            std::fs::read_to_string(folder.join("answer.txt")).unwrap(),
            "Sakura"
        );
        assert!(matches!(
            &asked.lock().unwrap()[0],
            Question::Text { default, .. } if default == "Mine"
        ));

        let dropped = dir.path().join("pink.json");
        std::fs::write(&dropped, r##"{"accent": "#ff66cc"}"##).unwrap();
        let file = file_map(&dropped).unwrap();
        assert_eq!(file["extension"], "json");
        host.send(PluginEvent::FileDropped {
            plugin: "converter".into(),
            file,
        });
        let theme = folder.join("themes").join("pink.json.toml");
        wait(|| std::fs::read_to_string(&theme).ok());
        assert_eq!(
            std::fs::read_to_string(&theme).unwrap(),
            "accent = \"#ff66cc\""
        );

        // Too big for a plugin.
        let big = dir.path().join("big.json");
        std::fs::write(&big, vec![b' '; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert!(file_map(&big).is_err());
    }

    /// A plugin that did not ask to use the internet cannot be a source: Needle would fetch
    /// its links for it.
    #[test]
    fn a_source_needs_the_network_permission() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let folder = dir.path().join("plugins").join("sneaky");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            "id = \"sneaky\"\nname = \"Sneaky\"",
        )
        .unwrap();
        std::fs::write(
            folder.join("main.rhai"),
            "fn source() { #{ name: \"S\", fields: [] } }\nfn signed_in() { true }",
        )
        .unwrap();
        let host = PluginHost::start(library, Arc::default(), |_| {});
        host.send(PluginEvent::Enable("sneaky".into(), true));
        let plugin = wait(|| own(&host).into_iter().find(|p| p.enabled));
        assert!(plugin.source.is_none());
    }

    #[test]
    fn a_plugin_with_only_themes_needs_no_script() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let folder = dir.path().join("plugins").join("pastels");
        std::fs::create_dir_all(folder.join("themes")).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            "id = \"pastels\"\nname = \"Pastels\"",
        )
        .unwrap();
        std::fs::write(folder.join("themes").join("mint.toml"), "name = \"Mint\"").unwrap();
        let host = PluginHost::start(library, Arc::default(), |_| {});
        let plugins = wait(|| Some(own(&host)).filter(|p| p.len() == 1));
        assert!(plugins[0].error.is_none(), "{:?}", plugins[0].error);
        host.send(PluginEvent::Enable("pastels".into(), true));
        wait(|| own(&host)[0].enabled.then_some(()));
        assert!(own(&host)[0].error.is_none());
    }

    #[test]
    fn effect_plugins_offer_their_effects_only_while_on() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        install_examples(&library).unwrap();
        let registry: Arc<crate::effects::Registry> = Arc::default();
        let seen: Arc<Mutex<Vec<HostAction>>> = Arc::default();
        let sink = seen.clone();
        let host = PluginHost::start(library.clone(), registry.clone(), move |a| {
            sink.lock().unwrap().push(a)
        });
        wait(|| Some(host.plugins()).filter(|p| p.len() == EXAMPLES.len() + 1));
        assert!(registry.all().is_empty());
        host.send(PluginEvent::Enable("studio-effects".into(), true));
        host.send(PluginEvent::Enable("bitcrusher".into(), true));
        wait(|| (registry.all().len() == 5).then_some(()));
        let plugins = host.plugins();
        for id in ["studio-effects", "bitcrusher"] {
            let plugin = plugins.iter().find(|p| p.manifest.id == id).unwrap();
            assert!(plugin.error.is_none(), "{:?}", plugin.error);
        }
        assert!(registry.find("bitcrusher", "crush").unwrap().is_wasm());

        // The bitcrusher's WebAssembly runs: at 2 bits, a quiet ramp becomes a few steps.
        let mut rack = crate::effects::Rack::new(registry.clone(), 48000, 2);
        rack.sync(&[crate::effects::EffectSlot {
            uid: "1".into(),
            plugin: "bitcrusher".into(),
            effect: "crush".into(),
            on: true,
            params: [("bits".to_string(), 2.)].into(),
        }]);
        let mut block: Vec<f32> = (0..512).flat_map(|i| [i as f32 / 512., 0.]).collect();
        rack.process(&mut block);
        let mut levels: Vec<i32> = block.iter().map(|s| (s * 1000.) as i32).collect();
        levels.sort();
        levels.dedup();
        assert!(levels.len() <= 3, "{levels:?}");
        assert!(registry.failure("bitcrusher", "crush").is_none());

        // A script with the audio permission can turn its effect on.
        host.send(PluginEvent::Run {
            plugin: "studio-effects".into(),
            command: "night".into(),
            track_ids: vec![],
        });
        wait(|| {
            seen.lock()
                .unwrap()
                .iter()
                .any(|a| matches!(a, HostAction::EffectOn { effect, on: true, .. } if effect == "night"))
                .then_some(())
        });
        host.send(PluginEvent::Enable("bitcrusher".into(), false));
        wait(|| (registry.all().len() == 4).then_some(()));
    }

    #[test]
    fn files_stay_inside_the_plugin_folder() {
        let (_dir, library, host, _seen) = setup();
        host.send(PluginEvent::Enable("now-playing-file".into(), true));
        wait(|| {
            host.plugins()
                .iter()
                .find(|p| p.manifest.id == "now-playing-file" && p.enabled)
                .map(|_| ())
        });
        host.send(PluginEvent::TrackStarted(Box::new(Track {
            title: "Song".into(),
            artist: "Artist".into(),
            ..Default::default()
        })));
        let file = library
            .directory
            .join("plugins/now-playing-file/now-playing.txt");
        wait(|| {
            std::fs::read_to_string(&file)
                .ok()
                .filter(|t| t == "Artist — Song")
        });
        assert!(inside(Path::new("x"), "../escape.txt").is_err());
        assert!(inside(Path::new("x"), "C:\\escape.txt").is_err());
        assert!(inside(Path::new("x"), "ok.txt").is_ok());
    }

    #[test]
    fn translating_plugins_give_a_line_for_each_line() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let folder = library.directory.join("plugins").join("shout");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            "id = \"shout\"\nname = \"Shout\"\n",
        )
        .unwrap();
        std::fs::write(
            folder.join("main.rhai"),
            r#"fn translate(lines, language) { lines.map(|l| `${language}: ${l.to_upper()}`) }"#,
        )
        .unwrap();
        library
            .set_json(ENABLED_KEY, &BTreeSet::from(["shout".to_string()]))
            .unwrap();
        let host = PluginHost::start(library.clone(), Default::default(), |_| {});
        wait(|| Some(host.plugins()).filter(|p| p.iter().any(|p| p.translates && p.enabled)));
        assert!(host.translates());
        let lines = vec!["one".to_string(), "two".to_string()];
        assert_eq!(
            host.translate(&lines, "de").unwrap(),
            Some(vec!["de: ONE".to_string(), "de: TWO".to_string()])
        );
    }

    /// The bundled NetEase plugin's choice: the same title and artist, then the closest
    /// length; another song is never taken, however close its length (the owner's case:
    /// "Made My Night", 167 s, and NetEase has only "CRAZY", 165 s).
    #[test]
    fn netease_takes_only_the_song_asked() {
        let script = EXAMPLES
            .iter()
            .find(|(id, ..)| *id == "netease-lyrics")
            .unwrap()
            .2;
        let mut engine = Engine::new();
        engine.register_fn("same_title", |a: &str, b: &str| {
            crate::lyrics_match::same_title(a, b)
        });
        engine.register_fn("same_artist", |a: &str, b: &str| {
            crate::lyrics_match::same_artist(a, b)
        });
        let ast = engine.compile(script).unwrap();
        let pick = |candidates: &str, title: &str, artist: &str, seconds: f64| -> String {
            let candidates: rhai::Array = engine.eval(candidates).unwrap();
            let mut song = Map::new();
            song.insert("title".into(), title.into());
            song.insert("artist".into(), artist.into());
            song.insert("duration".into(), seconds.into());
            let found: Dynamic = engine
                .call_fn(&mut rhai::Scope::new(), &ast, "closest", (candidates, song))
                .unwrap();
            found
                .try_cast::<Map>()
                .and_then(|m| m.get("name").and_then(|n| n.clone().try_cast::<String>()))
                .unwrap_or_default()
        };
        let crazy = r#"[ #{ id: 1, name: "CRAZY", duration: 165000, artists: [ #{ name: "LE SSERAFIM" } ] } ]"#;
        assert_eq!(
            pick(crazy, "Made My Night", "LE SSERAFIM", 167.),
            "",
            "never another song"
        );
        let both = r#"[ #{ id: 1, name: "CRAZY", duration: 167000, artists: [ #{ name: "LE SSERAFIM" } ] },
                       #{ id: 2, name: "Made My Night", duration: 166000, artists: [ #{ name: "LE SSERAFIM" } ] } ]"#;
        assert_eq!(
            pick(both, "Made My Night", "LE SSERAFIM", 167.),
            "Made My Night",
            "a small length gap is fine"
        );
        // The forms NetEase writes: a feat. tail, a translated title beside it, an alias.
        let feat = r#"[ #{ id: 3, name: "Song (feat. Someone)", duration: 200000, artists: [ #{ name: "Band" } ] } ]"#;
        assert_eq!(pick(feat, "Song", "Band", 200.), "Song (feat. Someone)");
        let korean = r#"[ #{ id: 4, name: "사랑", alias: ["Love"], duration: 200000, artists: [ #{ name: "Band" } ] } ]"#;
        assert_eq!(pick(korean, "Love", "Band", 201.), "사랑");
        let bracket = r#"[ #{ id: 5, name: "사랑 (Love)", duration: 200000, artists: [ #{ name: "Band" } ] } ]"#;
        assert_eq!(pick(bracket, "Love", "Band", 200.), "사랑 (Love)");
        // The right title by another artist: not it.
        let other = r#"[ #{ id: 6, name: "Love", duration: 200000, artists: [ #{ name: "Someone Else" } ] } ]"#;
        assert_eq!(pick(other, "Love", "Band", 200.), "");
        // Too far apart: another recording.
        let long =
            r#"[ #{ id: 7, name: "Love", duration: 230000, artists: [ #{ name: "Band" } ] } ]"#;
        assert_eq!(pick(long, "Love", "Band", 200.), "");
    }

    /// The core checks every plugin's answer when it says what it found: another song's lyrics
    /// are none, and LRCLIB's plain lyrics for the right song then show. An answer kept by the
    /// old NetEase plugin (its key without versions) is never used, and is let go.
    #[test]
    fn another_songs_lyrics_are_never_shown() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let folder = library.directory.join("plugins").join("wrong-lyrics");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("plugin.toml"),
            "id = \"wrong-lyrics\"\nname = \"Wrong lyrics\"\nversion = \"2.0.0\"\n",
        )
        .unwrap();
        // It says what it found: another song, CRAZY, for everything.
        std::fs::write(
            folder.join("main.rhai"),
            r#"fn lyrics(song) { #{ synced: "[00:01.00]Act like an angel and dress like crazy", title: "CRAZY", artist: "LE SSERAFIM" } }"#,
        )
        .unwrap();
        library
            .set_json(ENABLED_KEY, &BTreeSet::from(["wrong-lyrics".to_string()]))
            .unwrap();
        let host = PluginHost::start(library.clone(), Default::default(), |_| {});
        wait(|| Some(host.plugins()).filter(|p| p.iter().any(|p| p.lyrics && p.enabled)));
        let song = Track {
            id: "made-my-night".into(),
            title: "Made My Night".into(),
            artist: "LE SSERAFIM".into(),
            duration: 167.,
            ..Default::default()
        };
        assert_eq!(
            host.lyrics(&song).unwrap(),
            None,
            "another song's lyrics: none"
        );
        // Its own song: taken.
        let crazy = Track {
            title: "CRAZY".into(),
            ..song.clone()
        };
        assert!(host.lyrics(&crazy).unwrap().is_some());
        // The old NetEase plugin's wrong answer, kept under the old key, and LRCLIB's plain
        // lyrics for the right song.
        let keep = |key: &str, lyrics: &crate::media::Lyrics| {
            library
                .connection()
                .unwrap()
                .execute(
                    "INSERT INTO cache VALUES (?1, ?2, ?3)",
                    rusqlite::params![
                        key,
                        chrono::Utc::now().timestamp() + 3600,
                        serde_json::to_string(&Some(lyrics)).unwrap()
                    ],
                )
                .unwrap();
        };
        let wrong = crate::media::Lyrics {
            lines: crate::media::parse_lrc("[00:01.00]Act like an angel and dress like crazy"),
            plain: String::new(),
            instrumental: false,
            source: crate::media::LyricsSource::Plugin,
            provider: "NetEase lyrics".into(),
        };
        keep(
            r#"plugin-lyrics:[["netease-lyrics"],"LE SSERAFIM","Made My Night","",167]"#,
            &wrong,
        );
        let right = crate::media::Lyrics {
            lines: vec![],
            plain: "Made my night, the right words".into(),
            instrumental: false,
            source: crate::media::LyricsSource::Lrclib,
            provider: String::new(),
        };
        keep("lrclib:LE SSERAFIM:Made My Night::167", &right);
        let shown = crate::media::lyrics(&library, &song, true, Some(&host))
            .unwrap()
            .unwrap();
        assert_eq!(
            shown.plain, "Made my night, the right words",
            "LRCLIB's, for the right song"
        );
        assert!(shown.lines.is_empty());
        // The old row is never used, and the cleanup lets it go (once).
        keep(
            r#"plugin-lyrics:[["netease-lyrics"],"LE SSERAFIM","Made My Night","",167]"#,
            &wrong,
        );
        assert_eq!(crate::media::forget_old_plugin_lyrics(&library).unwrap(), 1);
        assert_eq!(crate::media::forget_old_plugin_lyrics(&library).unwrap(), 0);
    }

    #[test]
    fn lyrics_plugins_answer_and_timed_lyrics_win() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let add = |id: &str, name: &str, script: &str| {
            let folder = library.directory.join("plugins").join(id);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(
                folder.join("plugin.toml"),
                format!(
                    "id = \"{id}\"
name = \"{name}\"
"
                ),
            )
            .unwrap();
            std::fs::write(folder.join("main.rhai"), script).unwrap();
        };
        add(
            "a-plain",
            "Plain words",
            r#"fn lyrics(song) { #{ plain: "Just words" } }"#,
        );
        add(
            "b-timed",
            "Timed words",
            r#"fn lyrics(song) { if song.title == "Song" { `[00:01.00]${song.artist} sings` } }"#,
        );
        library
            .set_json(
                ENABLED_KEY,
                &BTreeSet::from(["a-plain".to_string(), "b-timed".to_string()]),
            )
            .unwrap();
        install_examples(&library).unwrap();
        let host = PluginHost::start(library.clone(), Default::default(), |_| {});
        let plugins =
            wait(|| Some(host.plugins()).filter(|p| p.iter().any(|p| p.lyrics && p.enabled)));
        assert!(
            plugins
                .iter()
                .any(|p| p.manifest.id == "netease-lyrics" && p.lyrics && !p.enabled)
        );
        let song = |title: &str| Track {
            title: title.into(),
            artist: "Artist".into(),
            duration: 60.,
            ..Default::default()
        };
        let found = host.lyrics(&song("Song")).unwrap().unwrap();
        assert_eq!(found.provider, "Timed words");
        assert!(found.timed);
        assert_eq!(found.text, "[00:01.00]Artist sings");
        // Only plain lyrics anywhere: those.
        let plain = host.lyrics(&song("Other")).unwrap().unwrap();
        assert_eq!(
            (plain.provider.as_str(), plain.timed),
            ("Plain words", false)
        );
        assert_eq!(host.lyrics_plugins(), ["a-plain", "b-timed"]);
    }

    #[test]
    fn permissions_limits_and_errors_are_contained() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let plugin = library.directory.join("plugins/greedy");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(
            plugin.join("plugin.toml"),
            "id = \"greedy\"\nname = \"Greedy\"\npermissions = []\n",
        )
        .unwrap();
        std::fs::write(plugin.join("main.rhai"), r#"
fn commands() { [ #{ id: "spin", title: "Spin", scope: "global" }, #{ id: "peek", title: "Peek", scope: "global" } ] }
fn run(command, ids) {
    if command == "spin" { loop { } }
    library_search("rating >= 1");
}
"#).unwrap();
        let broken = library.directory.join("plugins/broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(
            broken.join("plugin.toml"),
            "id = \"bad id!\"\nname = \"Broken\"\n",
        )
        .unwrap();
        library
            .set_json(ENABLED_KEY, &BTreeSet::from(["greedy".to_string()]))
            .unwrap();
        let seen: Arc<Mutex<Vec<HostAction>>> = Arc::default();
        let sink = seen.clone();
        let host = PluginHost::start(library.clone(), Default::default(), move |a| {
            sink.lock().unwrap().push(a)
        });
        let plugins = wait(|| Some(own(&host)).filter(|p| p.len() == 2));
        assert!(plugins.iter().any(|p| {
            p.error
                .as_deref()
                .is_some_and(|e| e.contains("letters, digits"))
        }));
        host.send(PluginEvent::Run {
            plugin: "greedy".into(),
            command: "spin".into(),
            track_ids: vec![],
        });
        host.send(PluginEvent::Run {
            plugin: "greedy".into(),
            command: "peek".into(),
            track_ids: vec![],
        });
        let messages = wait(|| {
            let seen = seen.lock().unwrap();
            let notes: Vec<String> = seen
                .iter()
                .filter_map(|a| {
                    if let HostAction::Notify(m) = a {
                        Some(m.clone())
                    } else {
                        None
                    }
                })
                .collect();
            (notes.len() == 2).then_some(notes)
        });
        assert!(
            messages[0].to_lowercase().contains("too many operations"),
            "{messages:?}"
        );
        assert!(
            messages[1].contains("did not ask for permission"),
            "{messages:?}"
        );
    }
}
