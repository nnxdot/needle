//! Music videos: a kind of their own (DESIGN part 11). A video's SOUND is its own audio link
//! and plays through Needle's engine as any catalogue link does (bounded parts, the first
//! fragment, the retry, the failure rules, the real length), so every sound tool works. Its
//! PICTURE link is the app's to decode and draw, in time with the engine's clock ([`Clock`]).
//!
//! A video is a queue item whose service id starts with [`PREFIX`]: `source://<source>/video:<id>`
//! (its library id is so never a song's). It is stream-only. A song knows its video and a video
//! its song through `Track::catalogue` (`video_id`, `song_id`), and the player can switch from
//! one to the other ([`other_version`]).
//!
//! An app says what it can do with a picture ([`set_shape`]): show it apart from the sound
//! (the way Needle plays videos), only play picture and sound together in its own player (then
//! a video is an outside stream for [`OUTSIDE_PLAYER`]: the hook is here, no such player is
//! built), or nothing (the sound plays alone and nothing breaks).
use crate::{model::Track, sources::Link};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
};

/// The start of a music video's service id in its path.
pub const PREFIX: &str = "video:";
/// The outside player that would play a video's picture and sound together (not built).
pub const OUTSIDE_PLAYER: &str = "video";

/// A video's picture: the link the app reads (H.264 in fragmented MP4, picture only), and what
/// it holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureLink {
    pub url: String,
    /// Sent with every request for it.
    pub headers: Vec<(String, String)>,
    /// Unix seconds; past it, ask for a fresh one ([`fresh_picture`]).
    pub expires_at: Option<i64>,
    /// Such as "avc1.4d401f".
    pub codec: String,
    /// Such as "video/mp4".
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub bitrate: u64,
    /// Bytes, when the source says.
    pub size: u64,
}

/// What a source's `video(id)` gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoLinks {
    pub id: String,
    /// The video's own sound, for Needle's engine.
    pub sound: Option<Link>,
    pub picture: Option<PictureLink>,
    /// Picture and sound in one file (for a player that plays both together).
    pub muxed: Option<PictureLink>,
    /// Every picture the source has for the video (largest first; DESIGN part 19): the core
    /// picks one (`video_quality`). Empty: one picture (`picture`), no choice.
    pub pictures: Vec<PictureLink>,
    /// Its still (a large wide picture, 1280x720), when the source has one: shown before the
    /// live frame in place of a list's small one. `None` when the answer leaves it out.
    pub still: Option<String>,
}

