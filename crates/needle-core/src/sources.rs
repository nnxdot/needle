//! Music sources: songs a plugin brings from a server (Subsonic, Navidrome, …), streamed
//! instead of read from a file on this computer.
//!
//! A source song is a library track whose path is `source://<plugin>/<id>`. Its id is made
//! from that path, so syncing again keeps its ratings, plays, and playlists. To play it,
//! Needle asks the plugin for a stream link and downloads the song into a cache folder while
//! the decoder reads what has arrived. A finished download stays in the cache (up to
//! `CACHE_LIMIT`), so playing it again needs no network.
use crate::{database::Library, model::Track};
use anyhow::{Context, Result, bail};
use rodio::Source;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, LazyLock, Mutex, RwLock},
    time::{Duration, Instant, SystemTime},
};

pub const SCHEME: &str = "source://";
/// The most the stream cache keeps; the songs played longest ago go first.
pub const CACHE_LIMIT: u64 = 2 << 30;
/// How long a stream may stall before playback gives up.
const STALL: Duration = Duration::from_secs(30);
/// How long a dropped stream is asked for again, from where it stopped, before playback gives
/// up: a locked phone's Wi-Fi can sleep for a while, and a train goes through tunnels.
const GIVE_UP: Duration = Duration::from_secs(5 * 60);
/// The least time between two fresh links for one song (DESIGN part 18: a changed network
/// refuses the old link; one fresh link for each refusal, never faster than this).
#[cfg(not(test))]
const FRESH_GAP: Duration = Duration::from_secs(10);
#[cfg(test)]
const FRESH_GAP: Duration = Duration::from_millis(400);

/// A network error in plain words, without the link: a source's links carry sign-in tokens,
/// which must not end up on screen or in the log.
pub fn http_error(error: &reqwest::Error) -> String {
    let host = error
        .url()
        .and_then(|u| {
            u.host_str()
                .map(|h| u.port().map_or(h.to_string(), |p| format!("{h}:{p}")))
        })
        .unwrap_or_else(|| "the server".into());
    if error.is_timeout() {
        format!("{host} did not answer in time")
    } else if error.is_connect() {
        format!("Could not connect to {host}")
    } else if let Some(status) = error.status() {
        format!("{host} answered {status}")
    } else {
        format!("The connection to {host} failed")
    }
}

/// A song as a source plugin describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    /// The artists one by one, in credit order, when the source gives them.
    pub artists: Vec<crate::model::ArtistCredit>,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
    pub year: i64,
    pub track: i64,
    pub disc: i64,
    pub duration: f64,
    /// File type, such as "flac" or "mp3".
    pub format: String,
    /// Kilobits per second.
    pub bitrate: i64,
    pub sample_rate: i64,
    pub bit_depth: i64,
    pub channels: i64,
    pub size: i64,
    /// A link to the cover, if the server has one.
    pub cover: String,
    /// The server's name for the cover. Songs that share it share one download, even when
    /// their links differ (a link can carry a new sign-in code each time).
    pub cover_id: String,
    pub musicbrainz_id: String,
    /// A catalogue source's own ids for it, when its list gives them (`artist_id`,
    /// `album_id`, `video_id`, `web_url`): kept on its row.
    pub ids: crate::model::CatalogueIds,
}

impl Song {
    /// Covers arriving through a library sync and a playlist share a download.
    /// IDs from different sources may look identical in a delayed batch.
    pub(crate) fn cover_key(&self, plugin: &str) -> String {
        let key = if self.cover_id.is_empty() {
            &self.cover
        } else {
            &self.cover_id
        };
        format!("{plugin}\0{key}")
    }

    /// Read a song from a plugin's map. Numbers may come as numbers or as text.
    pub fn from_value(value: &Value) -> Option<Self> {
        let text = |key: &str| match &value[key] {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let number = |key: &str| match &value[key] {
            Value::Number(n) => n.as_f64().unwrap_or(0.),
            // "NaN" and "inf" parse as numbers but cannot be stored.
            Value::String(s) => s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .unwrap_or(0.),
            _ => 0.,
        };
        let song = Self {
            id: text("id"),
            title: text("title"),
            artist: text("artist"),
            artists: crate::model::artist_credits(&value["artists"]),
            album: text("album"),
            album_artist: text("album_artist"),
            genre: text("genre"),
            year: number("year") as i64,
            track: number("track") as i64,
            disc: number("disc") as i64,
            duration: number("duration"),
            format: text("format").to_lowercase(),
            bitrate: number("bitrate") as i64,
            sample_rate: number("sample_rate") as i64,
            bit_depth: number("bit_depth") as i64,
            channels: number("channels") as i64,
            size: number("size") as i64,
            cover: text("cover"),
            cover_id: text("cover_id"),
            musicbrainz_id: text("musicbrainz_id"),
            ids: crate::model::CatalogueIds {
                artist_id: text("artist_id"),
                album_id: text("album_id"),
                video_id: text("video_id"),
                web_url: crate::catalogue::web_url(&text("web_url")),
                ..Default::default()
            },
        };
        (!song.id.is_empty() && !song.title.is_empty()).then_some(song)
    }
}

/// The path of a source song.
pub fn path_for(plugin: &str, id: &str) -> String {
    let mut encoded = String::new();
    for c in id.chars() {
        match c {
            '%' | '/' | '#' | '\\' | '?' => encoded += &format!("%{:02X}", c as u32),
            c => encoded.push(c),
        }
    }
    format!("{SCHEME}{plugin}/{encoded}")
}

/// The plugin and server id of a source song's path.
pub fn parse_path(path: &str) -> Option<(&str, String)> {
    let rest = path.strip_prefix(SCHEME)?;
    let (plugin, encoded) = rest.split_once('/')?;
    if !crate::plugin_link::valid_id(plugin) {
        return None;
    }
    let mut id = String::new();
    let mut chars = encoded.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            let hex: String = chars.by_ref().take(2).collect();
            id.push(
                u32::from_str_radix(&hex, 16)
                    .ok()
                    .and_then(char::from_u32)?,
            );
        } else {
            id.push(c);
        }
    }
    Some((plugin, id))
}

/// The library id of a source song: the same every time it is synced.
pub fn track_id(plugin: &str, id: &str) -> String {
    let hash = blake3::hash(path_for(plugin, id).as_bytes()).to_hex();
    format!("src-{}", &hash[..32])
}

/// The rule that lists one source's songs.
pub fn rule(plugin: &str) -> String {
    format!("path starts with \"{SCHEME}{plugin}/\"")
}

/// A library track for `song`.
pub fn to_track(plugin: &str, song: &Song, now: i64) -> Track {
    Track {
        id: track_id(plugin, &song.id),
        path: path_for(plugin, &song.id),
        title: song.title.clone(),
        artist: song.artist.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        album_artist: song.album_artist.clone(),
        genre: song.genre.clone(),
        year: song.year,
        track_number: song.track,
        disc: song.disc,
        duration: song.duration,
        sample_rate: song.sample_rate,
        bit_depth: song.bit_depth,
        channels: song.channels,
        format: song.format.to_uppercase(),
        bitrate: song.bitrate,
        added_at: now,
        modified_at: now,
        file_size: song.size,
        musicbrainz_id: Some(song.musicbrainz_id.clone()).filter(|m| !m.is_empty()),
        catalogue: (song.ids != crate::model::CatalogueIds::default()).then(|| song.ids.clone()),
        ..Default::default()
    }
}

/// What a sync changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Synced {
    pub added: usize,
    pub updated: usize,
    /// Songs the server no longer has; they stay in the library, marked missing.
    pub gone: usize,
    /// Songs the server no longer has that left the library (Refresh everything).
    pub removed: usize,
    /// Tracks without a cover yet: the track, the link to fetch it from, and which cover it is
    /// (tracks with the same one share a download).
    pub covers: Vec<(String, String, String)>,
}

/// Bring the library in step with the full list of a source's songs.
pub fn apply(library: &Library, plugin: &str, songs: &[Song]) -> Result<Synced> {
    apply_with(library, plugin, songs, false)
}

/// `apply`, or with `full` ("Refresh everything"): every song's cover is fetched again (a
/// cover changed on the server comes in), moving covers are looked for again, and songs the
/// server no longer has leave the library instead of staying, marked missing. An empty list
/// removes nothing (a server that lists nothing for a moment must not empty the library).
pub fn apply_with(library: &Library, plugin: &str, songs: &[Song], full: bool) -> Result<Synced> {
    let remove_missing = full && !songs.is_empty();
    let now = chrono::Utc::now().timestamp();
    let mut db = library.connection()?;
    let mut existing: HashMap<String, Track> = HashMap::new();
    {
        let mut statement = db.prepare(
            "SELECT data,rating,play_count,last_played,missing FROM tracks WHERE path >= ?1 AND path < ?2",
        )?;
        let prefix = format!("{SCHEME}{plugin}/");
        let end = format!("{SCHEME}{plugin}0");
        for track in statement.query_map([&prefix, &end], Library::row_track)? {
            let track = track?;
            existing.insert(track.id.clone(), track);
        }
    }
    let mut synced = Synced::default();
    let mut seen = std::collections::HashSet::new();
    let mut moving_covers = std::collections::HashSet::new();
    // Take the playlist lock before SQLite's write lock, as a playlist save does.
    let write = remove_missing.then(crate::server_playlists::writing);
    // Defer the write lock until the first change. All changes, including missing
    // flags and the sync timestamp, must roll back together on either kind of sync.
    let tx = db.transaction()?;
    for song in songs {
        let mut track = to_track(plugin, song, now);
        if !seen.insert(track.id.clone()) {
            continue;
        }
        match existing.get(&track.id) {
            Some(old) => {
                track.added_at = old.added_at;
                track.modified_at = old.modified_at;
                track.rating = old.rating;
                track.play_count = old.play_count;
                track.last_played = old.last_played;
                track.artwork = old.artwork.clone();
                track.replay_gain = old.replay_gain;
                track.replay_peak = old.replay_peak;
                track.bpm = old.bpm;
                // A sync's list rarely carries a catalogue source's ids: the row's pair, page
                // and ids stay unless the list gives new ones.
                track.catalogue = crate::model::CatalogueIds::merged(
                    old.catalogue.as_ref(),
                    track.catalogue.as_ref(),
                );
                if track != *old {
                    synced.updated += 1;
                    track.modified_at = now;
                    Library::upsert_on(&tx, &track)?;
                }
            }
            None => {
                synced.added += 1;
                Library::upsert_on(&tx, &track)?;
            }
        }
        if full {
            moving_covers.extend(crate::media::server_moving_cover_key(&track));
        }
        if (full || track.artwork.is_none()) && !song.cover.is_empty() {
            let key = song.cover_key(plugin);
            synced
                .covers
                .push((track.id.clone(), song.cover.clone(), key));
        }
    }
    let mut removed = std::collections::HashSet::new();
    for (id, old) in &existing {
        if seen.contains(id) {
            continue;
        }
        if remove_missing {
            tx.execute("DELETE FROM tracks WHERE id=?", [id])?;
            tx.execute("DELETE FROM features WHERE track_id=?", [id])?;
            removed.insert(id.clone());
        } else if !old.missing {
            tx.execute("UPDATE tracks SET missing=1 WHERE id=?", [id])?;
            synced.gone += 1;
        }
    }
    synced.removed = removed.len();
    // Playlists let go of the songs that left (listening history keeps them by name).
    if !removed.is_empty() {
        let prune = |ids: &mut Vec<String>| {
            let before = ids.len();
            ids.retain(|id| !removed.contains(id));
            ids.len() != before
        };
        for mut playlist in Library::playlists_on(&tx)? {
            let mut changed = prune(&mut playlist.track_ids);
            // Prune the last synced list too, so cleanup is not sent as a user edit.
            if let Some(link) = &mut playlist.server {
                changed |= prune(&mut link.songs);
            }
            if changed {
                Library::store_playlist_on(&tx, &playlist)?;
            }
        }
    }
    Library::set_json_on(&tx, &format!("source-synced:{plugin}"), &now)?;
    tx.commit()?;
    drop(write);
    // Files cannot roll back. Clear each album once, after releasing the writer.
    for key in moving_covers {
        crate::media::forget_server_moving_cover_by_key(library, &key);
    }
    Ok(synced)
}

/// Mark every song of a source missing (after signing out); syncing again brings them back.
pub fn forget(library: &Library, plugin: &str) -> Result<usize> {
    let prefix = format!("{SCHEME}{plugin}/");
    let end = format!("{SCHEME}{plugin}0");
    Ok(library.connection()?.execute(
        "UPDATE tracks SET missing=1 WHERE path >= ?1 AND path < ?2",
        [prefix, end],
    )?)
}

/// How many songs a source has in the library (not counting ones marked missing), and when
/// it was last synced.
pub fn status(library: &Library, plugin: &str) -> (usize, Option<i64>) {
    let prefix = format!("{SCHEME}{plugin}/");
    let end = format!("{SCHEME}{plugin}0");
    let count = library
        .connection()
        .and_then(|db| {
            Ok(db.query_row(
                "SELECT count(*) FROM tracks WHERE path >= ?1 AND path < ?2 AND missing=0",
                [prefix, end],
                |r| r.get::<_, i64>(0),
            )?)
        })
        .unwrap_or(0);
    let synced = library
        .get_json(&format!("source-synced:{plugin}"))
        .ok()
        .flatten();
    (count as usize, synced)
}

