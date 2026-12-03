//! A music video's picture quality (DESIGN part 19). A source may give every H.264 picture it
//! has for a video (`VideoLinks::pictures`, largest first); the core picks the one the app
//! reads, from:
//! - the listener's choice for this device: Auto (the start value) or a height ([`choice`]); a
//!   height the video lacks gives the nearest below it, else the smallest;
//! - for Auto, what the app says of itself ([`set_view`]: the lines the picture is drawn with,
//!   full screen, the measured speed), "Low data mode" ([`low_data`]: at most 480 lines), and
//!   stalls ([`stalled`]: two in 30 s step down one height). Auto picks once for a video, and
//!   again only at a new full-screen state or a new choice: it never steps back up in one video.
//!
//! A change of pick is a new picture link for the same video: the app reads on at the same
//! second, as with a fresh link. A fresh link keeps the height that plays.
use crate::{database::Library, model::Track, video::PictureLink};
use anyhow::Result;
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// The choice "Auto".
pub const AUTO: u32 = 0;
/// The most lines "Low data mode" lets Auto pick.
pub const LOW_DATA_LINES: u32 = 480;
/// Auto before a speed is measured: a phone's picture, a computer's.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub const UNMEASURED_LINES: u32 = 720;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub const UNMEASURED_LINES: u32 = 1080;
/// Two stalls within this step Auto down one height.
const STALLS_WITHIN: Duration = Duration::from_secs(30);

const CHOICE_KEY: &str = "video-quality";
const LOW_DATA_KEY: &str = "video-low-data";

static CHOICE: AtomicU32 = AtomicU32::new(AUTO);
static LOW_DATA: AtomicBool = AtomicBool::new(false);
/// What the app says of the picture: the lines it is drawn with (0: not said), full screen, and
/// the measured speed in bytes a second (0: none yet).
static LINES: AtomicU32 = AtomicU32::new(0);
static FULL_SCREEN: AtomicBool = AtomicBool::new(false);
static SPEED: AtomicU64 = AtomicU64::new(0);
/// Counts full-screen changes: Auto picks again at each.
static FULL_SCREEN_STATE: AtomicU64 = AtomicU64::new(0);
/// Counts what the app said of the picture (`set_view`): a first say soon after a video's
/// first pick may correct it once (see [`EARLY`]).
static VIEWS: AtomicU64 = AtomicU64::new(0);
/// A video's first pick is made before the app has drawn it (from the view kept from the last
/// video, or none): what the app says within this time after it may correct it, once.
const EARLY: Duration = Duration::from_secs(3);

/// What decided a video's pick: Auto picks again when it changes.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Asked {
    choice: u32,
    low_data: bool,
    full_screen_state: u64,
}

/// What a video offers, and what plays.
#[derive(Default)]
struct Offer {
    /// Largest first.
    pictures: Vec<PictureLink>,
    /// The height picked, and what it was picked for.
    playing: Option<(u32, Asked)>,
    /// Auto's highest height after stalls (for this video).
    cap: Option<u32>,
    /// Auto plays a smaller picture than it would without Low data mode ("Auto · 480p · Low
    /// data").
    low_data_limits: bool,
    stalls: Vec<Instant>,
    /// When the first picture of this video was given, the app's view count it was picked
    /// with, and whether the one early correction was made.
    first_at: Option<Instant>,
    view_seen: u64,
    corrected: bool,
}

static OFFERS: LazyLock<Mutex<HashMap<(String, String), Offer>>> = LazyLock::new(Default::default);
/// The video whose picture the app read last: a stall is its.
static SHOWN: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Read the kept choice and "Low data mode" (once, when the player starts).
pub fn load(library: &Library) {
    let choice: Option<u32> = library.get_json(CHOICE_KEY).ok().flatten();
    CHOICE.store(choice.unwrap_or(AUTO), Ordering::SeqCst);
    let low: Option<bool> = library.get_json(LOW_DATA_KEY).ok().flatten();
    LOW_DATA.store(low.unwrap_or(false), Ordering::SeqCst);
}