fn text(value: &Value, key: &str) -> String {
    match &value[key] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn headers(value: &Value) -> Vec<(String, String)> {
    value["headers"]
        .as_object()
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn picture_from(value: &Value, top: &Value) -> Option<PictureLink> {
    let url = text(value, "url");
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let mut headers = headers(value);
    if headers.is_empty() {
        headers = self::headers(top);
    }
    let number = |key: &str| value[key].as_f64().filter(|n| n.is_finite() && *n >= 0.);
    Some(PictureLink {
        url,
        headers,
        expires_at: value["expires_at"]
            .as_f64()
            .or_else(|| top["expires_at"].as_f64())
            .map(|t| t as i64),
        codec: text(value, "codec"),
        mime: text(value, "mime"),
        width: number("width").unwrap_or(0.) as u32,
        height: number("height").unwrap_or(0.) as u32,
        fps: number("fps").unwrap_or(0.),
        bitrate: number("bitrate").unwrap_or(0.) as u64,
        size: number("size").unwrap_or(0.) as u64,
    })
}

/// Read what a source's `video(id)` gave: `{ id, expires_at, headers, picture: {…}, sound:
/// { url, format, … }, muxed: {…} | null }`, or `{ error, retry_after }` (its own sentence).
pub fn parse_video(value: &Value) -> Result<VideoLinks> {
    if let Some(message) = value["error"].as_str().filter(|m| !m.trim().is_empty()) {
        return Err(crate::sources::SourceError {
            message: message.trim().to_string(),
            retry_after: value["retry_after"]
                .as_f64()
                .filter(|s| s.is_finite() && *s > 0.)
                .map(|s| s.ceil() as u64),
        }
        .into());
    }
    let sound = picture_from(&value["sound"], value).map(|part| Link {
        url: part.url,
        expires_at: part.expires_at,
        format: Some(text(&value["sound"], "format").to_lowercase()).filter(|f| !f.is_empty()),
        headers: part.headers,
        open_ended: value["sound"]["open_ended"].as_bool().unwrap_or(false),
        bitrate: crate::sources::kbps(Some(part.bitrate as f64)),
    });
    let links = VideoLinks {
        id: text(value, "id"),
        sound,
        picture: picture_from(&value["picture"], value),
        muxed: picture_from(&value["muxed"], value),
        pictures: value["pictures"]
            .as_array()
            .map(|all| all.iter().filter_map(|p| picture_from(p, value)).collect())
            .unwrap_or_default(),
        still: web_link(&text(value, "still")),
    };
    if links.sound.is_none() && links.picture.is_none() && links.muxed.is_none() {
        bail!("The source gave no link for this video");
    }
    Ok(links)
}

/// A link an app can load (http or https), else none: never an empty link.
fn web_link(link: &str) -> Option<String> {
    let link = link.trim();
    (link.starts_with("https://") || link.starts_with("http://")).then(|| link.to_string())
}

/// Whether a queue item or library row is a music video.
pub fn is_video(track: &Track) -> bool {
    track.source().is_some_and(|(_, id)| id.starts_with(PREFIX))
}

/// The source and the video's own id of a music video's track.
pub fn video_of(track: &Track) -> Option<(String, String)> {
    let (source, id) = track.source()?;
    let id = id.strip_prefix(PREFIX)?.to_string();
    Some((source.to_string(), id))
}

// ---- What the app can do with a picture -------------------------------------------------

/// What an app can do with a video's picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// No video part (or no decoder on this device): the sound plays alone.
    #[default]
    None,
    /// It shows the picture apart from the sound, in time with Needle's clock.
    Apart,
    /// It can only play picture and sound together in its own player: a video is an outside
    /// stream (not built).
    Together,
}

static SHAPE: AtomicU8 = AtomicU8::new(0);

/// What this app can do with a video's picture (it says so at start, and again when it
/// changes: a window with no video part, a device without a decoder).
pub fn set_shape(shape: Shape) {
    SHAPE.store(shape as u8, Ordering::SeqCst);
}

/// Tests that change the shape take this, one at a time (it is one value for the process).
#[cfg(test)]
pub(crate) fn shape_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn shape() -> Shape {
    match SHAPE.load(Ordering::SeqCst) {
        1 => Shape::Apart,
        2 => Shape::Together,
        _ => Shape::None,
    }
}

/// Whether the app shows this item's picture.
pub fn shows_picture(track: &Track) -> bool {
    is_video(track) && shape() == Shape::Apart
}

// ---- The picture links -------------------------------------------------------------------

#[derive(Default)]
struct Kept {
    picture: Option<PictureLink>,
    muxed: Option<PictureLink>,
    /// Its large still (`VideoLinks::still`), kept for the run: an answer that leaves it out
    /// never takes it away.
    still: Option<String>,
    /// When the app was last given a fresh link, and the network's change count then.
    fresh_at: Option<std::time::Instant>,
    fresh_epoch: u64,
    /// When the source was last asked for one (also when it could not be reached): the gap.
    asked_at: Option<std::time::Instant>,
    /// Fresh links refused at once (see [`REFUSED_AT_ONCE`]), in a row: two is the end.
    refused_at_once: u32,
    /// When the last fresh links after a refusal were given (at most [`MOST_FRESH`] in
    /// [`FRESH_WINDOW`]).
    refusals: Vec<std::time::Instant>,
}

/// The most fresh picture links for one video's refusals in [`FRESH_WINDOW`]: a guard that holds
/// even when an app tells of network changes too often (each would count as a new refusal).
const MOST_FRESH: usize = 4;
const FRESH_WINDOW: std::time::Duration = std::time::Duration::from_secs(120);

/// A fresh picture link refused this soon after it was given, on the same network, did not
/// work at all; one refused later did work for a while (a new refusal: the network changed).
const REFUSED_AT_ONCE: std::time::Duration = std::time::Duration::from_secs(30);
/// The least time between two fresh picture links for one video (DESIGN part 18), in ms.
static PICTURE_GAP_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(10_000);

/// Tests: a shorter least time between two fresh picture links.
#[doc(hidden)]
pub fn set_picture_gap_for_tests(gap: std::time::Duration) {
    PICTURE_GAP_MS.store(gap.as_millis() as u64, std::sync::atomic::Ordering::SeqCst);
}

/// The newest picture links, by source and video id.
static PICTURES: LazyLock<Mutex<HashMap<(String, String), Kept>>> = LazyLock::new(Default::default);

/// Keep a video's picture links (each time its source gives them, also with a fresh sound link).
pub fn keep(source: &str, id: &str, links: &VideoLinks) {
    let key = (source.to_string(), id.to_string());
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 200 {
        // Old ones go, never the one shown.
        let shown = crate::video_quality::shown_key();
        all.retain(|k, _| *k == key || Some(k) == shown.as_ref());
    }
    let kept = all.entry(key).or_default();
    kept.picture = links.picture.clone();
    kept.muxed = links.muxed.clone();
    if links.still.is_some() {
        kept.still.clone_from(&links.still);
    }
    drop(all);
    crate::video_quality::offer(source, id, &links.pictures);
    // A video made later from the list it was seen in starts with the large still too.
    if let Some(still) = &links.still {
        crate::catalogue::better_still(source, id, still);
    }
}

/// The large still the source gave for a video in this run (`VideoLinks::still`).
pub fn kept_still(track: &Track) -> Option<String> {
    let key = video_of(track)?;
    PICTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .and_then(|k| k.still.clone())
}

/// The best still known for a music video, to show before its live frame: the large one its
/// source's `video(id)` gave, else its own picture, else the one its source's lists gave. `None`
/// for a song, or while none is known (never an empty link).
pub fn still_of(track: &Track) -> Option<String> {
    if !is_video(track) {
        return None;
    }
    kept_still(track)
        .or_else(|| {
            track
                .catalogue
                .as_ref()
                .and_then(|ids| web_link(&ids.picture))
        })
        .or_else(|| {
            let (source, id) = video_of(track)?;
            web_link(&crate::catalogue::seen_video(&source, &id)?.cover)
        })
}

/// The picture link for a playing video, for the app to read (none for a song, or when the app
/// shows no picture, or before its source gave one).
pub fn picture_for(track: &Track) -> Option<PictureLink> {
    if !shows_picture(track) {
        return None;
    }
    let key = video_of(track)?;
    // The picked one of every picture the source offers (DESIGN part 19), else its one.
    let link = crate::video_quality::picked(&key).or_else(|| {
        PICTURES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .and_then(|k| k.picture.clone())
    });
    if link.is_some() {
        crate::plugin_calls::switch_step("a picture link given to the app");
        // A picture shows: what it offers is known (asked once when it is not).
        crate::video_quality::know_offers(&key);
    }
    link
}

/// A fresh picture link: when the old one expired, or the app says the server refused it
/// (`refused`). Each refusal gets a fresh link (a changed network refuses the old one, and that
/// may happen more than once for one video: Wi-Fi -> mobile data -> Wi-Fi), never two within
/// 10 s (it waits). A fresh link refused at once (within 30 s, on the same network) two times in
/// a row is the end, in plain words (the sound plays on). A request that could not reach the
/// source (the network is not back yet) is a failed request, not a refusal: nothing is counted,
/// and the app asks again later. Call it off the main thread.
pub fn fresh_picture(
    source: &dyn crate::catalogue::Catalogue,
    track: &Track,
    refused: bool,
) -> Result<PictureLink> {
    let Some(key) = video_of(track) else {
        bail!("This is not a music video");
    };
    let (wait, at_once) = {
        let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        let kept = all.entry(key.clone()).or_default();
        let epoch = crate::network::epoch();
        // The link refused was a fresh one given moments ago on this network: it did not work
        // at all. Else it worked for a while, or the network changed since: a new refusal.
        let at_once = refused
            && kept
                .fresh_at
                .is_some_and(|at| at.elapsed() < REFUSED_AT_ONCE && kept.fresh_epoch == epoch);
        kept.refusals.retain(|at| at.elapsed() < FRESH_WINDOW);
        if (at_once && kept.refused_at_once + 1 >= 2)
            || (refused && kept.refusals.len() >= MOST_FRESH)
        {
            bail!("The video's picture cannot be shown now; its sound plays on.");
        }
        let gap = std::time::Duration::from_millis(
            PICTURE_GAP_MS.load(std::sync::atomic::Ordering::SeqCst),
        );
        let wait = kept
            .asked_at
            .map(|at| gap.saturating_sub(at.elapsed()))
            .unwrap_or_default();
        kept.asked_at = Some(std::time::Instant::now() + wait);
        (wait, at_once)
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
    // Counted only when the source answered: a request that could not reach it changes nothing.
    let links = source.video(&key.1)?;
    {
        let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        let kept = all.entry(key.clone()).or_default();
        kept.fresh_at = Some(std::time::Instant::now());
        kept.fresh_epoch = crate::network::epoch();
        if refused {
            kept.refused_at_once = if at_once { kept.refused_at_once + 1 } else { 0 };
            kept.refusals.push(std::time::Instant::now());
        }
    }
    keep(&key.0, &key.1, &links);
    // The height that plays (DESIGN part 19), else the source's one picture.
    crate::video_quality::picked(&key)
        .or(links.picture)
        .ok_or_else(|| anyhow::anyhow!("The source gave no picture for this video"))
}

// ---- The other version -------------------------------------------------------------------

/// The other version of a playing song or video, when its source knows the pair: a song's
/// music video, or a video's song. Only what the pair shares is known here (the artist, the
/// ids, the length when the source said it): its own title and the rest come from what the
/// player knows or from its source (see `audio`). The title is left empty rather than the
/// other version's.
pub fn other_version(track: &Track) -> Option<Track> {
    let ids = track.catalogue.as_ref()?;
    let (source, _) = track.source()?;
    let video = is_video(track);
    let other_id = if video { &ids.song_id } else { &ids.video_id };
    if other_id.is_empty() {
        return None;
    }
    let service_id = if video {
        other_id.clone()
    } else {
        format!("{PREFIX}{other_id}")
    };
    let mut other = crate::sources::to_track(
        source,
        &crate::sources::Song {
            id: service_id,
            artist: track.artist.clone(),
            duration: ids.other_length,
            ..Default::default()
        },
        chrono::Utc::now().timestamp(),
    );
    let (_, own_id) = track.source()?;
    let own_id = own_id
        .strip_prefix(PREFIX)
        .map(str::to_string)
        .unwrap_or(own_id);
    other.catalogue = Some(crate::model::CatalogueIds {
        artist_id: ids.artist_id.clone(),
        album_id: if video {
            String::new()
        } else {
            ids.album_id.clone()
        },
        video_id: if video { own_id.clone() } else { String::new() },
        song_id: if video { String::new() } else { own_id },
        other_length: track.duration,
        // A video's song wears the cover the video kept of it; a song's video its still.
        picture: if video {
            ids.song_cover.clone()
        } else {
            ids.other_picture.clone()
        },
        // To a song: its video's still is this one's picture.
        other_picture: if video {
            ids.picture.clone()
        } else {
            String::new()
        },
        // Its own page is its own (not the other version's): from what is known of it.
        web_url: String::new(),
        // To a video: its song is this one.
        song_title: if video {
            String::new()
        } else {
            track.title.clone()
        },
        looked_up: false,
        looked_up_at: 0,
        looked_up_by: String::new(),
        // To a video: its song's cover is this one's.
        song_cover: if video {
            String::new()
        } else {
            ids.picture.clone()
        },
        // A shift kept on this one is the other's, turned round.
        other_shift: ids.other_shift.map(|s| -s),
        shift_lengths: ids.shift_lengths.map(|(this, other)| (other, this)),
        // The parts are in the song's time on both.
        shift_parts: ids.shift_parts.clone(),
    });
    // A video takes its song's album (the "From <album>" line, the links).
    if !video {
        other.album = track.album.clone();
        other.album_artist = track.album_artist.clone();
    }
    Some(other)
}

/// A video that has a song shows the song's names where its own are missing (the artist,
/// its id, the album and its id), and keeps the song's title for what goes out. Its own title
/// stays when the source gave one.
pub fn fill_from_song(video: &mut Track, song: &Track) {
    if !is_video(video) || is_video(song) {
        return;
    }
    if video.artist.trim().is_empty() {
        video.artist = song.artist.clone();
    }
    if video.artists.is_empty() && video.artist == song.artist {
        video.artists = song.artists.clone();
    }
    if video.album.trim().is_empty() {
        video.album = song.album.clone();
        video.album_artist = song.album_artist.clone();
    }
    if video.title.trim().is_empty() {
        video.title = song.title.clone();
    }
    let ids = video.catalogue.get_or_insert_with(Default::default);
    let theirs = song.catalogue.clone().unwrap_or_default();
    if ids.artist_id.is_empty() {
        ids.artist_id = theirs.artist_id;
    }
    if ids.album_id.is_empty() {
        ids.album_id = theirs.album_id;
    }
    if ids.song_title.is_empty() {
        ids.song_title = song.title.clone();
    }
    if ids.song_cover.is_empty() {
        ids.song_cover = theirs.picture;
    }
}

/// The picture the app shows at once when the listener presses Song | Video (DESIGN part 17),
/// for the item's other version, before the press: for a song, its video's still (its wide
/// picture, as the source gave it with the pair or in its lists); for a video, its song's cover.
/// `None` while it is not known (then the app keeps what it shows until the live frame).
pub fn other_still(track: &Track) -> Option<String> {
    let other = other_version(track)?;
    if is_video(&other) {
        // The best still known (the large one of its `video(id)` answer, once it is here: the
        // app swaps it in as this changes).
        return still_of(&other);
    }
    web_link(&small_cover_link(&other)?)
}

/// The link of an item's small cover (the bar, the players, the queue, the system's media
/// controls, a history row), for an item with no cover file of its own (`Track::artwork`,
/// which comes first): a song's cover link from its source; for a music video (DESIGN part 13)
/// its song's cover, else (a video with no song) its own wide picture, which the app cuts to a
/// centred square. A video of a song never wears its own picture's colours: while its song's
/// cover is not known, none. Load it as it is (the source gave it in the size to show).
pub fn small_cover_link(track: &Track) -> Option<String> {
    let ids = track.catalogue.as_ref()?;
    let link = if !is_video(track) || ids.song_id.is_empty() {
        ids.picture.clone()
    } else if !ids.song_cover.is_empty() {
        ids.song_cover.clone()
    } else {
        let (source, _) = track.source()?;
        crate::catalogue::seen_song(source, &ids.song_id)?.cover
    };
    let link = link.trim();
    (link.starts_with("https://") || link.starts_with("http://")).then(|| link.to_string())
}

/// A video's song, as well as it is known: its library row, else what the source's lists
/// gave lately, else what the pair shares (the artist, the length) with the video's own title
/// cleaned of words such as "Official MV". `None` for a song, or a video with no song.
pub fn song_of(library: &crate::database::Library, track: &Track) -> Option<Track> {
    if !is_video(track) {
        return None;
    }
    let mut song = other_version(track)?;
    if let Ok(Some(row)) = library.track(&song.id)
        && !row.missing
    {
        return Some(row);
    }
    let (source, id) = song.source().map(|(s, i)| (s.to_string(), i))?;
    if let Some(seen) = crate::catalogue::seen_song(&source, &id) {
        return Some(crate::catalogue::song_track(&seen));
    }
    let ids = track.catalogue.clone().unwrap_or_default();
    song.title = if ids.song_title.is_empty() {
        clean_title(&track.title)
    } else {
        ids.song_title
    };
    if song.artist.is_empty() {
        song.artist = track.artist.clone();
    }
    song.album = track.album.clone();
    Some(song)
}

/// The names that go out for an item (Last.fm, ListenBrainz, Discord, the listen's names): a
/// video of a song goes out as the song (the services know the song, not "(Official MV)").
pub fn told_names(track: &Track) -> (String, String, String) {
    (
        shown_title(track),
        track.artist.clone(),
        track.album.clone(),
    )
}

/// The title to show and send for an item: a video of a song shows its SONG's title (kept from
/// the song, else its own cleaned of words such as "(Official Video)"); anything else, and a
/// video with no song, its own title. The video's own upload title stays in its data.
pub fn shown_title(track: &Track) -> String {
    if song_id_of(track).is_none() {
        return track.title.clone();
    }
    track
        .catalogue
        .as_ref()
        .map(|c| c.song_title.clone())
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| clean_title(&track.title))
}

/// A video's song's library id, when it has a song.
pub fn song_id_of(track: &Track) -> Option<String> {
    if !is_video(track) {
        return None;
    }
    other_version(track).map(|song| song.id)
}

/// What a play of an item is a play of: a video of a song is a play of the SONG (one play,
/// also across switches between the two); anything else, of itself.
pub fn listen_key(track: &Track) -> String {
    song_id_of(track).unwrap_or_else(|| track.id.clone())
}

/// What the heart and the stars on an item act on: a video of a song acts on the SONG (its
/// library row when it has one; a song not in the library does what a heart on that song does
/// today); anything else on its own row; `None` for an item with no row and no song.
pub fn heart_id(library: &crate::database::Library, track: &Track) -> Option<String> {
    if let Some(song) = song_id_of(track) {
        return Some(song);
    }
    library.track(&track.id).ok().flatten().map(|row| row.id)
}

/// The radio seed for an item: a video of a song starts the song's radio.
pub fn radio_seed(track: &Track) -> Option<crate::catalogue::Seed> {
    let (_, own) = track.source()?;
    if is_video(track)
        && let Some(song) = other_version(track)
        && let Some((_, id)) = song.source()
    {
        return Some(crate::catalogue::Seed::Song(id));
    }
    Some(crate::catalogue::Seed::Song(own))
}

/// A video's title without the words that are not the song's name: a part in brackets that
/// says "Official", "MV", "M/V", "Music Video", "Video", "Visualizer", "Performance", "Lyric",
/// "Teaser" or "Audio"; a trailing " MV" or " M/V"; and, when the title quotes the song
/// ("IVE 'BANG BANG' MV"), the quoted name.
pub fn clean_title(title: &str) -> String {
    const WORDS: [&str; 11] = [
        "official",
        "mv",
        "m/v",
        "music video",
        "video",
        "visualizer",
        "performance",
        "lyric",
        "teaser",
        "audio",
        "dance practice",
    ];
    let title = title.trim();
    // A quoted name wins ('…', "…", ‘…’, “…”): a quote that opens at the start of a word and
    // closes at the end of one (an apostrophe inside "Don't" is no quote).
    for (open, close) in [('\'', '\''), ('"', '"'), ('‘', '’'), ('“', '”')] {
        if let Some(quoted) = quoted_part(title, open, close) {
            return quoted;
        }
    }
    let mut out = String::new();
    let mut rest = title;
    while let Some(start) = rest.find(['(', '[']) {
        let close = if rest[start..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(len) = rest[start..].find(close) else {
            break;
        };
        let inside = rest[start + 1..start + len].to_lowercase();
        out.push_str(&rest[..start]);
        if !WORDS.iter().any(|w| inside.contains(w)) {
            out.push_str(&rest[start..=start + len]);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for tail in [" M/V", " MV", " - Official Video", " -"] {
        if out.to_lowercase().ends_with(&tail.to_lowercase()) {
            out.truncate(out.len() - tail.len());
        }
    }
    let out = out.trim().trim_end_matches(['-', '|']).trim().to_string();
    if out.is_empty() {
        title.to_string()
    } else {
        out
    }
}

/// The first part of `title` between `open` and `close`, where `open` starts a word (at the
/// start or after a space or bracket) and `close` ends one (at the end or before a space,
/// bracket or mark).
fn quoted_part(title: &str, open: char, close: char) -> Option<String> {
    let starts_word = |at: usize| {
        title[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || "([{-–—|:".contains(c))
    };
    let ends_word = |at: usize| {
        title[at..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || ")]}-–—|:,.!?".contains(c))
    };
    for (start, _) in title.match_indices(open) {
        if !starts_word(start) {
            continue;
        }
        let from = start + open.len_utf8();
        for (end, _) in title[from..].match_indices(close) {
            let end = from + end;
            if ends_word(end + close.len_utf8()) {
                let quoted = title[from..end].trim();
                if !quoted.is_empty() {
                    return Some(quoted.to_string());
                }
            }
        }
    }
    None
}

/// Whether the switch keeps the place: the two lengths are within 2 seconds of each other.
pub fn same_length(a: f64, b: f64) -> bool {
    a > 0. && b > 0. && (a - b).abs() <= 2.
}

// ---- The clock -----------------------------------------------------------------------------

/// The playback clock a picture follows: `position` was true at `at_ns`, and it moves at `rate`
/// while `playing` and not `waiting`. `at_ns` is the platform's monotonic host time in
/// nanoseconds (see [`host_now_ns`]). Subtract `output_latency` to match what is HEARD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    /// Seconds into the playing item.
    pub position: f64,
    pub at_ns: u64,
    pub rate: f64,
    pub playing: bool,
    /// The sound waits for data (a stream that is connecting, a seek that waits for its part,
    /// a stall): the position stands.
    pub waiting: bool,
    /// Seconds the output plays behind the position (what the app says its device reports,
    /// such as Bluetooth's).
    pub output_latency: f64,
    /// Grows with each change (play, pause, seek, rate, stall, resume, a new item).
    pub generation: u64,
}

impl Clock {
    /// Where the clock is at host time `now_ns`.
    pub fn at(&self, now_ns: u64) -> f64 {
        if !self.playing || self.waiting {
            return self.position;
        }
        let since = now_ns.saturating_sub(self.at_ns) as f64 / 1e9;
        self.position + since * self.rate
    }

    /// Where the sound the ear hears is at host time `now_ns`: the clock's place, less what the
    /// output still holds. That delay is in the clock's seconds, so at another speed it holds
    /// `output_latency × rate` seconds of the song (at 2× and Bluetooth's 0.2 s: 0.4 s).
    pub fn heard(&self, now_ns: u64) -> f64 {
        let moving = self.playing && !self.waiting;
        let rate = if moving { self.rate } else { 0. };
        (self.at(now_ns) - self.output_latency * rate).max(0.)
    }

    /// The host time at which the ear hears `place` of the song, with the clock moving (`None`
    /// while it stands): the inverse of [`Clock::heard`].
    pub fn host_of(&self, place: f64) -> Option<u64> {
        if !self.playing || self.waiting || self.rate <= 0. {
            return None;
        }
        let ahead = (place - self.position) / self.rate + self.output_latency;
        let ns = self.at_ns as f64 + ahead * 1e9;
        (ns > 0.).then_some(ns as u64)
    }
}

/// The platform's monotonic host time, in nanoseconds:
/// - Windows: `QueryPerformanceCounter` (ticks × 10⁹ / `QueryPerformanceFrequency`);
/// - macOS, iPhone, iPad: `mach_absolute_time` in nanoseconds (= `CACurrentMediaTime()` × 10⁹);
/// - Android and Linux: `CLOCK_MONOTONIC` (= Java's `System.nanoTime()` on Android).
pub fn host_now_ns() -> u64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Performance::{
            QueryPerformanceCounter, QueryPerformanceFrequency,
        };
        let (mut ticks, mut frequency) = (0i64, 0i64);
        // SAFETY: both take a pointer to an i64 they fill.
        unsafe {
            QueryPerformanceCounter(&mut ticks);
            QueryPerformanceFrequency(&mut frequency);
        }
        if frequency <= 0 {
            return 0;
        }
        (ticks as i128 * 1_000_000_000 / frequency as i128) as u64
    }
    // libc marks the Mach clock calls as moved to another crate; they are the same calls.
    #[cfg(target_vendor = "apple")]
    #[allow(deprecated)]
    {
        let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: plain system calls that fill a struct / give a number.
        let ticks = unsafe {
            libc::mach_timebase_info(&mut base);
            libc::mach_absolute_time()
        };
        if base.denom == 0 {
            return ticks;
        }
        (ticks as u128 * base.numer as u128 / base.denom as u128) as u64
    }
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: fills the timespec.
        unsafe {
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now);
        }
        now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64
    }
    #[cfg(not(any(
        windows,
        target_vendor = "apple",
        target_os = "linux",
        target_os = "android"
    )))]
    {
        static START: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
        START.elapsed().as_nanos() as u64
    }
}