/// Covers from music servers still to download.
static COVERS_LEFT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many covers from music servers are still on their way.
pub fn covers_left() -> usize {
    COVERS_LEFT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Download covers, several at once and one per cover, and give them to their tracks.
/// `progress` is called every second while covers arrive, so views can show them.
pub fn fetch_covers(
    library: &Library,
    covers: &[(String, String, String)],
    progress: impl Fn() + Sync,
) -> usize {
    let Ok(client) = crate::integrations::client() else {
        return 0;
    };
    let mut by_cover: HashMap<&str, (&str, Vec<&str>)> = HashMap::new();
    for (track, link, key) in covers {
        by_cover
            .entry(key)
            .or_insert_with(|| (link, vec![]))
            .1
            .push(track);
    }
    let jobs = Mutex::new(by_cover.into_values().collect::<Vec<_>>());
    let count = jobs.lock().unwrap_or_else(|e| e.into_inner()).len();
    COVERS_LEFT.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::atomic::AtomicUsize::new(0);
    let told = Mutex::new(Instant::now());
    std::thread::scope(|scope| {
        // Servers make each small cover on request, so several at once hide the wait.
        for _ in 0..count.min(12) {
            scope.spawn(|| {
                loop {
                    let Some((link, tracks)) = jobs.lock().unwrap_or_else(|e| e.into_inner()).pop()
                    else {
                        break;
                    };
                    let saved = (|| -> Result<PathBuf> {
                        crate::request_cap::ask("cover", link).map_err(anyhow::Error::msg)?;
                        let response = client
                            .get(link)
                            .timeout(Duration::from_secs(20))
                            .send()?
                            .error_for_status()?;
                        let mut bytes = vec![];
                        response.take(20 * 1024 * 1024).read_to_end(&mut bytes)?;
                        if bytes.len() < 64 {
                            bail!("not an image");
                        }
                        let path = library
                            .directory
                            .join("artwork")
                            .join(format!("{}.img", blake3::hash(&bytes).to_hex()));
                        if !path.exists() {
                            std::fs::write(&path, &bytes)?;
                        }
                        Ok(path)
                    })();
                    COVERS_LEFT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                    let path = match saved {
                        Ok(path) => path,
                        Err(error) => {
                            // A few, not thousands, when a whole server's covers fail alike.
                            if failed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3 {
                                crate::logfile::warn(format!(
                                    "A cover from a music server: {error:#}"
                                ));
                            }
                            continue;
                        }
                    };
                    let given = library.set_artwork(&tracks, &path.to_string_lossy());
                    done.fetch_add(given.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
                    // A moving picture is the album's moving cover too (one file for
                    // both; nothing is fetched again for it).
                    if let Some(track) = tracks
                        .iter()
                        .find_map(|id| library.track(id).ok().flatten())
                    {
                        crate::media::keep_moving_still_cover(library, &track);
                    }
                    let mut last = told.lock().unwrap_or_else(|e| e.into_inner());
                    if last.elapsed() > Duration::from_secs(1) {
                        *last = Instant::now();
                        drop(last);
                        progress();
                    }
                }
            });
        }
    });
    done.into_inner()
}

// ---- Streaming ----------------------------------------------------------------------------

pub type Resolver = dyn Fn(&str, &str) -> Result<String> + Send + Sync;
static RESOLVER: RwLock<Option<Arc<Resolver>>> = RwLock::new(None);

/// A stream link with what goes with it: when it stops working, the file type, and headers to
/// send with every request for it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Link {
    pub url: String,
    /// Unix seconds; past it, the source is asked for a new link before the next request.
    pub expires_at: Option<i64>,
    pub format: Option<String>,
    pub headers: Vec<(String, String)>,
    /// The source wants the song in one open request (`Range: bytes=N-`), not in bounded parts
    /// of [`CHUNK`] (the default for a catalogue source's link).
    #[serde(default)]
    pub open_ended: bool,
    /// The stream's bitrate in kbps, when the source says (see [`kbps`]).
    #[serde(default)]
    pub bitrate: Option<u32>,
}

/// A bitrate a source gave, in kbps: a number under 16 000 is kbps already, a bigger one is
/// bits per second (as YouTube's formats give it). None for none, zero, or nonsense.
pub fn kbps(number: Option<f64>) -> Option<u32> {
    let n = number.filter(|n| n.is_finite() && *n > 0.)?;
    let kbps = if n >= 16_000. { n / 1000. } else { n };
    Some(kbps.round().min(f64::from(u32::MAX)) as u32).filter(|k| *k > 0)
}

/// The size of one request for a catalogue source's link: a service may slow down a request
/// for the whole rest of a file to a crawl, and answer bounded parts at full speed. (Tests use
/// small parts, so a small test file comes in several.)
#[cfg(not(test))]
pub const CHUNK: u64 = 512 * 1024;
#[cfg(test)]
pub const CHUNK: u64 = 16 * 1024;
/// Tests: the file a link is for, for the time line ("video-sound/v1").
#[cfg(test)]
fn test_name(url: &str) -> String {
    let path = url
        .split("//")
        .nth(1)
        .and_then(|r| r.split_once('/'))
        .map_or("", |(_, p)| p);
    path.split('?').next().unwrap_or_default().to_string()
}

/// Tests: the part size, when one measures with the real one (`CHUNK` otherwise).
#[cfg(test)]
pub(crate) static TEST_CHUNK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn chunk() -> u64 {
    #[cfg(test)]
    {
        let set = TEST_CHUNK.load(std::sync::atomic::Ordering::SeqCst);
        if set > 0 {
            return set;
        }
    }
    CHUNK
}
/// How far a catalogue link's download may run ahead of where its song is read, for a song
/// that does not play now, or with "Low data mode" on.
fn ahead() -> u64 {
    3 * chunk()
}

/// The stream each player plays now (its key: the player's own; the stream: the song's id and
/// its cache file, plugin folder and name). With "Low data mode" off it downloads whole at once
/// (still in its parts, one after another with no hold): its shape is whole in the first
/// seconds on a fast line. Everything else stays [`ahead`] of its reader, as with Low data mode
/// on. A song that stops playing goes back to that hold after its running part.
static PLAYING: LazyLock<Mutex<HashMap<usize, Playing>>> = LazyLock::new(Default::default);
/// A stream that plays: the item's id, and its cache file's plugin folder and name.
type Playing = (String, (String, String));

/// Say which streamed item `player` plays now (`None`: none). Cheap when it did not change.
pub fn set_playing(player: usize, track: Option<&Track>) {
    let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    let now = track.map(|t| t.id.as_str());
    if playing.get(&player).map(|(id, _)| id.as_str()) == now {
        return;
    }
    match track.and_then(|t| Some((t.id.clone(), file_name(t).ok()?))) {
        Some(entry) => playing.insert(player, entry),
        None => playing.remove(&player),
    };
    drop(playing);
    // A download held back may go on now.
    for job in ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).values() {
        job.changed.notify_all();
    }
}

/// Whether a download is the stream of an item that plays now.
fn plays(job: &Download) -> bool {
    let name = job.target.file_name().and_then(|n| n.to_str());
    let folder = job
        .target
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|p| p.to_str());
    PLAYING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .any(|(_, (plugin, file))| Some(file.as_str()) == name && Some(plugin.as_str()) == folder)
}

/// A catalogue source's own sentence for why a song cannot play (shown as it is), and, when
/// the source said so, how many seconds not to ask it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub message: String,
    pub retry_after: Option<u64>,
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SourceError {}

/// The source's own error, when that is why a song could not play.
pub fn source_error(error: &anyhow::Error) -> Option<&SourceError> {
    error.chain().find_map(|e| e.downcast_ref::<SourceError>())
}

/// Sources that asked not to be asked again for a while: until when, and their sentence.
static RESTING: LazyLock<Mutex<HashMap<String, (Instant, String)>>> =
    LazyLock::new(Default::default);

/// A source said "try again later": it is not asked again until then.
fn note_rest(source: &str, error: &anyhow::Error) {
    if let Some(error) = source_error(error)
        && let Some(seconds) = error.retry_after.filter(|s| *s > 0)
    {
        // Concurrent downloads may finish in any order. Preserve the longest delay.
        rest(source, seconds, &error.message);
    }
}

/// A source asked not to be asked for `seconds` (its sentence `message`; Needle's own wait for
/// its request budget too): nothing asks it until then.
pub(crate) fn rest(source: &str, seconds: u64, message: &str) {
    if seconds == 0 {
        return;
    }
    let until = Instant::now() + Duration::from_secs(seconds.min(86_400));
    let mut all = RESTING.lock().unwrap_or_else(|e| e.into_inner());
    // A longer rest already under way stays.
    if all.get(source).is_some_and(|(at, _)| *at >= until) {
        return;
    }
    all.insert(source.to_string(), (until, message.trim().to_string()));
}

/// While a source rests: the plain line for the listener, with its name and the seconds left
/// ("<source> asked Needle to wait: <its words>. Try again in 40 s.").
pub fn rest_line(source: &str) -> Option<SourceError> {
    let rest = resting(source)?;
    let name = crate::catalogue::source_name(source).unwrap_or_else(|| source.to_string());
    let seconds = rest.retry_after.unwrap_or(1);
    let words = rest.message.trim().trim_end_matches('.');
    let message = if words.is_empty() {
        format!("{name} asked Needle to wait. Try again in {seconds} s.")
    } else {
        format!("{name} asked Needle to wait: {words}. Try again in {seconds} s.")
    };
    Some(SourceError {
        message,
        retry_after: Some(seconds),
    })
}

/// Make a source rest for `seconds` (tests).
#[cfg(test)]
pub(crate) fn rest_for_tests(source: &str, seconds: u64) {
    RESTING.lock().unwrap_or_else(|e| e.into_inner()).insert(
        source.to_string(),
        (
            Instant::now() + Duration::from_secs(seconds),
            "Try again later.".into(),
        ),
    );
}

/// The source's sentence while it rests, with the seconds left.
pub fn resting(source: &str) -> Option<SourceError> {
    let mut all = RESTING.lock().unwrap_or_else(|e| e.into_inner());
    let (until, message) = all.get(source)?.clone();
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        all.remove(source);
        return None;
    }
    Some(SourceError {
        message,
        retry_after: Some(left.as_secs().max(1)),
    })
}

/// Links got ready before a switch was pressed (see `ready_link`), by source and id, with when.
type ReadyLinks = HashMap<(String, String), (Link, Instant)>;
static READY: LazyLock<Mutex<ReadyLinks>> = LazyLock::new(Default::default);
/// How long a link with no end time is kept.
const READY_KEPT: Duration = Duration::from_secs(300);

/// Ask the song's catalogue source for its link now (one request; none while the source rests)
/// and keep it for the song's next open, until it expires. Links only: nothing is downloaded.
/// `links`: the way to ask (the plugin host's when `None`).
pub fn ready_link(track: &Track, links: Option<Arc<LinkResolver>>) -> bool {
    let Some((plugin, id)) = track.source() else {
        return false;
    };
    let Some(links) = links.or_else(link_resolver) else {
        return false;
    };
    if resting(plugin).is_some() {
        return false;
    }
    if ready_for(plugin, &id).is_some() {
        return true;
    }
    let account = crate::web_sign_in::account(plugin).changes;
    match links(plugin, &id, None) {
        Some(Ok(Resolved::Link(link))) => {
            let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
            if crate::web_sign_in::account(plugin).changes != account {
                return false;
            }
            if ready.len() >= 64 {
                ready.clear();
            }
            ready.insert((plugin.to_string(), id), (link, Instant::now()));
            true
        }
        Some(Err(error)) => {
            note_rest(plugin, &error);
            false
        }
        _ => false,
    }
}

/// Forget what was kept of a source's answers that may differ with its account (a sign-in, a
/// sign-out, a session that ended): pages, links got ready ahead and a rest it asked for.
pub(crate) fn forget_answers(source: &str) {
    crate::catalogue::forget_pages(source);
    READY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(s, _), _| s != source);
    RESTING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(source);
}

/// A link got ready for this song, when it is still good. It stays for the next open too (a
/// second press after a switch was turned round, a switch back): the source is not asked again
/// for a link it gave a moment ago. A link that stops working is asked again as always.
fn ready_for(plugin: &str, id: &str) -> Option<Link> {
    let key = (plugin.to_string(), id.to_string());
    let mut ready = READY.lock().unwrap_or_else(|e| e.into_inner());
    let (link, at) = ready.get(&key)?.clone();
    let fresh = match link.expires_at {
        Some(end) => end > chrono::Utc::now().timestamp() + 30,
        None => at.elapsed() < READY_KEPT,
    };
    if !fresh {
        ready.remove(&key);
    }
    fresh.then_some(link)
}

/// The file type each catalogue song's link said, by library id (for the player's chip).
static LINK_FORMATS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
/// The bitrate (kbps) each catalogue song's link said, by library id (for the player's chip).
static LINK_BITRATES: LazyLock<Mutex<HashMap<String, u32>>> = LazyLock::new(Default::default);

/// The bitrate in kbps a catalogue song's link said, once its link came, when it said one.
pub fn link_bitrate(track_id: &str) -> Option<u32> {
    LINK_BITRATES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(track_id)
        .copied()
}

/// The file type a catalogue song's link said, once its link came.
pub fn link_format(track_id: &str) -> Option<String> {
    LINK_FORMATS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(track_id)
        .cloned()
}

/// What a source song's stream on this device said when it opened with no link asked (a
/// cached or kept stream; the link maps above are lost when the app ends): its type by its
/// first bytes, and its kbps by its size over its length. By library id.
static FILE_FACTS: LazyLock<Mutex<HashMap<String, FileFacts>>> = LazyLock::new(Default::default);

/// What a stream's file on this device says of itself (see [`file_facts`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileFacts {
    /// A file type as a link gives it ("m4a", "webm", ...), for [`chip_format`].
    pub format: Option<String>,
    pub kbps: Option<u32>,
}

/// What the stream of a source song said of itself the last time it opened from this device
/// with no link asked (a cached replay, a replay after a restart).
pub fn file_facts(track_id: &str) -> Option<FileFacts> {
    FILE_FACTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(track_id)
        .cloned()
}

/// The file type of a stream by its first bytes, as a link names it.
fn sniffed_format(head: &[u8]) -> Option<&'static str> {
    if head.len() >= 8 && &head[4..8] == b"ftyp" {
        Some("m4a")
    } else if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        Some("webm")
    } else if head.starts_with(b"OggS") {
        Some("ogg")
    } else if head.starts_with(b"fLaC") {
        Some("flac")
    } else if head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WAVE" {
        Some("wav")
    } else if head.starts_with(b"ID3")
        || head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE6 == 0xE2
    {
        Some("mp3")
    } else if head.len() >= 2 && head[0] == 0xFF && head[1] & 0xF6 == 0xF0 {
        Some("aac")
    } else {
        None
    }
}

/// Note what `path`, the whole stream of `track` on this device, says of itself, for the
/// player's chip (see [`file_facts`]): `seconds` is its length as its decoder knows it.
fn note_file_facts(track: &Track, path: &Path, seconds: Option<f64>) {
    let mut head = [0u8; 12];
    let read = File::open(path)
        .and_then(|mut f| {
            let mut n = 0;
            while n < head.len() {
                match f.read(&mut head[n..])? {
                    0 => break,
                    got => n += got,
                }
            }
            Ok(n)
        })
        .unwrap_or(0);
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let seconds = seconds
        .filter(|s| s.is_finite() && *s > 0.)
        .or_else(|| Some(track.duration).filter(|s| s.is_finite() && *s > 0.));
    let facts = FileFacts {
        format: sniffed_format(&head[..read]).map(str::to_string),
        kbps: seconds
            .map(|s| (size as f64 * 8. / s / 1000.).round() as u32)
            .filter(|k| *k > 0),
    };
    let mut all = FILE_FACTS.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 10_000 {
        all.clear();
    }
    all.insert(track.id.clone(), facts);
}

/// Tests: as after a restart, nothing is known of a song's link or its file any more.
#[cfg(test)]
pub fn forget_stream_facts(track_id: &str) {
    LINK_FORMATS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(track_id);
    LINK_BITRATES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(track_id);
    FILE_FACTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(track_id);
}

/// How a link's file type reads on the player's chip: the codec people know.
pub fn chip_format(format: &str) -> String {
    match format.to_ascii_lowercase().as_str() {
        "m4a" | "mp4" | "m4b" | "aac" | "adts" => "AAC".into(),
        "webm" | "opus" => "OPUS".into(),
        "oga" | "ogg" => "OGG".into(),
        other => other.to_ascii_uppercase(),
    }
}

/// How a catalogue source plays a song.
#[derive(Clone, Debug, PartialEq)]
pub enum Resolved {
    Link(Link),
    /// Only a player outside the core can play it.
    Outside {
        player: String,
        id: String,
    },
}

/// How catalogue sources play their songs: `(source, id, failed)`, where `failed` is the
/// status of a link that stopped working (the one time it is asked again). `None` when the
/// source is not a catalogue source: then [`Resolver`] gives the link.
pub type LinkResolver = dyn Fn(&str, &str, Option<u16>) -> Option<Result<Resolved>> + Send + Sync;
static LINK_RESOLVER: RwLock<Option<Arc<LinkResolver>>> = RwLock::new(None);

