//! Music videos in the app (DESIGN part 11): the Video look in the big player and in full
//! screen, the Song | Video switch, the "Video" sign, and playing a source's videos.
//!
//! - The sound plays in Needle's engine, as a song's does. On Windows the picture comes from
//!   `video_engine` (Media Foundation) and follows the core's clock: the core tells each change
//!   (play, pause, seek, rate, a stall, a new item) to the listener set at start, and the window
//!   shows the newest frame whose time has come. After a seek the last frame holds until a
//!   frame of the new place comes; a frame of the old place never shows.
//! - On Linux there is no picture part: the app says "none" to the core, the sound plays, and
//!   nothing about videos is offered.
//! - The Video look is the big player's look while the playing item has a picture, unless the
//!   listener chose another look for this video. It never changes the look setting.
use super::{AppView, pal};
use gpui::{prelude::*, *};
use needle_core::{
    audio::{Command, Player, QueueItem, SwitchState},
    catalogue::{self, CatalogueVideo},
    model::Track,
    video::{self, Clock, Shape},
};
use std::{
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

/// The clock the core told last.
static CLOCK: LazyLock<Mutex<Clock>> = LazyLock::new(Default::default);
/// Grows with each jump of the clock (a seek, a new item): frames of an older one are dropped.
static SEEKS: AtomicU64 = AtomicU64::new(0);
/// The playing picture's seek handle, for the listener.
#[cfg(windows)]
static SEEKER: Mutex<Option<super::video_engine::Seeker>> = Mutex::new(None);

/// A frame shows when its time is this near (half a frame at 60 fps).
#[cfg(windows)]
const EARLY: f64 = 0.008;
/// Seconds behind the sound at which the picture jumps ahead instead.
#[cfg(windows)]
const CATCH_UP: f64 = 0.6;
/// No new frame for this long while the sound's clock goes on: the picture stalled.
#[cfg(windows)]
const STALL_AFTER: f64 = 0.5;

/// Each video's wide picture link, by its source and id, as the source gave it: a video built
/// by the switch from its song carries none.
static PICTURES: LazyLock<Mutex<std::collections::HashMap<(String, String), String>>> =
    LazyLock::new(Default::default);

/// Each song's cover, by its source and id: the link the source gave, and the file here when
/// the song played with one (a library row's own cover). A video of that song wears it (DESIGN
/// part 13): the core's video item carries only the video's own picture.
type SongCovers = std::collections::HashMap<(String, String), (String, Option<String>)>;
static SONG_COVERS: LazyLock<Mutex<SongCovers>> = LazyLock::new(Default::default);

/// Keep the covers of songs a source gave (search, pages), for their videos.
pub fn remember_song_covers(songs: &[catalogue::CatalogueSong]) {
    let mut all = SONG_COVERS.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 4000 {
        all.clear();
    }
    for s in songs.iter().filter(|s| !s.cover.is_empty()) {
        all.entry((s.source.id.clone(), s.id.clone()))
            .or_insert_with(|| (s.cover.clone(), None))
            .0 = s.cover.clone();
    }
}

/// Keep a playing (or switched-to) song's cover: its link, and its file when it has one.
fn remember_song(track: &Track) {
    if video::is_video(track) {
        return;
    }
    let Some((source, id)) = track.source() else {
        return;
    };
    let link = track
        .catalogue
        .as_ref()
        .map(|ids| ids.picture.clone())
        .unwrap_or_default();
    if link.is_empty() && track.artwork.is_none() {
        return;
    }
    let mut all = SONG_COVERS.lock().unwrap_or_else(|e| e.into_inner());
    let kept = all.entry((source.to_string(), id.to_string())).or_default();
    if !link.is_empty() {
        kept.0 = link;
    }
    if track.artwork.is_some() {
        kept.1 = track.artwork.clone();
    }
}

/// Whether a video has a song (its source knows the pair).
pub fn has_song(track: &Track) -> bool {
    video::is_video(track)
        && track
            .catalogue
            .as_ref()
            .is_some_and(|ids| !ids.song_id.is_empty())
}

/// The cover a video of a song wears: its song's (the file here, or the copy of its link), when
/// it is known; `None` while it is not (then no colour comes from the video's own picture).
fn song_cover(track: &Track) -> Option<String> {
    let ids = track.catalogue.as_ref()?;
    let (source, _) = track.source()?;
    let kept = SONG_COVERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(source.to_string(), ids.song_id.clone()))
        .cloned()?;
    kept.1.or_else(|| super::catalogue_ui::cover_path(&kept.0))
}

/// The album page each item was played from: its cover link (by the item's id).
static PLAYED_FROM: LazyLock<Mutex<std::collections::HashMap<String, String>>> =
    LazyLock::new(Default::default);

/// These items were played from an album page with this cover.
pub fn played_from_album(ids: impl IntoIterator<Item = String>, cover: &str) {
    if cover.is_empty() {
        return;
    }
    let mut all = PLAYED_FROM.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 4000 {
        all.clear();
    }
    for id in ids {
        all.insert(id, cover.to_string());
    }
}

/// The cover of the album a video was played from, or belongs to (its album id, by what the
/// source's lists said of that album).
fn album_cover(track: &Track) -> Option<String> {
    let link = PLAYED_FROM
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&track.id)
        .cloned()
        .or_else(|| {
            let ids = track.catalogue.as_ref()?;
            let (source, _) = track.source()?;
            super::catalogue_ui::album_cover_link(source, &ids.album_id)
        })?;
    super::catalogue_ui::cover_path(&link)
}

/// The small cover of a video (the bar, the top and floating players, the queue, Details, the
/// system's media controls), in this order: its song's cover; the cover of the album it was
/// played from or belongs to; only then its own picture (cut to a centred square from a larger
/// copy where it shows). A video of a song never takes its own picture's colours: while its
/// song's cover is not known, the album's, else none.
pub fn small_cover(track: &Track) -> Option<String> {
    if !video::is_video(track) {
        return track
            .artwork
            .clone()
            .or_else(|| picture_link(track).and_then(|l| super::catalogue_ui::cover_path(&l)));
    }
    if has_song(track) {
        // After a restart the lists in memory are empty: the song's cover link that the
        // video kept (the core's one rule) still gives its cover.
        return song_cover(track)
            .or_else(|| album_cover(track))
            .or_else(|| {
                video::small_cover_link(track).and_then(|l| super::catalogue_ui::cover_path(&l))
            });
    }
    album_cover(track)
        .or_else(|| picture_link(track).and_then(|l| super::catalogue_ui::cover_path(&l)))
}

/// Keep the wide picture links of videos the source gave.
pub fn remember_pictures(videos: &[CatalogueVideo]) {
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > 2000 {
        all.clear();
    }
    for v in videos.iter().filter(|v| !v.cover.is_empty()) {
        all.insert((v.source.id.clone(), v.id.clone()), v.cover.clone());
    }
}

/// A video's wide picture link: its own, or the one its source gave before.
fn picture_link(track: &Track) -> Option<String> {
    if let Some(link) = track
        .catalogue
        .as_ref()
        .map(|ids| ids.picture.clone())
        .filter(|l| !l.is_empty())
    {
        return Some(link);
    }
    let key = video::video_of(track)?;
    PICTURES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
}

/// Requests for picture parts since the start (for the test run's count).
#[cfg(debug_assertions)]
pub fn picture_requests() -> u64 {
    #[cfg(windows)]
    return super::video_engine::REQUESTS.load(Ordering::Relaxed);
    #[cfg(not(windows))]
    0
}

/// Whether this app shows videos at all (Windows with Media Foundation).
pub fn offered() -> bool {
    video::shape() == Shape::Apart
}

/// At start: tell the core what this app can do with a picture, and follow its clock.
pub fn start(player: &Player) {
    #[cfg(windows)]
    let shape = if super::video_engine::available() {
        Shape::Apart
    } else {
        Shape::None
    };
    #[cfg(not(windows))]
    let shape = Shape::None;
    video::set_shape(shape);
    // A video's sound (at its start, and at a switch into it) waits for its first frame, for at
    // most 1.5 s: the app says when it has it (`picture_state`).
    video::set_hold_for_picture(shape == Shape::Apart);
    // The output's own delay is not known here (the core's output does not report it): 0.
    video::set_output_latency(0.);
    if shape != Shape::Apart {
        return;
    }
    player.on_clock(Some(Arc::new(|clock: Clock| {
        let mut last = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
        let expected = last.at(clock.at_ns);
        let jumped = (clock.position - expected).abs() > 0.3;
        *last = clock;
        drop(last);
        if jumped {
            let seek = SEEKS.fetch_add(1, Ordering::SeqCst) + 1;
            #[cfg(windows)]
            if let Some(seeker) = SEEKER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                seeker.seek(clock.position, seek);
            }
            #[cfg(not(windows))]
            let _ = seek;
        }
    })));
}

