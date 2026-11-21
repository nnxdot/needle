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
    });
    let links = VideoLinks {
        id: text(value, "id"),
        sound,
        picture: picture_from(&value["picture"], value),
        muxed: picture_from(&value["muxed"], value),
    };
    if links.sound.is_none() && links.picture.is_none() && links.muxed.is_none() {
        bail!("The source gave no link for this video");
    }
    Ok(links)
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
    /// The app was given a fresh link after it said one was refused: a second refusal is the end.
    refused_once: bool,
}

/// The newest picture links, by source and video id.
static PICTURES: LazyLock<Mutex<HashMap<(String, String), Kept>>> = LazyLock::new(Default::default);

/// Keep a video's picture links (each time its source gives them, also with a fresh sound link).
pub fn keep(source: &str, id: &str, links: &VideoLinks) {
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 200 {
        all.clear();
    }
    let kept = all.entry((source.to_string(), id.to_string())).or_default();
    kept.picture = links.picture.clone();
    kept.muxed = links.muxed.clone();
}

/// The picture link for a playing video, for the app to read (none for a song, or when the app
/// shows no picture, or before its source gave one).
pub fn picture_for(track: &Track) -> Option<PictureLink> {
    if !shows_picture(track) {
        return None;
    }
    let key = video_of(track)?;
    PICTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .and_then(|k| k.picture.clone())
}

/// A fresh picture link: when the old one expired, or the app says the server refused it
/// (`refused`). After a refusal one fresh link is asked for; a second refusal is the end, in
/// plain words (the sound plays on).
pub fn fresh_picture(
    source: &dyn crate::catalogue::Catalogue,
    track: &Track,
    refused: bool,
) -> Result<PictureLink> {
    let Some(key) = video_of(track) else {
        bail!("This is not a music video");
    };
    if refused {
        let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
        let kept = all.entry(key.clone()).or_default();
        if kept.refused_once {
            bail!("The video's picture cannot be shown now; its sound plays on.");
        }
        kept.refused_once = true;
    }
    let links = source.video(&key.1)?;
    keep(&key.0, &key.1, &links);
    links
        .picture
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
        picture: String::new(),
        // Its own page is its own (not the other version's): from what is known of it.
        web_url: String::new(),
        looked_up: false,
    });
    Some(other)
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
    #[cfg(target_vendor = "apple")]
    {
        let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: plain system calls that fill a struct / give a number.
        #[allow(deprecated)]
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

/// "Hold the sound until the picture has its first frame, for at most 1.5 s", at a video's
/// start (not at a seek: then the sound goes on and the picture catches up). Off until the app
/// asks; an app asks once, at start.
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

/// A new start: what the app said of an earlier picture no longer counts.
pub(crate) fn clear_picture_state() {
    *PICTURE_STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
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

    #[test]
    fn a_videos_links_are_read() {
        let links = parse_video(&json!({
            "id": "v1",
            "expires_at": 2000000000,
            "headers": { "User-Agent": "test" },
            "picture": { "url": "https://x/p", "codec": "avc1.4d401f", "mime": "video/mp4",
                         "width": 1280, "height": 720, "fps": 30, "bitrate": 900000, "size": 12345 },
            "sound": { "url": "https://x/s", "format": "M4A" },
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
    fn lengths_close_enough_keep_the_place() {
        assert!(same_length(200., 201.5));
        assert!(!same_length(200., 210.));
        assert!(
            !same_length(0., 200.),
            "an unknown length starts at the start"
        );
    }
}