/// The listener's choice: [`AUTO`] (0) or a height.
pub fn choice() -> u32 {
    CHOICE.load(Ordering::SeqCst)
}

/// Set the choice ([`AUTO`] or a height) for every video on this device, kept in the library.
/// The playing video changes at once: the next `picture_for` gives the kept link of that
/// height (no request). The library is written beside it, so a busy library never holds the
/// change back.
pub fn set_choice(library: &Library, height: u32) -> Result<()> {
    CHOICE.store(height, Ordering::SeqCst);
    keep_beside(library, CHOICE_KEY, height);
    Ok(())
}

/// Write a setting to the library on a helper thread (it may wait for another writer).
fn keep_beside<T: serde::Serialize + Send + 'static>(
    library: &Library,
    key: &'static str,
    value: T,
) {
    let library = library.clone();
    std::thread::spawn(move || {
        if let Err(error) = library.set_json(key, &value) {
            crate::logfile::warn(format!("The video quality setting was not kept: {error:#}"));
        }
    });
}

/// "Low data mode": Auto picks at most [`LOW_DATA_LINES`].
pub fn low_data() -> bool {
    LOW_DATA.load(Ordering::SeqCst)
}

/// Turn "Low data mode" on or off, kept in the library. The playing video changes at once.
pub fn set_low_data(library: &Library, on: bool) -> Result<()> {
    LOW_DATA.store(on, Ordering::SeqCst);
    keep_beside(library, LOW_DATA_KEY, on);
    Ok(())
}

/// What the app knows of the picture, for Auto: the lines (pixels, not points; the drawn
/// picture's shorter side) it is drawn with, whether the player is full screen, and the measured speed in bytes a second (0: not
/// measured yet). Wait-free; say it when one of them changes.
pub fn set_view(lines: u32, full_screen: bool, bytes_per_second: u64) {
    // 0 is "not known": the last view stays (it is the next video's first guess).
    if lines > 0 {
        LINES.store(lines, Ordering::SeqCst);
    }
    if bytes_per_second > 0 {
        SPEED.store(bytes_per_second, Ordering::SeqCst);
    }
    if FULL_SCREEN.swap(full_screen, Ordering::SeqCst) != full_screen {
        FULL_SCREEN_STATE.fetch_add(1, Ordering::SeqCst);
    }
    VIEWS.fetch_add(1, Ordering::SeqCst);
}

/// The picture of the playing video stalled (it waited for its next part). Two stalls within
/// 30 s step Auto down one height, at the same second; never back up in this video.
pub fn stalled() {
    let Some(key) = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return;
    };
    if choice() != AUTO {
        return;
    }
    let mut offers = OFFERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(offer) = offers.get_mut(&key) else {
        return;
    };
    offer.stalls.retain(|at| at.elapsed() < STALLS_WITHIN);
    offer.stalls.push(Instant::now());
    if offer.stalls.len() < 2 {
        return;
    }
    offer.stalls.clear();
    let Some((playing, _)) = offer.playing else {
        return;
    };
    if let Some(lower) = offer
        .pictures
        .iter()
        .map(lines_of)
        .find(|&h| h > 0 && h < playing)
    {
        offer.cap = Some(lower);
        offer.playing = None;
        crate::logfile::info(format!(
            "The video's picture stalled twice: {lower} lines now"
        ));
    }
}

/// Keep what a video offers (each time its source gives its links: a fresh link keeps the
/// height that plays).
pub(crate) fn offer(source: &str, id: &str, pictures: &[PictureLink]) {
    let key = (source.to_string(), id.to_string());
    let mut offers = OFFERS.lock().unwrap_or_else(|e| e.into_inner());
    if offers.len() > 200 {
        // Old ones go, never the one shown or one read in the last hour.
        let shown = shown_key();
        offers.retain(|k, o| {
            *k == key
                || Some(k) == shown.as_ref()
                || o.first_at
                    .is_some_and(|at| at.elapsed() < Duration::from_secs(3600))
        });
    }
    let offer = offers.entry(key).or_default();
    // An answer with no pictures (an older plugin's, or one that left them out) never takes
    // the place of what the video was known to offer.
    if pictures.is_empty() && !offer.pictures.is_empty() {
        return;
    }
    let mut pictures: Vec<PictureLink> = pictures.to_vec();
    pictures.sort_by(|a, b| {
        lines_of(b)
            .cmp(&lines_of(a))
            .then(b.bitrate.cmp(&a.bitrate))
    });
    pictures.dedup_by_key(|p| lines_of(p));
    offer.pictures = pictures;
}