/// Where the sound is now, as heard.
#[cfg(windows)]
fn heard() -> f64 {
    let clock = *CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    // The output's delay counts as that many seconds times the speed (see `Clock::heard`).
    clock.heard(video::host_now_ns())
}

/// Where the sound is now, as heard (the core's clock, moved on to this moment): `None` where
/// the app does not follow the core's clock (no video picture here).
pub(super) fn heard_now() -> Option<f64> {
    #[cfg(windows)]
    return offered().then(heard);
    #[cfg(not(windows))]
    None
}

/// What the player says while the song or the picture waits for the network (DESIGN part 18;
/// the core's words).
pub(super) const NO_NETWORK: &str = "No connection. Needle tries again when it is back.";

/// A playing video's state in the window.
#[derive(Default)]
pub struct VideoState {
    /// The video the listener chose another look for (its track id): the Video look comes back
    /// for the next video.
    pub opted_out: Option<String>,
    #[cfg(windows)]
    engine: Option<(String, super::video_engine::Engine)>,
    #[cfg(windows)]
    pending: std::collections::VecDeque<super::video_engine::Frame>,
    /// The frame shown, and the seek it belongs to.
    #[cfg(windows)]
    shown: Option<(Arc<RenderImage>, u64)>,
    /// Frames shown before, for the window to forget.
    to_drop: Vec<Arc<RenderImage>>,
    /// The picture's size once it opened.
    size: Option<(u32, u32)>,
    /// Why this video's picture cannot show (its track id, the line).
    failure: Option<(String, String)>,
    /// The video whose picture has had no network for the long limit (its track id): it holds
    /// its frame, says so under it, and goes on trying (DESIGN part 18).
    offline: Option<String>,
    /// Whether it played at the last poll (Play while there is no network tries again at once).
    #[cfg(windows)]
    was_playing: bool,
    /// The height of the picture the decoder reads (the core's pick, DESIGN part 19).
    #[cfg(windows)]
    engine_lines: u32,
    /// What the core was last told of the drawn picture: its lines, full screen, the speed.
    #[cfg(windows)]
    told_view: (u32, bool, u64),
    /// The time and seek of the frame shown, and whether a stall was told for this wait.
    #[cfg(windows)]
    shown_at: Option<(f64, u64)>,
    #[cfg(windows)]
    stalling: bool,
    /// The test dump (debug builds, `NEEDLE_VIDEO_DUMP`).
    #[cfg(all(debug_assertions, windows))]
    dump: Option<Dump>,
    /// Frames shown since the picture started (for the test run).
    pub frames_shown: u64,
    /// When the picture last jumped ahead to catch up with the sound.
    #[cfg(windows)]
    caught_up: Option<std::time::Instant>,
    /// Song | Video pressed: the side it goes to, at once (the core's switch follows).
    pressed: Option<Pressed>,
    /// The playing item whose other version was got ready (once for each item).
    readied: Option<String>,
    /// Song | Video's lit side last drawn, and how many times it changed (its pill slides).
    slide: std::cell::Cell<Option<(bool, u32)>>,
    /// The playing item's other still (DESIGN part 17): the item's id, and the still's file
    /// once it is here (loaded while the big player shows the item, before any press).
    still: Option<(String, Option<String>)>,
    /// The playing item whose video's first part was read ahead (once for each item).
    #[cfg(windows)]
    prepared: Option<String>,
    /// The playing item last seen: its id, whether it is a video, its cover.
    last: Option<(String, bool, Option<String>)>,
    /// The picture's fade at a switch.
    fade: Option<Fade>,
    /// The item whose picture the core was told is ready (or will not show).
    #[cfg(windows)]
    told_ready: Option<String>,
    /// The size the picture link says, before the first frame (the stage has its size).
    link_size: Option<(u32, u32)>,
    /// The test dump's last colour line.
    #[cfg(all(debug_assertions, windows))]
    last_colour: Option<String>,
    /// Settings › Appearance › Video glow (kept in the app's own settings, `GLOW_KEY`; on
    /// until the listener turns it off).
    pub glow_on: bool,
    glow_loaded: bool,
    /// The glow's newest small picture, the one before it (it blends over that), when the
    /// newest came, and the item it is of (with Reduce motion: one for each item).
    glow: Option<Arc<RenderImage>>,
    glow_prev: Option<Arc<RenderImage>>,
    glow_at: Option<std::time::Instant>,
    #[cfg(windows)]
    glow_item: Option<String>,
}

/// Song | Video was pressed.
struct Pressed {
    to_video: bool,
    at: std::time::Instant,
    /// The core's switch was seen on its way (then its end is the press's end).
    seen: bool,
    /// The press began the picture's fade itself (the blend does not begin another).
    faded: bool,
}

/// The picture's fade at a switch: into a video, the cover gives way to the first frame; into
/// the song, the last frame gives way to the cover.
pub struct Fade {
    into_video: bool,
    started: std::time::Instant,
    /// When the blend began (the fade waits from then for the first frame).
    waited: std::time::Instant,
    /// Into a video: the cover before it.
    cover: Option<String>,
    /// Into the song: the video's last frame.
    frame: Option<Arc<RenderImage>>,
    /// Into the song: the video's last glow (it gives way to the cover's backdrop).
    glow: Option<Arc<RenderImage>>,
    /// Into a video, from the press: the video's still, which the cover fades to at once and
    /// which stays until the first live frame has faded in over it.
    still: Option<String>,
    /// The video it goes to (its track id), with a still.
    target: Option<String>,
    /// When the first live frame showed (it fades in over the still from then).
    live_at: Option<std::time::Instant>,
    /// When a frame first drew the change (for the test run).
    drawn: Option<std::time::Instant>,
}

/// Into a video, for one frame: the cover under the picture, the still over the cover, how far
/// the still has come in (0 to 1), and how far the live frame has come in over them.
struct FadeIn {
    cover: Option<String>,
    still: Option<String>,
    t: f32,
    live: f32,
}

/// Where the video glow's switch is kept: the app's own settings (the library's JSON
/// settings, as `desktop.search_browse_by`), not the shared core's.
const GLOW_KEY: &str = "desktop.video_glow";
/// The glow is the video this much larger than the player, centred.
const GLOW_ZOOM: f32 = 1.6;
/// A new glow picture blends over the last in this long.
const GLOW_BLEND_MS: f32 = 160.;

/// Test builds: `NEEDLE_E2E_OLD_SWITCH` switches as before part 17 (no fade at the press, no
/// still, nothing read ahead), for the numbers and pictures before.
fn old_switch() -> bool {
    #[cfg(debug_assertions)]
    return std::env::var_os("NEEDLE_E2E_OLD_SWITCH").is_some();
    #[cfg(not(debug_assertions))]
    false
}

/// The fade's length: a short one, plainer with Reduce motion.
fn fade_ms(cx: &App) -> f32 {
    // Debug builds: `NEEDLE_FADE_MS` makes it longer, for a picture in the middle of it.
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("NEEDLE_FADE_MS")
        .ok()
        .and_then(|m| m.parse::<f32>().ok())
    {
        return ms;
    }
    if super::motion::enabled(cx) {
        250.
    } else {
        150.
    }
}

impl Fade {
    /// Into a video: whether it fades to the video's still picture (before its first frame).
    fn cover_still(&self) -> bool {
        self.still.is_some()
    }

    /// 0 to 1 along the fade.
    fn at(&self, ms: f32) -> f32 {
        (self.started.elapsed().as_secs_f32() * 1000. / ms).clamp(0., 1.)
    }
}

// For the test run (debug builds).
#[cfg_attr(not(debug_assertions), allow(dead_code))]
impl VideoState {
    /// Whether the picture is changing on the screen at a switch now: its fade has begun
    /// (into a video, the fade shows from its first frame or its still).
    pub fn picture_drawn(&self) -> bool {
        self.fade.as_ref().is_some_and(|f| f.drawn.is_some())
    }

    pub fn picture_changing(&self) -> bool {
        #[cfg(windows)]
        let shown = self.shown.is_some();
        #[cfg(not(windows))]
        let shown = false;
        self.fade
            .as_ref()
            .is_some_and(|f| !f.into_video || shown || f.cover_still())
    }

    /// Whether a frame of the video shows (not the still).
    pub fn has_frame(&self) -> bool {
        #[cfg(windows)]
        return self.shown.is_some();
        #[cfg(not(windows))]
        false
    }

    /// Whether a picture's reader runs now.
    pub fn running(&self) -> bool {
        #[cfg(windows)]
        return self.engine.is_some();
        #[cfg(not(windows))]
        false
    }

    /// Why the picture cannot show, when it cannot.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_ref().map(|(_, line)| line.as_str())
    }
}

impl AppView {
    /// The playing item, when it is a video whose picture this app shows.
    pub(super) fn playing_video(&self) -> Option<&Track> {
        self.playback
            .current
            .as_ref()
            .map(|c| &*c.track)
            .filter(|t| video::shows_picture(t))
    }