/// A song only an outside player can play: what `open` fails with for it. The core does not
/// decode it; the app's outside player will (not built yet).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideStream {
    pub player: String,
    pub id: String,
}

impl std::fmt::Display for OutsideStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "This song needs an outside player ({}), which this version of Needle does not have",
            self.player
        )
    }
}

impl std::error::Error for OutsideStream {}

/// The outside player a song needs, when that is why it could not be opened.
pub fn outside_player(error: &anyhow::Error) -> Option<&OutsideStream> {
    error.downcast_ref::<OutsideStream>()
}

/// Sources whose songs only stream: no Keep, no Save to my music, no export.
static STREAM_ONLY: LazyLock<RwLock<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);

/// Say whether a source's songs only stream (the plugin host and built-in sources do).
pub fn set_stream_only(source: &str, on: bool) {
    let mut all = STREAM_ONLY.write().unwrap_or_else(|e| e.into_inner());
    if on {
        all.insert(source.to_string());
    } else {
        all.remove(source);
    }
}

/// Whether a song comes from a source whose songs only stream.
pub fn is_stream_only(track: &Track) -> bool {
    // A music video only streams, whatever its source.
    if crate::video::is_video(track) {
        return true;
    }
    track.source().is_some_and(|(source, _)| {
        STREAM_ONLY
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(source)
    })
}

/// Refuse a song that only streams, in plain words: `what` is what was asked, such as "kept
/// on this device".
fn refuse_stream_only(track: &Track, what: &str) -> Result<()> {
    if is_stream_only(track) {
        bail!(
            "\"{}\" can only be streamed: its source does not allow it to be {what}",
            track.title
        );
    }
    Ok(())
}

/// Whether a song may leave Needle as a file (any export: to a folder, a device, another
/// app). Songs that only stream may not.
pub fn may_export(track: &Track) -> Result<()> {
    refuse_stream_only(track, "exported")
}
static CACHE: RwLock<Option<PathBuf>> = RwLock::new(None);
/// Downloads under way, by cache file.
static ACTIVE: LazyLock<Mutex<HashMap<PathBuf, Arc<Download>>>> = LazyLock::new(Default::default);
/// Songs (their cache files) whose stream gave up part way, until the player asks.
static CUT_SHORT: LazyLock<Mutex<std::collections::HashSet<PathBuf>>> =
    LazyLock::new(Default::default);
/// How far ahead of a download a reader may wait before the download jumps to it.
const JUMP_AFTER: u64 = 1 << 20;

/// How to turn a source song into a stream link (the plugin host sets this).
pub fn set_resolver(resolver: impl Fn(&str, &str) -> Result<String> + Send + Sync + 'static) {
    *RESOLVER.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(resolver));
}

/// How catalogue sources play their songs (the plugin host sets this; see [`LinkResolver`]).
pub fn set_link_resolver(
    resolver: impl Fn(&str, &str, Option<u16>) -> Option<Result<Resolved>> + Send + Sync + 'static,
) {
    *LINK_RESOLVER.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(resolver));
}

pub(crate) fn link_resolver() -> Option<Arc<LinkResolver>> {
    LINK_RESOLVER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Where streamed songs are kept. Songs kept on purpose go in `stream-kept` beside it.
pub fn set_cache_dir(dir: PathBuf) {
    *CACHE.write().unwrap_or_else(|e| e.into_inner()) = Some(dir);
}

fn cache_dir() -> Result<PathBuf> {
    CACHE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .context("Streaming is not set up")
}

fn resolver() -> Result<Arc<Resolver>> {
    RESOLVER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .context("Music sources are not running")
}

/// Where songs kept on this computer on purpose live: never pruned.
fn kept_dir(cache: &Path) -> PathBuf {
    cache.with_file_name("stream-kept")
}

/// The whole song on this device, when it is: kept on purpose, or fully downloaded to the
/// cache (a download in progress is still a `.part` file). Nothing is fetched.
pub fn local_copy(track: &Track) -> Option<PathBuf> {
    let cache = cache_dir().ok()?;
    [
        kept_path_in(&cache, track).ok()?,
        cache_path_in(&cache, track).ok()?,
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// The start of a source song's stream already on this device while it downloads: its `.part`
/// file and how many bytes from its start have come (none when no download runs for it).
pub fn partial_copy(track: &Track) -> Option<(PathBuf, u64)> {
    partial_copy_in(&cache_dir().ok()?, track)
}

/// `partial_copy` in the cache folder `cache`.
pub(crate) fn partial_copy_in(cache: &Path, track: &Track) -> Option<(PathBuf, u64)> {
    let target = cache_path_in(cache, track).ok()?;
    let job = ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&target)
        .cloned()?;
    let until = job.lock().covered_until(0)?;
    Some((job.part.clone(), until))
}

/// The cache file for a source song.
pub fn cache_path(track: &Track) -> Result<PathBuf> {
    cache_path_in(&cache_dir()?, track)
}

/// The file name of a source song's stream: its id's hash, and the song's file type. A
/// catalogue source's song (and a music video's sound) is always `.audio`: its type comes with
/// its link, and the player then writes that type on the song for the chip (`note_chip`), so
/// a name made from it would change while the song downloads, and the stream would no longer
/// be found (its shape, the whole file, the next play).
fn file_name(track: &Track) -> Result<(String, String)> {
    let (plugin, id) = track.source().context("Not a streamed song")?;
    let extension = if crate::catalogue::is_catalogue_track(track) {
        "audio".to_string()
    } else {
        named_type(track).unwrap_or_else(|| "audio".into())
    };
    Ok((plugin.to_string(), format!("{}.{extension}", hash_of(&id))))
}

fn hash_of(id: &str) -> String {
    blake3::hash(id.as_bytes()).to_hex()[..32].to_string()
}

/// The song's own file type, as a file name's end.
fn named_type(track: &Track) -> Option<String> {
    Some(track.format.to_lowercase())
        .filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// A source has exactly one directory component, using the plugin manifest grammar.
/// A symlink in its place must not redirect cache operations outside the profile.
fn source_dir(root: &Path, plugin: &str) -> Result<PathBuf> {
    if !crate::plugin_link::valid_id(plugin) {
        bail!("Invalid source identifier");
    }
    let folder = root.join(plugin);
    match std::fs::symlink_metadata(&folder) {
        Ok(meta) => {
            if !meta.is_dir() {
                bail!("The source cache must be a directory");
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    bail!("The source cache cannot be a reparse point");
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    Ok(folder)
}

pub(crate) fn cache_path_in(cache: &Path, track: &Track) -> Result<PathBuf> {
    let (plugin, name) = file_name(track)?;
    Ok(source_dir(cache, &plugin)?.join(name))
}

fn kept_path_in(cache: &Path, track: &Track) -> Result<PathBuf> {
    let (plugin, name) = file_name(track)?;
    let folder = source_dir(&kept_dir(cache), &plugin)?;
    let path = folder.join(name);
    // Kept before catalogue songs were always `.audio`: under its type's name.
    if !path.is_file()
        && crate::catalogue::is_catalogue_track(track)
        && let Some(extension) = named_type(track)
        && let Some((_, id)) = track.source()
    {
        let old = folder.join(format!("{}.{extension}", hash_of(&id)));
        if old.is_file() {
            return Ok(old);
        }
    }
    Ok(path)
}

/// Whether the song's stream holds its player still: a reader waits for a part that has not
/// come yet (a slow server, or a dropped connection that is asked again). The output does
/// not move then, but it is not stuck.
pub fn waiting(track: &Track) -> bool {
    job_of(track).is_some_and(|job| job.lock().waiting > 0)
}

/// Whether the song's stream is downloading now (once it is whole, or never started, false).
pub fn downloading(track: &Track) -> bool {
    job_of(track).is_some()
}

/// Whether the song's sound is being downloaded now (DESIGN part 22: the seek bar's loading
/// wave): a request for it in flight, or bytes in the last half second. False when it is whole,
/// held (Low data mode's few parts ahead, waiting for its reader), stopped, on the device, or
/// asking again after a dropped connection.
pub fn sound_loading(track: &Track) -> bool {
    job_of(track).is_some_and(|job| job.lock().loading_now())
}

/// The download under way for a song's stream (in whichever cache folder it goes to: found by
/// its file's name).
fn job_of(track: &Track) -> Option<Arc<Download>> {
    let (plugin, name) = file_name(track).ok()?;
    let active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    active
        .iter()
        .find(|(target, _)| {
            target.file_name().is_some_and(|n| n == name.as_str())
                && target
                    .parent()
                    .and_then(|p| p.file_name())
                    .is_some_and(|p| p == plugin.as_str())
        })
        .map(|(_, job)| job.clone())
}

/// Whether the song's stream is asking again for a part that did not come (a dropped or
/// stalled connection, a refused link waiting for a fresh one) while someone listens: the
/// player waits for the network.
pub fn retrying(track: &Track) -> bool {
    job_of(track).is_some_and(|job| {
        let progress = job.lock();
        progress.retrying && progress.readers > 0
    })
}

/// Whether the song's stream gave up part way (the server stopped answering for `GIVE_UP`,
/// or the download failed), so it ended short of its end. Asking forgets it.
pub fn cut_short(track: &Track) -> bool {
    track.source().is_some()
        && !CUT_SHORT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        && cache_dir().is_ok_and(|cache| cut_short_in(&cache, track))
}

fn cut_short_in(cache: &Path, track: &Track) -> bool {
    cache_path_in(cache, track).is_ok_and(|target| {
        CUT_SHORT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&target)
    })
}

#[cfg(test)]
fn waiting_in(cache: &Path, track: &Track) -> bool {
    let Ok(target) = cache_path_in(cache, track) else {
        return false;
    };
    ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&target)
        .is_some_and(|job| job.lock().waiting > 0)
}

/// Whether a source song is on this computer (kept, or in the cache), so it plays without
/// the network.
pub fn is_cached(track: &Track) -> bool {
    is_kept(track) || cache_path(track).is_ok_and(|p| p.is_file())
}

/// Whether a source song is kept on this computer on purpose.
pub fn is_kept(track: &Track) -> bool {
    cache_dir()
        .and_then(|c| kept_path_in(&c, track))
        .is_ok_and(|p| p.is_file())
}

/// Songs of a source kept on this computer, and their size in bytes.
pub fn kept_usage(plugin: &str) -> (usize, u64) {
    let Ok(cache) = cache_dir() else {
        return (0, 0);
    };
    let Ok(folder) = source_dir(&kept_dir(&cache), plugin) else {
        return (0, 0);
    };
    walkdir::WalkDir::new(folder)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .fold((0, 0), |(n, size), m| (n + 1, size + m.len()))
}

/// Songs of a source in the stream cache (played lately, not kept on purpose), and their
/// size in bytes. Parts still downloading are not counted.
pub fn cache_usage(plugin: &str) -> (usize, u64) {
    let Ok(cache) = cache_dir() else {
        return (0, 0);
    };
    let Ok(folder) = source_dir(&cache, plugin) else {
        return (0, 0);
    };
    walkdir::WalkDir::new(folder)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| e.path().extension().is_none_or(|x| x != "part"))
        .filter_map(|e| e.metadata().ok())
        .fold((0, 0), |(n, size), m| (n + 1, size + m.len()))
}

/// Empty a source's stream cache: songs played lately go (they stream again next time).
/// Kept songs and songs downloading now stay. Returns how many files went.
pub fn clear_cache(plugin: &str) -> Result<usize> {
    let folder = source_dir(&cache_dir()?, plugin)?;
    crate::catalogue::forget_pages(plugin);
    let active: Vec<PathBuf> = ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .cloned()
        .collect();
    let mut removed = 0;
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let busy = path.extension().is_some_and(|x| x == "part") || active.contains(&path);
        if !busy && path.is_file() && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Stop keeping every song of a source; they move back to the cache, which can clear them.
pub fn forget_kept(plugin: &str) -> Result<usize> {
    let cache = cache_dir()?;
    let from = source_dir(&kept_dir(&cache), plugin)?;
    let to = source_dir(&cache, plugin)?;
    std::fs::create_dir_all(&to)?;
    let mut moved = 0;
    for entry in std::fs::read_dir(&from).into_iter().flatten().flatten() {
        if std::fs::rename(entry.path(), to.join(entry.file_name())).is_ok() {
            moved += 1;
        }
    }
    let _ = std::fs::remove_dir(&from);
    prune(&cache, CACHE_LIMIT);
    Ok(moved)
}

#[derive(Default)]
struct Progress {
    /// The parts of the song that have arrived, as sorted, separate byte ranges.
    ranges: Vec<(u64, u64)>,
    /// Bytes received in all, to tell a slow server from a stopped one.
    received: u64,
    total: Option<u64>,
    done: bool,
    error: Option<String>,
    /// Readers still using the download; with none left, an unfinished download stops.
    readers: usize,
    /// Where a reader waits, far from where the download is: it jumps there.
    want: Option<u64>,
    /// The connection dropped and the download is asking again: readers wait for it.
    retrying: bool,
    /// Readers waiting now for a part that has not come yet.
    waiting: usize,
    /// The file type a catalogue source's link says, when it says one.
    format: Option<String>,
    /// The furthest a reader has read: a catalogue link's download stays at most [`AHEAD`]
    /// past it.
    read_to: u64,
    /// Someone waits for the whole song (Keep, a prefetch, a format read from its end).
    want_all: bool,
    /// A request for a part is in flight now, and when bytes last came (DESIGN part 22: the
    /// seek bar's loading wave).
    asking: bool,
    bytes_at: Option<Instant>,
    /// Requests sent for this song, and how many were refused (403), for the log and checks.
    requests: usize,
    forbidden: usize,
    /// The source's own sentence, when that is why the download failed (it was asked again
    /// for a link and said no).
    own: Option<SourceError>,
}

/// What a song's download did (see [`stream_stats_in`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamStats {
    pub requests: usize,
    /// Answers that were 403 (a link that stopped working).
    pub forbidden: usize,
    pub received: u64,
    pub total: Option<u64>,
    /// Since the download began (to its end, once done).
    pub seconds: f64,
    pub done: bool,
}

/// Downloads that ended, by cache file: what they did.
static ENDED: LazyLock<Mutex<HashMap<PathBuf, StreamStats>>> = LazyLock::new(Default::default);

/// What the download of `track` into `cache` did (or does, while it runs).
pub fn stream_stats_in(cache: &Path, track: &Track) -> Option<StreamStats> {
    let target = cache_path_in(cache, track).ok()?;
    if let Some(job) = ACTIVE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&target)
    {
        return Some(job.stats());
    }
    ENDED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&target)
        .cloned()
}

/// Bytes this recent count as "loading now" (between two parts that follow at once).
const LOADING_GAP: Duration = Duration::from_millis(500);

impl Progress {
    /// Being downloaded now (DESIGN part 22): a request in flight, or bytes in the last
    /// [`LOADING_GAP`]; never while it asks again after a dropped or stalled connection (the
    /// player says it waits for the network).
    fn loading_now(&self) -> bool {
        !self.retrying
            && (self.asking || self.bytes_at.is_some_and(|at| at.elapsed() < LOADING_GAP))
    }

    /// The end of the arrived part that holds `at`.
    fn covered_until(&self, at: u64) -> Option<u64> {
        self.ranges
            .iter()
            .find(|(start, end)| *start <= at && at < *end)
            .map(|r| r.1)
    }
    fn add(&mut self, start: u64, end: u64) {
        self.ranges.push((start, end));
        self.ranges.sort();
        let mut merged: Vec<(u64, u64)> = vec![];
        for (s, e) in self.ranges.drain(..) {
            match merged.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => merged.push((s, e)),
            }
        }
        self.ranges = merged;
    }
    /// Where a waiting reader makes the download (now at `at`, its part from `start`) go: to the
    /// reader when it waits behind this part or well past it; else nowhere yet. The reader's
    /// wish stays until the download goes there (or the part arrives): taken and dropped, a
    /// reader just past the download could wait for ever once the download stops at its lead.
    fn jump_for_reader(&mut self, start: u64, at: u64) -> Option<u64> {
        let want = self.want?;
        if self.covered_until(want).is_some() {
            self.want = None;
            return None;
        }
        if want < start || want > at + JUMP_AFTER {
            self.want = None;
            return Some(want);
        }
        None
    }
    /// The first byte that has not arrived, if any is missing.
    fn first_gap(&self) -> Option<u64> {
        let total = self.total?;
        let gap = match self.ranges.first() {
            Some((0, end)) => *end,
            _ => 0,
        };
        (gap < total).then_some(gap)
    }

    /// A seek can leave a hole before the part being heard. On reconnect serve that reader
    /// first, then fill older holes as usual. A newer seek during backoff takes priority.
    fn resume_at(&self, at: u64, ranged: bool) -> u64 {
        if !ranged {
            return 0;
        }
        let missing = |&byte: &u64| {
            self.total.is_none_or(|end| byte < end) && self.covered_until(byte).is_none()
        };
        self.want
            .filter(missing)
            .or_else(|| Some(at).filter(missing))
            .or_else(|| self.first_gap())
            .unwrap_or(0)
    }
}