/// Seconds the app says its sound output plays behind (its device's latency); `u64::MAX`
/// while it has said nothing.
static LATENCY_US: AtomicU64 = AtomicU64::new(u64::MAX);

/// The output's latency as the app knows it (AVAudioSession, AudioTrack, Bluetooth), in
/// seconds. It wins over the core's own estimate (see `audio`); a negative value goes back to
/// the core's estimate.
pub fn set_output_latency(seconds: f64) {
    let micros = if seconds < 0. || !seconds.is_finite() {
        u64::MAX
    } else {
        (seconds.min(10.) * 1e6) as u64
    };
    LATENCY_US.store(micros, Ordering::SeqCst);
}

/// The latency the app said, if it said one.
pub fn app_output_latency() -> Option<f64> {
    let micros = LATENCY_US.load(Ordering::SeqCst);
    (micros != u64::MAX).then(|| micros as f64 / 1e6)
}

// ---- The picture's first frame ------------------------------------------------------------

/// The app asked: hold a video's sound at its start until its picture has its first frame.
static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// What the app last said of the playing video's picture: its item (library id) and whether its
/// first frame is ready.
static PICTURE_STATE: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// The most a start waits for the picture.
pub const HOLD_MAX: std::time::Duration = std::time::Duration::from_millis(1500);