    /// Whether the big player shows the Video look now.
    pub(super) fn video_look(&self) -> bool {
        match &self.video.pressed {
            // Pressed: the side pressed shows at once (DESIGN part 17): the song's look, or the
            // video's still while its picture comes.
            Some(p) if !p.to_video && !old_switch() => false,
            Some(_) if self.still_fade() => true,
            _ => self
                .playing_video()
                .is_some_and(|t| self.video.opted_out.as_deref() != Some(t.id.as_str())),
        }
    }

    /// A fade into a video from its still (from the press until its first frame is in).
    fn still_fade(&self) -> bool {
        self.video
            .fade
            .as_ref()
            .is_some_and(|f| f.into_video && f.still.is_some())
    }

    /// The Look button on a video: from Video to the listener's own look (the setting stays).
    pub(super) fn leave_video_look(&mut self) {
        self.video.opted_out = self.playing_video().map(|t| t.id.clone());
    }

    /// Back to the Video look for the playing video.
    pub(super) fn back_to_video_look(&mut self) {
        self.video.opted_out = None;
    }

    /// Each poll: a video's small cover (its wide picture, cut to the square where it shows),
    /// and the picture's reader started where it shows and stopped where it does not.
    pub(super) fn follow_video(&mut self) {
        // The big player's own choices (Settings shows them before the player opens).
        self.load_big_options();
        if !self.video.glow_loaded {
            self.video.glow_loaded = true;
            self.video.glow_on = self
                .library
                .get_json::<bool>(GLOW_KEY)
                .ok()
                .flatten()
                // On until the listener turns it off (a stored choice is kept).
                .unwrap_or(true);
            #[cfg(windows)]
            super::video_engine::GLOW.store(self.video.glow_on, Ordering::Relaxed);
        }
        // The songs heard (and the one a switch goes to) lend their covers to their videos.
        if let Some(item) = self.playback.current.as_ref() {
            remember_song(&item.track);
        }
        if let Some(other) = self.playback.switch_other.as_ref() {
            remember_song(other);
        }
        // The playing item's cover, which every colour and small cover reads (DESIGN part 13):
        // a video of a song wears its song's cover (none while it is not known: never the
        // video's own picture); a video with no song its own picture; a source's song with no
        // cover here yet the copy of its link.
        if let Some(item) = self.playback.current.as_mut() {
            if video::is_video(&item.track) {
                item.track.artwork = small_cover(&item.track);
            } else if item.track.artwork.is_none()
                && let Some(link) = picture_link(&item.track)
            {
                item.track.artwork = super::catalogue_ui::cover_path(&link);
            }
        }
        // The queue's videos, too (the queue is copied only when one needs it).
        let stale =
            |i: &QueueItem| video::is_video(&i.track) && i.track.artwork != small_cover(&i.track);
        if self.playback.queue.iter().any(stale) {
            for item in Arc::make_mut(&mut self.playback.queue).iter_mut() {
                if video::is_video(&item.track) {
                    item.track.artwork = small_cover(&item.track);
                }
            }
        }
        // After the cover is in place (the fade keeps it), before the picture's reader moves on
        // (the fade keeps its last frame).
        self.follow_switch();
        #[cfg(windows)]
        self.follow_engine();
    }