struct Download {
    part: PathBuf,
    target: PathBuf,
    progress: Mutex<Progress>,
    changed: Condvar,
    /// A catalogue source's link (its id): its errors are the source's own.
    source: Option<String>,
    started: Instant,
}

impl Download {
    fn lock(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn stats(&self) -> StreamStats {
        let progress = self.lock();
        StreamStats {
            requests: progress.requests,
            forbidden: progress.forbidden,
            received: progress.received,
            total: progress.total,
            seconds: self.started.elapsed().as_secs_f64(),
            done: progress.done,
        }
    }
    fn add_reader(&self) {
        self.lock().readers += 1;
    }
    /// One reader is done; with none left, an unfinished download stops.
    fn release(&self) {
        let mut progress = self.lock();
        progress.readers = progress.readers.saturating_sub(1);
    }
    /// Wait until `until` holds or the download ends or stalls.
    fn wait(&self, until: impl Fn(&Progress) -> bool, limit: Duration) -> io::Result<()> {
        let started = Instant::now();
        let mut progress = self.lock();
        let mut last = progress.received;
        let mut quiet = Instant::now();
        loop {
            if let Some(error) = &progress.error {
                return Err(io::Error::other(error.clone()));
            }
            if until(&progress) || progress.done {
                return Ok(());
            }
            if progress.received != last {
                last = progress.received;
                quiet = Instant::now();
            }
            // The download asks again by itself after a dropped or stalled connection, and
            // gives up after `GIVE_UP` (DESIGN part 18: the player waits at its second): it is
            // waited for, with a margin in case it never says.
            if quiet.elapsed() > GIVE_UP + STALL || started.elapsed() > limit {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "The server stopped sending the song",
                ));
            }
            progress = self
                .changed
                .wait_timeout(progress, Duration::from_millis(500))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    /// Wait for the whole song.
    fn finish(&self, limit: Duration) -> io::Result<()> {
        self.lock().want_all = true;
        self.changed.notify_all();
        self.wait(|_| false, limit)
    }
}

/// Start (or join) the download of a source song into `target`. The caller counts as a
/// reader until it calls `release`.
/// Asks a catalogue source for a new link once a link stopped working (its status, if any).
type AskAgain = Box<dyn Fn(Option<u16>) -> Result<Link> + Send>;

/// The link for a source song: from its catalogue source (with a way to ask again), or from
/// the music server's plugin as today.
fn link_for(
    plugin: &str,
    id: &str,
    resolver: &Resolver,
    links: Option<&Arc<LinkResolver>>,
) -> Result<(Link, Option<AskAgain>)> {
    // A source that asked not to be asked for a while is not asked.
    if links.is_some()
        && let Some(rest) = resting(plugin)
    {
        return Err(rest.into());
    }
    if let Some(links) = links
        && let Some(answer) = ready_for(plugin, id)
            .map(|link| Ok(Resolved::Link(link)))
            .or_else(|| links(plugin, id, None))
    {
        let answer = answer.inspect_err(|error| note_rest(plugin, error));
        return match answer? {
            Resolved::Link(link) => {
                let (links, plugin, id) = (links.clone(), plugin.to_string(), id.to_string());
                let again: AskAgain = Box::new(move |failed| match links(&plugin, &id, failed) {
                    Some(Ok(Resolved::Link(link))) => Ok(link),
                    Some(Ok(Resolved::Outside { player, id })) => {
                        Err(OutsideStream { player, id }.into())
                    }
                    Some(Err(error)) => {
                        note_rest(&plugin, &error);
                        Err(error)
                    }
                    None => bail!("The music source is no longer on"),
                });
                Ok((link, Some(again)))
            }
            Resolved::Outside { player, id } => Err(OutsideStream { player, id }.into()),
        };
    }
    Ok((
        Link {
            url: resolver(plugin, id)?,
            ..Default::default()
        },
        None,
    ))
}

fn web_link(link: &Link) -> Result<()> {
    if !(link.url.starts_with("http://") || link.url.starts_with("https://")) {
        bail!("The plugin gave no stream link for this song");
    }
    Ok(())
}

/// `download_with`, for a music server's song (no catalogue source asked).
#[cfg(test)]
fn download(
    track: &Track,
    target: &Path,
    cache: &Path,
    resolver: &Resolver,
) -> Result<Arc<Download>> {
    download_with(track, target, cache, resolver, None)
}

fn download_with(
    track: &Track,
    target: &Path,
    cache: &Path,
    resolver: &Resolver,
    links: Option<&Arc<LinkResolver>>,
) -> Result<Arc<Download>> {
    if let Some(running) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).get(target) {
        running.add_reader();
        return Ok(running.clone());
    }
    let (plugin, id) = track.source().context("Not a streamed song")?;
    // Asked with no lock held: a source's answer takes a while, and every other stream that
    // opens meanwhile (the next song, the other version of a switch) must not wait for it.
    let (link, again) = link_for(plugin, &id, resolver, links)?;
    crate::switch::mark("link in hand");
    crate::plugin_calls::switch_step("a sound link in hand");
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    // Someone else started it meanwhile: theirs.
    if let Some(running) = active.get(target) {
        running.add_reader();
        return Ok(running.clone());
    }
    web_link(&link)?;
    let format = link
        .format
        .clone()
        .filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric()));
    if let Some(format) = &format {
        let mut formats = LINK_FORMATS.lock().unwrap_or_else(|e| e.into_inner());
        if formats.len() > 10_000 {
            formats.clear();
        }
        formats.insert(track.id.clone(), format.clone());
    }
    {
        let mut bitrates = LINK_BITRATES.lock().unwrap_or_else(|e| e.into_inner());
        if bitrates.len() > 10_000 {
            bitrates.clear();
        }
        match link.bitrate {
            Some(kbps) => bitrates.insert(track.id.clone(), kbps),
            None => bitrates.remove(&track.id),
        };
    }
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = target.with_extension(format!(
        "{}.part",
        target.extension().unwrap_or_default().to_string_lossy()
    ));
    let job = Arc::new(Download {
        part,
        target: target.to_path_buf(),
        progress: Mutex::new(Progress {
            readers: 1,
            format,
            ..Default::default()
        }),
        changed: Condvar::new(),
        source: again.is_some().then(|| plugin.to_string()),
        started: Instant::now(),
    });
    active.insert(target.to_path_buf(), job.clone());
    drop(active);
    let (thread_job, cache) = (job.clone(), cache.to_path_buf());
    let spawned = std::thread::Builder::new()
        .name("needle-stream".into())
        .spawn(move || {
            let job = thread_job;
            let result = fetch(&job, link, again);
            if let (Err(error), Some(source)) = (&result, &job.source) {
                note_rest(source, error);
            }
            let mut progress = job.lock();
            match result {
                Ok(()) => progress.done = true,
                Err(error) => {
                    progress.own = source_error(&error).cloned();
                    progress.error = Some(format!("{error:#}"));
                    let _ = std::fs::remove_file(&job.part);
                }
            }
            drop(progress);
            job.changed.notify_all();
            let stats = job.stats();
            if job.source.is_some() {
                crate::logfile::info(format!(
                    "A source's song came in {} requests ({} refused): {} KB in {:.1} s{}",
                    stats.requests,
                    stats.forbidden,
                    stats.received / 1024,
                    stats.seconds,
                    if stats.done { "" } else { ", not whole" }
                ));
            }
            {
                let mut ended = ENDED.lock().unwrap_or_else(|e| e.into_inner());
                if ended.len() > 1000 {
                    ended.clear();
                }
                ended.insert(job.target.clone(), stats);
            }
            ACTIVE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&job.target);
            prune_except(&cache, CACHE_LIMIT, Some(&job.target));
        });
    if let Err(error) = spawned {
        // Nothing will ever finish this download: forget it, so the next try starts afresh.
        ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&job.target);
        return Err(error.into());
    }
    Ok(job)
}