/// "Hold the sound until the picture has its first frame, for at most 1.5 s", at the start of an
/// item that STARTS as a video (not at a seek, and not at a Song | Video switch: there the app
/// shows the video's still at once, `other_still`, and the sound goes in as soon as it is
/// ready). Off until the app asks; an app asks once, at start.
pub fn set_hold_for_picture(on: bool) {
    HOLD.store(on, Ordering::SeqCst);
}

pub fn hold_for_picture() -> bool {
    HOLD.load(Ordering::SeqCst)
}

/// The app says the playing video's picture is waiting (`ready` false) or has its first frame.
pub fn set_picture_state(track_id: &str, ready: bool) {
    *PICTURE_STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some((track_id.to_string(), ready));
}

/// A new start of these items: what the app said of the picture of one of them no longer counts
/// (it is said again for this start). What it said of another item never counted for these
/// (`picture_ready` asks by the item), so it is left alone.
pub(crate) fn clear_picture_state_of<'a>(ids: impl IntoIterator<Item = &'a str>) {
    let mut state = PICTURE_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let said = state.as_ref().map(|(id, _)| id.clone());
    if let Some(said) = said
        && ids.into_iter().any(|id| id == said)
    {
        *state = None;
    }
}

/// Whether the app said this item's picture is ready (`None`: it said nothing of it yet).
pub fn picture_ready(track_id: &str) -> Option<bool> {
    PICTURE_STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(id, _)| id == track_id)
        .map(|(_, ready)| *ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The large still of a `video(id)` answer (the owner: "the video shows a low quality
    /// thumbnail then shows the video"): read when it is a link, else none (never an empty
    /// link); kept for the run, never taken away by an answer that leaves it out; the best still
    /// of the video, and its song's still for the switch; a video made from its list later starts
    /// with it.
    #[test]
    fn the_large_still_of_the_answer_is_the_best() {
        let source = crate::catalogue::ItemSource::plain("large-still-test");
        crate::catalogue::describe_sources([source.clone()]);
        let answer = |still: serde_json::Value| {
            parse_video(&json!({
                "id": "v1",
                "picture": { "url": "https://media.example/v1.mp4" },
                "still": still,
            }))
            .unwrap()
        };
        assert_eq!(
            answer(json!("https://i.example/v1/maxres.jpg"))
                .still
                .as_deref(),
            Some("https://i.example/v1/maxres.jpg")
        );
        for none in [json!(null), json!(""), json!("  "), json!("not a link")] {
            assert_eq!(answer(none.clone()).still, None, "{none}");
        }
        // Seen first in a search row: the small picture.
        let small = "https://i.example/v1/small.jpg";
        crate::catalogue::remember(
            &[],
            &[crate::catalogue::CatalogueVideo {
                source: source.clone(),
                id: "v1".into(),
                title: "Girls (Official Video)".into(),
                cover: small.into(),
                song_id: "s1".into(),
                ..Default::default()
            }],
        );
        let song = crate::catalogue::song_track(&crate::catalogue::CatalogueSong {
            source: source.clone(),
            id: "s1".into(),
            title: "Girls".into(),
            video_id: "v1".into(),
            ..Default::default()
        });
        let video = crate::catalogue::video_track(
            &crate::catalogue::seen_video("large-still-test", "v1").unwrap(),
        );
        assert_eq!(still_of(&video).as_deref(), Some(small));
        assert_eq!(other_still(&song).as_deref(), Some(small));
        assert_eq!(still_of(&song), None, "a song has no still");
        // The answer comes (asked anyway when the video starts or gets ready).
        let large = "https://i.example/v1/maxres.jpg";
        keep("large-still-test", "v1", &answer(json!(large)));
        assert_eq!(still_of(&video).as_deref(), Some(large));
        assert_eq!(
            other_still(&song).as_deref(),
            Some(large),
            "the switch's still changes"
        );
        // An answer with no still keeps the large one.
        keep("large-still-test", "v1", &answer(json!(null)));
        assert_eq!(still_of(&video).as_deref(), Some(large));
        // A video made from the list later starts with it.
        let again = crate::catalogue::video_track(
            &crate::catalogue::seen_video("large-still-test", "v1").unwrap(),
        );
        assert_eq!(again.catalogue.as_ref().unwrap().picture, large);
    }

    /// The still the app shows at once at a press (DESIGN part 17), known before the press: a
    /// song's video's wide picture as the source gave it with the pair (kept with the song), or
    /// from its lists; a video's song's cover; none while not known; the switch keeps it both ways.
    #[test]
    fn the_still_is_known_before_the_press() {
        let source = crate::catalogue::ItemSource::plain("still-test");
        let song = |id: &str, video_cover: &str| {
            crate::catalogue::song_track(&crate::catalogue::CatalogueSong {
                source: source.clone(),
                id: id.into(),
                title: "Girls".into(),
                cover: format!("https://covers.example/{id}.jpg"),
                video_id: format!("v-{id}"),
                video_cover: video_cover.into(),
                ..Default::default()
            })
        };
        let given = song("a", "https://pictures.example/a-wide.jpg");
        assert_eq!(
            other_still(&given).as_deref(),
            Some("https://pictures.example/a-wide.jpg")
        );
        // Not given with the pair: from the source's lists, else none.
        assert_eq!(other_still(&song("b", "")), None);
        crate::catalogue::remember(
            &[],
            &[crate::catalogue::CatalogueVideo {
                source: source.clone(),
                id: "v-c".into(),
                cover: "https://pictures.example/c-wide.jpg".into(),
                ..Default::default()
            }],
        );
        assert_eq!(
            other_still(&song("c", "")).as_deref(),
            Some("https://pictures.example/c-wide.jpg")
        );
        // The switch to the video: the video wears its still; back to the song: its cover.
        let mut to_video = other_version(&given).unwrap();
        fill_from_song(&mut to_video, &given);
        assert_eq!(
            to_video.catalogue.as_ref().unwrap().picture,
            "https://pictures.example/a-wide.jpg"
        );
        assert_eq!(
            other_still(&to_video).as_deref(),
            Some("https://covers.example/a.jpg")
        );
        let back = other_version(&to_video).unwrap();
        assert_eq!(
            other_still(&back).as_deref(),
            Some("https://pictures.example/a-wide.jpg")
        );
        // Only web links.
        let odd = song("d", "javascript:x");
        assert_eq!(other_still(&odd), None);
    }

    /// The small cover's one rule (DESIGN part 13): a song's own link; a video of a song wears
    /// its song's cover (kept on the video, else what the lists gave), never its own picture; a
    /// video with no song its own picture; a switch to the song keeps the cover; only web links.
    #[test]
    fn the_small_cover_follows_one_rule() {
        let source = crate::catalogue::ItemSource::plain("small-cover-test");
        let song = crate::catalogue::song_track(&crate::catalogue::CatalogueSong {
            source: source.clone(),
            id: "s1".into(),
            title: "Girls".into(),
            cover: "https://covers.example/s1.jpg".into(),
            video_id: "v1".into(),
            ..Default::default()
        });
        assert_eq!(
            small_cover_link(&song).as_deref(),
            Some("https://covers.example/s1.jpg")
        );
        let video_of = |song_id: &str| {
            crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
                source: source.clone(),
                id: format!("v-{song_id}"),
                title: "Girls (Official MV)".into(),
                cover: "https://pictures.example/wide.jpg".into(),
                song_id: song_id.into(),
                ..Default::default()
            })
        };
        // Its song not known yet: none (never the video's own picture's colours).
        let mut video = video_of("s1");
        assert_eq!(small_cover_link(&video), None);
        // Filled from its song: the song's cover, kept on the video.
        fill_from_song(&mut video, &song);
        assert_eq!(
            small_cover_link(&video).as_deref(),
            Some("https://covers.example/s1.jpg")
        );
        // The switch from the song to its video, and from the video back to its song.
        let mut to_video = other_version(&song).unwrap();
        fill_from_song(&mut to_video, &song);
        assert_eq!(
            small_cover_link(&to_video).as_deref(),
            Some("https://covers.example/s1.jpg")
        );
        let back = other_version(&video).unwrap();
        assert_eq!(
            small_cover_link(&back).as_deref(),
            Some("https://covers.example/s1.jpg")
        );
        // What the source's lists gave lately counts too.
        crate::catalogue::remember(
            &[crate::catalogue::CatalogueSong {
                source: source.clone(),
                id: "s2".into(),
                cover: "https://covers.example/s2.jpg".into(),
                ..Default::default()
            }],
            &[],
        );
        assert_eq!(
            small_cover_link(&video_of("s2")).as_deref(),
            Some("https://covers.example/s2.jpg")
        );
        // A video with no song: its own picture.
        assert_eq!(
            small_cover_link(&video_of("")).as_deref(),
            Some("https://pictures.example/wide.jpg")
        );
        // Only web links; a file has none (its cover is `artwork`).
        let mut odd = song.clone();
        odd.catalogue.as_mut().unwrap().picture = "javascript:alert(1)".into();
        assert_eq!(small_cover_link(&odd), None);
        assert_eq!(small_cover_link(&Track::default()), None);
    }

    #[test]
    fn a_videos_links_are_read() {
        let links = parse_video(&json!({
            "id": "v1",
            "expires_at": 2000000000,
            "headers": { "User-Agent": "test" },
            "picture": { "url": "https://x/p", "codec": "avc1.4d401f", "mime": "video/mp4",
                         "width": 1280, "height": 720, "fps": 30, "bitrate": 900000, "size": 12345 },
            "sound": { "url": "https://x/s", "format": "M4A", "bitrate": 131687 },
            "muxed": null,
        }))
        .unwrap();
        let picture = links.picture.unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.fps),
            (1280, 720, 30.)
        );
        assert_eq!(picture.codec, "avc1.4d401f");
        assert_eq!(
            picture.headers,
            [("User-Agent".to_string(), "test".to_string())]
        );
        assert_eq!(picture.expires_at, Some(2000000000));
        let sound = links.sound.unwrap();
        assert_eq!(sound.format.as_deref(), Some("m4a"));
        // Its bitrate in bits per second, as YouTube lists the format: kbps for the chip.
        assert_eq!(sound.bitrate, Some(132));
        assert_eq!(sound.headers.len(), 1, "the top headers go with every part");
        assert!(links.muxed.is_none());
        let error = parse_video(&json!({ "error": "Not now.", "retry_after": 60 })).unwrap_err();
        assert_eq!(error.to_string(), "Not now.");
        assert!(parse_video(&json!({ "id": "v" })).is_err());
    }

    #[test]
    fn the_clock_moves_while_it_plays() {
        let clock = Clock {
            position: 10.,
            at_ns: 1_000_000_000,
            rate: 1.25,
            playing: true,
            ..Default::default()
        };
        assert!((clock.at(3_000_000_000) - 12.5).abs() < 1e-9);
        let paused = Clock {
            playing: false,
            ..clock
        };
        assert_eq!(paused.at(9_000_000_000), 10.);
        let waiting = Clock {
            waiting: true,
            ..clock
        };
        assert_eq!(waiting.at(9_000_000_000), 10.);
        // The output's delay is in the clock's seconds: at 2×, 0.2 s of it holds 0.4 s of song.
        let fast = Clock {
            rate: 2.,
            output_latency: 0.2,
            ..clock
        };
        assert!((fast.heard(3_000_000_000) - 13.6).abs() < 1e-9);
        let at = fast.host_of(13.6).unwrap();
        assert!(at.abs_diff(3_000_000_000) < 10, "{at}");
        assert_eq!(
            Clock {
                playing: false,
                ..fast
            }
            .heard(3_000_000_000),
            10.
        );
        assert_eq!(
            Clock {
                playing: false,
                ..fast
            }
            .host_of(12.),
            None
        );
        let a = host_now_ns();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = host_now_ns();
        assert!(b > a && b - a >= 15_000_000, "{a} {b}");
        let _shape = shape_lock();
        set_output_latency(0.2);
        assert!((app_output_latency().unwrap() - 0.2).abs() < 1e-6);
        set_output_latency(-1.);
        assert!(
            app_output_latency().is_none(),
            "back to the core's estimate"
        );
    }

    #[test]
    fn a_videos_title_is_cleaned_to_its_songs_name() {
        for (title, clean) in [
            ("BANG BANG (Official MV)", "BANG BANG"),
            ("IVE 아이브 'BANG BANG' MV", "BANG BANG"),
            ("EASY [Official Music Video]", "EASY"),
            ("Love Dive M/V", "Love Dive"),
            ("Song (feat. Someone) [Visualizer]", "Song (feat. Someone)"),
            ("Plain Title", "Plain Title"),
            ("(Official MV)", "(Official MV)"),
            ("LE SSERAFIM (르세라핌) 'CRAZY' OFFICIAL MV", "CRAZY"),
            ("LE SSERAFIM 'Made My Night' MV", "Made My Night"),
            // An apostrophe in a word is no quote.
            ("Don't Stop (Official Video)", "Don't Stop"),
            ("I Don't Know 'Why' M/V", "Why"),
        ] {
            assert_eq!(clean_title(title), clean, "{title}");
        }
    }

    #[test]
    fn lengths_close_enough_keep_the_place() {
        assert!(same_length(200., 201.5));
        assert!(!same_length(200., 210.));
        assert!(
            !same_length(0., 200.),
            "an unknown length starts at the start"
        );
    }
}