    #[cfg(windows)]
    fn follow_engine(&mut self) {
        use super::video_engine::{Engine, Failure, Note};
        let open = self.big || self.immersive;
        // A switch into a video: its picture is started at once, before the blend, and held at
        // its first frame (the core waits for it, at most 1.5 s).
        let into = self.switch_into_video();
        let shows = open && (self.video_look() || into.is_some());
        let track = into.clone().or_else(|| self.playing_video().cloned());
        // A video whose picture does not show here: its sound need not wait for it.
        if let Some(t) = track.as_ref().filter(|_| !shows)
            && self.video.told_ready.as_deref() != Some(t.id.as_str())
        {
            video::set_picture_state(&t.id, true);
            self.video.told_ready = Some(t.id.clone());
        }
        let want = track.filter(|_| shows).filter(|t| {
            self.video
                .failure
                .as_ref()
                .is_none_or(|(id, _)| *id != t.id)
        });
        let running = self.video.engine.as_ref().map(|(id, _)| id.clone());
        if want.as_ref().map(|t| &t.id) != running.as_ref() {
            // Another video, or none shows: the decoder goes (its thread ends at its next step).
            if self.video.engine.take().is_some() {
                *SEEKER.lock().unwrap_or_else(|e| e.into_inner()) = None;
                self.video.pending.clear();
                if let Some((image, _)) = self.video.shown.take() {
                    self.video.to_drop.push(image);
                }
                self.video.size = None;
                for glow in [self.video.glow.take(), self.video.glow_prev.take()]
                    .into_iter()
                    .flatten()
                {
                    let kept = self
                        .video
                        .fade
                        .as_ref()
                        .and_then(|f| f.glow.as_ref())
                        .is_some_and(|g| Arc::ptr_eq(g, &glow));
                    if !kept {
                        self.video.to_drop.push(glow);
                    }
                }
                self.video.glow_at = None;
            }
            if let Some(track) = want.clone()
                && let Some(link) = video::picture_for(&track)
            {
                let refresh = self.picture_refresh(&track);
                let seek = SEEKS.load(Ordering::SeqCst);
                // Where the sound is heard now: the reader gets ready from there. The core alone
                // decides the video's place; when its clock becomes the video's, a different
                // place is a jump the listener tells the picture (no copy of the core's rule).
                let at = heard().max(0.);
                self.video.link_size =
                    Some((link.width, link.height)).filter(|(w, h)| *w > 0 && *h > 0);
                if self.video.told_ready.as_deref() != Some(track.id.as_str()) {
                    video::set_picture_state(&track.id, false);
                }
                self.video.engine_lines = super::video_engine::lines_of(&link);
                let key = super::video_engine::parts_key(&track.id, &link);
                let engine = Engine::start(link, refresh, at, seek, key);
                self.video.frames_shown = 0;
                self.video.offline = None;
                *SEEKER.lock().unwrap_or_else(|e| e.into_inner()) = Some(engine.seeker());
                self.video.engine = Some((track.id.clone(), engine));
                #[cfg(debug_assertions)]
                self.dump_line(format!("start id={} at={at:.3}", track.id));
            }
        }
        // The core picked another picture of the same video (a choice, Low data mode, a new
        // full-screen state, two stalls; DESIGN part 19): the decoder reads the new one from
        // the sound's second, as with a fresh link. The last frame and the glow stand in, the
        // sound does not wait, and nothing else moves.
        if let Some(track) = want.as_ref()
            && self.playback.switch == SwitchState::None
            && self
                .video
                .engine
                .as_ref()
                .is_some_and(|(id, _)| *id == track.id)
            && let Some(link) = video::picture_for(track)
            && super::video_engine::lines_of(&link) != self.video.engine_lines
        {
            let lines = super::video_engine::lines_of(&link);
            #[cfg(debug_assertions)]
            self.dump_line(format!(
                "quality {} -> {lines} at={:.3}",
                self.video.engine_lines,
                heard()
            ));
            self.video.engine_lines = lines;
            self.video.link_size =
                Some((link.width, link.height)).filter(|(w, h)| *w > 0 && *h > 0);
            let refresh = self.picture_refresh(track);
            let seek = SEEKS.load(Ordering::SeqCst);
            // A little ahead while it plays: its first frame comes about when its time does.
            let at = heard().max(0.) + if self.playback.playing { 0.5 } else { 0. };
            let key = super::video_engine::parts_key(&track.id, &link);
            let engine = Engine::start(link, refresh, at, seek, key);
            self.video.pending.clear();
            self.video.frames_shown = 0;
            *SEEKER.lock().unwrap_or_else(|e| e.into_inner()) = Some(engine.seeker());
            self.video.engine = Some((track.id.clone(), engine));
        }
        let Some((id, engine)) = &self.video.engine else {
            return;
        };
        let id = id.clone();
        // Play (or pause) while the picture has no network: it tries again at once.
        let playing = self.playback.playing;
        if playing != self.video.was_playing && self.video.offline.is_some() {
            super::video_engine::network_back();
        }
        self.video.was_playing = playing;
        let notes: Vec<Note> = engine.notes.try_iter().collect();
        let mut failed = None;
        for note in notes {
            match note {
                Note::Opened {
                    width,
                    height,
                    hardware,
                    first_frame,
                } => {
                    self.video.size = Some((width, height));
                    // The first frame is here: the sound may go on (the switch may blend).
                    video::set_picture_state(&id, true);
                    self.video.told_ready = Some(id.clone());
                    #[cfg(debug_assertions)]
                    self.dump_line(format!(
                        "opened {width}x{height} hardware={hardware} first_frame_ms={}",
                        first_frame.as_millis()
                    ));
                    let _ = (hardware, first_frame);
                }
                Note::Offline(waiting) => {
                    #[cfg(debug_assertions)]
                    self.dump_line(format!("offline {waiting}"));
                    self.video.offline = waiting.then(|| id.clone());
                }
                Note::Failed(failure) => {
                    failed = Some(match failure {
                        Failure::NoDecoder => {
                            "This PC cannot show this video. The sound plays.".to_string()
                        }
                        Failure::Refused(line) if !line.is_empty() => line,
                        Failure::Refused(_) => {
                            "The video's picture cannot be shown now; its sound plays on.".into()
                        }
                        Failure::Network => {
                            "No network: the video's picture cannot load. The sound plays.".into()
                        }
                    });
                }
            }
        }
        if let Some(line) = failed {
            #[cfg(debug_assertions)]
            self.dump_line(format!("failed {line}"));
            // No picture: the sound does not wait for it.
            video::set_picture_state(&id, true);
            self.video.told_ready = Some(id.clone());
            self.video.failure = Some((id, line));
            self.video.offline = None;
            self.video.engine = None;
            *SEEKER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// A fresh picture link for this video, from its source (on the reader's thread).
    #[cfg(windows)]
    fn picture_refresh(&self, track: &Track) -> super::video_engine::Refresh {
        let (host, track) = (self.plugins.clone(), track.clone());
        Arc::new(move |refused| {
            let (source, _) = video::video_of(&track).ok_or("This is not a music video.")?;
            let source = catalogue::source(&host, &source)
                .ok_or_else(|| "That music source is not on.".to_string())?;
            #[cfg(debug_assertions)]
            dump_static(&format!("renew refused={refused}"));
            video::fresh_picture(&*source, &track, refused).map_err(|e| e.to_string())
        })
    }

    /// The frame to show now (the newest whose time has come), and whether the window should
    /// draw again soon for the next one.
    fn video_frame(&mut self, window: &mut Window) -> (Option<Arc<RenderImage>>, bool) {
        for image in self.video.to_drop.drain(..) {
            let _ = window.drop_image(image);
        }
        #[cfg(windows)]
        {
            if self.video.engine.is_none() {
                return (self.video.shown.as_ref().map(|(i, _)| i.clone()), false);
            }
            let seek = SEEKS.load(Ordering::SeqCst);
            let now = heard();
            let mut chosen = None;
            // The video being switched to: the clock is still the other version's until the
            // blend ends; its first frame holds.
            let holding = self.playback.switch != SwitchState::None
                && self.video.engine.as_ref().is_some_and(|(id, _)| {
                    self.playback
                        .switch_other
                        .as_ref()
                        .is_some_and(|o| o.id == *id)
                });
            if holding {
                // The clock is still the other version's: no frame shows until it is this
                // video's (then the core's own place decides which frame; the cover stays).
                return (self.video.shown.as_ref().map(|(i, _)| i.clone()), true);
            }
            let Some((_, engine)) = &self.video.engine else {
                return (self.video.shown.as_ref().map(|(i, _)| i.clone()), false);
            };
            loop {
                while self.video.pending.len() < 3 {
                    match engine.frames.try_recv() {
                        Ok(frame) if frame.generation >= seek => {
                            self.video.pending.push_back(frame)
                        }
                        // A frame of an older place: never shown.
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                self.video.pending.retain(|f| f.generation >= seek);
                let before = self.video.pending.len();
                while self
                    .video
                    .pending
                    .front()
                    .is_some_and(|f| f.pts <= now + EARLY)
                {
                    chosen = self.video.pending.pop_front();
                }
                // All of them were late: there may be more behind them.
                if self.video.pending.is_empty() && before > 0 {
                    continue;
                }
                break;
            }
            // Paused: the frame of this place as soon as it is decoded, its time or not (the
            // paused clock stands still, and the first frame after a start or a seek lies a
            // little after it): a paused video holds its own frame, never the still.
            if chosen.is_none()
                && !self.playback.playing
                && self.video.shown.as_ref().is_none_or(|(_, g)| *g < seek)
            {
                chosen = self.video.pending.pop_front();
            }
            // Far behind the sound (a slow server, a late start): the decoder jumps to a little
            // ahead of it instead of showing every late frame; once in 4 s at most.
            if let Some(frame) = &chosen
                && self.playback.playing
                && frame.pts < now - CATCH_UP
                && self
                    .video
                    .caught_up
                    .is_none_or(|at| at.elapsed().as_secs_f64() > 4.)
            {
                let seek = SEEKS.fetch_add(1, Ordering::SeqCst) + 1;
                engine.seeker().seek(now + 0.4, seek);
                self.video.caught_up = Some(std::time::Instant::now());
                self.video.pending.clear();
                #[cfg(debug_assertions)]
                self.dump_line(format!(
                    "catch up from {:.3} to {:.3}",
                    frame.pts,
                    now + 0.4
                ));
            }
            if let Some(frame) = chosen.as_ref()
                && let Some(glow) = frame.glow.clone()
            {
                self.take_glow(glow);
            }
            // A stall (DESIGN part 19): the sound's clock went on, and the picture had no frame
            // for it (not while it opens, after a seek, or in a switch). Told once for one wait.
            if let Some(frame) = chosen.as_ref() {
                self.video.shown_at = Some((frame.pts, frame.generation));
            }
            let late = self.playback.playing
                && self.playback.switch == SwitchState::None
                && self.video.frames_shown > 0
                && self.video.pending.is_empty()
                && self
                    .video
                    .shown_at
                    .is_some_and(|(pts, generation)| generation == seek && now - pts > STALL_AFTER);
            if late && !self.video.stalling {
                self.video.stalling = true;
                needle_core::video_quality::stalled();
                #[cfg(debug_assertions)]
                self.dump_line(format!("stalled at={now:.3}"));
            } else if !late && chosen.is_some() {
                self.video.stalling = false;
            }
            if let Some(frame) = chosen {
                self.video.frames_shown += 1;
                #[cfg(debug_assertions)]
                self.dump_frame(&frame, now);
                if let Some((old, _)) = self.video.shown.replace((frame.image, frame.generation)) {
                    self.video.to_drop.push(old);
                }
            }
            let waiting_frame = self.video.shown.as_ref().is_none_or(|(_, g)| *g < seek);
            let shown = self.video.shown.as_ref().map(|(i, _)| i.clone());
            (shown, self.playback.playing || waiting_frame)
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            (None, false)
        }
    }

    /// The playing video's shape (width over height): its frames', else its link's, else 16:9.
    pub(super) fn video_aspect(&self) -> f32 {
        let (vw, vh) = self.video.size.or(self.video.link_size).unwrap_or((16, 9));
        vw as f32 / vh.max(1) as f32
    }

    /// The video's picture where the cover stands: letterboxed in `room_w` by `room_h` on the
    /// player's backdrop (never stretched), with the cover's round corners. Before the first
    /// frame, the video's wide picture; when the picture cannot show, the line under it.
    pub(super) fn video_stage(
        &mut self,
        room_w: f32,
        room_h: f32,
        radius: f32,
        // Settings › Appearance › Immersive cover: no card; a soft halo of the frame round it,
        // fading to nothing (the frame itself is never cut or faded).
        melt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let (frame, again) = self.video_frame(window);
        if again {
            window.request_animation_frame();
        }
        let track = self
            .playing_video()
            .cloned()
            .or_else(|| self.switch_into_video());
        let failure = track.as_ref().and_then(|t| {
            self.video
                .failure
                .as_ref()
                .filter(|(id, _)| *id == t.id)
                .map(|(_, line)| line.clone())
                // No network for long (DESIGN part 18, point 5): the frame stays, these words
                // under it, and the picture comes back by itself (once: when the sound waits
                // too, the line is under the song's name).
                .or_else(|| {
                    (self.video.offline.as_deref() == Some(t.id.as_str())
                        && !self.playback.waiting_for_network)
                        .then(|| NO_NETWORK.to_string())
                })
        });
        // The fade into the video begins with its first frame of the core's place (until then
        // the cover stays, for at most 2 s). From a still it began at the press; the first
        // frame then fades in over the still.
        if let Some(f) = self.video.fade.as_mut().filter(|f| f.into_video) {
            if f.still.is_some() {
                if frame.is_some() && f.live_at.is_none() {
                    f.live_at = Some(std::time::Instant::now());
                }
            } else if frame.is_none() && f.waited.elapsed().as_secs_f32() < 2. {
                f.started = std::time::Instant::now();
            }
        }
        let fade = self.fade_in(cx);
        if let Some(f) = self.video.fade.as_mut().filter(|f| f.into_video)
            && f.drawn.is_none()
            && (f.still.is_some() || frame.is_some())
        {
            f.drawn = Some(std::time::Instant::now());
        }
        if fade.is_some() {
            window.request_animation_frame();
        }
        let (vw, vh) = self.video.size.or(self.video.link_size).unwrap_or((16, 9));
        let aspect = vw as f32 / vh.max(1) as f32;
        let failure_room = failure.is_some();
        let room_h = if failure_room { room_h - 40. } else { room_h };
        // The whole frame in its own shape, as large as the room lets it be.
        let (w, h) = if room_w / room_h > aspect {
            (room_h * aspect, room_h)
        } else {
            (room_w, room_w / aspect)
        };
        // Test builds: the card's size and its room, for the check that it fills the room
        // (`e2e::NEEDLE_E2E_PLACES`).
        #[cfg(debug_assertions)]
        if !melt {
            super::e2e::note_card(w, h, room_w, room_h);
        }
        // What the core's Auto needs (DESIGN part 19): the drawn picture's shorter side in the
        // screen's pixels, full screen, and the measured speed; said when one of them changes.
        #[cfg(windows)]
        {
            let view = (
                (w.min(h) * window.scale_factor()).round() as u32,
                self.immersive,
                super::video_engine::measured_speed(),
            );
            let (lines, full, speed) = self.video.told_view;
            let speed_moved = (speed == 0 && view.2 > 0) || view.2.abs_diff(speed) * 4 > speed;
            if view.0 != lines || view.1 != full || speed_moved {
                self.video.told_view = view;
                needle_core::video_quality::set_view(view.0, view.1, view.2);
            }
        }
        #[cfg(all(debug_assertions, windows))]
        if let Some(f) = &fade {
            self.dump_line(format!(
                "fade into the video at {:.2}: the cover {} under it, the still {}, the first frame {} at {:.2}",
                f.t,
                if f.cover.is_some() { "shown" } else { "none" },
                if f.still.is_some() { "shown" } else { "none" },
                if frame.is_some() { "shown" } else { "not yet" },
                f.live
            ));
        }
        let still = fade
            .as_ref()
            .and_then(|f| Some((f.still.clone()?, super::motion::ease_out(f.t))));
        let strength = fade
            .as_ref()
            .map_or(1., |f| super::motion::ease_out(f.live));
        // In the fade the cover before (or the still) stays until the first frame comes; with
        // no fade, the video's wide picture while the first frame comes.
        let waiting = (frame.is_none()
            && !fade
                .as_ref()
                .is_some_and(|f| f.cover.is_some() || f.still.is_some()))
        .then(|| {
            track
                .as_ref()
                .and_then(picture_link)
                .and_then(|link| super::catalogue_ui::cover_path(&link))
        })
        .flatten();
        let radius = if melt { 0. } else { radius };
        // What the stage shows, `w` by `h` from its top left (made again for each copy when it
        // melts at its foot).
        let layers = move |w: f32, h: f32| -> Vec<AnyElement> {
            let place = |el: Img| {
                el.absolute()
                    .top_0()
                    .left_0()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(radius))
            };
            // The Video look never draws the song's cover: the still, then the frame.
            let mut out = vec![];
            if let Some((path, t)) = still.clone() {
                out.push(
                    place(img(PathBuf::from(path)).object_fit(ObjectFit::Contain))
                        .opacity(t)
                        .into_any_element(),
                );
            }
            if let Some(image) = frame.clone() {
                out.push(
                    place(img(ImageSource::Render(image)).object_fit(ObjectFit::Fill))
                        .opacity(strength)
                        .into_any_element(),
                );
            } else if let Some(path) = waiting.clone() {
                out.push(
                    place(img(PathBuf::from(path)).object_fit(ObjectFit::Contain))
                        .into_any_element(),
                );
            }
            out
        };
        let stage = div()
            .id("video-picture")
            .w(px(w))
            .h(px(h))
            .flex_shrink_0()
            .relative();
        let stage = if melt {
            // Settings › Appearance › Immersive cover: no card; the frame melts at its foot
            // into the plain backdrop (nested copies, each a little shorter and stronger: GPUI
            // has no masks). No halo round it (copies of a sharp picture made rays).
            const COPIES: usize = 40;
            let foot = h * 0.22;
            let mut shown = 0f32;
            let mut stage = stage;
            for k in 0..COPIES {
                let t = (k + 1) as f32 / COPIES as f32;
                let target = t * t * (3. - 2. * t);
                let alpha = if shown >= 1. {
                    0.
                } else {
                    1. - (1. - target) / (1. - shown)
                };
                shown = target;
                let lift = foot * k as f32 / COPIES as f32;
                stage = stage.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(w))
                        .h(px(h - lift))
                        .overflow_hidden()
                        .opacity(alpha.clamp(0., 1.))
                        .children(layers(w, h)),
                );
            }
            stage
        } else {
            stage
                .rounded(px(radius))
                .overflow_hidden()
                // The cover's plain tile, not black: never a black flash.
                .bg(p.raised)
                .shadow(vec![BoxShadow {
                    color: gpui::black().opacity(if p.dark { 0.55 } else { 0.18 }),
                    offset: point(px(0.), px(18.)),
                    blur_radius: px(48.),
                    spread_radius: px(-6.),
                }])
                .children(layers(w, h))
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(stage)
            .children(failure.map(|line| div().text_size(px(13.)).text_color(p.ink_2).child(line)))
            .into_any_element()
    }

    /// The More row "Video quality": its value while a video's picture shows and the video offers
    /// more than one picture (DESIGN part 19; none where a video plays as its sound).
    pub(super) fn quality_value(&self) -> Option<String> {
        use needle_core::video_quality as quality;
        if !offered() || !self.video_look() {
            return None;
        }
        let track = self.playing_video()?;
        if quality::heights(track).len() < 2 {
            return None;
        }
        let playing = quality::playing_height(track);
        Some(match quality::choice() {
            quality::AUTO if playing > 0 && quality::low_data_limits(track) => {
                format!("Auto · {playing}p · Low data")
            }
            quality::AUTO if playing > 0 => format!("Auto · {playing}p"),
            quality::AUTO => "Auto".into(),
            // A height the video lacks plays the nearest below it: what plays is said.
            chosen => format!("{}p", if playing > 0 { playing } else { chosen }),
        })
    }

    /// The choices of "Video quality": Auto, then each height the video offers (the chosen one
    /// marked), and after a divider the switch "Low data mode" (it keeps the list open).
    pub(super) fn quality_entries(&self, track: &Track) -> Vec<super::menus::Entry> {
        use super::menus::Entry;
        use needle_core::video_quality as quality;
        let heights = quality::heights(track);
        let choice = quality::choice();
        // A chosen height the video lacks: the one that plays for it is marked.
        let marked = if choice == quality::AUTO || heights.contains(&choice) {
            choice
        } else {
            quality::playing_height(track)
        };
        let choose = |height: u32, label: String| {
            Entry::item(
                if marked == height { "check" } else { "blank" },
                label,
                None,
                move |this: &mut AppView, _, _| {
                    if let Err(error) = quality::set_choice(&this.library, height) {
                        this.fail(error.to_string());
                    }
                },
            )
        };
        let mut entries = vec![choose(quality::AUTO, "Auto".into())];
        entries.extend(heights.iter().map(|&h| choose(h, format!("{h}p"))));
        // "Low data mode" lives in Settings › Playback only (the owner, 2026-11-23).
        entries
    }

    /// The video a switch goes to (from the press until its blend ends), when its picture
    /// shows here.
    pub(super) fn switch_into_video(&self) -> Option<Track> {
        if self.playback.switch == SwitchState::None {
            return None;
        }
        self.playback
            .switch_other
            .clone()
            .filter(video::shows_picture)
    }

    /// Each poll: the press's state, the other version got ready once while the player or
    /// Details shows the playing item, and the picture's fade when a switch's blend starts.
    fn follow_switch(&mut self) {
        let switching = self.playback.switch != SwitchState::None;
        let current = self.playback.current.as_ref().map(|c| {
            (
                c.track.id.clone(),
                video::is_video(&c.track),
                c.track.artwork.clone(),
            )
        });
        let was_pressed = self.video.pressed.is_some();
        let press_faded = self.video.pressed.as_ref().is_some_and(|p| p.faded);
        // The press ends with the core's switch (done, turned round, or failed: then the side
        // shown is the version that plays), or after 2 s if the core changed it at once (paused).
        if let Some(pressed) = self.video.pressed.as_mut() {
            if switching {
                pressed.seen = true;
            } else if pressed.seen
                || current.as_ref().is_some_and(|c| c.1 == pressed.to_video)
                || pressed.at.elapsed().as_secs_f32() > 2.
            {
                self.video.pressed = None;
            }
        }
        // The blend starts when the core's playing item becomes the other version.
        let last = self.video.last.clone();
        if let (Some((before, was_video, cover)), Some((now, is_video, _))) =
            (last.as_ref(), current.as_ref())
            && before != now
            && (switching || was_pressed)
            && *was_video != *is_video
            // The press began it already (to the still, or the last frame to the song).
            && !press_faded
        {
            if let Some(old) = self.end_fade() {
                self.video.to_drop.push(old);
            }
            self.video.fade = Some(Fade {
                into_video: *is_video,
                started: std::time::Instant::now(),
                waited: std::time::Instant::now(),
                cover: cover.clone(),
                #[cfg(windows)]
                frame: if *is_video {
                    None
                } else {
                    self.video.shown.as_ref().map(|(i, _)| i.clone())
                },
                #[cfg(not(windows))]
                frame: None,
                glow: if *is_video {
                    None
                } else {
                    self.video.glow.clone()
                },
                still: None,
                target: None,
                live_at: None,
                drawn: None,
            });
            #[cfg(all(debug_assertions, windows))]
            self.dump_line(format!(
                "fade {} begins",
                if *is_video {
                    "into the video"
                } else {
                    "into the song"
                }
            ));
        }
        self.video.last = current.clone();
        // The other version's cover is measured while the switch gets ready, so at the blend
        // its colour is known (the same cover: the same colour; never a frame without one).
        if let Some(other) = self.playback.switch_other.clone() {
            let path = if has_song(&other) {
                song_cover(&other)
            } else {
                other.artwork.clone().or_else(|| {
                    picture_link(&other).and_then(|l| super::catalogue_ui::cover_path(&l))
                })
            };
            if let Some(path) = path {
                let _ = self.look(&path);
            }
        }
        // A fade nobody drew (another look): it ends anyway. A still stays until the first
        // frame is in, while its video is on its way or plays and shows.
        let goes_on = |f: &Fade| {
            let Some(target) = f.target.as_deref() else {
                return false;
            };
            let on_way = self.video.pressed.is_some()
                || self.switch_into_video().is_some_and(|t| t.id == target)
                || self.playing_video().is_some_and(|t| t.id == target);
            on_way
                && (self.big || self.immersive)
                && self.video_look()
                && f.live_at.is_none_or(|at| at.elapsed().as_secs_f32() < 1.)
        };
        if self
            .video
            .fade
            .as_ref()
            .is_some_and(|f| f.started.elapsed().as_secs_f32() > 1. && !goes_on(f))
            && let Some(frame) = self.end_fade()
        {
            self.video.to_drop.push(frame);
        }
        // Ready before the press: the playing item's other link, once for each item, while the
        // big player or Details shows it.
        let details = self.settings.show_inspector
            && self.panel == super::Panel::Details
            && self
                .details_track()
                .is_none_or(|f| current.as_ref().is_some_and(|(id, _, _)| *id == f.id));
        self.ready_still();
        if offered()
            && (self.big || details)
            // Really playing (the core gets nothing ready while an item still connects).
            && self.playback.playing
            && !self.playback.loading
            && self.playback.position > 1.
            && let Some(item) = self.playback.current.as_ref()
            && self.video.readied.as_deref() != Some(item.track.id.as_str())
            && video::other_version(&item.track).is_some()
        {
            self.video.readied = Some(item.track.id.clone());
            self.player.send(Command::ReadyOther);
            #[cfg(all(debug_assertions, windows))]
            self.dump_line(format!("ready the other version of {}", item.track.id));
        }
    }

    /// While the big player shows an item with a pair (DESIGN part 17), before any press: the
    /// other version's still is loaded (a copy on disk, by the covers' own loader), and for a
    /// video, its picture's first part (header and index) is read ahead: one request for each
    /// playing item, never a frame decoded. Nothing while the big player is not in view.
    fn ready_still(&mut self) {
        if old_switch() || !offered() || !(self.big || self.immersive) || self.playback.loading {
            return;
        }
        let Some(item) = self.playback.current.as_ref().map(|c| (*c.track).clone()) else {
            return;
        };
        if self
            .video
            .still
            .as_ref()
            .is_none_or(|(id, _)| *id != item.id)
        {
            self.video.still = video::other_version(&item).map(|_| (item.id.clone(), None));
        }
        if let Some((_, path)) = self.video.still.as_mut()
            && path.is_none()
            && let Some(link) = video::other_still(&item)
        {
            *path = super::catalogue_ui::cover_path(&link);
        }
        #[cfg(windows)]
        if self.video.prepared.as_deref() != Some(item.id.as_str())
            && self.playback.playing
            && self.playback.switch == SwitchState::None
            && let Some(other) = video::other_version(&item).filter(video::shows_picture)
            && let Some(link) = video::picture_for(&other)
        {
            self.video.prepared = Some(item.id.clone());
            let refresh = self.picture_refresh(&other);
            let key = super::video_engine::parts_key(&other.id, &link);
            super::video_engine::prepare(link, refresh, key);
            #[cfg(debug_assertions)]
            self.dump_line(format!("read ahead the first part of {}", other.id));
        }
    }

    /// A press on Song | Video (or the menu's row): the side moves at once; a press while a
    /// switch is on its way turns it round.
    pub(super) fn press_switch(&mut self, to_video: bool) {
        // Test builds: the last plugin calls at each press, in the log and the video dump.
        #[cfg(debug_assertions)]
        {
            let facts = needle_core::plugin_calls::facts_text();
            needle_core::logfile::info(format!(
                "Switch pressed; the last plugin calls: {}",
                facts.trim_end().replace('\n', " | ")
            ));
            #[cfg(windows)]
            self.dump_line(format!("plugin calls at the switch:\n{}", facts.trim_end()));
        }
        let shown = self.switch_side();
        if self.video.pressed.is_some() || self.playback.switch != SwitchState::None {
            // Turned round: back to the other side.
            let faded = self.press_fade(!shown);
            self.video.pressed = Some(Pressed {
                to_video: !shown,
                at: std::time::Instant::now(),
                seen: self.playback.switch != SwitchState::None,
                faded,
            });
            self.player.send(Command::SwitchVersion);
            return;
        }
        if to_video == shown {
            return;
        }
        let faded = self.press_fade(to_video);
        self.video.pressed = Some(Pressed {
            to_video,
            at: std::time::Instant::now(),
            seen: false,
            faded,
        });
        self.player.send(Command::SwitchVersion);
    }

    /// The picture's fade at the press itself (DESIGN part 17): into a video, the cover fades
    /// to the video's still (loaded before the press; without it the fade waits for the first
    /// frame, at the blend); into the song, the video's last frame fades to the song's cover.
    /// Returns whether it began.
    fn press_fade(&mut self, to_video: bool) -> bool {
        if old_switch() {
            return false;
        }
        if let Some(old) = self.end_fade() {
            self.video.to_drop.push(old);
        }
        let Some(current) = self.playback.current.as_ref().map(|c| (*c.track).clone()) else {
            return false;
        };
        let now = std::time::Instant::now();
        if to_video {
            let target = self
                .playback
                .switch_other
                .clone()
                .filter(|_| self.playback.switch != SwitchState::None)
                .or_else(|| video::other_version(&current))
                .filter(video::shows_picture);
            let still = self
                .video
                .still
                .as_ref()
                .filter(|(id, _)| *id == current.id)
                .and_then(|(_, path)| path.clone());
            let (Some(target), Some(still)) = (target, still) else {
                return false;
            };
            // The stage's shape from the press: the picture link's size when it is known.
            self.video.link_size = video::picture_for(&target)
                .map(|l| (l.width, l.height))
                .filter(|(w, h)| *w > 0 && *h > 0);
            self.video.fade = Some(Fade {
                into_video: true,
                started: now,
                waited: now,
                cover: current.artwork.clone(),
                frame: None,
                glow: None,
                still: Some(still),
                target: Some(target.id),
                live_at: None,
                drawn: None,
            });
        } else {
            if !video::shows_picture(&current) {
                return false;
            }
            self.video.fade = Some(Fade {
                into_video: false,
                started: now,
                waited: now,
                cover: None,
                #[cfg(windows)]
                frame: self.video.shown.as_ref().map(|(i, _)| i.clone()),
                #[cfg(not(windows))]
                frame: None,
                glow: self.video.glow.clone(),
                still: None,
                target: None,
                live_at: None,
                drawn: None,
            });
        }
        #[cfg(all(debug_assertions, windows))]
        self.dump_line(format!(
            "fade {} begins at the press",
            if to_video {
                "into the video's still"
            } else {
                "into the song"
            }
        ));
        true
    }

    /// Whether Song | Video shows "Video" lit (for the test run).
    #[cfg(debug_assertions)]
    pub(super) fn switch_lit(&self) -> bool {
        self.switch_side()
    }

    /// The side Song | Video shows lit: the pressed one, else the version that plays.
    fn switch_side(&self) -> bool {
        match &self.video.pressed {
            Some(p) => p.to_video,
            None => self
                .playback
                .current
                .as_ref()
                .is_some_and(|c| video::is_video(&c.track)),
        }
    }

    /// The "Video" chip (PORT-1123 P8; it replaced the two-part Song | Video switch): shown when
    /// the playing item's source knows its other version. One small capsule with the video icon
    /// and the word: the app's small glass while the song plays, filled with the accent while
    /// the video shows (the fill blends in 150 ms). One press changes between them, as the
    /// switch did. While the other version gets ready, a small quiet mark breathes in it. It
    /// fades in when it comes (GPUI scales no box, so no scale from 0.95; a press dims it). What
    /// is given is the place a press takes: 44 high, the chip drawn at its foot, so the caller
    /// lays it out at the switch's old height (34) and the chip's left edge on the title's.
    pub(super) fn version_switch(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !offered() {
            return None;
        }
        // The item playing; for a moment with none, the last one (the chip does not blink).
        let track = match self.playback.current.as_ref() {
            Some(c) => &c.track,
            None => {
                &self
                    .last_item
                    .as_ref()
                    .filter(|(_, at)| at.elapsed() < std::time::Duration::from_millis(1500))?
                    .0
                    .track
            }
        };
        if video::other_version(track).is_none() && self.playback.switch == SwitchState::None {
            return None;
        }
        let p = pal(cx);
        let lit = self.switch_side();
        let busy = self.video.pressed.is_some() && self.playback.switch != SwitchState::Blending;
        // A change of side since the last frame: the fill blends (counted, for its motion).
        let serial = match self.video.slide.get() {
            Some((side, serial)) if side == lit => serial,
            Some((_, serial)) => serial + 1,
            None => 0,
        };
        self.video.slide.set(Some((lit, serial)));
        const HIGH: f32 = 28.;
        let ink = if lit {
            p.accent_ink
        } else {
            p.ink.opacity(0.85)
        };
        // The accent over the glass: in when the video shows, out when the song does.
        let fill = div().absolute().inset_0().rounded_full().bg(p.accent);
        let fill = if serial == 0 {
            fill.opacity(if lit { 1. } else { 0. }).into_any_element()
        } else {
            super::motion::animate(fill, (id, serial as usize), 150, cx, move |el, t| {
                el.opacity(if lit { t } else { 1. - t })
            })
        };
        let chip = super::big_card::big_glass(div(), HIGH / 2., cx)
            .relative()
            .h(px(HIGH))
            .px(px(11.))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(fill)
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(super::widgets::glyph("video").size(px(14.)).text_color(ink))
                    .child("Video")
                    // Getting ready: a small mark that breathes (still with Reduce motion).
                    .when(busy, |el| {
                        el.child(super::motion::slow_repeat(
                            div().size(px(5.)).rounded_full().bg(ink),
                            900,
                            1.,
                            cx,
                            |el, t| el.opacity(0.35 + 0.65 * t),
                        ))
                    }),
            );
        let tip = if lit {
            "Show the song"
        } else {
            "Show the video"
        };
        // It comes in with a short fade (once for each item).
        let chip = super::motion::animate(
            chip,
            SharedString::from(format!("{id}-in-{}", track.id)),
            150,
            cx,
            |el, t| el.opacity(t),
        );
        Some(
            div()
                .id(id)
                .min_w(px(44.))
                .h(px(44.))
                .pt(px(44. - HIGH))
                .flex()
                .cursor_pointer()
                .active(|s| s.opacity(0.85))
                .child(chip)
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.press_switch(!lit);
                    cx.notify();
                })),
        )
    }

    /// Into a video: the cover under the picture while its first frame fades in (0 to 1), and
    /// whether the fade is on its way.
    fn fade_in(&mut self, cx: &App) -> Option<FadeIn> {
        let ms = fade_ms(cx);
        let fade = self.video.fade.as_ref().filter(|f| f.into_video)?;
        let t = fade.at(ms);
        let live = match (&fade.still, fade.live_at) {
            // From a still: the first frame fades in over it, from when it came.
            (Some(_), Some(at)) => (at.elapsed().as_secs_f32() * 1000. / ms).clamp(0., 1.),
            (Some(_), None) => 0.,
            (None, _) => t,
        };
        if t >= 1. && live >= 1. {
            self.video.fade = None;
            return None;
        }
        Some(FadeIn {
            cover: fade.cover.clone(),
            still: fade.still.clone(),
            t,
            live,
        })
    }

    /// Into the song: the video's last frame over the cover while it fades out (`w` by `h`, the
    /// cover's place; `radius` its corners), for the cover look and the immersive cover.
    pub(super) fn fade_out_frame(
        &mut self,
        w: f32,
        h: f32,
        radius: f32,
        window: &mut Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let ms = fade_ms(cx);
        let fade = self.video.fade.as_ref().filter(|f| !f.into_video)?;
        let t = fade.at(ms);
        if t >= 1. {
            if let Some(frame) = self.end_fade() {
                self.video.to_drop.push(frame);
            }
            return None;
        }
        let frame = fade.frame.clone()?;
        if let Some(f) = self.video.fade.as_mut() {
            f.drawn.get_or_insert_with(std::time::Instant::now);
        }
        // Pictures the window no longer shows (not the one fading out).
        for image in std::mem::take(&mut self.video.to_drop) {
            if !Arc::ptr_eq(&image, &frame) {
                let _ = window.drop_image(image);
            }
        }
        window.request_animation_frame();
        #[cfg(all(debug_assertions, windows))]
        self.dump_line(format!(
            "fade into the song at {t:.2}: the last frame at {:.2}, the cover under it",
            1. - t
        ));
        Some(
            img(ImageSource::Render(frame))
                .absolute()
                .top_0()
                .left_0()
                .w(px(w))
                .h(px(h))
                .rounded(px(radius))
                .object_fit(ObjectFit::Cover)
                .opacity(1. - super::motion::ease_out(t))
                .into_any_element(),
        )
    }

    /// The fade ends: its kept glow goes; its kept frame is given back (for the caller to drop).
    fn end_fade(&mut self) -> Option<Arc<RenderImage>> {
        let fade = self.video.fade.take()?;
        if let Some(glow) = fade.glow {
            let shown = [&self.video.glow, &self.video.glow_prev]
                .iter()
                .any(|g| g.as_ref().is_some_and(|g| Arc::ptr_eq(g, &glow)));
            if !shown {
                self.video.to_drop.push(glow);
            }
        }
        fade.frame
    }

    /// Settings › Appearance › Video glow.
    pub(super) fn set_video_glow(&mut self, on: bool) {
        self.video.glow_on = on;
        let _ = self.library.set_json(GLOW_KEY, &on);
        #[cfg(windows)]
        super::video_engine::GLOW.store(on, Ordering::Relaxed);
    }

    /// A frame's small glow picture: the newest, blending over the one before. With Reduce
    /// motion one for each item (no moving glow).
    #[cfg(windows)]
    fn take_glow(&mut self, glow: Arc<RenderImage>) {
        let item = self.playback.current.as_ref().map(|c| c.track.id.clone());
        if !self.motion_allowed() && self.video.glow.is_some() && self.video.glow_item == item {
            return;
        }
        #[cfg(debug_assertions)]
        if let Some(bytes) = glow.as_bytes(0) {
            let n = (bytes.len() / 4).max(1) as u64;
            let mut sum = [0u64; 3];
            for p in bytes.as_chunks::<4>().0 {
                sum[0] += p[0] as u64;
                sum[1] += p[1] as u64;
                sum[2] += p[2] as u64;
            }
            self.dump_line(format!(
                "glow picture: average r={} g={} b={}",
                sum[2] / n,
                sum[1] / n,
                sum[0] / n
            ));
        }
        if let Some(old) = self.video.glow_prev.take() {
            let kept = self
                .video
                .fade
                .as_ref()
                .and_then(|f| f.glow.as_ref())
                .is_some_and(|g| Arc::ptr_eq(g, &old));
            if !kept {
                self.video.to_drop.push(old);
            }
        }
        self.video.glow_prev = self.video.glow.replace(glow);
        self.video.glow_at = Some(std::time::Instant::now());
        self.video.glow_item = item;
    }

    /// The video glow in the big player or full screen (`w` by `h`, the backdrop's place, at
    /// `opacity`): the video far out of focus and zoomed, the newest picture blending over the
    /// last; while a switch fades, it fades with the picture. `None`: the cover's backdrop as
    /// with the switch off (a song, the glow off, the picture waiting or failed). Returns
    /// whether it covers the cover's backdrop wholly.
    pub(super) fn video_glow_layer(
        &mut self,
        w: f32,
        h: f32,
        opacity: f32,
        window: &mut Window,
        cx: &App,
    ) -> Option<(AnyElement, bool)> {
        if !self.video.glow_on || !offered() {
            return None;
        }
        let ms = fade_ms(cx);
        // Into the song: the last glow gives way to the cover's backdrop.
        if let Some(fade) = self.video.fade.as_ref().filter(|f| !f.into_video)
            && let Some(glow) = fade.glow.clone()
        {
            let t = fade.at(ms);
            if t < 1. {
                window.request_animation_frame();
                let layer = glow_image(glow, w, h, opacity * (1. - super::motion::ease_out(t)));
                return Some((layer, false));
            }
            return None;
        }
        if !self.video_look() {
            return None;
        }
        let current = self.video.glow.clone()?;
        // Into the video: the glow comes with the picture's fade.
        let strength = self
            .video
            .fade
            .as_ref()
            .filter(|f| f.into_video)
            .map_or(1., |f| super::motion::ease_out(f.at(ms)));
        let blend = self.video.glow_at.map_or(1., |at| {
            (at.elapsed().as_secs_f32() * 1000. / GLOW_BLEND_MS).min(1.)
        });
        if blend < 1. || strength < 1. {
            window.request_animation_frame();
        }
        #[cfg(all(debug_assertions, windows))]
        self.dump_line(format!(
            "backdrop: the video glow at {:.2} (blend {blend:.2})",
            strength
        ));
        let has_prev = self.video.glow_prev.is_some() && blend < 1.;
        let (prev_a, cur_a) = glow_crossfade_alphas(opacity * strength, blend, has_prev);
        let layer = div()
            .absolute()
            .inset_0()
            .children(
                self.video
                    .glow_prev
                    .clone()
                    .filter(|_| prev_a > 0.)
                    .map(|prev| glow_image(prev, w, h, prev_a)),
            )
            .child(glow_image(current, w, h, cur_a))
            .into_any_element();
        Some((layer, strength >= 1. && blend >= 1.))
    }

    /// The "…" menu's row for the switch, when there is another version.
    pub(super) fn version_entry(&self) -> Option<super::menus::Entry> {
        if !offered() {
            return None;
        }
        let track = &self.playback.current.as_ref()?.track;
        let other = video::other_version(track)?;
        let to_video = video::is_video(&other);
        Some(super::menus::Entry::item(
            if to_video { "video" } else { "songs" },
            if to_video {
                "Switch to the video"
            } else {
                "Switch to the song"
            },
            None,
            move |this, _, cx| {
                this.press_switch(to_video);
                cx.notify();
            },
        ))
    }

    /// Play a source's videos from `start` (their sound in Needle's engine, their picture here).
    pub(super) fn play_videos(&mut self, videos: &[CatalogueVideo], start: usize, reason: &str) {
        remember_pictures(videos);
        // From an album page: the album's cover is these videos' small cover.
        if let Some(cover) = self.open_album_cover() {
            played_from_album(videos.iter().map(|v| catalogue::video_track(v).id), &cover);
        }
        let items: Vec<QueueItem> = videos
            .iter()
            .map(|v| {
                let mut track = catalogue::video_track(v);
                track.artwork = small_cover(&track);
                QueueItem {
                    track: track.into(),
                    reason: reason.to_string(),
                }
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let start = start.min(items.len() - 1);
        self.player.send(Command::PlayAt(items, start));
    }
}

/// Opacities `(prev, current)` for crossfading two stacked glow layers over a backdrop while
/// keeping their combined opacity constant at `opacity` across every `blend` in 0..=1.
fn glow_crossfade_alphas(opacity: f32, blend: f32, has_prev: bool) -> (f32, f32) {
    let a = opacity.clamp(0., 1.);
    let blend = blend.clamp(0., 1.);
    if !has_prev || blend >= 1. {
        return (0., a);
    }
    let cur_a = (a * blend).max(0.001).min(a);
    let prev_a = if cur_a < 1. {
        ((a - cur_a) / (1. - cur_a)).clamp(0., 1.)
    } else {
        0.
    };
    (prev_a, cur_a)
}

/// A glow picture drawn large: zoomed and centred over the backdrop's place, smoothly scaled
/// up by the drawing (which makes it soft).
fn glow_image(image: Arc<RenderImage>, w: f32, h: f32, opacity: f32) -> AnyElement {
    let (gw, gh) = (w * GLOW_ZOOM, h * GLOW_ZOOM);
    img(ImageSource::Render(image))
        .absolute()
        .left(px(-(gw - w) / 2.))
        .top(px(-(gh - h) / 2.))
        .w(px(gw))
        .h(px(gh))
        .object_fit(ObjectFit::Cover)
        .opacity(opacity)
        .into_any_element()
}

/// The small "Video" sign beside a video's name (the queue, Details).
pub fn video_sign(cx: &App) -> Div {
    let p = pal(cx);
    div()
        .flex_shrink_0()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .border_color(p.line)
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.ink_2)
        .child("Video")
}