/// After the connection dropped: wait a little (longer each time), and say whether to ask
/// again: someone still listens, and the song has not been quiet for `GIVE_UP`.
fn may_retry(job: &Download, tries: &mut u32, quiet: Instant) -> bool {
    if job.lock().readers == 0 || quiet.elapsed() > GIVE_UP {
        return false;
    }
    job.lock().retrying = true;
    job.changed.notify_all();
    let pause = Duration::from_secs(1 << (*tries).min(4)).min(Duration::from_secs(15));
    *tries += 1;
    let until = Instant::now() + pause;
    let seen = crate::network::epoch();
    while Instant::now() < until {
        if job.lock().readers == 0 {
            return false;
        }
        // The network came back or changed: ask again at once (the next wait still grows: a
        // phone may say so often).
        if crate::network::epoch() != seen {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Whether a source that could not give a fresh link is waited for: the network is away (its
/// request could not connect), and the source did not say its own "no" or "rest".
fn waits_for_network(error: &anyhow::Error) -> bool {
    crate::network::seems_down() && source_error(error).is_none()
}

/// A media server can throttle a range request even after the plugin returned a
/// usable link. Honor delta seconds and HTTP dates, as for a catalogue response.
fn media_retry_delay(value: Option<&str>) -> Option<u64> {
    let text = value?.trim();
    let seconds = text.parse::<u64>().ok().or_else(|| {
        let at = chrono::DateTime::parse_from_rfc2822(text).ok()?;
        u64::try_from(at.timestamp() - chrono::Utc::now().timestamp()).ok()
    })?;
    Some(seconds.clamp(1, 86_400))
}

/// The web client of every stream: ONE for the run, so a stream's parts, its fresh links and
/// the next song reuse its connections (and their TLS). `timeout` bounds each read of an
/// answer, so a server that goes quiet ends the download (and frees its place for the next
/// try) instead of hanging it.
fn stream_client() -> Result<reqwest::blocking::Client> {
    static CLIENT: LazyLock<Result<reqwest::blocking::Client, String>> = LazyLock::new(|| {
        crate::tls::client_builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(STALL)
            .build()
            .map_err(|e| format!("{e:#}"))
    });
    CLIENT.clone().map_err(anyhow::Error::msg)
}

/// Fresh links for a catalogue source's song (DESIGN part 18): one for each refusal (a changed
/// network refuses the old link, and that may happen more than once for one song), never two
/// within [`FRESH_GAP`]; a fresh link refused before any of it came, two times in a row, is the
/// end.
struct Fresh {
    ask: Option<AskAgain>,
    /// When the last fresh link was asked for.
    at: Option<Instant>,
    /// The link in use is fresh, and nothing has come from it yet.
    unproven: bool,
    /// Fresh links refused before any of them came, in a row.
    refused_at_once: u32,
}

/// Why no fresh link came.
enum NoFresh {
    /// The end: say it (two fresh links refused at once, nobody listens).
    End(anyhow::Error),
    /// The source could not be asked now (the network may be away, or it rests).
    NotNow(anyhow::Error),
}

impl Fresh {
    /// Ask for a fresh link in place of `link` (`status`: why, when it was refused).
    fn get(&mut self, job: &Download, status: Option<u16>, link: &mut Link) -> Result<(), NoFresh> {
        let Some(ask) = &self.ask else {
            return Err(NoFresh::End(anyhow::anyhow!(
                "No new link can be asked for"
            )));
        };
        if status.is_some() && self.unproven {
            self.refused_at_once += 1;
            if self.refused_at_once >= 2 {
                return Err(NoFresh::End(anyhow::anyhow!(
                    "The song's link stopped working, and two new links were refused at once too (the server answered {})",
                    status.unwrap_or(403)
                )));
            }
        }
        if let Some(at) = self.at {
            job.lock().retrying = true;
            job.changed.notify_all();
            while at.elapsed() < FRESH_GAP {
                if job.lock().readers == 0 {
                    return Err(NoFresh::End(anyhow::anyhow!(
                        "Nobody is listening any more"
                    )));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if let Some(pause) = job.source.as_deref().and_then(resting) {
            return Err(NoFresh::NotNow(pause.into()));
        }
        self.at = Some(Instant::now());
        let fresh = ask(status).map_err(NoFresh::NotNow)?;
        web_link(&fresh).map_err(NoFresh::End)?;
        crate::logfile::info("A stream's link stopped working; the source gave a new one");
        *link = fresh;
        self.unproven = true;
        Ok(())
    }
    /// Some of the song came from the link in use.
    fn came(&mut self) {
        self.unproven = false;
        self.refused_at_once = 0;
    }
}

/// Download the song into its `.part` file, jumping to where a reader waits when the server
/// can send part of a file, then filling the gaps. Renames it to the cache file when whole.
/// A dropped connection is asked again from where the song stopped (see `may_retry`), so a
/// network that sleeps for a while does not end the song.
///
/// A catalogue source's link comes in bounded parts of [`CHUNK`] (`Range: bytes=a-b`), at most
/// [`AHEAD`] past where the song is read (unless someone waits for the whole song), with the
/// link's headers on every request. A server that answers the first part with the whole file
/// (200) is read whole, as a music server's song is. A music server's link, or one whose source
/// asked for `open_ended`, is one open request as before.
fn fetch(job: &Download, mut link: Link, again: Option<AskAgain>) -> Result<()> {
    // A catalogue source's link may stop working (it expires, or answers 403 after the network
    // changed): the source is asked for a new one (see `Fresh`), and the song goes on from
    // where it was.
    let could_ask = again.is_some();
    let mut chunked = could_ask && !link.open_ended;
    // This request's part: two parts' worth when it goes to a reader that jumped (a seek, a
    // switch into the other version, the place looked for by sound: they read on from there, and
    // one request saves a whole wait for the next answer), else one.
    let mut part = chunk();
    let mut fresh = Fresh {
        ask: again,
        at: None,
        unproven: false,
        refused_at_once: 0,
    };
    let expired = |link: &Link| {
        link.expires_at
            .is_some_and(|at| chrono::Utc::now().timestamp() >= at)
    };
    let client = stream_client()?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&job.part)?;
    let mut start = 0u64;
    // Whether the server sends parts of the file; unknown until it is asked.
    let mut ranged = true;
    let mut buffer = vec![0u8; 64 * 1024];
    // When data last came, and how often it was asked again since.
    let (mut quiet, mut tries) = (Instant::now(), 0u32);
    loop {
        if job.lock().readers == 0 {
            bail!("Nobody is listening any more");
        }
        if let Some(rest) = job.source.as_deref().and_then(resting) {
            return Err(rest.into());
        }
        if expired(&link) {
            match fresh.get(job, None, &mut link) {
                Ok(()) => {}
                Err(NoFresh::End(error)) => return Err(error),
                // The network is away: wait and try again (it ends after `GIVE_UP`). A
                // source's own "no" or "rest" stays its own.
                Err(NoFresh::NotNow(error)) => {
                    if waits_for_network(&error) && may_retry(job, &mut tries, quiet) {
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        let mut request = client.get(&link.url);
        for (key, value) in &link.headers {
            // Needle asks for the parts itself.
            if !key.eq_ignore_ascii_case("range") && !key.eq_ignore_ascii_case("host") {
                request = request.header(key.as_str(), value.as_str());
            }
        }
        let range = if chunked {
            format!("bytes={start}-{}", start + part - 1)
        } else if start > 0 {
            format!("bytes={start}-")
        } else {
            String::new()
        };
        if !range.is_empty() {
            request = request.header("Range", range.as_str());
        }
        // Debug test runs: the hard stop for requests to a real service.
        let number = crate::request_cap::ask("sound", &link.url).map_err(anyhow::Error::msg)?;
        let asked_at = Instant::now();
        {
            let mut progress = job.lock();
            progress.requests += 1;
            progress.asking = true;
        }
        #[cfg(test)]
        crate::switch::mark(format!("ask {} {range}", test_name(&link.url)));
        let mut response = match request.send() {
            Ok(response) => {
                crate::network::note_worked();
                #[cfg(test)]
                crate::switch::mark(format!("answer {} {range}", test_name(&link.url)));
                response
            }
            Err(error) => {
                crate::request_cap::answered(number, "sound", &link.url, &range, None, 0, asked_at);
                crate::network::note_failed(&error);
                if may_retry(job, &mut tries, quiet) {
                    crate::logfile::info(format!(
                        "A stream's connection failed ({}); asking again",
                        http_error(&error)
                    ));
                    start = job.lock().resume_at(start, ranged);
                    continue;
                }
                bail!("{}", http_error(&error));
            }
        };
        let status = response.status();
        if job.source.is_some() && matches!(status.as_u16(), 429 | 503) {
            let delay = media_retry_delay(
                response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok()),
            );
            if status.as_u16() == 429 || delay.is_some() {
                crate::request_cap::answered(
                    number,
                    "sound",
                    &link.url,
                    &range,
                    Some(status.as_u16()),
                    0,
                    asked_at,
                );
                return Err(SourceError {
                    message: if status.as_u16() == 429 {
                        "The music service is limiting requests. Try again later."
                    } else {
                        "The music service is temporarily unavailable. Try again later."
                    }
                    .into(),
                    retry_after: Some(delay.unwrap_or(300)),
                }
                .into());
            }
        }
        if status == reqwest::StatusCode::FORBIDDEN {
            job.lock().forbidden += 1;
        }
        if status == reqwest::StatusCode::FORBIDDEN && could_ask {
            crate::request_cap::answered(
                number,
                "sound",
                &link.url,
                &range,
                Some(403),
                0,
                asked_at,
            );
            match fresh.get(job, Some(403), &mut link) {
                Ok(()) => continue,
                Err(NoFresh::End(error)) => return Err(error),
                // The source could not be asked now because the network is away: wait, and
                // the next refusal asks again (it ends after `GIVE_UP`). A source's own "no"
                // or "rest" stays its own.
                Err(NoFresh::NotNow(error)) => {
                    if waits_for_network(&error) && may_retry(job, &mut tries, quiet) {
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        if !status.is_success() {
            bail!("The server answered {status}");
        }
        // Every answer, not just the first: a login or error page must never be kept as
        // part of a song.
        if response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| t.starts_with("text/") || t.contains("json") || t.contains("xml"))
        {
            let mut text = String::new();
            let _ = response.take(2000).read_to_string(&mut text);
            bail!(
                "The server sent a message instead of music: {}",
                text.trim()
            );
        }
        if status == reqwest::StatusCode::PARTIAL_CONTENT {
            // "bytes 1000-1999/5000": the whole size is after the slash.
            let range = response
                .headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split_once('/'));
            let total = range.map(|(_, size)| size).and_then(|v| v.parse().ok());
            let mut progress = job.lock();
            // Never splice an answer starting elsewhere (or a replacement of another
            // length) into a partially downloaded song after a seek or a fresh link.
            let offset = range
                .and_then(|(bytes, _)| bytes.split_once('-'))
                .and_then(|(first, _)| first.split_whitespace().last())
                .and_then(|n| n.parse::<u64>().ok());
            if offset.is_some_and(|byte| byte != start)
                || (start != 0 && offset.is_none())
                || progress
                    .total
                    .zip(total)
                    .is_some_and(|(old, new)| old != new)
            {
                bail!("The server stopped sending the song");
            }
            if progress.total.is_none() {
                progress.total = total;
            }
        } else {
            // The whole file, from the start: this server does not send parts.
            if start > 0 || chunked {
                ranged = false;
                chunked = false;
                start = 0;
            }
            let mut progress = job.lock();
            if progress.total.is_none() {
                progress.total = response.content_length();
            }
        }
        file.seek(SeekFrom::Start(start))?;
        let mut at = start;
        let mut next = None;
        let mut dropped = false;
        loop {
            let n = match response.read(&mut buffer) {
                Ok(n) => n,
                Err(_) if may_retry(job, &mut tries, quiet) => {
                    crate::logfile::info("A stream stopped coming; asking again from where it was");
                    dropped = true;
                    break;
                }
                Err(_) => bail!("The server stopped sending the song"),
            };
            if n == 0 {
                break;
            }
            (quiet, tries) = (Instant::now(), 0);
            fresh.came();
            crate::plugin_calls::switch_step("a sound's first bytes");
            file.write_all(&buffer[..n])?;
            file.flush()?;
            let mut progress = job.lock();
            // No song is bigger than the whole cache; a server that keeps sending is wrong.
            if at + n as u64 > CACHE_LIMIT || progress.total.is_some_and(|t| t > CACHE_LIMIT) {
                bail!(
                    "The server sent more than {} GB for one song",
                    CACHE_LIMIT >> 30
                );
            }
            progress.add(at, at + n as u64);
            progress.received += n as u64;
            progress.retrying = false;
            progress.bytes_at = Some(Instant::now());
            at += n as u64;
            let stop = progress.readers == 0;
            // A reader waiting well past this download, or this download reaching a part
            // that already arrived: go where the song is still missing.
            if ranged {
                next = progress.jump_for_reader(start, at);
                if next.is_none() && progress.covered_until(at).is_some_and(|end| end > at) {
                    next = progress.first_gap();
                }
            }
            drop(progress);
            job.changed.notify_all();
            if stop {
                bail!("Nobody is listening any more");
            }
            if next.is_some() {
                break;
            }
        }
        crate::request_cap::answered(
            number,
            "sound",
            &link.url,
            &range,
            Some(status.as_u16()),
            at - start,
            asked_at,
        );
        if dropped {
            start = job.lock().resume_at(at, ranged);
            continue;
        }
        // An answer with nothing in it: the song cannot be read from here, so the download
        // fails (and nothing is cached) instead of keeping an empty song or asking again.
        if at == start && next.is_none() {
            bail!("The server sent an empty answer for this song");
        }
        let mut progress = job.lock();
        // This part's answer is in (the next one, when it follows at once, keeps it loading).
        progress.asking = false;
        // No size was given: the end of the answer is the end of the song (a whole part of
        // a bounded download says nothing yet).
        if progress.total.is_none() && next.is_none() && !(chunked && at - start >= part) {
            progress.total = Some(at);
        }
        // A reader waits there: go at once (the lead is counted from what was read, and the
        // reader has read nothing there yet, so pacing would hold it back for ever).
        let for_reader = next.is_some();
        let gap = next.or_else(|| {
            if !ranged {
                None
            } else if chunked
                && progress.total.is_none_or(|total| at < total)
                && progress.covered_until(at).is_none()
            {
                // The next part, where this one ended.
                Some(at)
            } else {
                progress.first_gap()
            }
        });
        drop(progress);
        match gap {
            Some(gap) => {
                start = gap;
                part = if for_reader { 2 * chunk() } else { chunk() };
                if chunked && !for_reader {
                    pace(job, &mut start)?;
                }
            }
            None => break,
        }
    }
    drop(file);
    std::fs::rename(&job.part, &job.target)?;
    Ok(())
}

/// Before a catalogue link's next part: wait while the download is [`AHEAD`] past where the
/// song is read (unless someone waits for the whole song, or it plays now with "Low data mode"
/// off: see [`set_playing`]). A reader that jumps to a part not here yet is followed at once.
fn pace(job: &Download, start: &mut u64) -> Result<()> {
    let mut progress = job.lock();
    loop {
        if progress.readers == 0 {
            bail!("Nobody is listening any more");
        }
        if let Some(want) = progress.want
            && progress.covered_until(want).is_none()
        {
            progress.want = None;
            *start = want;
            return Ok(());
        }
        if progress.want_all
            || *start <= progress.read_to + ahead()
            || (!crate::video_quality::low_data() && plays(job))
        {
            return Ok(());
        }
        progress = job
            .changed
            .wait_timeout(progress, Duration::from_millis(200))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}

/// Keep the cache under `limit` bytes, removing the files used longest ago.
pub fn prune(dir: &Path, limit: u64) {
    prune_except(dir, limit, None);
}

/// `prune`, leaving `keep` alone (a song that just finished downloading, which the one
/// waiting for it is about to open).
fn prune_except(dir: &Path, limit: u64, keep: Option<&Path>) {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| e.path().extension().is_none_or(|x| x != "part"))
        .filter(|e| keep.is_none_or(|keep| e.path() != keep))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                meta.len(),
                e.into_path(),
            ))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
}

/// Reads a download while it is still arriving: a read of a part that has not come yet
/// waits for it, and the download jumps there when it is far ahead.
struct Growing {
    job: Arc<Download>,
    file: Option<File>,
    position: u64,
    /// While the decoder first looks through a fragmented MP4 (see [`Scan`]).
    scan: Option<Scan>,
    /// Bytes shown in place of the file's own, by where they start (see [`mp4_layout`]).
    patches: Vec<(u64, Vec<u8>)>,
}

/// A fragmented MP4 (ftyp, moov, sidx, then moof + mdat pairs) as the decoder's first look
/// sees it. That look walks every top-level part of the file, reading the end of each
/// fragment to skip it, so it would wait for the whole download. From the first fragment on it
/// sees one part to skip (a `skip` atom over the rest of the file, its bytes not waited for).
/// The decoder then goes back to the start (a seek to 0) and reads the real fragments one after
/// the other as they come, as it does anyway.
struct Scan {
    first_fragment: u64,
    total: u64,
    /// The pretend part was read: the next seek to the start ends the look.
    shown: bool,
}

impl Scan {
    /// The pretend bytes at `at` (at or past the first fragment): the `skip` atom's header,
    /// then zeros to the end of the file.
    fn fill(&mut self, at: u64, buffer: &mut [u8]) -> usize {
        self.shown = true;
        if at >= self.total {
            return 0;
        }
        let size = self.total - self.first_fragment;
        let header: Vec<u8> = match u32::try_from(size) {
            Ok(small) => [small.to_be_bytes().as_slice(), b"skip"].concat(),
            Err(_) => [
                1u32.to_be_bytes().as_slice(),
                b"skip",
                size.to_be_bytes().as_slice(),
            ]
            .concat(),
        };
        let offset = (at - self.first_fragment) as usize;
        let n = buffer.len().min((self.total - at) as usize);
        for (i, byte) in buffer[..n].iter_mut().enumerate() {
            *byte = header.get(offset + i).copied().unwrap_or(0);
        }
        n
    }
}

impl Growing {
    fn new(job: Arc<Download>) -> Self {
        Self {
            job,
            file: None,
            position: 0,
            scan: None,
            patches: vec![],
        }
    }
    fn file(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            // Finished downloads are renamed; an open file keeps working after that.
            let file = File::open(&self.job.part).or_else(|_| File::open(&self.job.target))?;
            self.file = Some(file);
        }
        Ok(self.file.as_mut().unwrap())
    }
}

impl Read for Growing {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let position = self.position;
        let mut buffer = buffer;
        if let Some(scan) = &mut self.scan {
            if position >= scan.first_fragment {
                let n = scan.fill(position, buffer);
                self.position += n as u64;
                return Ok(n);
            }
            // Before the first fragment: never past it while the decoder looks.
            let room = (scan.first_fragment - position) as usize;
            let room = room.min(buffer.len());
            buffer = &mut buffer[..room];
        }
        let missing = {
            let mut progress = self.job.lock();
            let missing = progress.covered_until(position).is_none() && !progress.done;
            if missing {
                progress.want = Some(position);
                progress.waiting += 1;
            }
            missing
        };
        let arrived = self.job.wait(
            |p| p.covered_until(position).is_some() || p.total.is_some_and(|t| position >= t),
            Duration::from_secs(600),
        );
        if missing {
            let mut progress = self.job.lock();
            progress.waiting = progress.waiting.saturating_sub(1);
        }
        if arrived.is_err() {
            // The song ends here, short of its end: the player pauses at this place.
            CUT_SHORT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(self.job.target.clone());
        }
        arrived?;
        let end = {
            let progress = self.job.lock();
            match progress.covered_until(position) {
                Some(end) => end,
                None => return Ok(0),
            }
        };
        let size = buffer.len().min((end - position) as usize);
        let file = self.file()?;
        file.seek(SeekFrom::Start(position))?;
        let n = file.read(&mut buffer[..size])?;
        for (at, bytes) in &self.patches {
            for (i, byte) in bytes.iter().enumerate() {
                let spot = at + i as u64;
                if spot >= position && spot < position + n as u64 {
                    buffer[(spot - position) as usize] = *byte;
                }
            }
        }
        self.position += n as u64;
        {
            let mut progress = self.job.lock();
            progress.read_to = progress.read_to.max(self.position);
        }
        self.job.changed.notify_all();
        Ok(n)
    }
}

impl Seek for Growing {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        // Back to the start after the pretend part: the decoder's first look is over.
        if to == SeekFrom::Start(0) && self.scan.as_ref().is_some_and(|s| s.shown) {
            self.scan = None;
        }
        self.position = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::Current(by) => self
                .position
                .checked_add_signed(by)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Seek before start"))?,
            SeekFrom::End(by) => {
                self.job
                    .wait(|p| p.total.is_some(), Duration::from_secs(600))?;
                let total = self.job.lock().total.unwrap_or(0);
                total.checked_add_signed(by).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Seek before start")
                })?
            }
        };
        Ok(self.position)
    }
}

impl Drop for Growing {
    fn drop(&mut self) {
        self.job.release();
    }
}

/// What Needle reads of an MP4's top-level layout before the decoder opens it.
#[derive(Debug, Default, PartialEq)]
struct Mp4 {
    /// Where the first fragment (`moof`) starts, for a fragmented file.
    first_fragment: Option<u64>,
    /// Bytes the decoder is shown in place of the file's own (see [`mp4_layout`]).
    patches: Vec<(u64, Vec<u8>)>,
}

/// Read an MP4's layout as it arrives, one top-level header at a time: where its first
/// fragment is, and, for a fragmented file whose header says it is 0 seconds long (common: the
/// length is only known from its fragments), the real length from its segment index (`sidx`),
/// or else `seconds`, written into each track's `mdhd` as the decoder reads it. Without a
/// length a seek can only go to the start. `None` for a plain MP4 (its `mdat` first) or one
/// that cannot be read so.
fn mp4_layout<R: Read + Seek>(reader: &mut R, total: u64, seconds: f64) -> Option<Mp4> {
    let mut at = 0u64;
    let (mut moov, mut sidx) = (None, None);
    let mut first_fragment = None;
    for _ in 0..32 {
        if at + 8 > total {
            break;
        }
        let (size, kind, _) = atom_at(reader, at)?;
        match &kind {
            b"moof" => {
                first_fragment = Some(at);
                break;
            }
            b"mdat" => return None,
            b"moov" => moov = Some((at, size)),
            b"sidx" => sidx = Some((at, size)),
            _ => {}
        }
        if size < 8 {
            return None;
        }
        at += size;
    }
    let first_fragment = first_fragment?;
    let mut mp4 = Mp4 {
        first_fragment: Some(first_fragment),
        patches: vec![],
    };
    let Some((moov_at, moov_size)) = moov.filter(|(_, size)| *size < 4 << 20) else {
        return Some(mp4);
    };
    let moov_bytes = read_range(reader, moov_at, moov_size)?;
    // The segment index: its timescale and the sum of its parts' lengths.
    let indexed = sidx
        .filter(|(_, size)| *size < 1 << 20)
        .and_then(|(at, size)| read_range(reader, at, size))
        .and_then(|bytes| sidx_length(&bytes));
    for (offset, timescale, width) in mdhd_durations(&moov_bytes) {
        let field = moov_at + offset as u64;
        let now = &moov_bytes[offset..offset + width];
        if now.iter().any(|b| *b != 0) || timescale == 0 {
            continue;
        }
        let ticks = match indexed {
            Some((ticks, scale)) if scale > 0 => {
                (ticks as u128 * timescale as u128 / scale as u128) as u64
            }
            _ if seconds > 0. => (seconds * timescale as f64) as u64,
            _ => continue,
        };
        let bytes = if width == 8 {
            ticks.to_be_bytes().to_vec()
        } else {
            match u32::try_from(ticks) {
                Ok(t) => t.to_be_bytes().to_vec(),
                Err(_) => continue,
            }
        };
        mp4.patches.push((field, bytes));
    }
    Some(mp4)
}

/// The size and kind of the atom at `at` (and its header's length).
fn atom_at<R: Read + Seek>(reader: &mut R, at: u64) -> Option<(u64, [u8; 4], u64)> {
    reader.seek(SeekFrom::Start(at)).ok()?;
    let mut header = [0u8; 8];
    reader.read_exact(&mut header).ok()?;
    let kind: [u8; 4] = header[4..].try_into().ok()?;
    let size = u64::from(u32::from_be_bytes(header[..4].try_into().ok()?));
    if size == 1 {
        let mut large = [0u8; 8];
        reader.read_exact(&mut large).ok()?;
        return Some((u64::from_be_bytes(large), kind, 16));
    }
    Some((size, kind, 8))
}

fn read_range<R: Read + Seek>(reader: &mut R, at: u64, size: u64) -> Option<Vec<u8>> {
    reader.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn be(bytes: &[u8], at: usize, width: usize) -> Option<u64> {
    let part = bytes.get(at..at + width)?;
    Some(part.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b)))
}

/// The children of an atom's payload `bytes[from..to]`: (start, size, kind).
fn children(bytes: &[u8], from: usize, to: usize) -> Vec<(usize, usize, [u8; 4])> {
    let mut out = vec![];
    let mut at = from;
    while at + 8 <= to {
        let Some(size) = be(bytes, at, 4) else {
            break;
        };
        let kind: [u8; 4] = bytes[at + 4..at + 8].try_into().unwrap_or_default();
        let size = size as usize;
        if size < 8 || at + size > to {
            break;
        }
        out.push((at, size, kind));
        at += size;
    }
    out
}

/// Each track's `mdhd` duration field in a `moov` atom's bytes: its offset, the track's
/// timescale, and the field's width (4 or 8 bytes).
fn mdhd_durations(moov: &[u8]) -> Vec<(usize, u32, usize)> {
    let mut found = vec![];
    for (trak, size, kind) in children(moov, 8, moov.len()) {
        if &kind != b"trak" {
            continue;
        }
        for (mdia, size, kind) in children(moov, trak + 8, trak + size) {
            if &kind != b"mdia" {
                continue;
            }
            for (mdhd, _, kind) in children(moov, mdia + 8, mdia + size) {
                if &kind != b"mdhd" {
                    continue;
                }
                let version = moov.get(mdhd + 8).copied().unwrap_or(0);
                let (scale_at, width) = if version == 1 {
                    (mdhd + 12 + 16, 8)
                } else {
                    (mdhd + 12 + 8, 4)
                };
                if let Some(scale) = be(moov, scale_at, 4)
                    && moov.len() >= scale_at + 4 + width
                {
                    found.push((scale_at + 4, scale as u32, width));
                }
            }
        }
    }
    found
}

/// A segment index's whole length: the sum of its parts' durations, in its timescale.
fn sidx_length(sidx: &[u8]) -> Option<(u64, u32)> {
    let version = *sidx.get(8)?;
    let timescale = be(sidx, 16, 4)? as u32;
    let refs_at = if version == 0 { 20 + 8 } else { 20 + 16 };
    let count = be(sidx, refs_at + 2, 2)? as usize;
    let mut ticks = 0u64;
    for n in 0..count {
        ticks += be(sidx, refs_at + 4 + n * 12 + 4, 4)?;
    }
    Some((ticks, timescale))
}

/// Formats the stream decoder reads while they arrive; others wait for the whole song.
fn streams_as_it_comes(format: &str) -> bool {
    matches!(
        format,
        "mp3" | "flac" | "wav" | "aac" | "adts" | "ogg" | "oga" | "m4a" | "mp4" | "m4b" | "alac"
    )
}

/// Play a source song: from this computer when it is here, else streamed from the server.
pub fn open(track: &Track) -> Result<Box<dyn Source + Send>> {
    open_with(track, &cache_dir()?, &*resolver()?)
}

/// `open`, with the cache folder and the way to get stream links given.
pub fn open_with(
    track: &Track,
    cache: &Path,
    resolver: &Resolver,
) -> Result<Box<dyn Source + Send>> {
    open_with_links(track, cache, resolver, link_resolver().as_ref())
}

/// `open_with`, with the way catalogue sources give their links given too.
pub fn open_with_links(
    track: &Track,
    cache: &Path,
    resolver: &Resolver,
    links: Option<&Arc<LinkResolver>>,
) -> Result<Box<dyn Source + Send>> {
    let kept = kept_path_in(cache, track)?;
    if kept.is_file() {
        let decoder = crate::audio_file::decode(&kept)?;
        note_file_facts(
            track,
            &kept,
            decoder.total_duration().map(|d| d.as_secs_f64()),
        );
        return Ok(Box::new(decoder));
    }
    let target = cache_path_in(cache, track)?;
    // Opened again: an earlier stream of it that gave up is old news.
    CUT_SHORT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&target);
    if target.is_file() {
        // Played again: move it to the back of the queue for pruning.
        let _ = File::options()
            .append(true)
            .open(&target)
            .and_then(|f| f.set_modified(SystemTime::now()));
        // No link is asked: what the player's chip shows comes from the file (see
        // `file_facts`).
        // A fragmented MP4 that says it is 0 seconds long gets its length (see `mp4_layout`).
        if let Some(decoder) = open_fragmented(&target, track.duration) {
            let seconds = decoder.total_duration().map(|d| d.as_secs_f64());
            note_file_facts(track, &target, seconds);
            return Ok(decoder);
        }
        match crate::audio_file::decode(&target) {
            Ok(decoder) => {
                let seconds = decoder.total_duration().map(|d| d.as_secs_f64());
                note_file_facts(track, &target, seconds);
                return Ok(Box::new(decoder));
            }
            // A kept stream that cannot be read would fail every time, after a restart too:
            // it goes, and the song is fetched again.
            Err(error) => {
                crate::logfile::warn(format!(
                    "A kept stream of {} could not be read ({error:#}); it is fetched again",
                    track.title
                ));
                let _ = std::fs::remove_file(&target);
            }
        }
    }
    let job = download_with(track, &target, cache, resolver, links)?;
    let format = job
        .lock()
        .format
        .clone()
        .unwrap_or_else(|| track.format.to_lowercase());
    if streams_as_it_comes(&format) {
        if let Err(error) = job.wait(
            |p| p.total.is_some() || !p.ranges.is_empty(),
            GIVE_UP + STALL,
        ) {
            job.release();
            return Err(stream_error(&job, track, error));
        }
        let total = job.lock().total;
        // A fragmented MP4 starts with its first fragments, not after the whole file, and
        // knows its length, so a seek goes where it should.
        let mp4 = match (format.as_str(), total) {
            ("m4a" | "mp4" | "m4b", Some(total)) => {
                job.add_reader();
                mp4_layout(&mut Growing::new(job.clone()), total, track.duration)
            }
            _ => None,
        };
        job.add_reader();
        let mut reader = Growing::new(job.clone());
        if let (Some(mp4), Some(total)) = (mp4, total) {
            reader.scan = mp4.first_fragment.map(|first_fragment| Scan {
                first_fragment,
                total,
                shown: false,
            });
            reader.patches = mp4.patches;
        }
        let mut builder = rodio::Decoder::builder()
            .with_data(reader)
            .with_seekable(true)
            .with_gapless(true)
            .with_hint(&format);
        if let Some(total) = total {
            builder = builder.with_byte_len(total);
        }
        match builder.build() {
            Ok(decoder) => {
                job.release();
                return Ok(Box::new(decoder));
            }
            Err(error) => crate::logfile::warn(format!(
                "Streaming {} as it arrives failed ({error}); waiting for the whole song",
                track.title
            )),
        }
    }
    // The whole song first (formats read from the end, and Dolby through FFmpeg).
    let waited = job.finish(Duration::from_secs(600));
    job.release();
    waited.map_err(|e| stream_error(&job, track, e))?;
    Ok(Box::new(crate::audio_file::decode(&target)?))
}

/// A cached fragmented MP4 whose header needs its length, with that length shown to the
/// decoder; `None` for any other file (it opens as files do).
fn open_fragmented(path: &Path, seconds: f64) -> Option<Box<dyn Source + Send>> {
    let mut file = File::open(path).ok()?;
    let total = file.metadata().ok()?.len();
    let mut head = [0u8; 8];
    file.read_exact(&mut head).ok()?;
    if &head[4..] != b"ftyp" {
        return None;
    }
    let mp4 = mp4_layout(&mut file, total, seconds)?;
    if mp4.patches.is_empty() {
        return None;
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    let reader = Patched {
        file,
        position: 0,
        patches: mp4.patches,
    };
    let decoder = rodio::Decoder::builder()
        .with_data(reader)
        .with_byte_len(total)
        .with_seekable(true)
        .with_gapless(true)
        .with_hint("m4a")
        .build()
        .ok()?;
    Some(Box::new(decoder))
}

/// A file read with some bytes shown in place of its own.
struct Patched {
    file: File,
    position: u64,
    patches: Vec<(u64, Vec<u8>)>,
}

impl Read for Patched {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buffer)?;
        let start = self.position;
        for (at, bytes) in &self.patches {
            for (i, byte) in bytes.iter().enumerate() {
                let spot = at + i as u64;
                if spot >= start && spot < start + n as u64 {
                    buffer[(spot - start) as usize] = *byte;
                }
            }
        }
        self.position += n as u64;
        Ok(n)
    }
}