/// The video whose picture the app read last.
pub(crate) fn shown_key() -> Option<(String, String)> {
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Videos whose source was asked for their offers in this run (once each).
static ASKED: LazyLock<Mutex<std::collections::HashSet<(String, String)>>> =
    LazyLock::new(Default::default);

/// Tests: how the source is asked for a video's offers.
#[cfg(test)]
type Asker = dyn Fn(&str, &str) + Send + Sync;
#[cfg(test)]
pub(crate) static ASKER: Mutex<Option<std::sync::Arc<Asker>>> = Mutex::new(None);

/// A video's picture is to show, and what it offers is not known (no answer with its
/// `pictures` came in this run: a stream already on the device, a start of the app with it
/// playing, an answer that left them out): ask its source once (its `video(id)`, on a helper thread, after what the listener asks for). Not
/// again for that video in this run, also when it fails.
pub(crate) fn know_offers(key: &(String, String)) {
    let known = OFFERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .is_some_and(|o| !o.pictures.is_empty());
    if known
        || !ASKED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone())
    {
        return;
    }
    let key = key.clone();
    std::thread::spawn(move || {
        crate::plugin_calls::set_why(crate::plugin_calls::Why::Ahead);
        #[cfg(test)]
        if let Some(ask) = ASKER.lock().unwrap().clone() {
            ask(&key.0, &key.1);
            return;
        }
        // The video's links: `resolve_video` keeps its pictures (and its offers).
        if let Some(links) = crate::sources::link_resolver() {
            let _ = links(&key.0, &format!("{}{}", crate::video::PREFIX, key.1), None);
        }
    });
}

/// The picture to read now for a video (`None` when its source offers no choice).
pub(crate) fn picked(key: &(String, String)) -> Option<PictureLink> {
    let mut offers = OFFERS.lock().unwrap_or_else(|e| e.into_inner());
    let offer = offers.get_mut(key)?;
    if offer.pictures.is_empty() {
        return None;
    }
    let asked = Asked {
        choice: choice(),
        low_data: low_data(),
        full_screen_state: FULL_SCREEN_STATE.load(Ordering::SeqCst),
    };
    let views = VIEWS.load(Ordering::SeqCst);
    // The app's first say about this video's picture, soon after its first pick: one correction,
    // up or down (the first pick was a guess). Later, part 19 holds as written.
    let early_view = asked.choice == AUTO
        && !offer.corrected
        && views != offer.view_seen
        && offer.first_at.is_some_and(|at| at.elapsed() < EARLY);
    if early_view {
        offer.corrected = true;
    }
    let height = match offer.playing {
        Some((height, then)) if then == asked && !early_view => height,
        playing => {
            // A new full-screen state may step up again.
            if playing.is_some_and(|(_, then)| then.full_screen_state != asked.full_screen_state) {
                offer.cap = None;
            }
            let (lines, speed) = (LINES.load(Ordering::SeqCst), SPEED.load(Ordering::SeqCst));
            let height = pick(
                &offer.pictures,
                asked.choice,
                asked.low_data,
                lines,
                speed,
                offer.cap,
            );
            offer.low_data_limits = asked.choice == AUTO
                && asked.low_data
                && pick(&offer.pictures, AUTO, false, lines, speed, offer.cap) > height;
            offer.playing = Some((height, asked));
            height
        }
    };
    offer.view_seen = views;
    offer.first_at.get_or_insert_with(Instant::now);
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.clone());
    offer
        .pictures
        .iter()
        .find(|p| lines_of(p) == height)
        .cloned()
}