// ---- The test dump (debug builds only) ------------------------------------------------------

/// `NEEDLE_VIDEO_DUMP=<file>`: a line for each frame shown (its own number, read from the
/// test video's blocks, against the clock), the start, the first frame, and each renewal.
#[cfg(all(debug_assertions, windows))]
struct Dump {
    file: std::fs::File,
    began: std::time::Instant,
}

#[cfg(all(debug_assertions, windows))]
static DUMP_PATH: LazyLock<Option<String>> = LazyLock::new(|| {
    std::env::var("NEEDLE_VIDEO_DUMP")
        .ok()
        .filter(|p| !p.is_empty())
});

#[cfg(all(debug_assertions, windows))]
fn dump_static(line: &str) {
    use std::io::Write;
    if let Some(path) = DUMP_PATH.as_ref()
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(all(debug_assertions, windows))]
impl AppView {
    fn dump_line(&mut self, line: String) {
        use std::io::Write;
        let Some(path) = DUMP_PATH.as_ref() else {
            return;
        };
        if self.video.dump.is_none()
            && let Ok(file) = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(path)
        {
            self.video.dump = Some(Dump {
                file,
                began: std::time::Instant::now(),
            });
        }
        if let Some(dump) = self.video.dump.as_mut() {
            let ms = dump.began.elapsed().as_millis();
            let _ = writeln!(dump.file, "t={ms} {line}");
        }
    }

