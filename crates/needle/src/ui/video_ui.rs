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
    audio::{Command, Player, QueueItem},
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

/// Each video's wide picture link, by its source and id, as the source gave it: a video built
/// by the switch from its song carries none.
static PICTURES: LazyLock<Mutex<std::collections::HashMap<(String, String), String>>> =
    LazyLock::new(Default::default);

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
    clock.at(video::host_now_ns()) - clock.output_latency
}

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
    /// The test dump (debug builds, `NEEDLE_VIDEO_DUMP`).
    #[cfg(all(debug_assertions, windows))]
    dump: Option<Dump>,
    /// Frames shown since the picture started (for the test run).
    pub frames_shown: u64,
    /// When the picture last jumped ahead to catch up with the sound.
    #[cfg(windows)]
    caught_up: Option<std::time::Instant>,
}

// For the test run (debug builds).
#[cfg_attr(not(debug_assertions), allow(dead_code))]
impl VideoState {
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
            .map(|c| &c.track)
            .filter(|t| video::shows_picture(t))
    }

    /// Whether the big player shows the Video look now.
    pub(super) fn video_look(&self) -> bool {
        self.playing_video()
            .is_some_and(|t| self.video.opted_out.as_deref() != Some(t.id.as_str()))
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
        if let Some(item) = self.playback.current.as_mut()
            && item.track.artwork.is_none()
            && video::is_video(&item.track)
            && let Some(link) = picture_link(&item.track)
        {
            item.track.artwork = super::catalogue_ui::cover_path(&link);
        }
        #[cfg(windows)]
        self.follow_engine();
    }

    #[cfg(windows)]
    fn follow_engine(&mut self) {
        use super::video_engine::{Engine, Failure, Note};
        let shows = (self.big || self.immersive) && self.video_look();
        let track = self.playing_video().cloned();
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
            }
            if let Some(track) = want
                && let Some(link) = video::picture_for(&track)
            {
                let refresh = self.picture_refresh(&track);
                let seek = SEEKS.load(Ordering::SeqCst);
                let at = heard().max(0.);
                let engine = Engine::start(link, refresh, at, seek, track.id.clone());
                self.video.frames_shown = 0;
                *SEEKER.lock().unwrap_or_else(|e| e.into_inner()) = Some(engine.seeker());
                self.video.engine = Some((track.id.clone(), engine));
                #[cfg(debug_assertions)]
                self.dump_line(format!("start id={} at={at:.3}", track.id));
            }
        }
        let Some((id, engine)) = &self.video.engine else {
            return;
        };
        let id = id.clone();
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
                    #[cfg(debug_assertions)]
                    self.dump_line(format!(
                        "opened {width}x{height} hardware={hardware} first_frame_ms={}",
                        first_frame.as_millis()
                    ));
                    let _ = (hardware, first_frame);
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
            self.video.failure = Some((id, line));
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
            let Some((_, engine)) = &self.video.engine else {
                return (self.video.shown.as_ref().map(|(i, _)| i.clone()), false);
            };
            let seek = SEEKS.load(Ordering::SeqCst);
            let now = heard();
            let mut chosen = None;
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

    /// The video's picture where the cover stands: letterboxed in `room_w` by `room_h` on the
    /// player's backdrop (never stretched), with the cover's round corners. Before the first
    /// frame, the video's wide picture; when the picture cannot show, the line under it.
    pub(super) fn video_stage(
        &mut self,
        room_w: f32,
        room_h: f32,
        radius: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let (frame, again) = self.video_frame(window);
        if again {
            window.request_animation_frame();
        }
        let track = self.playing_video().cloned();
        let failure = track.as_ref().and_then(|t| {
            self.video
                .failure
                .as_ref()
                .filter(|(id, _)| *id == t.id)
                .map(|(_, line)| line.clone())
        });
        let (vw, vh) = self.video.size.unwrap_or((16, 9));
        let aspect = vw as f32 / vh.max(1) as f32;
        let room_h = if failure.is_some() {
            room_h - 40.
        } else {
            room_h
        };
        let (w, h) = if room_w / room_h > aspect {
            (room_h * aspect, room_h)
        } else {
            (room_w, room_w / aspect)
        };
        let picture = match frame {
            Some(image) => img(ImageSource::Render(image))
                .size_full()
                .rounded(px(radius))
                .into_any_element(),
            None => {
                // The video's wide picture while the first frame comes.
                let still = track
                    .as_ref()
                    .and_then(picture_link)
                    .and_then(|link| super::catalogue_ui::cover_path(&link));
                match still {
                    Some(path) => img(PathBuf::from(path))
                        .size_full()
                        .rounded(px(radius))
                        .object_fit(ObjectFit::Cover)
                        .into_any_element(),
                    None => div().size_full().into_any_element(),
                }
            }
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(
                div()
                    .id("video-picture")
                    .w(px(w))
                    .h(px(h))
                    .flex_shrink_0()
                    .rounded(px(radius))
                    .overflow_hidden()
                    .bg(gpui::black())
                    .shadow(vec![BoxShadow {
                        color: gpui::black().opacity(if p.dark { 0.55 } else { 0.18 }),
                        offset: point(px(0.), px(18.)),
                        blur_radius: px(48.),
                        spread_radius: px(-6.),
                    }])
                    .child(picture),
            )
            .children(failure.map(|line| div().text_size(px(13.)).text_color(p.ink_2).child(line)))
            .into_any_element()
    }

    /// Song | Video: shown when the playing item's source knows its other version; it switches
    /// to it at the same place (or at its start when their lengths differ).
    pub(super) fn version_switch(&self, id: &'static str, cx: &mut Context<Self>) -> Option<Div> {
        if !offered() {
            return None;
        }
        let track = &self.playback.current.as_ref()?.track;
        video::other_version(track)?;
        let selected = usize::from(video::is_video(track));
        let entity = cx.entity();
        Some(super::widgets::segmented(
            id,
            &["Song", "Video"],
            selected,
            cx,
            move |index, _, cx| {
                if index != selected {
                    entity.update(cx, |this, cx| {
                        this.player.send(Command::SwitchVersion);
                        cx.notify();
                    });
                }
            },
        ))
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
            |this, _, _| this.player.send(Command::SwitchVersion),
        ))
    }

    /// Play a source's videos from `start` (their sound in Needle's engine, their picture here).
    pub(super) fn play_videos(&mut self, videos: &[CatalogueVideo], start: usize, reason: &str) {
        remember_pictures(videos);
        let items: Vec<QueueItem> = videos
            .iter()
            .map(|v| {
                let mut track = catalogue::video_track(v);
                track.artwork = super::catalogue_ui::cover_path(&v.cover);
                QueueItem {
                    track,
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