/// A picture's height as its choice names it: a standing video counts its shorter side.
fn lines_of(picture: &PictureLink) -> u32 {
    if picture.width > 0 && picture.height > 0 {
        picture.width.min(picture.height)
    } else {
        picture.height
    }
}

/// Which height to read (DESIGN part 19), from `pictures` (largest first).
fn pick(
    pictures: &[PictureLink],
    choice: u32,
    low_data: bool,
    lines: u32,
    speed: u64,
    cap: Option<u32>,
) -> u32 {
    let smallest = pictures.last().map_or(0, lines_of);
    let largest_that = |fits: &dyn Fn(&PictureLink) -> bool| {
        pictures.iter().find(|p| fits(p)).map_or(smallest, lines_of)
    };
    if choice != AUTO {
        // The nearest below the choice, else the smallest.
        return largest_that(&|p| lines_of(p) <= choice);
    }
    // The room: the drawn lines, and one height above them (never two).
    let above = pictures
        .iter()
        .rev()
        .find(|p| lines_of(p) > lines)
        .map(lines_of);
    largest_that(&|p| {
        let room = lines == 0 || lines_of(p) <= lines || Some(lines_of(p)) == above;
        let line = if speed > 0 {
            p.bitrate == 0 || p.bitrate <= speed * 8 / 2
        } else {
            lines_of(p) <= UNMEASURED_LINES
        };
        let data = !low_data || lines_of(p) <= LOW_DATA_LINES;
        let stalls = cap.is_none_or(|c| lines_of(p) <= c);
        room && line && data && stalls
    })
}

/// The heights a video offers, largest first (empty: no choice; the app shows no row).
pub fn heights(track: &Track) -> Vec<u32> {
    let Some(key) = crate::video::video_of(track) else {
        return vec![];
    };
    OFFERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .map(|o| o.pictures.iter().map(lines_of).collect())
        .unwrap_or_default()
}

/// Whether Low data mode is why Auto plays a smaller picture of this video now ("Auto · 480p ·
/// Low data").
pub fn low_data_limits(track: &Track) -> bool {
    let Some(key) = crate::video::video_of(track) else {
        return false;
    };
    OFFERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .is_some_and(|o| o.playing.is_some() && o.low_data_limits)
}

/// The height that plays now for a video (0: not known, or no choice).
pub fn playing_height(track: &Track) -> u32 {
    let Some(key) = crate::video::video_of(track) else {
        return 0;
    };
    let playing = OFFERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .and_then(|o| o.playing.map(|(h, _)| h));
    // Not picked yet (the app has not read the picture): the one it would get.
    playing
        .or_else(|| picked(&key).map(|p| lines_of(&p)))
        .unwrap_or(0)
}

/// One line for the facts (`plugin_calls::facts_text`): what the video shown last offers, and
/// what plays.
pub fn facts_line() -> String {
    let Some(key) = shown_key() else {
        return "Quality: no video's picture shown yet".into();
    };
    let (offered, playing, low) = OFFERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .map(|o| {
            (
                o.pictures.len(),
                o.playing.map(|(h, _)| h),
                o.low_data_limits,
            )
        })
        .unwrap_or((0, None, false));
    let how = match choice() {
        AUTO if low => "Auto, Low data".to_string(),
        AUTO => "Auto".to_string(),
        height => format!("chosen {height}"),
    };
    match playing {
        Some(height) => format!("Quality: {offered} heights offered, {height} plays ({how})"),
        None => {
            format!("Quality: {offered} heights offered, the source's one picture plays ({how})")
        }
    }
}