impl Seek for Patched {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = self.file.seek(to)?;
        Ok(self.position)
    }
}

/// Why a song's stream failed. (the apps show
/// it as it is); a music server's says which song.
///
/// A catalogue source's: its own sentence when it said one (asked again for a link), else the
/// technical detail, which the player puts in the log and replaces with a plain line naming the
/// source (see `audio_links`).
fn stream_error(job: &Download, track: &Track, error: io::Error) -> anyhow::Error {
    if job.source.is_some() {
        if let Some(own) = job.lock().own.clone() {
            return own.into();
        }
        return anyhow::anyhow!("{error}");
    }
    anyhow::anyhow!("{} could not be streamed: {error}", track.title)
}

/// Make sure a source song is whole in the cache (downloading it if needed), and return
/// where it is: kept, or cached.
fn ensure_local(track: &Track, cache: &Path, resolver: &Resolver) -> Result<PathBuf> {
    let kept = kept_path_in(cache, track)?;
    if kept.is_file() {
        return Ok(kept);
    }
    let target = cache_path_in(cache, track)?;
    if !target.is_file() {
        let job = download_with(track, &target, cache, resolver, link_resolver().as_ref())?;
        let waited = job.finish(Duration::from_secs(1800));
        job.release();
        waited?;
    }
    Ok(target)
}

/// Start downloading a source song into the cache, so it starts at once when it plays.
/// Returns straight away; does nothing when the song is here or already coming.
pub fn prefetch(track: &Track) {
    if crate::network::seems_down()
        || track
            .source()
            .is_some_and(|(source, _)| resting(source).is_some())
    {
        return;
    }
    let (Ok(cache), Ok(resolver)) = (cache_dir(), resolver()) else {
        return;
    };
    prefetch_with(track, &cache, resolver);
}

fn prefetch_with(track: &Track, cache: &Path, resolver: Arc<Resolver>) {
    let (Ok(kept), Ok(target)) = (kept_path_in(cache, track), cache_path_in(cache, track)) else {
        return;
    };
    if kept.is_file()
        || target.is_file()
        || ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&target)
    {
        return;
    }
    let (track, cache) = (track.clone(), cache.to_path_buf());
    std::thread::spawn(move || {
        // Ahead of its turn: after what the listener asks for.
        crate::plugin_calls::set_why(crate::plugin_calls::Why::Ahead);
        if let Ok(job) = download_with(
            &track,
            &target,
            &cache,
            &*resolver,
            link_resolver().as_ref(),
        ) {
            let _ = job.finish(Duration::from_secs(1800));
            job.release();
        }
    });
}

/// Keep a source song on this computer: download it if needed, and move it where the cache
/// never clears it.
pub fn keep(track: &Track) -> Result<()> {
    refuse_stream_only(track, "kept on this device")?;
    keep_with(track, &cache_dir()?, &*resolver()?)
}