    /// The colour the app takes from the playing cover, for the test dump: each frame while a
    /// switch is on its way (and 2 s after), else when it changes.
    pub(super) fn dump_colour(&mut self, tint: Option<Hsla>) {
        if DUMP_PATH.is_none() {
            return;
        }
        let item = self
            .playback
            .current
            .as_ref()
            .map(|c| c.track.title.clone())
            .unwrap_or_default();
        let colour = tint.map_or("none".to_string(), |c| {
            format!("h={:.3} s={:.3} l={:.3}", c.h, c.s, c.l)
        });
        let line = format!(
            "colour {colour} item=\"{item}\" switch={}",
            self.playback.switch.name()
        );
        let busy = self.playback.switch != SwitchState::None
            || self.video.pressed.is_some()
            || self
                .video
                .fade
                .as_ref()
                .is_some_and(|f| f.started.elapsed().as_secs_f32() < 2.);
        if busy || self.video.last_colour.as_deref() != Some(line.as_str()) {
            self.video.last_colour = Some(line.clone());
            self.dump_line(line);
        }
    }

    fn dump_frame(&mut self, frame: &super::video_engine::Frame, heard: f64) {
        if DUMP_PATH.is_none() {
            return;
        }
        let number = frame
            .image
            .as_bytes(0)
            .map(|bgra| drawn_number(bgra, frame.width as usize * 4));
        let clock = *CLOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.dump_line(format!(
            "frame pts={:.3} heard={heard:.3} number={} gen={} rate={} playing={} waiting={}",
            frame.pts,
            number.map_or(-1, |n| n as i64),
            frame.generation,
            clock.rate,
            clock.playing,
            clock.waiting
        ));
    }
}