/// Tests share the process-wide choice, view and offers: one at a time.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn four() -> Vec<PictureLink> {
        [
            (1080, 4_000_000),
            (720, 2_000_000),
            (480, 1_000_000),
            (360, 600_000),
        ]
        .into_iter()
        .map(|(height, bitrate)| PictureLink {
            url: format!("https://pictures.example/{height}.mp4"),
            height,
            bitrate,
            ..Default::default()
        })
        .collect()
    }

    /// The pick, as part 19 says: a chosen height or the nearest below, else the smallest; Auto
    /// by the room (one step above), the line (half the speed; before a measure, the device's
    /// default), Low data mode, and stalls.
    #[test]
    fn the_pick_follows_part_19() {
        let p = four();
        assert_eq!(pick(&p, 720, false, 0, 0, None), 720);
        assert_eq!(pick(&p, 600, false, 0, 0, None), 480, "nearest below");
        assert_eq!(pick(&p, 240, false, 0, 0, None), 360, "else the smallest");
        assert_eq!(
            pick(&p, 1080, true, 300, 1, None),
            1080,
            "a chosen height is kept"
        );
        // Auto.
        assert_eq!(pick(&p, AUTO, false, 0, 0, None), UNMEASURED_LINES);
        assert_eq!(
            pick(&p, AUTO, false, 500, 10_000_000, None),
            720,
            "one step above"
        );
        assert_eq!(
            pick(&p, AUTO, false, 720, 10_000_000, None),
            1080,
            "one step above 720"
        );
        assert_eq!(pick(&p, AUTO, false, 400, 10_000_000, None), 480);
        assert_eq!(pick(&p, AUTO, false, 2160, 10_000_000, None), 1080);
        // Half the speed: 4 Mbit/s needs 1 MB/s.
        assert_eq!(pick(&p, AUTO, false, 2160, 1_000_000, None), 1080);
        assert_eq!(pick(&p, AUTO, false, 2160, 999_999, None), 720);
        assert_eq!(
            pick(&p, AUTO, false, 2160, 1_000, None),
            360,
            "none fits: the smallest"
        );
        assert_eq!(
            pick(&p, AUTO, true, 2160, 10_000_000, None),
            480,
            "low data"
        );
        assert_eq!(
            pick(&p, AUTO, false, 2160, 10_000_000, Some(720)),
            720,
            "after stalls"
        );
    }

    /// A source's `pictures` (plugin 0.6.5): every picture, each as a picture link; one without
    /// them has one picture and no choice.
    #[test]
    fn a_source_gives_every_picture() {
        let picture = |height: u32| {
            serde_json::json!({
                "url": format!("https://pictures.example/{height}.mp4"),
                "height": height, "bitrate": height * 4000, "fps": 30, "size": 1000,
            })
        };
        let value = serde_json::json!({
            "id": "v2", "expires_at": 2_000_000_000, "headers": { "Referer": "x" },
            "picture": picture(1080),
            "pictures": [picture(1080), picture(720), picture(480), picture(360)],
        });
        let links = crate::video::parse_video(&value).unwrap();
        let heights: Vec<u32> = links.pictures.iter().map(|p| p.height).collect();
        assert_eq!(heights, [1080, 720, 480, 360]);
        assert_eq!(links.pictures[2].headers, [("Referer".into(), "x".into())]);
        assert_eq!(links.pictures[2].expires_at, Some(2_000_000_000));
        let older = serde_json::json!({ "id": "v3", "picture": picture(1080) });
        assert!(
            crate::video::parse_video(&older)
                .unwrap()
                .pictures
                .is_empty()
        );
        offer("quality-old", "v3", &[]);
        assert!(
            picked(&("quality-old".into(), "v3".into())).is_none(),
            "no choice"
        );
    }

    /// A video with four pictures, end to end: Auto picks once; two stalls in 30 s step down one
    /// height and never back up in the video; a full-screen change may step up again; the
    /// listener's choice and Low data mode change it at once; a fresh link keeps the height.
    #[test]
    fn a_video_with_four_pictures() {
        let _lock = test_lock();
        CHOICE.store(AUTO, Ordering::SeqCst);
        LOW_DATA.store(false, Ordering::SeqCst);
        set_view(1080, false, 10_000_000);
        let key = ("quality-test".to_string(), "v1".to_string());
        offer(&key.0, &key.1, &four());
        assert_eq!(picked(&key).unwrap().height, 1080);
        stalled();
        assert_eq!(picked(&key).unwrap().height, 1080, "one stall: no change");
        stalled();
        assert_eq!(
            picked(&key).unwrap().height,
            720,
            "two in 30 s: one step down"
        );
        set_view(1080, false, 50_000_000);
        assert_eq!(
            picked(&key).unwrap().height,
            720,
            "never back up in one video"
        );
        // A fresh link: the same height, the new link.
        let mut fresh = four();
        for p in &mut fresh {
            p.url = p.url.replace(".mp4", "-fresh.mp4");
        }
        offer(&key.0, &key.1, &fresh);
        assert_eq!(
            picked(&key).unwrap().url,
            "https://pictures.example/720-fresh.mp4"
        );
        // Full screen: picks again.
        set_view(2160, true, 50_000_000);
        assert_eq!(picked(&key).unwrap().height, 1080);
        // Low data mode, then the listener's own choice.
        LOW_DATA.store(true, Ordering::SeqCst);
        assert_eq!(picked(&key).unwrap().height, 480);
        let track_of = |id: &str| {
            crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
                source: crate::catalogue::ItemSource::plain("quality-test"),
                id: id.into(),
                title: "Video".into(),
                ..Default::default()
            })
        };
        assert!(low_data_limits(&track_of("v1")), "Auto · 480p · Low data");
        CHOICE.store(360, Ordering::SeqCst);
        assert_eq!(picked(&key).unwrap().height, 360);
        assert!(!low_data_limits(&track_of("v1")), "chosen by hand");
        // A standing video: its shorter side names its choices.
        let standing: Vec<PictureLink> = [(1080, 1920), (720, 1280), (480, 854)]
            .into_iter()
            .map(|(width, height)| PictureLink {
                url: format!("https://pictures.example/standing-{width}.mp4"),
                width,
                height,
                ..Default::default()
            })
            .collect();
        offer("quality-test", "standing", &standing);
        CHOICE.store(720, Ordering::SeqCst);
        assert_eq!(
            picked(&("quality-test".into(), "standing".into()))
                .unwrap()
                .width,
            720
        );
        assert_eq!(heights(&track_of("standing")), [1080, 720, 480]);
        let track = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source: crate::catalogue::ItemSource::plain("quality-test"),
            id: "v1".into(),
            title: "Video".into(),
            ..Default::default()
        });
        assert_eq!(heights(&track), [1080, 720, 480, 360]);
        assert_eq!(playing_height(&track), 360);
        CHOICE.store(AUTO, Ordering::SeqCst);
        LOW_DATA.store(false, Ordering::SeqCst);
        set_view(0, false, 0);
    }

    /// Auto's first pick for a video is a guess: the view kept from the last video, else none.
    /// A small room told 1 s after the start corrects 720 to 480; the same told 10 s after does
    /// not; with the view kept from the last video the first pick is right with no correction.
    #[test]
    fn an_early_view_corrects_the_first_pick_once() {
        let _lock = test_lock();
        CHOICE.store(AUTO, Ordering::SeqCst);
        LOW_DATA.store(false, Ordering::SeqCst);
        // Nothing known of the room; a speed for 720 (2 Mbit/s fits, 4 does not).
        LINES.store(0, Ordering::SeqCst);
        SPEED.store(600_000, Ordering::SeqCst);
        let early = ("quality-early".to_string(), "e1".to_string());
        offer(&early.0, &early.1, &four());
        assert_eq!(picked(&early).unwrap().height, 720, "the first guess");
        std::thread::sleep(Duration::from_millis(1000));
        set_view(400, false, 600_000);
        assert_eq!(picked(&early).unwrap().height, 480, "corrected once");
        set_view(1080, false, 600_000);
        assert_eq!(picked(&early).unwrap().height, 480, "only once");

        // Told 10 s after: part 19 holds (no step up or down in the video).
        LINES.store(0, Ordering::SeqCst);
        let late = ("quality-early".to_string(), "e2".to_string());
        offer(&late.0, &late.1, &four());
        assert_eq!(picked(&late).unwrap().height, 720);
        OFFERS.lock().unwrap().get_mut(&late).unwrap().first_at =
            Some(Instant::now() - Duration::from_secs(10));
        set_view(400, false, 600_000);
        assert_eq!(picked(&late).unwrap().height, 720, "too late to correct");

        // The next video: the view kept from the last one (an unknown size does not wipe it).
        set_view(0, false, 0);
        let next = ("quality-early".to_string(), "e3".to_string());
        offer(&next.0, &next.1, &four());
        assert_eq!(picked(&next).unwrap().height, 480, "right at once");
        set_view(400, false, 600_000);
        assert_eq!(picked(&next).unwrap().height, 480, "nothing to correct");
        LINES.store(0, Ordering::SeqCst);
        SPEED.store(0, Ordering::SeqCst);
    }

    /// A press on a height takes the kept link of that height at once: no request to the
    /// source (whose `video` here takes 2 s), and no wait for a busy library.
    #[test]
    fn a_new_choice_takes_the_kept_link_at_once() {
        let _lock = test_lock();
        let _shape = crate::video::shape_lock();
        crate::video::set_shape(crate::video::Shape::Apart);
        CHOICE.store(AUTO, Ordering::SeqCst);
        LOW_DATA.store(false, Ordering::SeqCst);
        set_view(600, false, 10_000_000);
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let source = Slow::default();
        let track = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source: crate::catalogue::ItemSource::plain("quality-slow"),
            id: "s1".into(),
            title: "Video".into(),
            ..Default::default()
        });
        // The video's links come once (the source takes 2 s): every height, kept.
        let first = crate::video::fresh_picture(&source, &track, false).unwrap();
        assert_eq!((first.height, source.asked()), (720, 1));
        // Another writer holds the library for 2 s.
        let path = library.directory.join("library.db");
        let busy = std::thread::spawn(move || {
            let db = rusqlite::Connection::open(path).unwrap();
            db.execute_batch(
                "BEGIN IMMEDIATE; INSERT OR REPLACE INTO settings VALUES ('busy', '1');",
            )
            .unwrap();
            std::thread::sleep(Duration::from_secs(2));
            db.execute_batch("COMMIT").unwrap();
        });
        std::thread::sleep(Duration::from_millis(200));
        let began = Instant::now();
        set_choice(&library, 480).unwrap();
        let now = crate::video::picture_for(&track).unwrap();
        assert!(
            began.elapsed() < Duration::from_millis(100),
            "{:?}",
            began.elapsed()
        );
        assert_eq!(now.height, 480);
        assert_eq!(source.asked(), 1, "no request to the source");
        busy.join().unwrap();
        // Kept in the library once it is free.
        let until = Instant::now() + Duration::from_secs(10);
        while library.get_json::<u32>(CHOICE_KEY).unwrap() != Some(480) {
            assert!(Instant::now() < until, "kept");
            std::thread::sleep(Duration::from_millis(50));
        }
        CHOICE.store(AUTO, Ordering::SeqCst);
        crate::video::set_shape(crate::video::Shape::None);
        LINES.store(0, Ordering::SeqCst);
        SPEED.store(0, Ordering::SeqCst);
    }

    /// A source whose `video` takes 2 s and gives four pictures.
    #[derive(Default)]
    struct Slow {
        asked: std::sync::atomic::AtomicUsize,
    }

    impl Slow {
        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }
    }

    impl crate::catalogue::Catalogue for Slow {
        fn info(&self) -> crate::catalogue::CatalogueInfo {
            crate::catalogue::CatalogueInfo {
                id: "quality-slow".into(),
                name: "Slow".into(),
                ..Default::default()
            }
        }
        fn search(
            &self,
            _: &str,
            _: &[crate::catalogue::Kind],
            _: u32,
        ) -> Result<crate::catalogue::SearchResults> {
            anyhow::bail!("no")
        }
        fn album(&self, _: &str) -> Result<crate::catalogue::AlbumPage> {
            anyhow::bail!("no")
        }
        fn artist(&self, _: &str) -> Result<crate::catalogue::ArtistPage> {
            anyhow::bail!("no")
        }
        fn playlist(&self, _: &str, _: u32) -> Result<crate::catalogue::PlaylistPage> {
            anyhow::bail!("no")
        }
        fn home(&self) -> Result<crate::catalogue::HomePage> {
            anyhow::bail!("no")
        }
        fn radio(
            &self,
            _: &crate::catalogue::Seed,
        ) -> Result<Vec<crate::catalogue::CatalogueSong>> {
            anyhow::bail!("no")
        }
        fn song(&self, _: &str) -> Result<crate::catalogue::CatalogueSong> {
            anyhow::bail!("no")
        }
        fn stream(&self, _: &str, _: Option<u16>) -> Result<crate::catalogue::Stream> {
            anyhow::bail!("no")
        }
        fn library(&self, _: u32) -> Result<crate::catalogue::LibraryPage> {
            anyhow::bail!("no")
        }
        fn video(&self, id: &str) -> Result<crate::video::VideoLinks> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(2));
            Ok(crate::video::VideoLinks {
                id: id.into(),
                pictures: four(),
                picture: four().into_iter().next(),
                ..Default::default()
            })
        }
    }

    /// While a video's picture shows, what it offers stays known: an answer with no pictures
    /// never replaces a good offer; 250 other videos do not wipe the one shown; an offer not
    /// known is asked once (not again, also when that fails); the playing height is known
    /// before the app reads the picture; the facts say it in one line.
    #[test]
    fn the_offer_of_the_video_shown_stays_known() {
        let _lock = test_lock();
        CHOICE.store(AUTO, Ordering::SeqCst);
        LOW_DATA.store(false, Ordering::SeqCst);
        set_view(720, false, 10_000_000);
        let key = ("quality-kept".to_string(), "k1".to_string());
        offer(&key.0, &key.1, &four());
        let track = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source: crate::catalogue::ItemSource::plain("quality-kept"),
            id: "k1".into(),
            title: "Video".into(),
            ..Default::default()
        });
        assert!(
            playing_height(&track) > 0,
            "known before the picture is read"
        );
        assert!(picked(&key).is_some());
        // An answer with no pictures (a fresh sound link): the offer stays.
        offer(&key.0, &key.1, &[]);
        assert_eq!(heights(&track).len(), 4);
        // Many other videos: the one shown stays.
        for n in 0..250 {
            offer("quality-many", &format!("m{n}"), &four());
        }
        assert_eq!(heights(&track).len(), 4, "the shown one is never wiped");
        picked(&key);
        let line = facts_line();
        assert!(line.starts_with("Quality: 4 heights offered,"), "{line}");
        assert!(line.contains("plays (Auto)"), "{line}");
        // Not known while a picture shows: asked once, then known.
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        *ASKER.lock().unwrap() = Some(std::sync::Arc::new(move |source: &str, id: &str| {
            count.fetch_add(1, Ordering::SeqCst);
            if id == "u1" {
                offer(source, id, &four());
            }
        }));
        let unknown = ("quality-unknown".to_string(), "u1".to_string());
        for _ in 0..5 {
            know_offers(&unknown);
        }
        let failing = ("quality-unknown".to_string(), "u2".to_string());
        for _ in 0..5 {
            know_offers(&failing);
        }
        let until = Instant::now() + Duration::from_secs(5);
        while asked.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < until, "asked");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(asked.load(Ordering::SeqCst), 2, "once for each video");
        assert_eq!(
            OFFERS
                .lock()
                .unwrap()
                .get(&unknown)
                .map(|o| o.pictures.len()),
            Some(4)
        );
        know_offers(&failing);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            asked.load(Ordering::SeqCst),
            2,
            "a failed one is not asked again"
        );
        *ASKER.lock().unwrap() = None;
        LINES.store(0, Ordering::SeqCst);
        SPEED.store(0, Ordering::SeqCst);
    }
}