fn keep_with(track: &Track, cache: &Path, resolver: &Resolver) -> Result<()> {
    let kept = kept_path_in(cache, track)?;
    if kept.is_file() {
        return Ok(());
    }
    let local = ensure_local(track, cache, resolver)?;
    if let Some(folder) = kept.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::rename(&local, &kept).or_else(|_| std::fs::copy(&local, &kept).map(|_| ()))?;
    Ok(())
}

/// Stop keeping a source song: it moves back to the cache, which clears the oldest songs.
pub fn unkeep(track: &Track) -> Result<()> {
    let cache = cache_dir()?;
    let kept = kept_path_in(&cache, track)?;
    if kept.is_file() {
        let target = cache_path_in(&cache, track)?;
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::rename(&kept, &target)?;
        let _ = File::options()
            .append(true)
            .open(&target)
            .and_then(|f| f.set_modified(SystemTime::now()));
        prune(&cache, CACHE_LIMIT);
    }
    Ok(())
}

/// Download a source song completely and copy it into `folder` as
/// `Artist/Album/NN Title.ext`. Returns the new file.
pub fn save_to(track: &Track, folder: &Path) -> Result<PathBuf> {
    refuse_stream_only(track, "saved as a file")?;
    let local = ensure_local(track, &cache_dir()?, &*resolver()?)?;
    let clean = |s: &str, fallback: &str| {
        let s: String = s
            .chars()
            .map(|c| {
                if "<>:\"/\\|?*".contains(c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let s = s.trim().trim_end_matches('.').to_string();
        if s.is_empty() {
            fallback.to_string()
        } else {
            s
        }
    };
    let extension = local
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_else(|| "audio".into());
    let name = if track.track_number > 0 {
        format!(
            "{:02} {}",
            track.track_number,
            clean(&track.title, "Untitled")
        )
    } else {
        clean(&track.title, "Untitled")
    };
    let dir = folder
        .join(clean(track.display_album_artist(), "Unknown artist"))
        .join(clean(&track.album, "Unknown album"));
    std::fs::create_dir_all(&dir)?;
    // Claim the name by creating the file, so two saves at once never pick the same one.
    let mut n = 1;
    let (destination, mut file) = loop {
        let path = if n == 1 {
            dir.join(format!("{name}.{extension}"))
        } else {
            dir.join(format!("{name} ({n}).{extension}"))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => break (path, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(error) => return Err(error.into()),
        }
    };
    let copied = io::copy(&mut File::open(&local)?, &mut file).and_then(|_| file.sync_all());
    if let Err(error) = copied {
        drop(file);
        let _ = std::fs::remove_file(&destination);
        return Err(error.into());
    }
    Ok(destination)
}

#[cfg(test)]
#[path = "sources_link_tests.rs"]
pub(crate) mod link_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cache_folders_follow_the_plugin_id_grammar() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["", ".", "..", "a/b", r"a\b", "a:", "a b"] {
            assert!(source_dir(dir.path(), name).is_err());
        }
        assert_eq!(
            source_dir(dir.path(), "radio_2-x").unwrap(),
            dir.path().join("radio_2-x")
        );
        std::fs::write(dir.path().join("file"), []).unwrap();
        assert!(source_dir(dir.path(), "file").is_err());
    }

    #[test]
    fn paths_and_ids_round_trip() {
        let path = path_for("subsonic", "al/12#3%");
        assert_eq!(path, "source://subsonic/al%2F12%233%25");
        assert_eq!(
            parse_path(&path),
            Some(("subsonic", "al/12#3%".to_string()))
        );
        assert_eq!(parse_path("C:\\Music\\a.flac"), None);
        assert_eq!(track_id("subsonic", "1"), track_id("subsonic", "1"));
        assert_ne!(track_id("subsonic", "1"), track_id("jellyfin", "1"));
        let track = to_track(
            "subsonic",
            &Song {
                id: "7".into(),
                title: "T".into(),
                ..Default::default()
            },
            0,
        );
        assert!(track.is_streamed());
        assert_eq!(track.source(), Some(("subsonic", "7".to_string())));
    }

    #[test]
    fn songs_are_read_leniently() {
        let song = Song::from_value(&json!({
            "id": 42, "title": "Hey Hi", "artist": "KiiiKiii", "year": "2026",
            "duration": 170.6, "format": "FLAC", "bitrate": 900, "cover": "http://x/c"
        }))
        .unwrap();
        assert_eq!(
            (song.id.as_str(), song.year, song.format.as_str()),
            ("42", 2026, "flac")
        );
        assert!(
            Song::from_value(&json!({"id": "1"})).is_none(),
            "a song needs a title"
        );
        let odd =
            Song::from_value(&json!({"id": 1, "title": "T", "duration": "NaN", "year": "inf"}))
                .unwrap();
        assert_eq!((odd.duration, odd.year), (0., 0));
    }

    #[test]
    fn syncing_keeps_ratings_and_marks_songs_the_server_lost() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let song = |id: &str, title: &str| Song {
            id: id.into(),
            title: title.into(),
            artist: "A".into(),
            cover: format!("http://server/cover/{id}"),
            ..Default::default()
        };
        let first = apply(&library, "sub", &[song("1", "One"), song("2", "Two")]).unwrap();
        assert_eq!((first.added, first.updated, first.gone), (2, 0, 0));
        // The same list again changes nothing.
        let same = apply(&library, "sub", &[song("1", "One"), song("2", "Two")]).unwrap();
        assert_eq!((same.added, same.updated, same.gone), (0, 0, 0));
        assert_eq!(first.covers.len(), 2);
        let id = track_id("sub", "1");
        library
            .connection()
            .unwrap()
            .execute("UPDATE tracks SET rating=5 WHERE id=?", [&id])
            .unwrap();
        let again = apply(&library, "sub", &[song("1", "One (remaster)")]).unwrap();
        assert_eq!((again.added, again.updated, again.gone), (0, 1, 1));
        let one = library.track(&id).unwrap().unwrap();
        assert_eq!((one.title.as_str(), one.rating), ("One (remaster)", 5));
        assert!(
            library
                .track(&track_id("sub", "2"))
                .unwrap()
                .unwrap()
                .missing
        );
        assert_eq!(status(&library, "sub").0, 1);
        assert!(status(&library, "sub").1.is_some());
        // Another source's songs are left alone.
        apply(&library, "other", &[song("9", "Nine")]).unwrap();
        assert_eq!(forget(&library, "sub").unwrap(), 2);
        assert_eq!(status(&library, "other").0, 1);
        assert_eq!(library.search(&rule("other")).unwrap().len(), 1);
    }

    /// Refresh everything: every cover is asked for again, a song the server no longer has
    /// leaves the library and its playlists (others keep their ratings), and an empty list
    /// removes nothing.
    #[test]
    fn refresh_everything_fetches_all_covers_and_removes_lost_songs() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let song = |id: &str| Song {
            id: id.into(),
            title: format!("Song {id}"),
            artist: "A".into(),
            cover: format!("http://server/cover/{id}"),
            ..Default::default()
        };
        apply(&library, "sub", &[song("1"), song("2")]).unwrap();
        let (one, two) = (track_id("sub", "1"), track_id("sub", "2"));
        let conn = library.connection().unwrap();
        conn.execute("UPDATE tracks SET rating=5 WHERE id=?", [&one])
            .unwrap();
        // Both have covers now: a plain sync asks for none again.
        for id in [&one, &two] {
            let mut track = library.track(id).unwrap().unwrap();
            track.artwork = Some("cover.img".into());
            library.upsert(&track).unwrap();
        }
        assert!(
            apply(&library, "sub", &[song("1"), song("2")])
                .unwrap()
                .covers
                .is_empty()
        );
        library
            .save_playlist(&crate::model::Playlist {
                id: "p".into(),
                name: "Mix".into(),
                track_ids: vec![one.clone(), two.clone()],
                ..Default::default()
            })
            .unwrap();
        // An empty answer takes nothing away, even when refreshing.
        let empty = apply_with(&library, "sub", &[], true).unwrap();
        assert_eq!(empty.removed, 0);
        assert!(library.track(&two).unwrap().is_some());
        // The server lost song 2.
        let refreshed = apply_with(&library, "sub", &[song("1")], true).unwrap();
        assert_eq!((refreshed.removed, refreshed.covers.len()), (1, 1));
        assert!(library.track(&two).unwrap().is_none());
        assert_eq!(library.track(&one).unwrap().unwrap().rating, 5);
        let playlist = library
            .playlists()
            .unwrap()
            .into_iter()
            .find(|p| p.id == "p")
            .unwrap();
        assert_eq!(playlist.track_ids, vec![one]);
    }

    fn refresh_library() -> (tempfile::TempDir, Library, [Song; 3]) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let songs = ["one", "two", "three"].map(|id| Song {
            id: id.into(),
            title: id.into(),
            ..Default::default()
        });
        apply(&library, "sub", &songs).unwrap();
        library.set_json("source-synced:sub", &123).unwrap();
        let ids: Vec<_> = songs.iter().map(|s| track_id("sub", &s.id)).collect();
        for name in ["Local", "Server"] {
            library
                .store_playlist(&crate::model::Playlist {
                    id: name.into(),
                    name: name.into(),
                    track_ids: ids.clone(),
                    server: (name == "Server").then(|| crate::model::ServerPlaylist {
                        plugin: "sub".into(),
                        id: "remote".into(),
                        name: name.into(),
                        songs: ids.clone(),
                        ..Default::default()
                    }),
                    ..Default::default()
                })
                .unwrap();
        }
        (dir, library, songs)
    }

    fn assert_refresh_contents(library: &Library, songs: &[Song]) {
        let ids: Vec<_> = songs.iter().map(|s| track_id("sub", &s.id)).collect();
        assert_eq!(library.count().unwrap(), songs.len());
        for (id, song) in ids.iter().zip(songs) {
            let track = library.track(id).unwrap().unwrap();
            assert!(!track.missing);
            assert_eq!(track.title, song.title);
        }
        let lists = library.playlists().unwrap();
        assert_eq!(lists.len(), 2);
        for list in &lists {
            assert_eq!(list.track_ids, ids);
        }
        assert_eq!(lists[1].server.as_ref().unwrap().songs, ids);
        assert!(!lists[1].edited_here());
    }

    // Cross the old one-second commit interval before aborting the next write.
    fn fail_after_slow_write(library: &Library, trigger: &str) {
        let db = library.connection().unwrap();
        db.create_scalar_function(
            "slow_write",
            0,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8,
            |_| {
                std::thread::sleep(Duration::from_millis(1050));
                Ok(0)
            },
        )
        .unwrap();
        db.execute_batch(trigger).unwrap();
        // The next sync checks out this connection with its temporary trigger.
    }

    #[test]
    fn sync_rolls_back_slow_missing_updates_and_retries() {
        let (_dir, library, songs) = refresh_library();
        fail_after_slow_write(
            &library,
            "CREATE TEMP TRIGGER fail_second BEFORE UPDATE OF missing ON main.tracks
             WHEN OLD.missing=0 AND NEW.missing=1 BEGIN
                SELECT CASE WHEN (SELECT count(*) FROM tracks WHERE missing=1) = 0 THEN slow_write()
                            ELSE RAISE(ABORT, 'second missing update') END;
             END;",
        );
        let mut survivor = songs[0].clone();
        survivor.title = "Renamed".into();
        let error = apply(&library, "sub", std::slice::from_ref(&survivor)).unwrap_err();
        assert_eq!(error.to_string(), "second missing update");
        assert_eq!(status(&library, "sub"), (3, Some(123)));
        assert_refresh_contents(&library, &songs);

        library
            .connection()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_second")
            .unwrap();
        let retry = apply(&library, "sub", &[survivor]).unwrap();
        assert_eq!((retry.updated, retry.gone, retry.removed), (1, 2, 0));
        assert_eq!(status(&library, "sub").0, 1);
        assert_ne!(status(&library, "sub").1, Some(123));
        let ids: Vec<_> = songs.iter().map(|s| track_id("sub", &s.id)).collect();
        assert_eq!(library.track(&ids[0]).unwrap().unwrap().title, "Renamed");
        for id in &ids[1..] {
            assert!(library.track(id).unwrap().unwrap().missing);
        }
        for list in library.playlists().unwrap() {
            assert_eq!(list.track_ids, ids);
        }
    }

    #[test]
    fn refresh_rolls_back_slow_deletions_and_retries() {
        let (_dir, library, songs) = refresh_library();
        let mut survivor = to_track("sub", &songs[0], 0);
        let art = library.directory.join("artwork").join("cover.gif");
        let frame = b"\x21\xF9\x04\0\0\0\0\0\x2C";
        std::fs::write(&art, [b"GIF89a".as_slice(), frame, frame].concat()).unwrap();
        survivor.artwork = Some(art.to_string_lossy().into_owned());
        let moving = crate::media::keep_moving_still_cover(&library, &survivor).unwrap();
        fail_after_slow_write(
            &library,
            "CREATE TEMP TRIGGER fail_second BEFORE DELETE ON main.tracks BEGIN
                SELECT CASE WHEN (SELECT count(*) FROM tracks) = 3 THEN slow_write()
                            ELSE RAISE(ABORT, 'second deletion') END;
             END;",
        );
        let error = apply_with(&library, "sub", &songs[..1], true).unwrap_err();
        assert_eq!(error.to_string(), "second deletion");
        assert_refresh_contents(&library, &songs);
        assert_eq!(status(&library, "sub").1, Some(123));
        assert!(moving.is_file());

        library
            .connection()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_second")
            .unwrap();
        let retry = apply_with(&library, "sub", &songs[..1], true).unwrap();
        assert_eq!(retry.removed, 2);
        assert_refresh_contents(&library, &songs[..1]);
        assert_ne!(status(&library, "sub").1, Some(123));
        assert!(!moving.exists());
    }

    #[test]
    fn refresh_rolls_back_when_playlist_cleanup_fails() {
        let (_dir, library, songs) = refresh_library();
        // The local playlist is saved first. Failure on the next one must undo both.
        library
            .connection()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER fail_playlist BEFORE UPDATE ON playlists
                 WHEN OLD.id = 'Server' BEGIN SELECT RAISE(ABORT, 'playlist cleanup'); END;",
            )
            .unwrap();
        let mut changed = songs[0].clone();
        changed.title = "Renamed".into();
        let new = Song {
            id: "new".into(),
            title: "New".into(),
            ..Default::default()
        };
        let error = apply_with(&library, "sub", &[changed, new], true).unwrap_err();
        assert_eq!(error.to_string(), "playlist cleanup");
        assert_refresh_contents(&library, &songs);
        assert_eq!(status(&library, "sub").1, Some(123));
    }

    /// Server songs are not files here: they are never duplicates to recycle, files to move,
    /// albums to tag or give covers, or songs to download just to measure.
    #[test]
    fn file_only_features_leave_server_songs_alone() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let song = |id: &str| Song {
            id: id.into(),
            title: "Same".into(),
            artist: "A".into(),
            album: "B".into(),
            ..Default::default()
        };
        apply(&library, "sub", &[song("1"), song("2")]).unwrap();
        let tracks = library.search("").unwrap();
        assert_eq!(tracks.len(), 2);
        assert!(crate::doctor::find_duplicates(&tracks).is_empty());
        assert!(crate::doctor::album_issues(&tracks).is_empty());
        let plan = crate::doctor::plan_organize(&tracks, &["C:\\Music".into()], "{artist}/{title}");
        assert!(plan.moves.is_empty() && plan.skipped.is_empty());
        assert!(library.albums_without_covers().unwrap().is_empty());
        assert!(library.unmeasured(10).unwrap().is_empty());
    }

    /// A slow file server on this computer. With `ranges`, it answers "Range: bytes=N-" with
    /// that part (206); without, it always sends the whole file. Records each request's start.
    fn slow_server(data: Vec<u8>, ranges: bool) -> (String, Arc<Mutex<Vec<u64>>>) {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/song", listener.local_addr().unwrap());
        let starts: Arc<Mutex<Vec<u64>>> = Arc::default();
        let log = starts.clone();
        let data = Arc::new(data);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (data, log) = (data.clone(), log.clone());
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut start = 0u64;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                            break;
                        }
                        if let Some(value) = line.to_lowercase().strip_prefix("range: bytes=") {
                            start = value.trim().trim_end_matches('-').parse().unwrap_or(0);
                        }
                    }
                    let start = if ranges { start } else { 0 };
                    log.lock().unwrap().push(start);
                    let body = &data[start as usize..];
                    let head = if start > 0 {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{}/{}\r\nConnection: close\r\n\r\n",
                            body.len(),
                            data.len() - 1,
                            data.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                    };
                    let mut stream = stream;
                    if stream.write_all(head.as_bytes()).is_err() {
                        return;
                    }
                    for chunk in body.chunks(16 * 1024) {
                        if stream.write_all(chunk).is_err() {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(8));
                    }
                });
            }
        });
        (address, starts)
    }

    /// A file server whose first answer stops after `cut` bytes, as a connection that drops
    /// (a phone's Wi-Fi asleep); later ones answer "Range: bytes=N-" in full. Records each
    /// request's start.
    fn dropping_server(data: Vec<u8>, cut: usize) -> (String, Arc<Mutex<Vec<u64>>>) {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/song", listener.local_addr().unwrap());
        let starts: Arc<Mutex<Vec<u64>>> = Arc::default();
        let log = starts.clone();
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().flatten().enumerate() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut start = 0u64;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_lowercase().strip_prefix("range: bytes=") {
                        start = value.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                }
                log.lock().unwrap().push(start);
                let body = &data[start as usize..];
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{}/{}\r\nConnection: close\r\n\r\n",
                        body.len(),
                        data.len() - 1,
                        data.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/flac\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                };
                let mut stream = stream;
                let _ = stream.write_all(head.as_bytes());
                // The first answer drops part way; the rest are whole.
                let sent = if n == 0 { &body[..cut] } else { body };
                let _ = stream.write_all(sent);
                let _ = stream.flush();
                drop(stream);
            }
        });
        (address, starts)
    }

    fn song_bytes() -> Vec<u8> {
        (0..4_000_000u32).map(|i| (i % 251) as u8).collect()
    }

    fn server_track(id: &str) -> Track {
        to_track(
            "test",
            &Song {
                id: id.into(),
                title: id.into(),
                format: "flac".into(),
                ..Default::default()
            },
            0,
        )
    }

    /// A connection that drops in the middle of a song: the download asks again from where
    /// the song stopped (not from its start), and the song arrives whole.
    #[test]
    fn a_dropped_stream_goes_on_from_where_it_stopped() {
        let data = song_bytes();
        let cut = 1 << 20;
        let (link, starts) = dropping_server(data.clone(), cut);
        let dir = tempfile::tempdir().unwrap();
        let track = server_track("dropped");
        let target = dir.path().join("dropped.flac");
        let resolver = move |_: &str, _: &str| Ok(link.clone());
        let job = download(&track, &target, dir.path(), &resolver).unwrap();
        job.finish(Duration::from_secs(60)).unwrap();
        job.release();
        assert_eq!(std::fs::read(&target).unwrap(), data);
        let starts = starts.lock().unwrap().clone();
        assert_eq!(starts.len(), 2, "{starts:?}");
        assert_eq!(starts[1], cut as u64, "went on from where it stopped");
    }

    #[test]
    fn a_drop_after_a_seek_returns_to_the_reader_before_filling_old_holes() {
        use super::link_tests::{Serve, catalogue_track, links_for, serve};
        use std::sync::atomic::{AtomicBool, Ordering};
        let data = song_bytes();
        let mut how = Serve::new(data.clone(), "audio/flac");
        let dropped = Arc::new(AtomicBool::new(false));
        let once = dropped.clone();
        let seek = 2_000_000;
        how.hang_up = Arc::new(move |hit, _| {
            hit.range.is_some_and(|(start, _)| start == seek) && !once.swap(true, Ordering::SeqCst)
        });
        let (base, requests) = serve(how);
        let links = links_for("seek-back-test", move |_, _| {
            Ok(Link {
                url: format!("{base}/song"),
                ..Default::default()
            })
        });
        let dir = tempfile::tempdir().unwrap();
        let track = catalogue_track("seek-back-test", "drop", "flac");
        let target = cache_path_in(dir.path(), &track).unwrap();
        let job = download_with(
            &track,
            &target,
            dir.path(),
            &|_, _| unreachable!(),
            Some(&links),
        )
        .unwrap();
        assert_eq!(
            read_at(&job, seek, 20),
            data[seek as usize..seek as usize + 20]
        );
        assert!(dropped.load(Ordering::SeqCst));
        let starts: Vec<_> = requests
            .lock()
            .unwrap()
            .iter()
            .map(|hit| hit.range.unwrap().0)
            .collect();
        let jump = starts.iter().position(|start| *start == seek).unwrap();
        assert_eq!(starts[jump + 1], seek, "no backfill before the seek");
        job.finish(Duration::from_secs(20)).unwrap();
        job.release();
        assert_eq!(std::fs::read(target).unwrap(), data);
    }

    #[test]
    fn retry_follows_a_newer_seek_and_never_jumps_on_a_whole_file_response() {
        let mut progress = Progress {
            total: Some(1_000),
            ranges: vec![(0, 50), (500, 600)],
            ..Default::default()
        };
        assert_eq!(progress.resume_at(600, true), 600);
        progress.want = Some(900);
        assert_eq!(progress.resume_at(600, true), 900);
        assert_eq!(progress.resume_at(600, false), 0);
        progress.want = Some(510);
        assert_eq!(progress.resume_at(600, true), 600);
        assert_eq!(progress.resume_at(1_000, true), 50);
    }

    fn read_at(job: &Arc<Download>, at: u64, length: usize) -> Vec<u8> {
        job.add_reader();
        let mut reader = Growing::new(job.clone());
        reader.seek(SeekFrom::Start(at)).unwrap();
        let mut out = vec![0u8; length];
        reader.read_exact(&mut out).unwrap();
        out
    }

    /// Jumping near the end of a song that is still downloading asks the server for that part
    /// straight away; the gap is filled afterwards and the cached file is whole.
    #[test]
    fn a_jump_ahead_fetches_that_part_first() {
        let data = song_bytes();
        let (link, starts) = slow_server(data.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let track = server_track("jump");
        let target = cache_path_in(dir.path(), &track).unwrap();
        let resolver = move |_: &str, _: &str| Ok(link.clone());
        let job = download(&track, &target, dir.path(), &resolver).unwrap();
        let started = Instant::now();
        let at = 3_600_000u64;
        assert_eq!(
            read_at(&job, at, 1000),
            data[at as usize..at as usize + 1000]
        );
        // The whole file takes about two seconds at this speed; the jump comes back sooner.
        assert!(
            started.elapsed() < Duration::from_millis(900),
            "{:?}",
            started.elapsed()
        );
        assert!(starts.lock().unwrap().iter().any(|s| *s >= at - JUMP_AFTER));
        job.finish(Duration::from_secs(30)).unwrap();
        job.release();
        assert_eq!(std::fs::read(&target).unwrap(), data);
    }

    /// A reader that waits for a part that has not come yet makes the song "waiting" (so the
    /// player does not take the still output for a stuck one), until the part comes.
    #[test]
    fn a_reader_waiting_for_its_part_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let track = server_track("waiting");
        let target = cache_path_in(dir.path(), &track).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let part = target.with_extension("flac.part");
        std::fs::write(&part, vec![7u8; 1000]).unwrap();
        let job = Arc::new(Download {
            part,
            target: target.clone(),
            progress: Mutex::new(Progress {
                ranges: vec![(0, 100)],
                total: Some(1000),
                // The connection dropped: the reader waits however long it takes.
                retrying: true,
                ..Default::default()
            }),
            changed: Condvar::new(),
            source: None,
            started: Instant::now(),
        });
        ACTIVE.lock().unwrap().insert(target.clone(), job.clone());
        assert!(!waiting_in(dir.path(), &track));
        let reader = std::thread::spawn({
            let job = job.clone();
            move || read_at(&job, 500, 10)
        });
        let started = Instant::now();
        while !waiting_in(dir.path(), &track) {
            assert!(started.elapsed() < Duration::from_secs(5), "never waiting");
            std::thread::sleep(Duration::from_millis(10));
        }
        {
            let mut progress = job.lock();
            progress.add(100, 1000);
            progress.retrying = false;
        }
        job.changed.notify_all();
        assert_eq!(reader.join().unwrap(), vec![7u8; 10]);
        assert!(!waiting_in(dir.path(), &track));
        ACTIVE.lock().unwrap().remove(&target);
    }

    /// A download that fails while a reader waits for its next part ends the song short, and
    /// the song is reported once as cut short (for the player to pause there).
    #[test]
    fn a_failed_stream_is_reported_cut_short_once() {
        let dir = tempfile::tempdir().unwrap();
        let track = server_track("cut");
        let target = cache_path_in(dir.path(), &track).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let part = target.with_extension("flac.part");
        std::fs::write(&part, vec![7u8; 100]).unwrap();
        let job = Arc::new(Download {
            part,
            target,
            progress: Mutex::new(Progress {
                ranges: vec![(0, 100)],
                total: Some(1000),
                error: Some("The server stopped answering".into()),
                ..Default::default()
            }),
            changed: Condvar::new(),
            source: None,
            started: Instant::now(),
        });
        assert!(!cut_short_in(dir.path(), &track));
        job.add_reader();
        let mut reader = Growing::new(job.clone());
        reader.position = 500;
        assert!(reader.read(&mut [0u8; 10]).is_err());
        assert!(cut_short_in(dir.path(), &track));
        assert!(!cut_short_in(dir.path(), &track), "reported once");
    }

    /// An empty answer fails the download and leaves nothing in the cache to fail again.
    #[test]
    fn an_empty_answer_is_not_kept() {
        let (link, _) = slow_server(vec![], true);
        let dir = tempfile::tempdir().unwrap();
        let track = server_track("empty");
        let target = cache_path_in(dir.path(), &track).unwrap();
        let resolver = move |_: &str, _: &str| Ok(link.clone());
        let job = download(&track, &target, dir.path(), &resolver).unwrap();
        let result = job.finish(Duration::from_secs(10));
        job.release();
        assert!(result.unwrap_err().to_string().contains("empty"));
        assert!(!target.exists());
    }

    /// A server that always sends the whole file still gives the right bytes after a jump.
    #[test]
    fn a_jump_works_without_part_requests_too() {
        let data = song_bytes();
        let (link, starts) = slow_server(data.clone(), false);
        let dir = tempfile::tempdir().unwrap();
        let track = server_track("whole");
        let target = cache_path_in(dir.path(), &track).unwrap();
        let resolver = move |_: &str, _: &str| Ok(link.clone());
        let job = download(&track, &target, dir.path(), &resolver).unwrap();
        let at = 3_000_000u64;
        assert_eq!(
            read_at(&job, at, 1000),
            data[at as usize..at as usize + 1000]
        );
        job.finish(Duration::from_secs(30)).unwrap();
        job.release();
        assert_eq!(std::fs::read(&target).unwrap(), data);
        assert!(starts.lock().unwrap().iter().all(|s| *s == 0));
    }

    /// Kept songs live outside the cache, survive pruning, and play without the network;
    /// letting go moves them back. Prefetching fills the cache ahead of time.
    #[test]
    fn kept_and_prefetched_songs() {
        let data = song_bytes();
        let (link, starts) = slow_server(data.clone(), true);
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("stream-cache");
        let track = server_track("kept");
        let resolver = {
            let link = link.clone();
            move |_: &str, _: &str| Ok(link.clone())
        };
        keep_with(&track, &cache, &resolver).unwrap();
        let kept = kept_path_in(&cache, &track).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), data);
        assert!(!cache_path_in(&cache, &track).unwrap().exists());
        prune(&cache, 0);
        assert!(kept.exists(), "pruning the cache never touches kept songs");
        let requests = starts.lock().unwrap().len();
        keep_with(&track, &cache, &resolver).unwrap();
        assert_eq!(
            starts.lock().unwrap().len(),
            requests,
            "already kept: no download"
        );

        let next = server_track("next");
        let shared: Arc<Resolver> = Arc::new(resolver);
        prefetch_with(&next, &cache, shared);
        let target = cache_path_in(&cache, &next).unwrap();
        let started = Instant::now();
        while !target.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "prefetch did not finish"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(std::fs::read(&target).unwrap(), data);
    }

    #[test]
    fn prune_removes_the_oldest_files_first() {
        let dir = tempfile::tempdir().unwrap();
        for (i, name) in ["a.flac", "b.flac", "c.flac"].iter().enumerate() {
            let path = dir.path().join(name);
            std::fs::write(&path, vec![0u8; 100]).unwrap();
            File::options()
                .append(true)
                .open(&path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + i as u64))
                .unwrap();
        }
        std::fs::write(dir.path().join("d.flac.part"), vec![0u8; 100]).unwrap();
        prune(dir.path(), 200);
        assert!(!dir.path().join("a.flac").exists());
        assert!(dir.path().join("b.flac").exists() && dir.path().join("c.flac").exists());
        assert!(
            dir.path().join("d.flac.part").exists(),
            "downloads under way stay"
        );
    }

    /// A stream on this device names its own type by its first bytes (a cached replay asks for
    /// no link, so the chip's type comes from there).
    #[test]
    fn a_streams_type_is_read_from_its_first_bytes() {
        let cases: [(&[u8], Option<&str>); 9] = [
            (b"\0\0\0\x18ftypdash", Some("m4a")),
            (&[0x1A, 0x45, 0xDF, 0xA3, 0x9F], Some("webm")),
            (b"OggS\0\x02", Some("ogg")),
            (b"fLaC\0\0", Some("flac")),
            (b"RIFF$\0\0\0WAVEfmt ", Some("wav")),
            (b"ID3\x04\0", Some("mp3")),
            (&[0xFF, 0xFB, 0x90, 0x64], Some("mp3")),
            (&[0xFF, 0xF1, 0x50, 0x80], Some("aac")),
            (b"<html>", None),
        ];
        for (head, format) in cases {
            assert_eq!(sniffed_format(head), format, "{head:?}");
        }
        assert_eq!(
            chip_format(sniffed_format(b"\0\0\0\x18ftypM4A ").unwrap()),
            "AAC"
        );
        assert_eq!(
            chip_format(sniffed_format(&[0x1A, 0x45, 0xDF, 0xA3]).unwrap()),
            "OPUS"
        );
    }
}