/// The test video's own number: 11 blocks across the top, bit 0 at the left.
#[cfg(all(debug_assertions, windows))]
fn drawn_number(bgra: &[u8], stride: usize) -> u32 {
    (0..11)
        .filter(|b| {
            let (x, y) = (16 + b * 72 + 32, 48usize);
            bgra.get(y * stride + x * 4..y * stride + x * 4 + 3)
                .is_some_and(|p| (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3 > 128)
        })
        .fold(0, |n, b| n | (1 << b))
}

#[cfg(test)]
mod tests {
    use super::glow_crossfade_alphas;

    #[test]
    fn glow_crossfade_keeps_combined_opacity_constant() {
        for &target in &[0.55f32, 0.85, 1.0] {
            for step in 0..=20 {
                let blend = step as f32 / 20.;
                let (prev_a, cur_a) = glow_crossfade_alphas(target, blend, true);
                let combined = cur_a + prev_a * (1. - cur_a);
                assert!(
                    (combined - target).abs() < 1e-4,
                    "target={target} blend={blend} prev={prev_a} cur={cur_a} combined={combined}"
                );
            }
            assert_eq!(glow_crossfade_alphas(target, 0.3, false), (0., target));
            assert_eq!(glow_crossfade_alphas(target, 1.0, true), (0., target));
        }
    }
}
