//! Debug builds only: one end-to-end run of a catalogue plugin in a test copy, the steps a
//! listener takes, each result written with its time to `<library>/e2e.log`. Nothing is
//! pressed with the system's pointer; the steps call what the buttons call.
//!
//! - `NEEDLE_E2E_LINK`: the plugin's list file. It is looked at, added, and turned on.
//! - `NEEDLE_E2E_QUERY`: what Search looks for.
//! - `NEEDLE_E2E_REPLAY=1`: a second start: play the first library song of the plugin again.
//! - `NEEDLE_E2E_PAUSE`: seconds to pause and resume (default 120).
//! - `NEEDLE_E2E_VIDEO`: what Search looks for to play the first music video found, in the big
//!   player: the first frame, 30 s, one seek, the switch to the song and back.
//!   `NEEDLE_E2E_VIDEO_ALL=1` adds a pause, 1.25×, the Look button, the next video, and full
//!   screen (drawn in the test window as it is: the window does not take the screen).
//!
//! - `NEEDLE_E2E_PLACES` ("source/words"): Song <-> Video moves no part (PORT-1123 P1): the
//!   first music video found plays in the big player; at 3 window sizes, with the immersive
//!   cover on and off and the Record and Lyrics looks chosen, each part's place in Video and
//!   in Song is written and compared, with the side pane closed and on each tab (the tabs move
//!   nothing, the picture too). Several videos: "source/words|words".
//!
//! A line "SHOT <name>" asks the run's script for a picture of the window.
use super::{AppView, Page, catalogue_ui::CatKind};
use gpui::{AsyncWindowContext, Context, WeakEntity, Window};
use needle_core::{
    audio::Command,
    catalogue::{self, CatalogueSong},
    plugins::PluginEvent,
};
use std::{
    io::Write,
    time::{Duration, Instant},
};

fn log(dir: &std::path::Path, line: impl AsRef<str>) {
    let stamp = chrono::Local::now().format("%H:%M:%S%.3f");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("e2e.log"))
    {
        let _ = writeln!(f, "{stamp} {}", line.as_ref());
    }
}

type View = WeakEntity<AppView>;

/// Waits until `check` gives something (polling 4 times a second), at most `limit`.
async fn wait<T>(
    view: &View,
    cx: &mut AsyncWindowContext,
    limit: Duration,
    mut check: impl FnMut(&mut AppView, &mut Context<AppView>) -> Option<T>,
) -> Option<T> {
    let start = Instant::now();
    while start.elapsed() < limit {
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        if let Ok(Some(found)) = view.update(cx, |v, cx| check(v, cx)) {
            return Some(found);
        }
    }
    None
}

async fn sleep(cx: &mut AsyncWindowContext, seconds: f64) {
    cx.background_executor()
        .timer(Duration::from_secs_f64(seconds))
        .await;
}

/// What plays now, in one line: title, position, length, playing, chip, mark, error.
fn now_line(v: &AppView, cx: &mut Context<AppView>) -> String {
    let p = &v.playback;
    let (chip, _, _) = v.signal_path(cx);
    match &p.current {
        Some(item) => format!(
            "now \"{}\" {:.1}/{:.1}s playing={} loading={} chip=\"{}\" from={:?} queue={} error={:?} kind={} resting: eq={} crossfade={} speed={} visualizer={} speakers={}",
            item.track.title,
            p.position,
            item.track.duration,
            p.playing,
            p.loading,
            chip,
            super::marks::track_source_name(&item.track),
            p.queue.len(),
            p.error,
            p.error_kind.name(),
            v.resting(super::resting::Tool::Eq),
            v.resting(super::resting::Tool::Crossfade),
            v.resting(super::resting::Tool::Speed),
            v.resting(super::resting::Tool::RealVisualizer),
            v.resting(super::resting::Tool::Speakers),
        ),
        None => format!("nothing playing, error={:?}", p.error),
    }
}

impl AppView {
    pub(super) fn maybe_e2e(&self, window: &mut Window, cx: &mut Context<Self>) {
        let link = std::env::var("NEEDLE_E2E_LINK").ok();
        let replay = std::env::var_os("NEEDLE_E2E_REPLAY").is_some();
        let video = std::env::var("NEEDLE_E2E_VIDEO").ok();
        let switch = std::env::var("NEEDLE_E2E_SWITCH").ok();
        let pages = std::env::var_os("NEEDLE_E2E_PAGES").is_some();
        let places = std::env::var("NEEDLE_E2E_PLACES").ok();
        let lyrics = std::env::var("NEEDLE_E2E_LYRICS").ok();
        if let Ok(folder) = std::env::var("NEEDLE_E2E_FOLDER") {
            let dir = self.library.directory.clone();
            cx.spawn_in(window, async move |view, cx| {
                sleep(cx, 4.).await;
                folder_run(&view, cx, &dir, &folder).await;
                log(&dir, "END");
            })
            .detach();
            return;
        }
        if let Ok(plugin) = std::env::var("NEEDLE_E2E_SIGN_IN") {
            let dir = self.library.directory.clone();
            cx.spawn_in(window, async move |view, cx| {
                sleep(cx, 4.).await;
                sign_in_run(&view, cx, &dir, &plugin).await;
                log(&dir, "END");
            })
            .detach();
            return;
        }
        if lyrics.is_some() || places.is_some() {
            let dir = self.library.directory.clone();
            cx.spawn_in(window, async move |view, cx| {
                sleep(cx, 4.).await;
                if let Some(what) = lyrics {
                    lyrics_run(&view, cx, &dir, &what).await;
                } else if let Some(what) = places {
                    places_run(&view, cx, &dir, &what).await;
                }
                log(&dir, "END");
            })
            .detach();
            return;
        }
        if link.is_none()
            && !replay
            && video.is_none()
            && switch.is_none()
            && !pages
            && places.is_none()
        {
            return;
        }
        let query = std::env::var("NEEDLE_E2E_QUERY").unwrap_or_default();
        let pause = std::env::var("NEEDLE_E2E_PAUSE")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(120.);
        let dir = self.library.directory.clone();
        cx.spawn_in(window, async move |view, cx| {
            sleep(cx, 4.).await;
            if let Some(what) = places {
                places_run(&view, cx, &dir, &what).await;
            } else if pages {
                list_pages_run(&view, cx, &dir).await;
            } else if let Some(plan) = switch {
                switch_run(&view, cx, &dir, &plan).await;
            } else if let Some(query) = video {
                let all = std::env::var_os("NEEDLE_E2E_VIDEO_ALL").is_some();
                video_run(&view, cx, &dir, &query, all).await;
            } else if replay {
                replay_run(&view, cx, &dir).await;
            } else if let Some(link) = link {
                first_run(&view, cx, &dir, &link, &query, pause).await;
            }
            let count = needle_core::request_cap::count();
            let line = format!("REQUESTS to other hosts in this run: {count}");
            needle_core::request_cap::note(&line);
            log(&dir, line);
            log(&dir, "END");
        })
        .detach();
    }
}

/// Where each part of the big player's column was last painted (test builds): its name, and
/// x, y, width, height in pixels (`now_playing::placed`).
pub static BIG_PLACES: std::sync::Mutex<std::collections::BTreeMap<&'static str, [f32; 4]>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

pub fn note_big_place(name: &'static str, bounds: gpui::Bounds<gpui::Pixels>) {
    BIG_PLACES.lock().unwrap_or_else(|e| e.into_inner()).insert(
        name,
        [
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        ],
    );
}

/// What the lyrics did, while `NEEDLE_E2E_LYRICS` runs (test builds): each line with the ms
/// since the run began.
pub static LYRIC_LOG: std::sync::Mutex<Option<(Instant, Vec<String>)>> =
    std::sync::Mutex::new(None);

pub fn note_lyrics(line: impl FnOnce() -> String) {
    if let Some((began, lines)) = LYRIC_LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        lines.push(format!("{:>6} ms {}", began.elapsed().as_millis(), line()));
    }
}

fn lyric_lines() -> Vec<String> {
    LYRIC_LOG
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .map(|(_, lines)| std::mem::take(lines))
        .unwrap_or_default()
}

/// The lyrics' feel (`NEEDLE_E2E_LYRICS` = "source/words" of a video whose song has timed
/// lyrics): a library album with timed lyrics plays in the big player with the Lyrics pane
/// (when each lookup ends, each line lights against the heard place); then the video plays,
/// and Video -> Song -> Video (what the lyrics do at each switch).
async fn lyrics_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, what: &str) {
    *LYRIC_LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), vec![]));
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        v.big_side = super::now_playing::Side::Lyrics;
        v.play_rule("album = \"Harbor Lights\"".into(), "From Albums".into());
        cx.notify();
    });
    sleep(cx, 26.).await;
    for line in lyric_lines() {
        log(dir, format!("LYRICS {line}"));
    }
    if let Some((source, words)) = what.split_once('/') {
        let (source, words) = (source.to_string(), words.to_string());
        let Ok(host) = view.update(cx, |v, _| v.plugins.clone()) else {
            return;
        };
        let found = cx
            .background_executor()
            .spawn(async move {
                catalogue::source(&host, &source)
                    .and_then(|s| s.search(&words, &[catalogue::Kind::Video], 0).ok())
                    .map(|r| r.videos)
                    .unwrap_or_default()
            })
            .await;
        if let Some(first) = found.first().cloned() {
            log(dir, "LYRICS -- the video");
            let _ = view.update(cx, |v, cx| {
                v.play_videos(std::slice::from_ref(&first), 0, "From the test");
                cx.notify();
            });
            sleep(cx, 8.).await;
            for line in lyric_lines() {
                log(dir, format!("LYRICS {line}"));
            }
            for (to_video, name) in [(false, "song"), (true, "video")] {
                log(dir, format!("LYRICS -- switch to the {name}"));
                let _ = view.update(cx, |v, cx| {
                    v.press_switch(to_video);
                    cx.notify();
                });
                sleep(cx, 8.).await;
                for line in lyric_lines() {
                    log(dir, format!("LYRICS {line}"));
                }
            }
        } else {
            log(dir, "LYRICS: no video found");
        }
    }
    *LYRIC_LOG.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = cx.update(|_, cx| cx.quit());
}

/// The card video's size and its room when it was last drawn (test builds): width, height,
/// the room's width limit and its height.
pub static CARD: std::sync::Mutex<Option<[f32; 4]>> = std::sync::Mutex::new(None);

pub fn note_card(w: f32, h: f32, room_w: f32, room_h: f32) {
    *CARD.lock().unwrap_or_else(|e| e.into_inner()) = Some([w, h, room_w, room_h]);
}

/// The places painted after a fresh frame.
async fn places_now(view: &View, cx: &mut AsyncWindowContext) -> Places {
    BIG_PLACES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let _ = view.update_in(cx, |_, window, cx| {
        window.refresh();
        cx.notify();
    });
    sleep(cx, 0.6).await;
    BIG_PLACES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// To one version (video or song) and settled: it plays, no switch is on its way.
async fn settle_on(view: &View, cx: &mut AsyncWindowContext, video: bool) -> bool {
    let _ = view.update(cx, |v, cx| {
        let shown = v
            .playback
            .current
            .as_ref()
            .is_some_and(|c| needle_core::video::is_video(&c.track));
        if shown != video {
            v.press_switch(video);
        }
        cx.notify();
    });
    let done = wait(view, cx, Duration::from_secs(15), |v, _| {
        (v.playback.switch == needle_core::audio::SwitchState::None
            && v.playback
                .current
                .as_ref()
                .is_some_and(|c| needle_core::video::is_video(&c.track) == video))
        .then_some(())
    })
    .await
    .is_some();
    // The fade and the chip's fill end.
    sleep(cx, 1.5).await;
    done
}

type Places = std::collections::BTreeMap<&'static str, [f32; 4]>;

/// The parts of `a` and `b` that are not at the same place (to the pixel), and how many were
/// compared; `parts_only` leaves the picture out (a song's cover is not its video).
fn place_offs(a: &Places, b: &Places, parts_only: bool) -> (usize, Vec<String>) {
    let names: std::collections::BTreeSet<&str> = a
        .keys()
        .chain(b.keys())
        .copied()
        .filter(|n| !(parts_only && n.starts_with("picture")))
        .collect();
    let mut offs = vec![];
    for name in &names {
        let off = match (a.get(name), b.get(name)) {
            (Some(x), Some(y)) => (0..4).map(|i| (x[i] - y[i]).abs()).fold(0f32, f32::max),
            _ => f32::INFINITY,
        };
        if off >= 0.5 {
            offs.push(format!(
                "{name} {:?} / {:?} (off by {off:.1} px)",
                a.get(name),
                b.get(name)
            ));
        }
    }
    (names.len(), offs)
}

/// The places with the side pane closed and on each of its tabs, in turn.
const TABS: [super::now_playing::Side; 5] = [
    super::now_playing::Side::None,
    super::now_playing::Side::Lyrics,
    super::now_playing::Side::Queue,
    super::now_playing::Side::Stems,
    super::now_playing::Side::Lyrics,
];

async fn places_by_tab(view: &View, cx: &mut AsyncWindowContext) -> Vec<Places> {
    let mut all = vec![];
    for side in TABS {
        let _ = view.update(cx, |v, cx| {
            v.big_side = side;
            cx.notify();
        });
        all.push(places_now(view, cx).await);
    }
    let _ = view.update(cx, |v, cx| {
        v.big_side = super::now_playing::Side::None;
        cx.notify();
    });
    all
}

/// Song <-> Video moves no part (PORT-1123 P1), and the pane's tab moves none either: see
/// `NEEDLE_E2E_PLACES` ("source/words|words": each video found in turn).
async fn places_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, what: &str) {
    let Some((source, queries)) = what.split_once('/') else {
        log(dir, "PLACES: give source/words");
        return;
    };
    let mut all_same = true;
    for words in queries.split('|') {
        let (source, words) = (source.to_string(), words.to_string());
        let Ok(host) = view.update(cx, |v, _| v.plugins.clone()) else {
            return;
        };
        let search = words.clone();
        let found = cx
            .background_executor()
            .spawn(async move {
                catalogue::source(&host, &source)
                    .and_then(|s| s.search(&search, &[catalogue::Kind::Video], 0).ok())
                    .map(|r| r.videos)
                    .unwrap_or_default()
            })
            .await;
        let Some(first) = found.first().cloned() else {
            log(dir, format!("PLACES: no video found for {words}"));
            all_same = false;
            continue;
        };
        let _ = view.update(cx, |v, cx| {
            v.play_videos(std::slice::from_ref(&first), 0, "From the test");
            v.big = true;
            v.big_side = super::now_playing::Side::None;
            cx.notify();
        });
        if wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.video.frames_shown > 0).then_some(())
        })
        .await
        .is_none()
        {
            log(dir, "PLACES: the video's picture did not come");
        }
        let aspect = view.update(cx, |v, _| v.video_aspect()).unwrap_or(0.);
        log(
            dir,
            format!("PLACES video \"{}\" (shape {aspect:.2})", first.title),
        );
        for (w, h) in [(1280., 820.), (1872., 1040.), (760., 1000.), (1336., 1099.)] {
            let _ = view.update_in(cx, |_, window, _| {
                window.resize(gpui::size(gpui::px(w), gpui::px(h)))
            });
            sleep(cx, 1.).await;
            for (immersive, look) in [
                (true, "cover"),
                (false, "cover"),
                (false, "record"),
                (false, "lyrics"),
            ] {
                let _ = view.update(cx, |v, cx| {
                    v.settings.immersive_cover = immersive;
                    v.settings.big_look = look.into();
                    cx.notify();
                });
                let to_video = settle_on(view, cx, true).await;
                *CARD.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let first_video = places_now(view, cx).await;
                let card = *CARD.lock().unwrap_or_else(|e| e.into_inner());
                let edge = view
                    .update(cx, |v, _| v.big_opts.video_edge.get())
                    .unwrap_or(false);
                let in_video = places_by_tab(view, cx).await;
                let to_song = settle_on(view, cx, false).await;
                let in_song = places_by_tab(view, cx).await;
                let case = format!(
                    "{w}x{h} look={look} immersive={immersive} (settled: video {to_video}, song {to_song})"
                );
                if first_video.is_empty() || in_video[0].is_empty() || in_song[0].is_empty() {
                    all_same = false;
                    log(dir, format!("PLACES {case}: no places painted"));
                    continue;
                }
                // The card video fills its room: its height is the room's, or its width the
                // limit.
                match (edge, card) {
                    (true, _) => log(dir, format!("PLACES {case} video: edge to edge")),
                    (false, Some([cw, ch, rw, rh])) => {
                        let fills = (ch - rh).abs() < 0.5 || (cw - rw).abs() < 0.5;
                        all_same &= fills;
                        log(
                            dir,
                            format!(
                                "PLACES {case} video card {cw:.0}x{ch:.0} in a room {rw:.0} wide at most, {rh:.0} high -> {}",
                                if fills { "fills it" } else { "TOO SMALL" }
                            ),
                        );
                    }
                    (false, None) => {
                        all_same = false;
                        log(dir, format!("PLACES {case} video: no card drawn"));
                    }
                }
                // Song <-> Video (parts), the pane closed and on each tab.
                let mut compared = 0;
                let mut offs = vec![];
                for (i, (v, s)) in in_video.iter().zip(&in_song).enumerate() {
                    let (n, o) = place_offs(v, s, true);
                    compared += n;
                    offs.extend(o.into_iter().map(|o| format!("video/song, tab {i}: {o}")));
                }
                // The tabs (Lyrics, Up next, Stems, Lyrics) move nothing, the picture too.
                for (version, by_tab) in [("video", &in_video), ("song", &in_song)] {
                    for (i, places) in by_tab.iter().enumerate().skip(2) {
                        let (n, o) = place_offs(&by_tab[1], places, false);
                        compared += n;
                        offs.extend(o.into_iter().map(|o| format!("{version}, tab 1/{i}: {o}")));
                    }
                }
                all_same &= offs.is_empty();
                log(
                    dir,
                    format!(
                        "PLACES {case}: {compared} compared, {}",
                        if offs.is_empty() {
                            "all the same".to_string()
                        } else {
                            format!("{} OFF", offs.len())
                        }
                    ),
                );
                for off in offs {
                    log(dir, format!("PLACES {case} OFF {off}"));
                }
            }
        }
    }
    log(
        dir,
        if all_same {
            "PLACES: every part at the same place in Song and Video, and on every tab"
        } else {
            "PLACES: SOME PARTS MOVE"
        },
    );
    let _ = cx.update(|_, cx| cx.quit());
}

/// Play `songs` from `at` and log how long the first sound took.
async fn play_and_time(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
    at: usize,
) -> bool {
    let title = songs[at].title.clone();
    let pressed = Instant::now();
    let list = songs.to_vec();
    let _ = view.update(cx, |v, _| v.play_catalogue(&list, at, "From the test"));
    log(dir, format!("pressed \"{title}\""));
    let started = wait(view, cx, Duration::from_secs(180), |v, _| {
        let p = &v.playback;
        let on = p
            .current
            .as_ref()
            .is_some_and(|c| c.track.title == title && p.playing && p.position > 0.3);
        // An error may be cleared at once by the next song; the message stays.
        let error = p
            .error
            .clone()
            .or_else(|| v.toast_text().filter(|t| t.contains("not")));
        if on || error.is_some() {
            Some(error)
        } else {
            None
        }
    })
    .await;
    match started {
        Some(None) => {
            log(
                dir,
                format!("started after {:.1}s", pressed.elapsed().as_secs_f64()),
            );
            true
        }
        Some(Some(error)) => {
            log(
                dir,
                format!(
                    "FAILED after {:.1}s: {error}",
                    pressed.elapsed().as_secs_f64()
                ),
            );
            false
        }
        None => {
            log(dir, "FAILED: no sound after 180 s");
            false
        }
    }
}

async fn log_now(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    if let Ok(line) = view.update(cx, |v, cx| now_line(v, cx)) {
        log(dir, line);
    }
}

/// Seek to `at` seconds and log where it landed after 3 s.
async fn seek_and_check(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, at: f64) {
    let _ = view.update(cx, |v, _| v.player.send(Command::Seek(at)));
    log(dir, format!("seek to {at:.1}s"));
    sleep(cx, 3.).await;
    log_now(view, cx, dir).await;
}

/// The playing song's id.
fn now_id(view: &View, cx: &mut AsyncWindowContext) -> Option<String> {
    view.update(cx, |v, _| {
        v.playback.current.as_ref().map(|c| c.track.id.clone())
    })
    .ok()
    .flatten()
}

async fn first_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    link: &str,
    query: &str,
    pause: f64,
) {
    // 1. Add from a link: look, then yes.
    log(dir, format!("look at {link}"));
    let folder = dir.join("plugins");
    let _ = std::fs::create_dir_all(&folder);
    let offer = needle_core::plugin_link::look(&folder, link);
    let offer = match offer {
        Ok(offer) => offer,
        Err(error) => {
            log(dir, format!("LOOK REFUSED: {error:#}"));
            return;
        }
    };
    log(
        dir,
        format!(
            "offer: {} {} from {} secure={} permissions={:?} heavy={} mark={}",
            offer.name,
            offer.version,
            offer.from,
            offer.secure,
            offer.permission_texts,
            offer.heavy,
            offer.mark.is_some()
        ),
    );
    let _ = view.update(cx, |v, cx| {
        v.links.open = true;
        v.links.offer = Some(offer.clone());
        v.settings_tab = 7;
        v.page = Page::Settings;
        cx.notify();
    });
    sleep(cx, 1.5).await;
    log(dir, "SHOT offer");
    sleep(cx, 2.).await;
    let id = match needle_core::plugin_link::install(&folder, &offer.token) {
        Ok(id) => id,
        Err(error) => {
            log(dir, format!("INSTALL FAILED: {error:#}"));
            return;
        }
    };
    let _ = view.update(cx, |v, _| {
        v.links.offer = None;
        v.links.open = false;
        v.plugins.send(PluginEvent::Reload);
    });
    let listed = wait(view, cx, Duration::from_secs(20), |v, _| {
        v.plugins
            .plugins()
            .into_iter()
            .find(|p| p.manifest.id == id)
            .map(|p| (p.enabled, p.error))
    })
    .await;
    log(dir, format!("installed {id}: listed={listed:?}"));
    // 2. Turn it on.
    let _ = view.update(cx, |v, _| {
        v.plugins.send(PluginEvent::Enable(id.clone(), true))
    });
    let on = wait(view, cx, Duration::from_secs(30), |v, _| {
        catalogue::source(&v.plugins, &id).map(|s| s.info())
    })
    .await;
    let Some(info) = on else {
        let error = view
            .update(cx, |v, _| {
                v.plugins
                    .plugins()
                    .into_iter()
                    .find(|p| p.manifest.id == id)
                    .and_then(|p| p.error)
            })
            .ok()
            .flatten();
        log(dir, format!("NOT A SOURCE after turning on: {error:?}"));
        return;
    };
    log(
        dir,
        format!(
            "on: {} stream_only={} capabilities={:?} mark={}",
            info.name,
            info.stream_only,
            info.capabilities,
            info.mark.is_some()
        ),
    );
    sleep(cx, 1.).await;
    log(dir, "SHOT plugins");
    sleep(cx, 2.).await;
    // 3. Search, as typing does.
    let asked = Instant::now();
    let q = query.to_string();
    let _ = view.update_in(cx, |v, window, cx| {
        v.search
            .update(cx, |s, cx| s.set_value(q.clone(), window, cx));
        v.page = Page::Search;
        v.search_tab = Default::default();
        v.run_find(cx);
        cx.notify();
    });
    let found = wait(view, cx, Duration::from_secs(45), |v, _| {
        v.cat
            .search
            .iter()
            .find(|g| g.source.id == id)
            .map(|g| g.results.clone())
    })
    .await;
    let results = match found {
        Some(Ok(r)) => {
            log(
                dir,
                format!(
                    "search after {:.1}s: {} songs, {} albums, {} artists, {} playlists; first song \"{}\" by {}",
                    asked.elapsed().as_secs_f64(),
                    r.songs.len(),
                    r.albums.len(),
                    r.artists.len(),
                    r.playlists.len(),
                    r.songs.first().map(|s| s.title.as_str()).unwrap_or("-"),
                    r.songs.first().map(|s| s.artist.as_str()).unwrap_or("-"),
                ),
            );
            r
        }
        Some(Err(error)) => {
            log(dir, format!("SEARCH FAILED: {error}"));
            return;
        }
        None => {
            log(dir, "SEARCH: no answer in 45 s");
            return;
        }
    };
    sleep(cx, 3.).await;
    log(dir, "SHOT search");
    sleep(cx, 2.).await;
    if results.songs.len() < 3 {
        log(dir, "too few songs to go on");
        return;
    }
    // 4. Press the first song; the songs after it follow.
    let songs = results.songs.clone();
    if !play_and_time(view, cx, dir, &songs, 0).await {
        return;
    }
    sleep(cx, 3.).await;
    log_now(view, cx, dir).await;
    log(dir, "SHOT playing");
    sleep(cx, 2.).await;
    let length = view
        .update(cx, |v, _| {
            v.playback.current.as_ref().map_or(0., |c| c.track.duration)
        })
        .unwrap_or(0.);
    seek_and_check(view, cx, dir, (length / 2.).max(5.)).await;
    // Next.
    let before = Instant::now();
    let _ = view.update(cx, |v, _| v.player.send(Command::Next));
    log(dir, "next");
    let first_id = now_id(view, cx);
    let moved = wait(view, cx, Duration::from_secs(45), |v, _| {
        let p = &v.playback;
        (p.current
            .as_ref()
            .is_some_and(|c| Some(&c.track.id) != first_id.as_ref())
            && p.playing
            && p.position > 0.3)
            .then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "next playing: {} after {:.1}s",
            moved.is_some(),
            before.elapsed().as_secs_f64()
        ),
    );
    log_now(view, cx, dir).await;
    // 5. Crossfade on (4 s), then let this song end by itself.
    let _ = view.update(cx, |v, _| {
        v.settings.crossfade = 4.;
        v.configure();
    });
    log(dir, "crossfade 4 s on");
    let length = view
        .update(cx, |v, _| {
            v.playback.current.as_ref().map_or(0., |c| c.track.duration)
        })
        .unwrap_or(0.);
    seek_and_check(view, cx, dir, (length - 9.).max(1.)).await;
    let second_id = now_id(view, cx);
    let ended = Instant::now();
    let changed = wait(view, cx, Duration::from_secs(60), |v, _| {
        let p = &v.playback;
        (p.current
            .as_ref()
            .is_some_and(|c| Some(&c.track.id) != second_id.as_ref())
            && p.playing
            && p.position > 0.3)
            .then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "song ended by itself, the next began: {} after {:.1}s",
            changed.is_some(),
            ended.elapsed().as_secs_f64()
        ),
    );
    sleep(cx, 3.).await;
    log_now(view, cx, dir).await;
    let _ = view.update(cx, |v, _| {
        v.settings.crossfade = 0.;
        v.configure();
    });
    // 6. The source's album and artist in Needle's own pages; Add to library.
    if let Some(album) = results.albums.first().cloned() {
        let page = Page::Catalogue {
            source: id.clone(),
            kind: CatKind::Album,
            id: album.id.clone(),
            title: album.title.clone(),
        };
        let p2 = page.clone();
        let _ = view.update_in(cx, |v, window, cx| v.navigate(p2, window, cx));
        let opened = wait(view, cx, Duration::from_secs(30), |v, _| {
            if v.cat.opened.as_ref().is_some_and(|(p, _)| *p == page) {
                Some(Ok(v.tracks.len()))
            } else {
                v.cat.opened_error.clone().map(Err)
            }
        })
        .await;
        log(dir, format!("album \"{}\": {opened:?}", album.title));
        sleep(cx, 2.).await;
        log(dir, "SHOT album");
        sleep(cx, 2.).await;
        let songs = view
            .update(cx, |v, _| {
                v.cat.opened.as_ref().map(|(_, o)| o.songs().to_vec())
            })
            .ok()
            .flatten()
            .unwrap_or_default();
        let _ = view.update(cx, |v, _| v.add_catalogue(songs.clone()));
        sleep(cx, 3.).await;
        let rule = needle_core::sources::rule(&id);
        let rows = view
            .update(cx, |v, _| v.library.search_page(&rule, 0, 1000).ok())
            .ok()
            .flatten();
        if let Some(rows) = rows {
            let stream_only = rows.tracks.iter().all(needle_core::sources::is_stream_only);
            let marks: Vec<_> = rows
                .tracks
                .iter()
                .map(super::marks::track_source_name)
                .collect();
            log(
                dir,
                format!(
                    "in the library: {} rows, all stream-only (no Keep, no Save): {stream_only}, from: {:?}",
                    rows.tracks.len(),
                    marks.first()
                ),
            );
        }
    }
    if std::env::var_os("NEEDLE_E2E_ARTIST").is_some()
        && let Some(artist) = results.artists.first().cloned()
    {
        let page = Page::Catalogue {
            source: id.clone(),
            kind: CatKind::Artist,
            id: artist.id.clone(),
            title: artist.name.clone(),
        };
        let p2 = page.clone();
        let _ = view.update_in(cx, |v, window, cx| v.navigate(p2, window, cx));
        let opened = wait(view, cx, Duration::from_secs(30), |v, _| {
            match &v.cat.opened {
                Some((p, super::catalogue_ui::Opened::Artist(a))) if *p == page => {
                    Some(Ok((a.songs.len(), a.albums.len(), a.singles.len())))
                }
                _ => v.cat.opened_error.clone().map(Err),
            }
        })
        .await;
        log(
            dir,
            format!(
                "artist \"{}\": (top songs, albums, singles) {opened:?}",
                artist.name
            ),
        );
        sleep(cx, 2.).await;
        log(dir, "SHOT artist");
        sleep(cx, 2.).await;
    }
    // 7. Pause, wait, resume: the link may have gone stale.
    let _ = view.update(cx, |v, _| {
        if v.playback.playing {
            v.player.send(Command::Toggle);
        }
    });
    log(dir, format!("paused for {pause:.0} s"));
    sleep(cx, pause).await;
    let _ = view.update(cx, |v, _| v.player.send(Command::Toggle));
    let resumed = Instant::now();
    let at = view.update(cx, |v, _| v.playback.position).unwrap_or(0.);
    let going = wait(view, cx, Duration::from_secs(45), |v, _| {
        (v.playback.playing && v.playback.position > at + 1.).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "resumed: moving again {} after {:.1}s",
            going.is_some(),
            resumed.elapsed().as_secs_f64()
        ),
    );
    log_now(view, cx, dir).await;
    // 8. A song the source cannot find: what the listener sees.
    let mut bad = songs[0].clone();
    bad.id = "zzzzzzzzzzz".into();
    bad.title = "A song that is not there".into();
    let mut list = vec![bad];
    list.extend(songs.iter().skip(3).take(2).cloned());
    let _ = view.update(cx, |v, _| v.play_catalogue(&list, 0, "From the test"));
    let seen = wait(view, cx, Duration::from_secs(45), |v, _| {
        v.playback
            .error
            .clone()
            .map(|e| format!("{e} (kind {})", v.playback.error_kind.name()))
            .or_else(|| v.toast_text())
    })
    .await;
    log(dir, format!("a song that is not there: {seen:?}"));
    let _ = view.update(cx, |v, _| {
        log(
            &v.library.directory,
            format!(
                "the bar then: play button shows {} (core playing={} loading={}), toast {:?}",
                if v.shows_playing() { "pause" } else { "play" },
                v.playback.playing,
                v.playback.loading,
                v.toast_text()
            ),
        )
    });
    sleep(cx, 1.).await;
    log(dir, "SHOT error");
    sleep(cx, 6.).await;
    log_now(view, cx, dir).await;
    sleep(cx, 2.).await;
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// The Video look's state in one line.
fn video_line(v: &AppView) -> String {
    format!(
        "picture requests={} look={} video_look={} running={} frames={} failure={:?} is_video={} other={}",
        super::video_ui::picture_requests(),
        v.big_look(),
        v.video_look(),
        v.video.running(),
        v.video.frames_shown,
        v.video.failure(),
        v.playing_video().is_some(),
        v.playback
            .current
            .as_ref()
            .and_then(|c| needle_core::video::other_version(&c.track))
            .map(|o| o.title)
            .unwrap_or_default()
    )
}

async fn log_video(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, what: &str) {
    if let Ok(line) = view.update(cx, |v, cx| {
        format!("{} | {}", video_line(v), now_line(v, cx))
    }) {
        log(dir, format!("{what}: {line}"));
    }
}

/// A picture of the window: the run's script takes it at this line; the run waits for it.
async fn shot(cx: &mut AsyncWindowContext, dir: &std::path::Path, name: &str) {
    log(dir, format!("SHOT {name}"));
    sleep(cx, 1.2).await;
}

/// The Search page with `query` typed, scrolled down by `NEEDLE_E2E_SEARCH_SCROLL`, pictured.
async fn search_picture(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    query: &str,
) {
    let words = query.to_string();
    let _ = view.update_in(cx, |v, window, cx| {
        v.search.update(cx, |s, cx| s.set_value(words, window, cx));
        v.page = Page::Search;
        v.run_find(cx);
    });
    sleep(cx, 2.5).await;
    // Down to the source's group (after the library's own results).
    let down = std::env::var("NEEDLE_E2E_SEARCH_SCROLL")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.);
    let _ = view.update(cx, |v, cx| {
        v.page_scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(-down)));
        cx.notify();
    });
    sleep(cx, 0.8).await;
    shot(cx, dir, "search-videos").await;
}

async fn video_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    query: &str,
    all: bool,
) {
    let host = view.update(cx, |v, _| v.plugins.clone()).ok();
    let Some(host) = host else { return };
    log(
        dir,
        format!("video shape: {:?}", needle_core::video::shape()),
    );
    let words = query.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // The real run asks for songs and videos only (fewer requests); the made-up one for all.
        let found = if all {
            super::catalogue_ui::search_sources(&host, &words)
        } else {
            catalogue::all(&host)
                .into_iter()
                .filter(|s| {
                    let info = s.info();
                    info.capabilities.search && super::catalogue_ui::may_ask(&info)
                })
                .map(|s| catalogue::SourceResults {
                    source: s.info(),
                    results: s
                        .search(&words, &[catalogue::Kind::Song, catalogue::Kind::Video], 0)
                        .map_err(|e| format!("{e:#}")),
                })
                .collect()
        };
        let _ = tx.send(found);
    });
    let found = loop {
        if let Ok(found) = rx.try_recv() {
            break found;
        }
        sleep(cx, 0.25).await;
    };
    let videos: Vec<catalogue::CatalogueVideo> = found
        .iter()
        .filter_map(|g| g.results.as_ref().ok())
        .find(|r| !r.videos.is_empty())
        .map(|r| r.videos.clone())
        .unwrap_or_default();
    log(dir, format!("search: {} videos", videos.len()));
    if videos.is_empty() {
        return;
    }
    // Search's Videos row, in the test window: the words in the search box, as typed (the
    // made-up run only: it would search the source again and fetch every cover).
    if all {
        search_picture(view, cx, dir, query).await;
    }
    if all {
        // The source's artist page, scrolled to its Videos.
        let source = found
            .iter()
            .find(|g| g.results.as_ref().is_ok_and(|r| !r.videos.is_empty()))
            .map(|g| g.source.id.clone());
        let id = videos[0].artist_id.clone();
        let name = videos[0].artist.clone();
        if let Some(source) = source {
            let page = Page::Catalogue {
                source,
                kind: CatKind::Artist,
                id,
                title: name,
            };
            let _ = view.update_in(cx, |v, window, cx| v.navigate(page, window, cx));
            sleep(cx, 2.5).await;
            let _ = view.update(cx, |v, cx| {
                v.artist_scroll
                    .set_offset(gpui::point(gpui::px(0.), gpui::px(-520.)));
                cx.notify();
            });
            sleep(cx, 1.).await;
            shot(cx, dir, "artist-videos").await;
        }
    }
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        cx.notify();
    });
    let pressed = Instant::now();
    // The real run plays one video (one cover, one picture); the made-up one all of them.
    let list = if all {
        videos.clone()
    } else {
        videos[..1].to_vec()
    };
    let _ = view.update(cx, |v, _| v.play_videos(&list, 0, "From the test"));
    log(dir, format!("pressed video \"{}\"", videos[0].title));
    let first = wait(view, cx, Duration::from_secs(60), |v, _| {
        (v.video.frames_shown > 0 || v.video.failure().is_some()).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "first frame: {} after {:.2}s",
            first.is_some(),
            pressed.elapsed().as_secs_f64()
        ),
    );
    let sound = wait(view, cx, Duration::from_secs(60), |v, _| {
        (v.playback.playing && v.playback.position > 0.3).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "sound: {} after {:.2}s",
            sound.is_some(),
            pressed.elapsed().as_secs_f64()
        ),
    );
    log_video(view, cx, dir, "playing").await;
    shot(cx, dir, "video-look").await;
    if view
        .update(cx, |v, _| v.video.frames_shown == 0)
        .unwrap_or(true)
    {
        // No picture within the wait (or the cap): the run ends here.
        log(dir, "no first frame: the run ends");
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
        return;
    }
    if all {
        sleep(cx, 4.).await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Toggle));
        log(dir, "pause");
        sleep(cx, 2.).await;
        log_video(view, cx, dir, "paused").await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Toggle));
        log(dir, "play");
        sleep(cx, 2.).await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Seek(12.)));
        log(dir, "seek to 12.0s");
        sleep(cx, 2.5).await;
        log_video(view, cx, dir, "after the seek").await;
        let quick = needle_core::tempo::Tempo {
            speed: 1.25,
            ..Default::default()
        };
        let _ = view.update(cx, |v, _| v.player.send(Command::Tempo(quick, true)));
        log(dir, "speed 1.25");
        sleep(cx, 3.).await;
        log_video(view, cx, dir, "at 1.25").await;
        let _ = view.update(cx, |v, _| {
            v.player
                .send(Command::Tempo(needle_core::tempo::Tempo::default(), true))
        });
        log(dir, "speed 1");
        sleep(cx, 1.).await;
        // Back near the start, for the switch (the test videos are 20 s).
        let _ = view.update(cx, |v, _| v.player.send(Command::Seek(3.)));
        log(dir, "seek to 3.0s");
        sleep(cx, 1.5).await;
        log_video(view, cx, dir, "after the seek back").await;
    } else {
        sleep(cx, 30.).await;
        log_video(view, cx, dir, "after 30 s").await;
        let length = view
            .update(cx, |v, _| {
                v.playback.current.as_ref().map_or(0., |c| c.track.duration)
            })
            .unwrap_or(0.);
        // Back to 10 s: a seek into parts already here (no request for it).
        let at = 10f64.min(length * 0.5);
        let _ = view.update(cx, |v, _| v.player.send(Command::Seek(at)));
        log(dir, format!("seek to {at:.1}s"));
        sleep(cx, 5.).await;
        log_video(view, cx, dir, "after the seek").await;
        shot(cx, dir, "after-seek").await;
    }
    // Song | Video: to the song, the look falls back; to the video again, it comes back.
    let has_other = view
        .update(cx, |v, _| {
            v.playback
                .current
                .as_ref()
                .and_then(|c| needle_core::video::other_version(&c.track))
                .is_some()
        })
        .unwrap_or(false);
    if has_other {
        let _ = view.update(cx, |v, _| v.player.send(Command::SwitchVersion));
        log(dir, "switch to the song");
        let song = wait(view, cx, Duration::from_secs(30), |v, _| {
            (v.playing_video().is_none() && v.playback.playing && v.playback.position > 0.3)
                .then_some(())
        })
        .await;
        log(dir, format!("the song plays: {}", song.is_some()));
        sleep(cx, 1.).await;
        log_video(view, cx, dir, "as a song").await;
        shot(cx, dir, "switch-song").await;
        sleep(cx, 2.).await;
        let back = Instant::now();
        let _ = view.update(cx, |v, _| v.player.send(Command::SwitchVersion));
        log(dir, "switch to the video");
        let again = wait(view, cx, Duration::from_secs(40), |v, _| {
            (v.video.frames_shown > 0 || v.video.failure().is_some()).then_some(())
        })
        .await;
        log(
            dir,
            format!(
                "the video again: {} after {:.2}s",
                again.is_some(),
                back.elapsed().as_secs_f64()
            ),
        );
        sleep(cx, 2.).await;
        log_video(view, cx, dir, "as a video again").await;
        shot(cx, dir, "switch-video").await;
        if all {
            // Details in the side panel, with the big player closed: the switch and the sign.
            let _ = view.update(cx, |v, cx| {
                v.big = false;
                v.focused = None;
                v.details_here = true;
                v.settings.show_inspector = true;
                v.panel = super::Panel::Details;
                cx.notify();
            });
            sleep(cx, 1.5).await;
            shot(cx, dir, "details-switch").await;
            let _ = view.update(cx, |v, cx| {
                v.panel = super::Panel::Queue;
                cx.notify();
            });
            sleep(cx, 0.6).await;
            shot(cx, dir, "queue-sign").await;
            let _ = view.update(cx, |v, cx| {
                v.big = true;
                cx.notify();
            });
            sleep(cx, 0.6).await;
        }
    } else {
        log(dir, "no other version for this video");
    }
    if all {
        // The Look button: from Video to the listener's own look; the next video has Video.
        let _ = view.update(cx, |v, cx| {
            v.leave_video_look();
            cx.notify();
        });
        sleep(cx, 1.).await;
        log_video(view, cx, dir, "the Look button pressed").await;
        let id = now_id(view, cx);
        let _ = view.update(cx, |v, _| v.player.send(Command::Next));
        log(dir, "next");
        let next = wait(view, cx, Duration::from_secs(30), |v, _| {
            (v.playback.current.as_ref().map(|c| c.track.id.clone()) != id
                && v.video.frames_shown > 0)
                .then_some(())
        })
        .await;
        log(dir, format!("the next video shows: {}", next.is_some()));
        log_video(view, cx, dir, "next video").await;
        // Full screen, drawn in the test window as it is.
        let _ = view.update(cx, |v, cx| {
            v.immersive = true;
            v.immersive_moved = Instant::now();
            cx.notify();
        });
        sleep(cx, 1.5).await;
        log_video(view, cx, dir, "full screen").await;
        shot(cx, dir, "full-screen").await;
        sleep(cx, 4.).await;
        shot(cx, dir, "full-screen-resting").await;
        let _ = view.update(cx, |v, cx| {
            v.immersive = false;
            cx.notify();
        });
        sleep(cx, 1.).await;
        log_video(view, cx, dir, "left full screen").await;
    }
    let _ = view.update(cx, |v, cx| {
        v.player.send(Command::Stop);
        v.big = false;
        cx.notify();
    });
    sleep(cx, 1.).await;
    log_video(view, cx, dir, "stopped").await;
}

/// The switch's state in one line: the core's, the control's side, the look, the item.
fn switch_line(v: &AppView) -> String {
    let p = &v.playback;
    format!(
        "switch={} lit={} look={} now=\"{}\" at {:.2}/{:.1}s video={} frames={} error={:?}",
        p.switch.name(),
        if v.switch_lit() { "Video" } else { "Song" },
        v.big_look(),
        p.current.as_ref().map_or("", |c| c.track.title.as_str()),
        p.position,
        p.current.as_ref().map_or(0., |c| c.track.duration),
        p.current
            .as_ref()
            .is_some_and(|c| needle_core::video::is_video(&c.track)),
        v.video.frames_shown,
        p.error,
    )
}

/// The playing item's names, total, stars and lyrics, for the part 14 check.
fn shared_line(v: &AppView) -> String {
    let Some(c) = v.playback.current.as_ref() else {
        return "nothing playing".into();
    };
    let t = &c.track;
    let lyrics = match &v.lyrics {
        Some((id, Some(l))) if *id == t.id => format!(
            "{} timed lines, plain {} chars, whose: {}",
            l.lines.len(),
            l.plain.len(),
            if v.lyrics_owner == t.id {
                "its own"
            } else {
                "its song's"
            }
        ),
        Some((id, None)) if *id == t.id => "none found".into(),
        _ => "not answered".into(),
    };
    format!(
        "video {} shown title \"{}\" (own \"{}\"), artist \"{}\", album \"{}\", total {} ({:.1} s), stars {}, lyrics: {}",
        needle_core::video::is_video(t),
        needle_core::video::shown_title(t),
        t.title,
        t.artist,
        t.album,
        needle_core::model::format_duration(t.duration),
        t.duration,
        t.rating,
        lyrics
    )
}

async fn log_switch(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, what: &str) {
    if let Ok(line) = view.update(cx, |v, _| switch_line(v)) {
        log(dir, format!("{what}: {line}"));
    }
}

/// A press on Song | Video, as the control does it.
async fn press(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, to_video: bool) {
    let _ = view.update(cx, |v, cx| {
        v.press_switch(to_video);
        cx.notify();
    });
    log(
        dir,
        format!("press {}", if to_video { "Video" } else { "Song" }),
    );
    if let Ok(line) = view.update(cx, |v, _| switch_line(v)) {
        log(dir, format!("  at the press: {line}"));
    }
}

/// Waits until the playing item is a video (or a song), logs how long from the press: to the
/// blend, to the end.
async fn until_switched(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    to_video: bool,
    pressed: Instant,
) {
    let blend = wait(view, cx, Duration::from_secs(20), |v, _| {
        let p = &v.playback;
        (p.current
            .as_ref()
            .is_some_and(|c| needle_core::video::is_video(&c.track) == to_video))
        .then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "  the blend began: {} after {:.2}s",
            blend.is_some(),
            pressed.elapsed().as_secs_f64()
        ),
    );
    let done = wait(view, cx, Duration::from_secs(10), |v, _| {
        (v.playback.switch == needle_core::audio::SwitchState::None).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "  the switch ended: {} after {:.2}s",
            done.is_some(),
            pressed.elapsed().as_secs_f64()
        ),
    );
}

/// Opens a page in the test window and waits a little.
async fn open_page(view: &View, cx: &mut AsyncWindowContext, page: Page, wait: f64) {
    let _ = view.update_in(cx, |v, window, cx| {
        v.big = false;
        v.navigate(page, window, cx)
    });
    sleep(cx, wait).await;
}

fn source_page(kind: CatKind, id: &str, title: &str) -> Page {
    Page::Catalogue {
        source: "sample-catalogue".into(),
        kind,
        id: id.into(),
        title: title.into(),
    }
}

/// DESIGN part 13: a song (a red cover) and its video (a blue picture) wear the song's
/// colours, before, during and after a switch both ways; a video with no song its own (blue).
/// The colours go to the video dump each frame of a switch.
async fn colours_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
    videos: &[catalogue::CatalogueVideo],
) {
    let Some(song) = songs.iter().find(|s| s.video_id == "v1").cloned() else {
        log(dir, "no song with v1");
        return;
    };
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        cx.notify();
    });
    let _ = view.update(cx, |v, _| {
        v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
    });
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.playback.playing && v.playback.position > 1.5).then_some(())
    })
    .await;
    sleep(cx, 1.).await;
    log_switch(view, cx, dir, "the song").await;
    shot(cx, dir, "colours-as-song").await;
    let pressed = Instant::now();
    press(view, cx, dir, true).await;
    until_switched(view, cx, dir, true, pressed).await;
    sleep(cx, 1.5).await;
    log_switch(view, cx, dir, "the video").await;
    shot(cx, dir, "colours-as-video").await;
    let pressed = Instant::now();
    press(view, cx, dir, false).await;
    until_switched(view, cx, dir, false, pressed).await;
    sleep(cx, 1.).await;
    log_switch(view, cx, dir, "the song again").await;
    // A video with no song: its own picture.
    if let Some(v4) = videos.iter().position(|v| v.id == "v4") {
        let list = videos.to_vec();
        let _ = view.update(cx, |v, _| v.play_videos(&list[v4..=v4], 0, "From the test"));
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.playback.playing && v.playback.position > 1.).then_some(())
        })
        .await;
        sleep(cx, 1.).await;
        log_switch(view, cx, dir, "a video with no song").await;
        shot(cx, dir, "colours-no-song").await;
        // The player bar: a video with neither a song nor an album, its picture cut square.
        let _ = view.update(cx, |v, cx| {
            v.big = false;
            cx.notify();
        });
        sleep(cx, 1.5).await;
        shot(cx, dir, "bar-video-neither").await;
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// A pointer move inside the test window only (no real mouse): hover states for pictures.
async fn hover_at(view: &View, cx: &mut AsyncWindowContext, x: f32, y: f32) {
    let _ = view.update_in(cx, |_, window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                position: gpui::point(gpui::px(x), gpui::px(y)),
                pressed_button: None,
                modifiers: gpui::Modifiers::default(),
            }),
            cx,
        );
    });
}

/// The big player made like the phone (job 12): its pictures, by the brief's names. `mode` ""
/// is every state at this window size; "-size" only the card and the pane at this size.
async fn player_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    mode: &str,
    videos: &[catalogue::CatalogueVideo],
) {
    // NEEDLE_E2E_SIZE ("1920x1000"): the test window that size first.
    if let Some((sw, sh)) = std::env::var("NEEDLE_E2E_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
    }) {
        let _ = view.update_in(cx, |_, window, _| {
            window.resize(gpui::size(gpui::px(sw), gpui::px(sh)))
        });
        sleep(cx, 1.).await;
    }
    // NEEDLE_E2E_SONG_DIR: a folder with a test song of real loud and quiet parts (its lyrics
    // and a white cover beside it), added to the test library first; it plays first.
    if let Ok(folder) = std::env::var("NEEDLE_E2E_SONG_DIR") {
        let library = view.update(cx, |v, _| v.library.clone()).ok();
        if let Some(library) = library {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let done = needle_core::scan::import(
                    &library,
                    std::path::Path::new(&folder),
                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    |_| {},
                );
                let _ = tx.send(done.is_ok());
            });
            let added = loop {
                if let Ok(added) = rx.try_recv() {
                    break added;
                }
                sleep(cx, 0.2).await;
            };
            log(dir, format!("the test song added: {added}"));
        }
    }
    if mode == "-light" {
        let _ = view.update_in(cx, |v, window, cx| v.choose_look("light", window, cx));
        sleep(cx, 1.).await;
    }
    // A library song with timed lyrics (its .lrc beside it), and its album after it.
    let tracks = view
        .update(cx, |v, _| {
            v.library
                .find("Mara Quinn", 20)
                .map(|f| f.songs)
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let Some(at) = tracks.iter().position(|t| t.title == "Opening") else {
        log(dir, "no \"Opening\" in the test library");
        return;
    };
    let mut list = tracks.clone();
    list.rotate_left(at);
    // The test song of real loud and quiet parts first, when there is one.
    let shaped = view
        .update(cx, |v, _| {
            v.library
                .find("Tide Shape", 5)
                .ok()
                .and_then(|f| f.songs.into_iter().next())
        })
        .ok()
        .flatten();
    if let Some(song) = shaped {
        list.insert(0, song);
    }
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        v.big_side = super::now_playing::Side::None;
        v.settings.immersive_cover = false;
        v.settings.big_look = "cover".into();
        v.settings.seek_style = "shape".into();
        v.set_play_style("accent");
        v.play_tracks(list, "From the test");
        cx.notify();
    });
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.playback.playing && v.playback.position > 1.).then_some(())
    })
    .await;
    // The lyric line needs the song's lyrics read and a line reached.
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        v.lyric_line.map(|_| ())
    })
    .await;
    sleep(cx, 1.).await;
    let size = view
        .update_in(cx, |_, window, _| window.viewport_size())
        .unwrap_or_default();
    let (w, _h) = (f32::from(size.width), f32::from(size.height));
    if mode == "-light" {
        shot(cx, dir, "light-card").await;
        let _ = view.update(cx, |v, cx| {
            v.toggle_big_more(false);
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, "light-more").await;
        let _ = view.update(cx, |v, cx| {
            v.close_big_more();
            v.big_side = super::now_playing::Side::Lyrics;
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, "light-pane-lyrics").await;
        let _ = view.update(cx, |v, cx| {
            v.big_side = super::now_playing::Side::None;
            v.settings.immersive_cover = true;
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, "light-immersive").await;
        return;
    }
    if mode == "-imm" {
        let _ = view.update(cx, |v, cx| {
            v.settings.immersive_cover = true;
            cx.notify();
        });
        sleep(cx, 1.5).await;
        shot(cx, dir, "immersive-white").await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Next));
        sleep(cx, 3.).await;
        shot(cx, dir, "immersive-photo").await;
        return;
    }
    if mode == "-move" {
        // The column's move as the pane opens and closes, frames by time (the fast capture),
        // then the same with Reduce motion; More opening from its corner.
        let quick = |name: &str| format!("SHOT {name}");
        for (open, tag) in [(true, "open"), (false, "close")] {
            let at = Instant::now();
            let _ = view.update(cx, |v, cx| {
                v.big_side = if open {
                    super::now_playing::Side::Queue
                } else {
                    super::now_playing::Side::None
                };
                cx.notify();
            });
            for ms in [0u64, 80, 160, 320] {
                let wait = Duration::from_millis(ms).saturating_sub(at.elapsed());
                sleep(cx, wait.as_secs_f64()).await;
                log(dir, quick(&format!("move-{tag}-{ms}ms")));
            }
            sleep(cx, 1.).await;
        }
        super::motion::set_reduce(true);
        let at = Instant::now();
        let _ = view.update(cx, |v, cx| {
            v.big_side = super::now_playing::Side::Queue;
            cx.notify();
        });
        let wait = Duration::from_millis(60).saturating_sub(at.elapsed());
        sleep(cx, wait.as_secs_f64()).await;
        log(dir, quick("move-reduce-60ms"));
        sleep(cx, 1.).await;
        super::motion::set_reduce(false);
        let _ = view.update(cx, |v, cx| {
            v.big_side = super::now_playing::Side::None;
            cx.notify();
        });
        sleep(cx, 1.).await;
        let at = Instant::now();
        let _ = view.update(cx, |v, cx| {
            v.toggle_big_more(false);
            cx.notify();
        });
        for ms in [40u64, 90, 200] {
            let wait = Duration::from_millis(ms).saturating_sub(at.elapsed());
            sleep(cx, wait.as_secs_f64()).await;
            log(dir, quick(&format!("more-open-{ms}ms")));
        }
        sleep(cx, 0.8).await;
        let at = Instant::now();
        let _ = view.update(cx, |v, cx| {
            v.close_big_more();
            cx.notify();
        });
        let wait = Duration::from_millis(60).saturating_sub(at.elapsed());
        sleep(cx, wait.as_secs_f64()).await;
        log(dir, quick("more-close-60ms"));
        sleep(cx, 1.).await;
        return;
    }
    if mode == "-size" {
        shot(cx, dir, &format!("size-{}x{}", w as i32, _h as i32)).await;
        let _ = view.update(cx, |v, cx| {
            v.big_side = super::now_playing::Side::Lyrics;
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, &format!("size-{}x{}-pane", w as i32, _h as i32)).await;
        return;
    }
    shot(cx, dir, "card-song").await;
    // The window buttons, the pointer on Close, then on Maximise.
    hover_at(view, cx, w - 12. - 21., 24.).await;
    sleep(cx, 0.6).await;
    shot(cx, dir, "window-buttons-close").await;
    hover_at(view, cx, w - 12. - 42. - 21., 24.).await;
    sleep(cx, 0.6).await;
    shot(cx, dir, "window-buttons-maximise").await;
    hover_at(view, cx, w / 2., 300.).await;
    // More.
    let _ = view.update(cx, |v, cx| {
        v.toggle_big_more(false);
        cx.notify();
    });
    sleep(cx, 1.).await;
    shot(cx, dir, "more").await;
    let _ = view.update(cx, |v, cx| {
        v.close_big_more();
        cx.notify();
    });
    // The pane: Lyrics, then Up next.
    for (side, name) in [
        (super::now_playing::Side::Lyrics, "pane-lyrics"),
        (super::now_playing::Side::Queue, "pane-queue"),
    ] {
        let _ = view.update(cx, |v, cx| {
            v.big_side = side;
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, name).await;
    }
    let _ = view.update(cx, |v, cx| {
        v.big_side = super::now_playing::Side::None;
        v.settings.immersive_cover = true;
        cx.notify();
    });
    sleep(cx, 1.).await;
    shot(cx, dir, "immersive").await;
    let _ = view.update(cx, |v, cx| {
        v.settings.immersive_cover = false;
        cx.notify();
    });
    for (id, _) in super::big_card::PLAY_STYLES {
        let _ = view.update(cx, |v, cx| {
            v.set_play_style(id);
            cx.notify();
        });
        sleep(cx, 0.6).await;
        shot(cx, dir, &format!("buttons-{id}")).await;
    }
    let _ = view.update(cx, |v, _| v.set_play_style("accent"));
    for style in needle_core::model::SEEK_STYLES {
        let _ = view.update(cx, |v, cx| {
            v.settings.seek_style = style.into();
            cx.notify();
        });
        sleep(cx, 0.8).await;
        shot(cx, dir, &format!("seek-{style}")).await;
    }
    let _ = view.update(cx, |v, _| v.settings.seek_style = "shape".into());
    for look in needle_core::model::BIG_LOOKS {
        let _ = view.update(cx, |v, cx| {
            v.settings.big_look = look.into();
            cx.notify();
        });
        sleep(cx, 1.2).await;
        shot(cx, dir, &format!("look-{look}")).await;
    }
    let _ = view.update(cx, |v, cx| {
        v.settings.big_look = "cover".into();
        cx.notify();
    });
    // Full screen.
    let _ = view.update_in(cx, |v, window, cx| v.set_immersive(true, window, cx));
    sleep(cx, 1.5).await;
    shot(cx, dir, "full-screen").await;
    let _ = view.update_in(cx, |v, window, cx| v.set_immersive(false, window, cx));
    sleep(cx, 1.).await;
    // A music video.
    if let Some(i) = videos.iter().position(|v| v.id == "v1") {
        let list = videos[i..=i].to_vec();
        let _ = view.update(cx, |v, _| v.play_videos(&list, 0, "From the test"));
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.video.frames_shown > 10).then_some(())
        })
        .await;
        sleep(cx, 1.).await;
        shot(cx, dir, "card-video").await;
        // Over the colour bars: More, the pane (nothing sharp may read through them).
        let _ = view.update(cx, |v, cx| {
            v.toggle_big_more(false);
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, "check-more-video").await;
        let _ = view.update(cx, |v, cx| {
            v.close_big_more();
            v.big_side = super::now_playing::Side::Queue;
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, "check-pane-video").await;
        let _ = view.update(cx, |v, cx| {
            v.big_side = super::now_playing::Side::None;
            cx.notify();
        });
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
    // Settings › Appearance › While music plays: Buttons and Song format.
    let _ = view.update_in(cx, |v, window, cx| {
        v.big = false;
        v.settings_tab = 3;
        v.navigate(Page::Settings, window, cx);
    });
    sleep(cx, 1.).await;
    let _ = view.update(cx, |v, cx| {
        v.settings_scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(-1500.)));
        cx.notify();
    });
    sleep(cx, 1.).await;
    shot(cx, dir, "settings-player").await;
}

/// A source's artist page (Part B): its songs not out yet greyed, Play and Shuffle from all
/// its songs (none not out), "Single" / "EP", the "Appears on" shelf.
async fn artist_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    let page = Page::Catalogue {
        source: "sample-catalogue".into(),
        kind: super::catalogue_ui::CatKind::Artist,
        id: "ar0".into(),
        title: "Field Choir".into(),
    };
    let _ = view.update_in(cx, |v, window, cx| {
        v.big = false;
        v.navigate(page, window, cx)
    });
    sleep(cx, 3.).await;
    if let Ok(l) = view.update(cx, |v, _| {
        let top: Vec<String> = v
            .artist_view
            .top
            .iter()
            .map(|t| {
                format!(
                    "{}{}",
                    t.title,
                    if super::catalogue_ui::not_out(&t.id) {
                        " (not out)"
                    } else {
                        ""
                    }
                )
            })
            .collect();
        let groups: Vec<String> = v
            .groups
            .iter()
            .map(|g| format!("{} [{}]", g.title, g.subtitle))
            .collect();
        let appears: Vec<String> = v
            .artist_view
            .appears_on
            .iter()
            .map(|g| g.title.clone())
            .collect();
        format!("top: {top:?}; albums: {groups:?}; appears on: {appears:?}")
    }) {
        log(dir, l);
    }
    shot(cx, dir, "artist-source-top").await;
    let _ = view.update(cx, |v, cx| {
        v.artist_scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(-640.)));
        cx.notify();
    });
    sleep(cx, 1.).await;
    shot(cx, dir, "artist-source-albums").await;
    for shuffle in [false, true] {
        let _ = view.update(cx, |v, _| v.play_source_artist(shuffle));
        let _ = wait(view, cx, Duration::from_secs(10), |v, _| {
            v.playback.current.as_ref().map(|_| ())
        })
        .await;
        sleep(cx, 1.).await;
        if let Ok(l) = view.update(cx, |v, _| {
            let all: Vec<String> = v
                .playback
                .current
                .iter()
                .chain(v.playback.queue.iter())
                .map(|i| i.track.title.clone())
                .collect();
            let out = v
                .playback
                .current
                .iter()
                .chain(v.playback.queue.iter())
                .filter(|i| super::catalogue_ui::not_out(&i.track.id))
                .count();
            format!(
                "{}: {} in the queue, not out among them: {out}: {all:?}",
                if shuffle { "Shuffle" } else { "Play" },
                all.len()
            )
        }) {
            log(dir, l);
        }
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
        sleep(cx, 0.5).await;
    }
}

/// A song, its video and back, to the end: the history shows one play, of the song (DESIGN
/// part 14), and what the bar shows as the video's title.
async fn history_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
) {
    let Some(song) = songs.iter().find(|s| s.video_id == "v1").cloned() else {
        log(dir, "no song with v1");
        return;
    };
    let began = chrono::Utc::now().timestamp() - 1;
    let _ = view.update(cx, |v, _| {
        v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
    });
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.playback.playing && v.playback.position > 3.).then_some(())
    })
    .await;
    let pressed = Instant::now();
    press(view, cx, dir, true).await;
    until_switched(view, cx, dir, true, pressed).await;
    sleep(cx, 2.).await;
    if let Ok(l) = view.update(cx, |v, _| {
        let c = v.playback.current.as_ref().map(|c| c.track.clone());
        c.map(|t| {
            format!(
                "as the video: title \"{}\", shown \"{}\", artist \"{}\", length {:.1}",
                t.title,
                needle_core::video::shown_title(&t),
                t.artist,
                t.duration
            )
        })
    }) {
        log(dir, l.unwrap_or_default());
    }
    let pressed = Instant::now();
    press(view, cx, dir, false).await;
    until_switched(view, cx, dir, false, pressed).await;
    // To the end (the song is 20 s), and the listen written.
    let _ = wait(view, cx, Duration::from_secs(40), |v, _| {
        (!v.playback.playing || v.playback.current.is_none()).then_some(())
    })
    .await;
    sleep(cx, 2.).await;
    let listens: Vec<_> = view
        .update(cx, |v, _| v.library.history(20).unwrap_or_default())
        .unwrap_or_default()
        .into_iter()
        .filter(|l| l.started_at >= began)
        .collect();
    log(dir, format!("new listens: {}", listens.len()));
    for l in &listens {
        log(
            dir,
            format!(
                "listen: \"{}\" by {} (item {}), heard {:.0} of {:.0} s, counted {}",
                l.title, l.artist, l.track_id, l.listened_seconds, l.duration, l.qualified
            ),
        );
    }
}

/// The owner's bar case: a song whose video is not in the same answer (its length unknown to
/// the core until it opens). Song at 0:05, then Video: every 100 ms for 3 s, what the app draws
/// as the time text (`format_duration(playback.position)`, the one expression the bar, the big
/// player, full screen and the floating player use), beside the core's position, its clock,
/// and the length.
async fn time_text_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
) {
    let Some(song) = songs.iter().find(|s| s.video_id == "v13").cloned() else {
        log(dir, "no song with v13");
        return;
    };
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        cx.notify();
    });
    let _ = view.update(cx, |v, _| {
        v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
    });
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.playback.playing && v.playback.position > 5.).then_some(())
    })
    .await;
    let line = |v: &AppView| {
        let p = &v.playback;
        format!(
            "text \"{}\" position {:.2} clock {:.2} length {:.1} video {} switch {} knob shown {}",
            needle_core::model::format_duration(p.position),
            p.position,
            p.clock.at(needle_core::video::host_now_ns()),
            p.current.as_ref().map_or(0., |c| c.track.duration),
            p.current
                .as_ref()
                .is_some_and(|c| needle_core::video::is_video(&c.track)),
            p.switch.name(),
            !v.length_unknown(),
        )
    };
    if let Ok(l) = view.update(cx, |v, _| line(v)) {
        log(dir, format!("before: {l}"));
    }
    press(view, cx, dir, true).await;
    for n in 0..30 {
        sleep(cx, 0.1).await;
        if let Ok(l) = view.update(cx, |v, _| line(v)) {
            log(dir, format!("{:.1}s: {l}", (n + 1) as f64 / 10.));
        }
    }
    shot(cx, dir, "time-text-after-switch").await;
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// The video glow (Settings › Appearance › Video glow), `mode` "on" or "off" (pictures over
/// time of a clip whose colours turn, a white and a black clip, full screen, a switch), or
/// "cost-on" / "cost-off" (the 1080p clip for 20 s between two marks, for the processor time).
async fn glow_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    mode: &str,
    songs: &[CatalogueSong],
    videos: &[catalogue::CatalogueVideo],
) {
    super::video_ui::remember_song_covers(songs);
    let on = mode.ends_with("on");
    let _ = view.update(cx, |v, cx| {
        v.set_video_glow(on);
        v.big = true;
        cx.notify();
    });
    let play = |id: &str| {
        videos
            .iter()
            .position(|v| v.id == id)
            .map(|i| videos[i..=i].to_vec())
    };
    if mode.starts_with("cost") {
        let Some(list) = play("v9") else {
            log(dir, "no v9");
            return;
        };
        let _ = view.update(cx, |v, _| v.play_videos(&list, 0, "From the test"));
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.video.frames_shown > 30).then_some(())
        })
        .await;
        sleep(cx, 2.).await;
        log(dir, "CPU MARK start");
        sleep(cx, 20.).await;
        log(dir, "CPU MARK end");
        let frames = view.update(cx, |v, _| v.video.frames_shown).unwrap_or(0);
        log(dir, format!("frames shown: {frames}"));
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
        return;
    }
    if mode == "settings-on" {
        // Settings › Appearance, at "While music plays", the switch on.
        let _ = view.update_in(cx, |v, window, cx| {
            v.big = false;
            v.settings_tab = 3;
            v.navigate(Page::Settings, window, cx);
        });
        sleep(cx, 1.).await;
        let down = std::env::var("NEEDLE_E2E_SEARCH_SCROLL")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(1500.);
        let _ = view.update(cx, |v, cx| {
            v.settings_scroll
                .set_offset(gpui::point(gpui::px(0.), gpui::px(-down)));
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, "video-glow-setting").await;
        return;
    }
    if mode == "pictures-on" {
        // The owner's pictures: the 4:3 clip (the glow fills the sides), big player and full
        // screen.
        if let Some(list) = play("v9") {
            let _ = view.update(cx, |v, _| v.play_videos(&list, 0, "From the test"));
            let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
                (v.video.frames_shown > 20).then_some(())
            })
            .await;
            sleep(cx, 3.).await;
            shot(cx, dir, "video-glow-big-player").await;
            let _ = view.update(cx, |v, cx| {
                v.immersive = true;
                v.immersive_moved = Instant::now();
                cx.notify();
            });
            sleep(cx, 1.).await;
            shot(cx, dir, "video-glow-full-screen").await;
        }
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
        return;
    }
    let tag = if on { "on" } else { "off" };
    if let Some(list) = play("v10") {
        let _ = view.update(cx, |v, _| v.play_videos(&list, 0, "From the test"));
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.video.frames_shown > 10).then_some(())
        })
        .await;
        for n in 0..3 {
            sleep(cx, 4.).await;
            shot(cx, dir, &format!("glow-{tag}-colours-{n}")).await;
        }
        // Full screen (drawn in the test window as it is).
        let _ = view.update(cx, |v, cx| {
            v.immersive = true;
            v.immersive_moved = Instant::now();
            cx.notify();
        });
        sleep(cx, 1.).await;
        shot(cx, dir, &format!("glow-{tag}-full-screen")).await;
        let _ = view.update(cx, |v, cx| {
            v.immersive = false;
            cx.notify();
        });
    }
    for (id, name) in [("v11", "white"), ("v12", "black")] {
        if let Some(list) = play(id) {
            let _ = view.update(cx, |v, _| v.play_videos(&list, 0, "From the test"));
            let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
                (v.video.frames_shown > 10).then_some(())
            })
            .await;
            sleep(cx, 2.).await;
            shot(cx, dir, &format!("glow-{tag}-{name}")).await;
        }
    }
    // A switch: the song, then its video, then the song (the backdrop crosses in 0.25 s).
    if let Some(song) = songs.iter().find(|s| s.video_id == "v1").cloned() {
        let _ = view.update(cx, |v, _| {
            v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
        });
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.playback.playing && v.playback.position > 1.5).then_some(())
        })
        .await;
        sleep(cx, 1.).await;
        let pressed = Instant::now();
        press(view, cx, dir, true).await;
        until_switched(view, cx, dir, true, pressed).await;
        sleep(cx, 2.).await;
        let pressed = Instant::now();
        press(view, cx, dir, false).await;
        until_switched(view, cx, dir, false, pressed).await;
        sleep(cx, 1.).await;
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// A source's pages: loading (after 300 ms), arrived, no songs, failed; the bar for a video
/// played from an album page; a source artist with everything; a library artist.
async fn pages_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    videos: &[catalogue::CatalogueVideo],
) {
    // The lists a listener's tiles come from (Search's), as the app keeps them.
    let host = view.update(cx, |v, _| v.plugins.clone()).ok();
    if let Some(source) = host.and_then(|h| catalogue::source(&h, "sample-catalogue"))
        && let Ok(found) = source.search("o", &catalogue::Kind::ALL, 0)
    {
        super::catalogue_ui::remember_previews(&found.albums, &found.playlists);
    }
    // The slow album (4 s): the header from its tile, the placeholder rows after 300 ms.
    open_page(
        view,
        cx,
        source_page(CatKind::Album, "sa7", "Slow Tide"),
        0.7,
    )
    .await;
    shot(cx, dir, "album-loading").await;
    let came = wait(view, cx, Duration::from_secs(10), |v, _| {
        (!v.loading).then_some(())
    })
    .await;
    log(dir, format!("the slow album came: {}", came.is_some()));
    sleep(cx, 0.8).await;
    shot(cx, dir, "album-arrived").await;
    open_page(
        view,
        cx,
        source_page(CatKind::Album, "sa5", "Quiet Room"),
        2.,
    )
    .await;
    shot(cx, dir, "album-no-songs").await;
    open_page(
        view,
        cx,
        source_page(CatKind::Album, "sa6", "Broken Wire"),
        2.,
    )
    .await;
    shot(cx, dir, "album-failed").await;
    // Back to an album already opened: its rows again (the owner's "0 tracks").
    open_page(
        view,
        cx,
        source_page(CatKind::Album, "sa1", "Sample Sessions"),
        2.,
    )
    .await;
    let first = view.update(cx, |v, _| v.tracks.len()).unwrap_or(0);
    open_page(view, cx, Page::Songs, 1.).await;
    let _ = view.update_in(cx, |v, window, cx| v.go_back(window, cx));
    sleep(cx, 1.).await;
    let again = view.update(cx, |v, _| v.tracks.len()).unwrap_or(0);
    log(
        dir,
        format!("an album opened again: {first} rows, then {again} rows"),
    );
    // A video played from an album page: the album's cover in the bar.
    open_page(
        view,
        cx,
        source_page(CatKind::Album, "sa2", "Harbour Static"),
        2.,
    )
    .await;
    let _ = videos;
    let album_videos = view
        .update(cx, |v, _| match &v.cat.opened {
            Some((_, super::catalogue_ui::Opened::Album(a))) => a.videos.clone(),
            _ => vec![],
        })
        .unwrap_or_default();
    log(
        dir,
        format!("the album's own videos: {}", album_videos.len()),
    );
    if !album_videos.is_empty() {
        let _ = view.update(cx, |v, _| v.play_videos(&album_videos, 0, "From the test"));
        sleep(cx, 3.).await;
        shot(cx, dir, "bar-video-album").await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
    }
    // A source's artist with everything, and back to it (its albums must stay).
    open_page(
        view,
        cx,
        source_page(CatKind::Artist, "ar0", "Field Choir"),
        2.5,
    )
    .await;
    let line = view
        .update(cx, |v, _| {
            format!(
                "source artist: {} albums tiles, {} top songs, can play: {}",
                v.groups.len(),
                v.tracks.len(),
                !v.groups.is_empty() || !v.tracks.is_empty()
            )
        })
        .unwrap_or_default();
    log(dir, line);
    shot(cx, dir, "artist-source").await;
    let _ = view.update(cx, |v, cx| {
        v.artist_scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(-560.)));
        cx.notify();
    });
    sleep(cx, 0.8).await;
    shot(cx, dir, "artist-source-lower").await;
    open_page(view, cx, Page::Songs, 1.).await;
    let _ = view.update_in(cx, |v, window, cx| v.go_back(window, cx));
    sleep(cx, 1.5).await;
    let back = view.update(cx, |v, _| v.groups.len()).unwrap_or(0);
    log(
        dir,
        format!("back to the source artist: {back} album tiles"),
    );
    // A library artist, the same sections.
    open_page(view, cx, Page::Artist("Mara Quinn".into()), 3.).await;
    shot(cx, dir, "artist-library").await;
}

/// The switch's checks (made-up plugin): `NEEDLE_E2E_SWITCH` = "made-up" (the same length,
/// another length, a second press before and in the blend, a refused other version) or
/// "real:<words>" (one song that has a video: to Video and back, once each).
/// The frame log (test builds): when each frame began to be built, and how long building it
/// took (the app's own part; the toolkit's layout and paint come after it), while a run asks.
pub static FRAMES: std::sync::Mutex<Option<Vec<(Instant, Duration)>>> = std::sync::Mutex::new(None);

/// Test builds: how long each part of a frame's build took, summed over a motion (name:
/// total ms, longest ms, times), while the frame log runs.
pub static PARTS: std::sync::Mutex<Option<Parts>> = std::sync::Mutex::new(None);
type Parts = std::collections::BTreeMap<&'static str, (f64, f64, u32)>;

/// Times one part of a frame's build until dropped (only while the frame log runs).
pub struct Part(&'static str, Option<Instant>);

impl Part {
    pub fn new(name: &'static str) -> Self {
        let on = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        Self(name, on.then(Instant::now))
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let Some(began) = self.1 else { return };
        let ms = began.elapsed().as_secs_f64() * 1000.;
        let mut parts = PARTS.lock().unwrap_or_else(|e| e.into_inner());
        let entry = parts
            .get_or_insert_with(Default::default)
            .entry(self.0)
            .or_default();
        entry.0 += ms;
        entry.1 = entry.1.max(ms);
        entry.2 += 1;
    }
}

fn parts_take() -> String {
    let parts = PARTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_default();
    parts
        .iter()
        .map(|(name, (total, longest, n))| {
            format!("{name} {:.1}/{longest:.1} ms", total / (*n).max(1) as f64)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Marks one frame when dropped (at the end of the root's render).
pub struct FrameMark(Instant);

impl FrameMark {
    pub fn new() -> Self {
        Self(Instant::now())
    }
}

impl Drop for FrameMark {
    fn drop(&mut self) {
        frame_mark(self.0);
    }
}

pub fn frame_mark(began: Instant) {
    if let Some(frames) = FRAMES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        frames.push((began, began.elapsed()));
    }
}

fn frames_start() {
    *FRAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some(vec![]);
}

fn frames_take() -> Vec<(Instant, Duration)> {
    FRAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .unwrap_or_default()
}

/// One motion's frames from the press: the first frame's wait, each frame's time (from one
/// frame's start to the next), the worst, how many took over 2 frame times, and the longest
/// build of the app's own part.
fn frame_report(
    name: &str,
    pressed: Instant,
    frames: &[(Instant, Duration)],
    frame_ms: f64,
) -> String {
    let starts: Vec<f64> = frames
        .iter()
        .map(|(at, _)| at.duration_since(pressed).as_secs_f64() * 1000.)
        .collect();
    let first = starts.first().copied().unwrap_or(f64::NAN);
    let gaps: Vec<f64> = starts.windows(2).map(|w| w[1] - w[0]).collect();
    let worst = gaps.iter().copied().fold(0., f64::max);
    let over = gaps.iter().filter(|g| **g > 2. * frame_ms).count();
    let over_60 = gaps.iter().filter(|g| **g > 33.4).count();
    let build = frames
        .iter()
        .map(|(_, d)| d.as_secs_f64() * 1000.)
        .fold(0., f64::max);
    let list: Vec<String> = gaps.iter().map(|g| format!("{g:.0}")).collect();
    format!(
        "{name}: first frame {first:.1} ms after the press, {} frames, worst {worst:.1} ms, over 2 frame times ({:.1} ms): {over}, over 33.4 ms (2 frames at 60 Hz): {over_60}, longest build {build:.1} ms; frames: [{}]",
        frames.len(),
        2. * frame_ms,
        list.join(" ")
    )
}

/// The owner's A1 (2026-11-23), live on a copy of the owner's data: "ICONIC BY MISTAKE" played
/// to its end, then a switch back to the song from the video's outro and a press on Video,
/// with the place, the length and the switch state each second.
async fn live_a1_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    let state = |v: &AppView| {
        let c = v.playback.current.as_ref();
        format!(
            "{} \"{}\" at {:.2} of {:.2}, playing {} loading {} switch {:?} other {} lit {}",
            c.map_or("none", |c| if needle_core::video::is_video(&c.track) {
                "video"
            } else {
                "song"
            }),
            c.map_or(String::new(), |c| c.track.title.clone()),
            v.playback.position,
            c.map_or(0., |c| c.track.duration),
            v.playback.playing,
            v.playback.loading,
            v.playback.switch,
            c.and_then(|c| needle_core::video::other_version(&c.track))
                .map_or("none".into(), |o| o.id),
            v.switch_lit(),
        )
    };
    let watch = |secs: u32| async move { secs };
    let _ = watch;
    let _ = view.update(cx, |v, cx| {
        v.big = false;
        cx.notify();
    });
    let row = view
        .update(cx, |v, _| {
            v.library.find("ICONIC BY MISTAKE", 10).ok().and_then(|f| {
                f.songs
                    .into_iter()
                    .find(|t| t.title.starts_with("ICONIC BY MISTAKE"))
            })
        })
        .ok()
        .flatten();
    let Some(row) = row else {
        log(dir, "the row is not there");
        return;
    };
    log(
        dir,
        format!(
            "row: {} length {:.3} catalogue {:?}",
            row.id, row.duration, row.catalogue
        ),
    );
    // 1. The song to its end.
    let _ = view.update(cx, |v, _| v.play_tracks(vec![row.clone()], "From the test"));
    let _ = wait(view, cx, Duration::from_secs(25), |v, _| {
        (v.playback.playing && v.playback.position > 1.).then_some(())
    })
    .await;
    let _ = view.update(cx, |v, _| v.player.send(Command::Seek(171.)));
    for i in 0..14 {
        sleep(cx, 1.).await;
        let line = view.update(cx, |v, _| state(v)).unwrap_or_default();
        log(dir, format!("  to its end +{}s: {line}", i + 1));
    }
    // 2. From the video's outro back to the song, then Video again.
    let _ = view.update(cx, |v, _| v.play_tracks(vec![row.clone()], "From the test"));
    let _ = wait(view, cx, Duration::from_secs(25), |v, _| {
        (v.playback.playing && v.playback.position > 1.).then_some(())
    })
    .await;
    sleep(cx, 7.).await;
    press(view, cx, dir, true).await;
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.playback.switch == needle_core::audio::SwitchState::None
            && v.playback
                .current
                .as_ref()
                .is_some_and(|c| needle_core::video::is_video(&c.track)))
        .then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "  as the video: {}",
            view.update(cx, |v, _| state(v)).unwrap_or_default()
        ),
    );
    let _ = view.update(cx, |v, _| v.player.send(Command::Seek(194.)));
    sleep(cx, 7.).await;
    log(
        dir,
        format!(
            "  video at its outro: {}",
            view.update(cx, |v, _| state(v)).unwrap_or_default()
        ),
    );
    press(view, cx, dir, false).await;
    for i in 0..8 {
        sleep(cx, 1.).await;
        let line = view.update(cx, |v, _| state(v)).unwrap_or_default();
        log(dir, format!("  after Song +{}s: {line}", i + 1));
    }
    press(view, cx, dir, true).await;
    for i in 0..6 {
        sleep(cx, 1.).await;
        let line = view.update(cx, |v, _| state(v)).unwrap_or_default();
        log(dir, format!("  after Video +{}s: {line}", i + 1));
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// Point 5 of 2026-11-23, live (the owner's data, copied): the owner's library rows LEMONADE
/// and CRAZY, then the first song with a video from the search; for each, three switches from
/// 0:40, with the place, the length and the item before and after each.
async fn live5_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
) {
    let state = |v: &AppView| {
        let c = v.playback.current.as_ref();
        format!(
            "{} {} \"{}\" at {:.1} of {:.1} (switch {:?}){}",
            c.map_or("none", |c| if needle_core::video::is_video(&c.track) {
                "video"
            } else {
                "song"
            }),
            c.map_or(String::new(), |c| c.track.id.clone()),
            c.map_or(String::new(), |c| c.track.title.clone()),
            v.playback.position,
            c.map_or(0., |c| c.track.duration),
            v.playback.switch,
            c.and_then(|c| c.track.catalogue.as_ref())
                .map_or(String::new(), |ids| format!(
                    " other_length {:.1} shift {:?} lengths {:?}",
                    ids.other_length, ids.other_shift, ids.shift_lengths
                )),
        )
    };
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        cx.notify();
    });
    let mut cases: Vec<(
        String,
        Option<needle_core::model::Track>,
        Option<CatalogueSong>,
    )> = vec![];
    for (title, artist) in [("LEMONADE", "aespa"), ("CRAZY", "LE SSERAFIM")] {
        let row = view
            .update(cx, |v, _| {
                v.library.find(title, 20).ok().and_then(|f| {
                    f.songs
                        .into_iter()
                        .find(|t| t.title == title && t.artist == artist)
                })
            })
            .ok()
            .flatten();
        cases.push((format!("{artist} - {title} (the owner's row)"), row, None));
    }
    let fresh = songs.iter().find(|s| !s.video_id.is_empty()).cloned();
    if std::env::var_os("NEEDLE_E2E_LIVE5_FRESH").is_some() {
        cases.push((
            format!(
                "{} (fresh from the search)",
                fresh
                    .as_ref()
                    .map_or("none".into(), |s| format!("{} - {}", s.artist, s.title))
            ),
            None,
            fresh,
        ));
    }
    for (name, row, fresh) in cases {
        log(dir, format!("== {name}"));
        let started = view
            .update(cx, |v, _| match (&row, &fresh) {
                (Some(t), _) => {
                    v.play_tracks(vec![t.clone()], "From the test");
                    true
                }
                (None, Some(s)) => {
                    v.play_catalogue(std::slice::from_ref(s), 0, "From the test");
                    true
                }
                _ => false,
            })
            .unwrap_or(false);
        if !started {
            log(dir, "  not found");
            continue;
        }
        let _ = wait(view, cx, Duration::from_secs(25), |v, _| {
            (v.playback.playing && v.playback.position > 1.).then_some(())
        })
        .await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Seek(40.)));
        sleep(cx, 3.).await;
        for round in 0..3 {
            let to_video = round % 2 == 0;
            let before = view.update(cx, |v, _| state(v)).unwrap_or_default();
            log(dir, format!("  before switch {}: {before}", round + 1));
            press(view, cx, dir, to_video).await;
            let done = wait(view, cx, Duration::from_secs(20), |v, _| {
                (v.playback.switch == needle_core::audio::SwitchState::None
                    && v.playback
                        .current
                        .as_ref()
                        .is_some_and(|c| needle_core::video::is_video(&c.track) == to_video))
                .then_some(())
            })
            .await;
            for wait_s in [0.3, 2.5] {
                sleep(cx, wait_s).await;
                let after = view.update(cx, |v, _| state(v)).unwrap_or_default();
                log(
                    dir,
                    format!(
                        "  after switch {} (+{wait_s} s, {}): {after}",
                        round + 1,
                        if done.is_some() {
                            "done"
                        } else {
                            "NOT DONE in 20 s"
                        }
                    ),
                );
            }
        }
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// A paused video (the owner's 2026-11-23 report): the frame it was paused on must show, in
/// each state; pictures in a near square and a wide window, and the 954-wide shape playing.
async fn paused_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    videos: &[catalogue::CatalogueVideo],
) {
    let Some(i) = videos.iter().position(|v| v.id == "v1") else {
        log(dir, "no v1");
        return;
    };
    let size = |w: f32, h: f32| gpui::size(gpui::px(w), gpui::px(h));
    let frame = |v: &AppView| {
        format!(
            "frame {} running {} playing {} video {} at {:.2}",
            v.video.has_frame(),
            v.video.running(),
            v.playback.playing,
            v.playback
                .current
                .as_ref()
                .is_some_and(|c| needle_core::video::is_video(&c.track)),
            v.playback.position
        )
    };
    let _ = view.update_in(cx, |v, window, cx| {
        window.resize(size(1000., 960.));
        v.settings.immersive_cover = true;
        v.big_side = super::now_playing::Side::None;
        v.play_videos(&videos[i..=i], 0, "From the test");
        v.big = true;
        cx.notify();
    });
    let _ = wait(view, cx, Duration::from_secs(15), |v, _| {
        (v.video.frames_shown > 20).then_some(())
    })
    .await;
    let pause = |view: &View, cx: &mut AsyncWindowContext| {
        let _ = view.update(cx, |v, cx| {
            if v.playback.playing {
                v.toggle_playback(cx);
            }
        });
    };
    pause(view, cx);
    sleep(cx, 1.5).await;
    log(
        dir,
        format!(
            "paused: {}",
            view.update(cx, |v, _| frame(v)).unwrap_or_default()
        ),
    );
    log(dir, "SHOT paused-square");
    sleep(cx, 0.6).await;
    // Seek while paused.
    let _ = view.update(cx, |v, _| v.player.send(Command::Seek(12.)));
    sleep(cx, 1.5).await;
    log(
        dir,
        format!(
            "paused, sought: {}",
            view.update(cx, |v, _| frame(v)).unwrap_or_default()
        ),
    );
    // Paused, to the song and back.
    press(view, cx, dir, false).await;
    sleep(cx, 2.).await;
    press(view, cx, dir, true).await;
    sleep(cx, 2.5).await;
    log(
        dir,
        format!(
            "paused, song and back: {}",
            view.update(cx, |v, _| frame(v)).unwrap_or_default()
        ),
    );
    // Paused, the big player closed and opened again.
    let _ = view.update(cx, |v, cx| {
        v.big = false;
        cx.notify();
    });
    sleep(cx, 1.5).await;
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        cx.notify();
    });
    sleep(cx, 2.).await;
    log(
        dir,
        format!(
            "paused, opened again: {}",
            view.update(cx, |v, _| frame(v)).unwrap_or_default()
        ),
    );
    let _ = view.update_in(cx, |_, window, _| window.resize(size(1700., 800.)));
    sleep(cx, 1.5).await;
    log(dir, "SHOT paused-wide");
    sleep(cx, 0.6).await;
    // Playing, in the owner's window shape.
    let _ = view.update_in(cx, |v, window, cx| {
        window.resize(size(954., 735.));
        v.toggle_playback(cx);
    });
    sleep(cx, 2.).await;
    log(
        dir,
        format!(
            "playing 954: {}",
            view.update(cx, |v, _| frame(v)).unwrap_or_default()
        ),
    );
    log(dir, "SHOT playing-954");
    sleep(cx, 0.6).await;
    // Ended.
    let _ = view.update(cx, |v, _| v.player.send(Command::Seek(19.)));
    sleep(cx, 3.).await;
    log(
        dir,
        format!(
            "ended: {}",
            view.update(cx, |v, _| frame(v)).unwrap_or_default()
        ),
    );
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// The immersive cover on a song (the owner's 2026-11-23 report): wide with the pane open (a
/// picture) and closed, and tall (a picture).
async fn covers_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    let song = view
        .update(cx, |v, _| {
            v.library
                .find("Low Tide", 5)
                .ok()
                .and_then(|f| f.songs.into_iter().next())
        })
        .ok()
        .flatten();
    let Some(song) = song else {
        log(dir, "no song");
        return;
    };
    let _ = view.update(cx, |v, cx| {
        v.settings.immersive_cover = true;
        v.play_tracks(vec![song], "From the test");
        v.big = true;
        cx.notify();
    });
    sleep(cx, 2.).await;
    for (name, w, h, pane) in [
        ("46-cover-wide-pane", 1435., 880., true),
        ("", 1435., 880., false),
        ("46-cover-tall", 800., 1100., false),
    ] {
        let _ = view.update_in(cx, |v, window, cx| {
            window.resize(gpui::size(gpui::px(w), gpui::px(h)));
            v.big_side = if pane {
                super::now_playing::Side::Lyrics
            } else {
                super::now_playing::Side::None
            };
            cx.notify();
        });
        sleep(cx, 1.5).await;
        if !name.is_empty() {
            log(dir, format!("SHOT {name}"));
        }
        sleep(cx, 0.6).await;
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// The Video look in four window shapes (the owner's A3), Immersive cover on: a picture of each.
async fn shapes_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    videos: &[catalogue::CatalogueVideo],
) {
    let Some(i) = videos.iter().position(|v| v.id == "v1") else {
        log(dir, "no v1");
        return;
    };
    let _ = view.update(cx, |v, cx| {
        v.settings.immersive_cover = true;
        v.play_videos(&videos[i..=i], 0, "From the test");
        v.big = true;
        cx.notify();
    });
    let _ = wait(view, cx, Duration::from_secs(15), |v, _| {
        (v.video.frames_shown > 5).then_some(())
    })
    .await;
    for (name, w, h, pane) in [
        ("a3-very-wide-pane", 2000., 430., true),
        ("a3-wide", 1600., 900., false),
        ("a3-square-pane", 1300., 1200., true),
        ("a3-tall", 800., 1100., false),
    ] {
        let _ = view.update_in(cx, |v, window, cx| {
            window.resize(gpui::size(gpui::px(w), gpui::px(h)));
            v.big_side = if pane {
                super::now_playing::Side::Lyrics
            } else {
                super::now_playing::Side::None
            };
            cx.notify();
        });
        sleep(cx, 1.5).await;
        log(dir, format!("SHOT {name}"));
        sleep(cx, 0.6).await;
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// One pass through the pages for a glance (the run's script pictures the windows on a clock,
/// "STEP" lines say what shows): Songs, an album page, Artists, the big player on a streamed
/// song, its lyrics editor.
async fn glance_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
) {
    let step = |name: &str| format!("STEP {name}");
    // `NEEDLE_E2E_TOP`: the player in the title bar.
    if std::env::var_os("NEEDLE_E2E_TOP").is_some() {
        let _ = view.update(cx, |v, cx| {
            v.settings.layout.player_on_top = true;
            cx.notify();
        });
    }
    // A library song plays (the bar shows it on each page).
    let song = view
        .update(cx, |v, _| {
            v.library
                .find("Low Tide", 5)
                .ok()
                .and_then(|f| f.songs.into_iter().next())
        })
        .ok()
        .flatten();
    let _ = view.update(cx, |v, cx| {
        v.big = false;
        if let Some(t) = song.clone() {
            v.play_tracks(vec![t], "From the test");
        }
        cx.notify();
    });
    sleep(cx, 1.5).await;
    for (name, page) in [("songs", Page::Songs), ("artists", Page::Artists)] {
        let _ = view.update_in(cx, |v, window, cx| v.navigate(page, window, cx));
        log(dir, step(name));
        sleep(cx, 2.5).await;
    }
    if let Some(t) = song {
        let page = super::album_page(&t);
        let _ = view.update_in(cx, |v, window, cx| v.navigate(page, window, cx));
        log(dir, step(&format!("album {}", t.album)));
        sleep(cx, 2.5).await;
    }
    if let Some(song) = songs.first().cloned() {
        let _ = view.update(cx, |v, cx| {
            v.play_catalogue(std::slice::from_ref(&song), 0, "From the test");
            v.big = true;
            cx.notify();
        });
        sleep(cx, 3.).await;
        log(dir, step("big player"));
        sleep(cx, 2.5).await;
        let _ = view.update_in(cx, |v, window, cx| v.open_timing(window, cx));
        log(dir, step("lyrics editor"));
        sleep(cx, 2.5).await;
    }
    log(dir, step("done"));
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// The owner's points of 2026-11-23 for the big player: a picture of each, and a hit test of
/// the top strip ("HIT" lines: the run's script asks Windows what is under each spot).
async fn batch_a_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
) {
    let Some(song) = songs.iter().find(|s| s.video_id == "v9").cloned() else {
        log(dir, "no song with v9");
        return;
    };
    let shot = |name: &str| format!("SHOT {name}");
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        v.big_side = super::now_playing::Side::None;
        v.settings.immersive_cover = false;
        v.settings.seek_style = "shape".into();
        if std::env::var_os("NEEDLE_E2E_GLOW").is_some() {
            v.set_video_glow(true);
        }
        v.play_catalogue(std::slice::from_ref(&song), 0, "From the test");
        cx.notify();
    });
    // The seek bar before the stream's shape is known.
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.playback.playing && v.playback.position > 0.3).then_some(())
    })
    .await;
    let known = view
        .update(cx, |v, _| v.waveform.is_some())
        .unwrap_or(false);
    log(
        dir,
        format!("the shape known at the first picture: {known}"),
    );
    log(dir, shot("13-seek-shape-waiting"));
    sleep(cx, 2.5).await;
    log(dir, "HIT 02-04-top-strip");
    sleep(cx, 1.).await;
    log(dir, shot("08-top-buttons-09-switch-song"));
    sleep(cx, 0.6).await;
    press(view, cx, dir, true).await;
    sleep(cx, 0.12).await;
    log(dir, shot("09-switch-sliding"));
    let _ = wait(view, cx, Duration::from_secs(15), |v, _| {
        (v.video.frames_shown > 5).then_some(())
    })
    .await;
    sleep(cx, 0.8).await;
    log(dir, shot("09-switch-video-10-card"));
    sleep(cx, 0.6).await;
    let _ = view.update(cx, |v, cx| {
        v.settings.immersive_cover = true;
        cx.notify();
    });
    sleep(cx, 0.8).await;
    log(dir, shot("10-video-immersive"));
    sleep(cx, 0.6).await;
    press(view, cx, dir, false).await;
    let _ = wait(view, cx, Duration::from_secs(15), |v, _| {
        v.playback
            .current
            .as_ref()
            .is_some_and(|c| !needle_core::video::is_video(&c.track))
            .then_some(())
    })
    .await;
    sleep(cx, 1.).await;
    let _ = view.update(cx, |v, cx| {
        v.big_side = super::now_playing::Side::Lyrics;
        cx.notify();
    });
    sleep(cx, 1.).await;
    log(dir, shot("03-cover-under-pane"));
    sleep(cx, 0.6).await;
    let _ = view.update(cx, |v, cx| {
        v.big_side = super::now_playing::Side::None;
        v.toggle_big_more(true);
        cx.notify();
    });
    sleep(cx, 0.8).await;
    log(dir, shot("15-more-look-row"));
    sleep(cx, 0.6).await;
    // Full screen from the top strip's new button, for a song.
    let _ = view.update_in(cx, |v, window, cx| {
        v.close_big_more();
        v.set_immersive(true, window, cx);
    });
    sleep(cx, 1.).await;
    let full = view.update(cx, |v, _| v.immersive).unwrap_or(false);
    log(dir, format!("full screen for a song: {full}"));
    log(dir, shot("01-full-screen-song"));
    sleep(cx, 0.6).await;
    let _ = view.update_in(cx, |v, window, cx| v.set_immersive(false, window, cx));
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// The Song | Video switch (DESIGN part 17), both ways, in the big player: from the press, the
/// first change on the screen (the fade begins), the first live frame, and the other version
/// heard (the switch done); GPUI's frame log has a phase for each.
async fn switch_fast_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
) {
    let Some(song) = songs.iter().find(|s| s.video_id == "v9").cloned() else {
        log(dir, "no song with v9");
        return;
    };
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        v.big_side = super::now_playing::Side::None;
        v.settings.immersive_cover = false;
        cx.notify();
    });
    for round in 0..2 {
        let _ = view.update(cx, |v, _| {
            v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
        });
        let _ = wait(view, cx, Duration::from_secs(30), |v, _| {
            (v.playback.playing && v.playback.position > 1.).then_some(())
        })
        .await;
        // The player in view a while (its other version is made ready).
        sleep(cx, 3.).await;
        for to_video in [true, false] {
            let name = format!(
                "switch {} (round {})",
                if to_video {
                    "to the video"
                } else {
                    "to the song"
                },
                round + 1
            );
            let shots = std::env::var_os("NEEDLE_E2E_SHOTS").is_some();
            if shots {
                log(dir, format!("SHOT {}-before", shot_name(&name)));
                sleep(cx, 0.4).await;
            }
            let shown_before = view.update(cx, |v, _| v.video.frames_shown).unwrap_or(0);
            frames_start();
            gpui::frame_log_phase(&name);
            let pressed = Instant::now();
            press(view, cx, dir, to_video).await;
            let (mut change, mut drawn, mut live, mut heard) = (None, None, None, None);
            // The engine counts from 0 again when it starts: a frame after the lowest count.
            let mut low = shown_before;
            // This loop runs on the drawing thread every 5 ms: a late turn is the thread blocked.
            let (mut turn, mut blocked) = (Instant::now(), 0f64);
            // The fade alone (250 ms and 2 frames) in GPUI's log; then the rest.
            let mut faded = false;
            while pressed.elapsed() < Duration::from_secs(8) {
                if !faded && pressed.elapsed() > Duration::from_millis(259) {
                    faded = true;
                    gpui::frame_log_phase(&format!("{name}, after the fade"));
                    if shots {
                        log(dir, format!("SHOT {}-at-300ms", shot_name(&name)));
                    }
                }
                blocked = blocked.max(turn.elapsed().as_secs_f64() * 1000. - 5.);
                turn = Instant::now();
                let state = view
                    .update(cx, |v, _| {
                        let fading = (v.video.picture_changing(), v.video.picture_drawn());
                        let frames = v.video.frames_shown;
                        let done = v.playback.switch == needle_core::audio::SwitchState::None
                            && v.playback.current.as_ref().is_some_and(|c| {
                                needle_core::video::is_video(&c.track) == to_video
                            });
                        (fading, frames, done)
                    })
                    .unwrap_or(((false, false), 0, false));
                let at = pressed.elapsed().as_secs_f64() * 1000.;
                if change.is_none() && state.0.0 {
                    change = Some(at);
                }
                if drawn.is_none() && state.0.1 {
                    drawn = Some(at);
                }
                low = low.min(state.1);
                if to_video && live.is_none() && state.1 > low {
                    live = Some(at);
                }
                if heard.is_none() && state.2 {
                    heard = Some(at);
                }
                if heard.is_some()
                    && (!to_video || live.is_some())
                    && pressed.elapsed() > Duration::from_millis(800)
                {
                    break;
                }
                sleep(cx, 0.005).await;
            }
            gpui::frame_log_phase("idle");
            let frames = frames_take();
            let ms = |v: Option<f64>| v.map_or("never".to_string(), |v| format!("{v:.0} ms"));
            log(
                dir,
                format!(
                    "{name}: the picture changes {} (first drawn {}), the first live frame {}, the other version heard {}; {} app frames; the drawing thread blocked at most {blocked:.0} ms",
                    ms(change),
                    ms(drawn),
                    if to_video { ms(live) } else { "-".into() },
                    ms(heard),
                    frames.len()
                ),
            );
            log(dir, format!("  parts (mean/longest): {}", parts_take()));
            sleep(cx, 1.).await;
            if shots {
                log(dir, format!("SHOT {}-after", shot_name(&name)));
            }
            sleep(cx, 1.5).await;
        }
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// A picture's file name from a case's name ("video, card, open" -> "video-card-open").
fn shot_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// The big player's opening and closing (DESIGN part 17), frame by frame, for each case.
async fn fast_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    songs: &[CatalogueSong],
    videos: &[catalogue::CatalogueVideo],
) {
    if let Some((sw, sh)) = std::env::var("NEEDLE_E2E_SIZE").ok().and_then(|s| {
        let (w, h) = s.split_once('x')?;
        Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
    }) {
        let _ = view.update_in(cx, |_, window, _| {
            window.resize(gpui::size(gpui::px(sw), gpui::px(sh)))
        });
        sleep(cx, 1.).await;
    }
    // The search before opened the big player: closed, the first press opens it.
    let _ = view.update(cx, |v, cx| {
        v.big = false;
        cx.notify();
    });
    sleep(cx, 1.).await;
    // The covers' copies for this size made first (as on a page seen before), unless
    // `NEEDLE_E2E_COLD` asks for the first time: until none is made for 1.5 s, 20 s at most.
    if std::env::var_os("NEEDLE_E2E_COLD").is_none() {
        let start = Instant::now();
        let (mut last, mut since) = (super::thumbs::made(), Instant::now());
        while start.elapsed() < Duration::from_secs(20)
            && since.elapsed() < Duration::from_millis(1500)
        {
            sleep(cx, 0.1).await;
            let now = super::thumbs::made();
            if now != last {
                (last, since) = (now, Instant::now());
            }
        }
        log(dir, format!("covers' copies made before the run: {last}"));
    }
    // The display's frame time, from a steady run of frames.
    frames_start();
    let _ = view.update(cx, |v, cx| {
        v.frames_until = Some(Instant::now() + Duration::from_millis(600));
        cx.notify();
    });
    sleep(cx, 0.8).await;
    let steady = frames_take();
    let mut gaps: Vec<f64> = steady
        .windows(2)
        .map(|w| w[1].0.duration_since(w[0].0).as_secs_f64() * 1000.)
        .filter(|g| *g > 2.)
        .collect();
    gaps.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // The display's own frame time when given (NEEDLE_E2E_FRAME_MS: a test window off the
    // screens is not paced by it), else the steady run's.
    let frame_ms = std::env::var("NEEDLE_E2E_FRAME_MS")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or_else(|| gaps.get(gaps.len() / 2).copied().unwrap_or(16.7).max(4.));
    log(dir, format!("frame time: {frame_ms:.2} ms"));
    let library_song = view
        .update(cx, |v, _| {
            v.library
                .find("Tide Shape", 5)
                .ok()
                .and_then(|f| f.songs.into_iter().next())
                .or_else(|| {
                    v.library
                        .find("Opening", 5)
                        .ok()
                        .and_then(|f| f.songs.into_iter().next())
                })
        })
        .ok()
        .flatten();
    let source_song = songs.iter().find(|s| s.video_id.is_empty()).cloned();
    let video = videos
        .iter()
        .position(|v| v.id == "v1")
        .map(|i| videos[i..=i].to_vec());
    // One press, then frames until the motion ends (and a little after).
    async fn motion(
        view: &View,
        cx: &mut AsyncWindowContext,
        dir: &std::path::Path,
        name: &str,
        open: bool,
        frame_ms: f64,
    ) {
        sleep(cx, 0.6).await;
        // A click, as a real press is (a key opens it with no motion).
        super::motion::mouse_started();
        frames_start();
        gpui::frame_log_phase(name);
        let pressed = Instant::now();
        let _ = view.update(cx, |v, cx| {
            v.big = open;
            cx.notify();
        });
        sleep(cx, 0.08).await;
        // The motion's planned end (its start and length, as the app keeps them), and one frame
        // after it (the frame that ends it); a frame drawn later is not the motion's.
        let planned = view
            .update(cx, |v, _| {
                let (_, since, ms) = v.big_from;
                since + Duration::from_secs_f64((ms as f64 + 2. * frame_ms) / 1000.)
            })
            .unwrap_or_else(|_| Instant::now());
        // GPUI's own frame log: this motion's phase ends at its planned end.
        let wait_for = planned.saturating_duration_since(Instant::now());
        sleep(cx, wait_for.as_secs_f64()).await;
        gpui::frame_log_phase("idle");
        let _ = wait(view, cx, Duration::from_secs(3), |v, _| {
            (!v.big_moving).then_some(())
        })
        .await;
        let ended = planned.min(Instant::now());
        sleep(cx, 0.15).await;
        let frames: Vec<_> = frames_take()
            .into_iter()
            .filter(|(at, _)| *at <= ended)
            .collect();
        log(dir, frame_report(name, pressed, &frames, frame_ms));
        log(dir, format!("  parts (mean/longest): {}", parts_take()));
        // `NEEDLE_E2E_SHOTS`: a picture of each opened big player, at rest.
        if open && std::env::var_os("NEEDLE_E2E_SHOTS").is_some() {
            log(dir, format!("SHOT {}", shot_name(name)));
            sleep(cx, 0.4).await;
        }
    }
    let cases: [(&str, bool, bool); 4] = [
        ("card", false, false),
        ("immersive", true, false),
        ("card, pane open", false, true),
        ("immersive, pane open", true, true),
    ];
    for (what, item) in [("file song", 0), ("source song", 1), ("video", 2)] {
        let started = view
            .update(cx, |v, _| match item {
                0 => library_song
                    .clone()
                    .map(|t| v.play_tracks(vec![t], "From the test"))
                    .is_some(),
                1 => source_song
                    .clone()
                    .map(|s| v.play_catalogue(std::slice::from_ref(&s), 0, "From the test"))
                    .is_some(),
                _ => video
                    .clone()
                    .map(|l| v.play_videos(&l, 0, "From the test"))
                    .is_some(),
            })
            .unwrap_or(false);
        if !started {
            log(dir, format!("{what}: none in the test data"));
            continue;
        }
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.playback.playing && v.playback.position > 0.5).then_some(())
        })
        .await;
        if item == 2 {
            let _ = wait(view, cx, Duration::from_secs(15), |v, _| {
                (v.video.frames_shown > 10).then_some(())
            })
            .await;
        }
        for (case, immersive, pane) in cases {
            let _ = view.update(cx, |v, cx| {
                v.settings.immersive_cover = immersive;
                v.big_side = if pane {
                    super::now_playing::Side::Lyrics
                } else {
                    super::now_playing::Side::None
                };
                cx.notify();
            });
            motion(
                view,
                cx,
                dir,
                &format!("{what}, {case}, open"),
                true,
                frame_ms,
            )
            .await;
            motion(
                view,
                cx,
                dir,
                &format!("{what}, {case}, close"),
                false,
                frame_ms,
            )
            .await;
        }
        // Full screen in and out (from the big player).
        let _ = view.update(cx, |v, cx| {
            v.settings.immersive_cover = false;
            v.big_side = super::now_playing::Side::None;
            v.big = true;
            cx.notify();
        });
        sleep(cx, 1.).await;
        for on in [true, false] {
            frames_start();
            let pressed = Instant::now();
            super::motion::mouse_started();
            gpui::frame_log_phase(&format!(
                "{what}, full screen {}",
                if on { "in" } else { "out" }
            ));
            let _ = view.update_in(cx, |v, window, cx| v.set_immersive(on, window, cx));
            sleep(cx, 0.4).await;
            gpui::frame_log_phase("idle");
            sleep(cx, 0.6).await;
            let ended = Instant::now();
            sleep(cx, 0.2).await;
            let frames: Vec<_> = frames_take()
                .into_iter()
                .filter(|(at, _)| *at <= ended)
                .collect();
            log(
                dir,
                frame_report(
                    &format!("{what}, full screen {}", if on { "in" } else { "out" }),
                    pressed,
                    &frames,
                    frame_ms,
                ),
            );
        }
        let _ = view.update(cx, |v, cx| {
            v.big = false;
            cx.notify();
        });
        sleep(cx, 0.6).await;
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

/// Where Search's rows and heads were last drawn (their top, in window pixels), while a run
/// asks (`search_arrive_run`): for "nothing jumps".
pub static PLACES: std::sync::Mutex<Option<std::collections::HashMap<String, f32>>> =
    std::sync::Mutex::new(None);

pub fn note_place(key: &str, top: f32) {
    if let Some(map) = PLACES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.insert(key.to_string(), top);
    }
}

fn place(key: &str) -> Option<f32> {
    PLACES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(key).copied())
}

/// One search with a slow source (the test server holds its answer): pictures at the press,
/// 150 ms and 350 ms after, at the arrival and 200 ms after; the places of the library's first
/// row and of the source's head before and after the arrival.
async fn search_arrive_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    *PLACES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Default::default());
    let words = std::env::var("NEEDLE_E2E_QUERY").unwrap_or_else(|_| "night".into());
    let _ = view.update_in(cx, |v, window, cx| v.navigate(Page::Search, window, cx));
    sleep(cx, 2.).await;
    // A first search and back (the library's first look is slower in a fresh copy).
    for text in ["harbour", ""] {
        let text = text.to_string();
        let _ = view.update_in(cx, |v, window, cx| {
            v.search.update(cx, |s, cx| s.set_value(text, window, cx));
            v.run_find(cx);
        });
        sleep(cx, 4.).await;
    }
    let pressed = Instant::now();
    let _ = view.update_in(cx, |v, window, cx| {
        v.search
            .update(cx, |s, cx| s.set_value(words.clone(), window, cx));
        v.run_find(cx);
    });
    log(dir, "PRESS");
    let quick = |name: &str| format!("SHOT {name}");
    log(dir, quick("search-arrive-0ms"));
    // Down to where the source's group comes (under the library's results).
    let down = std::env::var("NEEDLE_E2E_SEARCH_SCROLL")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(0.);
    for ms in [150u64, 350, 850] {
        if ms == 850 {
            // The placeholders are there from the ask (after the typing pause) + 300 ms.
            let wait = Duration::from_millis(820).saturating_sub(pressed.elapsed());
            sleep(cx, wait.as_secs_f64()).await;
            let _ = view.update(cx, |v, cx| {
                v.page_scroll
                    .set_offset(gpui::point(gpui::px(0.), gpui::px(-down)));
                cx.notify();
            });
        }
        let wait = Duration::from_millis(ms).saturating_sub(pressed.elapsed());
        sleep(cx, wait.as_secs_f64()).await;
        log(dir, quick(&format!("search-arrive-{ms}ms")));
    }
    let first = view
        .update(cx, |v, _| {
            v.found
                .as_ref()
                .and_then(|f| f.songs.first().map(|t| t.id.clone()))
        })
        .ok()
        .flatten();
    log(dir, format!("library songs: {}", first.is_some()));
    let places = |label: &str| {
        let row = first.as_deref().and_then(place);
        let head = place("head:sample-catalogue");
        format!(
            "{label}: the library's first row at y={:?}, the source's head at y={:?}",
            row, head
        )
    };
    let wait_more = Duration::from_millis(1500).saturating_sub(pressed.elapsed());
    sleep(cx, wait_more.as_secs_f64()).await;
    log(dir, places("1.5 s after the press (before the arrival)"));
    let arrived = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.cat.waiting.is_empty() && !v.cat.search.is_empty()).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "the source answered: {} after {} ms",
            arrived.is_some(),
            pressed.elapsed().as_millis()
        ),
    );
    log(dir, quick("search-arrive-arrival"));
    sleep(cx, 0.2).await;
    log(dir, quick("search-arrive-after-200ms"));
    log(dir, places("200 ms after the arrival"));
    sleep(cx, 1.5).await;
    *PLACES.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

async fn switch_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, plan: &str) {
    if plan == "search-arrive" {
        search_arrive_run(view, cx, dir).await;
        return;
    }
    let host = view.update(cx, |v, _| v.plugins.clone()).ok();
    let Some(host) = host else { return };
    let real = plan.strip_prefix("real:").map(str::to_string);
    let words = real.clone().unwrap_or_else(|| match plan {
        "pictures" => "harbour lights".into(),
        "colours" => "o".into(),
        p if p.starts_with("glow") => "o".into(),
        "time-text" => "low lantern".into(),
        "switch-fast" | "batch-a" | "glance" => "harbour lights again".into(),
        _ => "field choir".into(),
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let found: Vec<catalogue::SourceResults> = catalogue::all(&host)
            .into_iter()
            .filter(|s| {
                let info = s.info();
                info.capabilities.search && super::catalogue_ui::may_ask(&info)
            })
            .map(|s| catalogue::SourceResults {
                source: s.info(),
                results: s
                    .search(&words, &[catalogue::Kind::Song, catalogue::Kind::Video], 0)
                    .map_err(|e| format!("{e:#}")),
            })
            .collect();
        let _ = tx.send(found);
    });
    let found = loop {
        if let Ok(found) = rx.try_recv() {
            break found;
        }
        sleep(cx, 0.25).await;
    };
    let results: Vec<catalogue::SearchResults> =
        found.into_iter().filter_map(|g| g.results.ok()).collect();
    let songs: Vec<CatalogueSong> = results.iter().flat_map(|r| r.songs.clone()).collect();
    let videos: Vec<catalogue::CatalogueVideo> =
        results.iter().flat_map(|r| r.videos.clone()).collect();
    log(
        dir,
        format!("search: {} songs, {} videos", songs.len(), videos.len()),
    );
    let _ = view.update(cx, |v, cx| {
        v.big = true;
        cx.notify();
    });
    if std::env::var_os("NEEDLE_E2E_LIVEA1").is_some() {
        live_a1_run(view, cx, dir).await;
        return;
    }
    if std::env::var_os("NEEDLE_E2E_LIVE5").is_some() {
        live5_run(view, cx, dir, &songs).await;
        return;
    }
    if real.is_some() {
        // One song that has a video: to Video and back, once each.
        let Some(song) = songs.iter().find(|s| !s.video_id.is_empty()).cloned() else {
            log(dir, "no song with a video");
            return;
        };
        let _ = view.update(cx, |v, _| {
            v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
        });
        log(dir, format!("pressed song \"{}\"", song.title));
        let on = wait(view, cx, Duration::from_secs(30), |v, _| {
            (v.playback.playing && v.playback.position > 0.5).then_some(())
        })
        .await;
        log(dir, format!("the song plays: {}", on.is_some()));
        sleep(cx, 4.).await;
        log_switch(view, cx, dir, "before").await;
        let pressed = Instant::now();
        press(view, cx, dir, true).await;
        let frame = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.video.frames_shown > 0).then_some(())
        })
        .await;
        log(
            dir,
            format!(
                "  the first frame: {} after {:.2}s",
                frame.is_some(),
                pressed.elapsed().as_secs_f64()
            ),
        );
        until_switched(view, cx, dir, true, pressed).await;
        sleep(cx, 1.).await;
        log_switch(view, cx, dir, "as a video").await;
        // What the video shows of its song (DESIGN part 14): its names, its total, its lyrics.
        let _ = wait(view, cx, Duration::from_secs(10), |v, _| {
            v.lyrics.as_ref().map(|_| ())
        })
        .await;
        if let Ok(l) = view.update(cx, |v, _| shared_line(v)) {
            log(dir, format!("  the video shares: {l}"));
        }
        shot(cx, dir, "switch-real-video").await;
        sleep(cx, 4.).await;
        let pressed = Instant::now();
        press(view, cx, dir, false).await;
        until_switched(view, cx, dir, false, pressed).await;
        sleep(cx, 1.).await;
        log_switch(view, cx, dir, "as the song").await;
        shot(cx, dir, "switch-real-song").await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
        return;
    }
    if plan == "colours" {
        colours_run(view, cx, dir, &songs, &videos).await;
        return;
    }
    if plan == "time-text" {
        time_text_run(view, cx, dir, &songs).await;
        return;
    }
    if plan == "batch-a" {
        batch_a_run(view, cx, dir, &songs).await;
        return;
    }
    if plan == "glance" {
        glance_run(view, cx, dir, &songs).await;
        return;
    }
    if plan == "paused" {
        paused_run(view, cx, dir, &videos).await;
        return;
    }
    if plan == "covers" {
        covers_run(view, cx, dir).await;
        return;
    }
    if plan == "shapes" {
        shapes_run(view, cx, dir, &videos).await;
        return;
    }
    if plan == "switch-fast" {
        switch_fast_run(view, cx, dir, &songs).await;
        return;
    }
    if plan == "fast" {
        fast_run(view, cx, dir, &songs, &videos).await;
        return;
    }
    if let Some(mode) = plan.strip_prefix("player") {
        player_run(view, cx, dir, mode, &videos).await;
        return;
    }
    if plan == "artist" {
        artist_run(view, cx, dir).await;
        return;
    }
    if plan == "history" {
        history_run(view, cx, dir, &songs).await;
        return;
    }
    if let Some(mode) = plan.strip_prefix("glow-") {
        glow_run(view, cx, dir, mode, &songs, &videos).await;
        return;
    }
    if plan == "pages" {
        pages_run(view, cx, dir, &videos).await;
        return;
    }
    if plan == "pictures" {
        // The control while the video gets ready (a slow server), and the fade in its middle
        // (NEEDLE_FADE_MS makes it longer).
        let Some(song) = songs.iter().find(|s| s.video_id == "v9").cloned() else {
            log(dir, "no song with the long video");
            return;
        };
        let _ = view.update(cx, |v, _| {
            v.play_catalogue(std::slice::from_ref(&song), 0, "From the test")
        });
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.playback.playing && v.playback.position > 1.5).then_some(())
        })
        .await;
        sleep(cx, 1.5).await;
        let pressed = Instant::now();
        press(view, cx, dir, true).await;
        sleep(cx, 0.8).await;
        log_switch(view, cx, dir, "getting ready").await;
        shot(cx, dir, "switch-getting-ready").await;
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            v.playback
                .current
                .as_ref()
                .is_some_and(|c| needle_core::video::is_video(&c.track))
                .then_some(())
        })
        .await;
        log(
            dir,
            format!(
                "the blend began after {:.2}s",
                pressed.elapsed().as_secs_f64()
            ),
        );
        // Back to the song, then to the video again: the picture right as its blend begins.
        sleep(cx, 2.).await;
        press(view, cx, dir, false).await;
        let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
            (v.playback.switch == needle_core::audio::SwitchState::None
                && v.playback
                    .current
                    .as_ref()
                    .is_some_and(|c| !needle_core::video::is_video(&c.track)))
            .then_some(())
        })
        .await;
        sleep(cx, 5.).await;
        press(view, cx, dir, true).await;
        let started = Instant::now();
        loop {
            let into = view
                .update(cx, |v, _| {
                    v.playback
                        .current
                        .as_ref()
                        .is_some_and(|c| needle_core::video::is_video(&c.track))
                })
                .unwrap_or(true);
            if into || started.elapsed() > Duration::from_secs(10) {
                break;
            }
            sleep(cx, 0.02).await;
        }
        log(dir, "SHOT switch-mid-fade");
        sleep(cx, 5.).await;
        let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
        return;
    }
    let video = |id: &str| videos.iter().position(|v| v.id == id);
    let (Some(v1), Some(v2), Some(v5)) = (video("v1"), video("v2"), video("v5")) else {
        log(dir, "the made-up videos are missing");
        return;
    };
    // 1. The same length (20 s and 20 s): the same second, both ways.
    let list = videos.clone();
    let _ = view.update(cx, |v, _| v.play_videos(&list[v1..=v1], 0, "From the test"));
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.video.frames_shown > 0 && v.playback.position > 0.5).then_some(())
    })
    .await;
    sleep(cx, 4.).await;
    log_switch(view, cx, dir, "1. the video, same length").await;
    let pressed = Instant::now();
    press(view, cx, dir, false).await;
    until_switched(view, cx, dir, false, pressed).await;
    log_switch(view, cx, dir, "  as the song").await;
    sleep(cx, 3.).await;
    log_switch(view, cx, dir, "  the song, before the press").await;
    let pressed = Instant::now();
    press(view, cx, dir, true).await;
    let frame = wait(view, cx, Duration::from_secs(10), |v, _| {
        (v.video.frames_shown > 0).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "  the first frame: {} after {:.2}s",
            frame.is_some(),
            pressed.elapsed().as_secs_f64()
        ),
    );
    until_switched(view, cx, dir, true, pressed).await;
    sleep(cx, 0.6).await;
    log_switch(view, cx, dir, "  as the video again").await;
    // 2. A second press before the blend: it turns round, nothing changes.
    sleep(cx, 1.).await;
    press(view, cx, dir, false).await;
    press(view, cx, dir, true).await;
    sleep(cx, 2.).await;
    log_switch(view, cx, dir, "2. two presses at once").await;
    // 3. A second press in the blend: it blends back.
    press(view, cx, dir, false).await;
    let blending = wait(view, cx, Duration::from_secs(5), |v, _| {
        (v.playback.switch == needle_core::audio::SwitchState::Blending).then_some(())
    })
    .await;
    log(dir, format!("  blending: {}", blending.is_some()));
    press(view, cx, dir, true).await;
    sleep(cx, 2.).await;
    log_switch(view, cx, dir, "3. a press in the blend").await;
    // 4. Another length (a 20 s video, its song 3:51): the beginning.
    let list = videos.clone();
    let _ = view.update(cx, |v, _| v.play_videos(&list[v2..=v2], 0, "From the test"));
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.video.frames_shown > 0 && v.playback.position > 0.5).then_some(())
    })
    .await;
    sleep(cx, 5.).await;
    log_switch(view, cx, dir, "4. the video, another length").await;
    let pressed = Instant::now();
    press(view, cx, dir, false).await;
    until_switched(view, cx, dir, false, pressed).await;
    sleep(cx, 0.6).await;
    log_switch(view, cx, dir, "  as the song").await;
    sleep(cx, 2.).await;
    let pressed = Instant::now();
    press(view, cx, dir, true).await;
    until_switched(view, cx, dir, true, pressed).await;
    sleep(cx, 0.6).await;
    log_switch(view, cx, dir, "  as the video again").await;
    // 5. A refused other version: the video plays on, one line says why.
    let list = videos.clone();
    let _ = view.update(cx, |v, _| v.play_videos(&list[v5..=v5], 0, "From the test"));
    let _ = wait(view, cx, Duration::from_secs(20), |v, _| {
        (v.video.frames_shown > 0 && v.playback.position > 0.5).then_some(())
    })
    .await;
    sleep(cx, 2.).await;
    press(view, cx, dir, false).await;
    sleep(cx, 3.).await;
    log_switch(view, cx, dir, "5. a refused song").await;
    if let Ok(toast) = view.update(cx, |v, _| v.toast_text()) {
        log(dir, format!("  the line: {toast:?}"));
    }
    let _ = view.update(cx, |v, _| v.player.send(Command::Stop));
}

async fn replay_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    // After a new start: crossfade on (4 s), two library songs of the source, a seek to 9 s
    // before the end of the first, its end into the second by itself, a 2-minute pause.
    let _ = view.update(cx, |v, _| {
        v.settings.crossfade = 4.;
        v.configure();
    });
    let tracks = view
        .update(cx, |v, _| {
            v.library
                .search_page("path starts with \"source://\" order by title", 0, 2)
                .ok()
                .map(|p| p.tracks)
        })
        .ok()
        .flatten()
        .unwrap_or_default();
    if tracks.len() < 2 {
        log(dir, "fewer than 2 library songs from a source");
        return;
    }
    let (title, first) = (tracks[0].title.clone(), tracks[0].id.clone());
    let pressed = Instant::now();
    let _ = view.update(cx, |v, _| v.play_tracks(tracks, "From the test"));
    log(
        dir,
        format!("after a new start, pressed library song \"{title}\" (crossfade 4 s on)"),
    );
    let started = wait(view, cx, Duration::from_secs(60), |v, _| {
        let p = &v.playback;
        if p.playing && p.position > 0.3 {
            Some(None)
        } else {
            p.error.clone().map(Some)
        }
    })
    .await;
    log(
        dir,
        format!(
            "started: {started:?} after {:.1}s",
            pressed.elapsed().as_secs_f64()
        ),
    );
    log_now(view, cx, dir).await;
    let length = view
        .update(cx, |v, _| {
            v.playback.current.as_ref().map_or(0., |c| c.track.duration)
        })
        .unwrap_or(0.);
    seek_and_check(view, cx, dir, (length - 9.).max(1.)).await;
    let ended = Instant::now();
    let changed = wait(view, cx, Duration::from_secs(40), |v, _| {
        let p = &v.playback;
        (p.current.as_ref().is_some_and(|c| c.track.id != first) && p.playing && p.position > 0.3)
            .then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "the song ended into the next by itself: {} after {:.1}s",
            changed.is_some(),
            ended.elapsed().as_secs_f64()
        ),
    );
    log_now(view, cx, dir).await;
    let at = view.update(cx, |v, _| v.playback.position).unwrap_or(0.);
    let _ = view.update(cx, |v, _| v.player.send(Command::Toggle));
    sleep(cx, 1.).await;
    let paused = view.update(cx, |v, _| !v.playback.playing).unwrap_or(false);
    log(dir, format!("paused at {at:.1}s: {paused}; waiting 120 s"));
    sleep(cx, 120.).await;
    let held = view.update(cx, |v, _| v.playback.position).unwrap_or(0.);
    let _ = view.update(cx, |v, _| v.player.send(Command::Toggle));
    let resumed = Instant::now();
    let going = wait(view, cx, Duration::from_secs(45), |v, _| {
        (v.playback.playing && v.playback.position > held + 1.).then_some(())
    })
    .await;
    log(
        dir,
        format!(
            "after the pause the place was {held:.1}s; resumed and moving again: {} after {:.1}s",
            going.is_some(),
            resumed.elapsed().as_secs_f64()
        ),
    );
    log_now(view, cx, dir).await;
    let _ = view.update(cx, |v, _| {
        v.settings.crossfade = 0.;
        v.configure();
        v.player.send(Command::Stop);
    });
}

/// `NEEDLE_E2E_PAGES`: one picture each of the list pages in glass (Songs with a row chosen,
/// Albums, an album, Artists, Artists narrow with the Details panel, an album in the light
/// look). Nothing plays.
async fn list_pages_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path) {
    let shot = |name: &str| log(dir, format!("SHOT {name}"));
    // A short Songs list: the cover square, the count line, the shelf under it.
    let _ = view.update_in(cx, |v, window, cx| {
        window.resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        v.navigate(Page::Songs, window, cx);
    });
    sleep(cx, 2.).await;
    let _ = view.update_in(cx, |v, window, cx| {
        v.search
            .update(cx, |s, cx| s.set_value("Harbor", window, cx));
        v.refresh(cx);
    });
    sleep(cx, 3.).await;
    shot("45-songs-short-shelf");
    sleep(cx, 0.4).await;
    // An album whose artist has another: "More by".
    let _ = view.update_in(cx, |v, window, cx| {
        v.search.update(cx, |s, cx| s.set_value("", window, cx));
        v.refresh(cx);
        v.navigate(Page::Albums, window, cx);
    });
    sleep(cx, 2.5).await;
    let album = view
        .update(cx, |v, _| {
            v.groups
                .iter()
                .find(|g| g.subtitle.contains("Juniper Hale"))
                .map(|g| g.page.clone())
        })
        .ok()
        .flatten();
    if let Some(album) = album {
        let _ = view.update_in(cx, |v, window, cx| v.navigate(album.clone(), window, cx));
        sleep(cx, 3.).await;
        shot("45-album-more-by");
        sleep(cx, 0.4).await;
    }
}

/// A plugin's web sign-in, end to end (`NEEDLE_E2E_SIGN_IN` = the plugin's id; with
/// `NEEDLE_TEST_SIGN_IN_PAGES` its pages are the made-up site in the app): the window opens,
/// the done page's cookies go to the plugin, the account is in, Home loads again, the window's
/// folder goes; sign-out; then a window closed before the done page. The cookie text is never
/// logged (only whether a made-up value is anywhere in the logs).
async fn sign_in_run(
    view: &View,
    cx: &mut AsyncWindowContext,
    dir: &std::path::Path,
    plugin: &str,
) {
    use needle_core::web_sign_in;
    let account = || web_sign_in::account(plugin);
    let plugins = view
        .update(cx, |v, _| {
            v.plugins
                .plugins()
                .into_iter()
                .map(|p| {
                    format!(
                        "{} on={} error={:?} catalogue={}",
                        p.manifest.id,
                        p.enabled,
                        p.error,
                        p.catalogue.is_some()
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    log(dir, format!("sign-in: plugins: {plugins:?}"));
    let a = account();
    log(
        dir,
        format!(
            "sign-in: before: signed_in={} web_sign_in={} changes={} site={:?}",
            a.signed_in,
            a.web_sign_in.is_some(),
            a.changes,
            a.site
        ),
    );
    let state = |view: &View, cx: &mut AsyncWindowContext| {
        view.update(cx, |v, _| {
            let s = v
                .web_sign_ins
                .states
                .get(plugin)
                .cloned()
                .unwrap_or_default();
            let home: Vec<String> = v
                .cat
                .home
                .iter()
                .flat_map(|(_, h)| h.shelves.iter().map(|s| s.title.clone()))
                .collect();
            (s.signing_in, s.window_open, s.line, home)
        })
        .unwrap_or_default()
    };
    log(
        dir,
        format!("sign-in: Home before: {:?}", state(view, cx).3),
    );
    // The one look at a real sign-in page (`NEEDLE_E2E_SIGN_IN_LOOK` = seconds): the window
    // opens on the screen, nobody types, and it is closed after that long.
    if let Some(look) = std::env::var("NEEDLE_E2E_SIGN_IN_LOOK")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        let _ = view.update(cx, |v, cx| v.start_web_sign_in(plugin, "YouTube Music", cx));
        let mut seen = None;
        let started = Instant::now();
        while started.elapsed().as_secs_f64() < look {
            sleep(cx, 0.25).await;
            let (signing, open, line, _) = state(view, cx);
            if seen.as_ref() != Some(&(signing, open, line.clone())) {
                log(
                    dir,
                    format!(
                        "sign-in look: {:.1} s: signing_in={signing} window_open={open} line={line:?}",
                        started.elapsed().as_secs_f32()
                    ),
                );
                seen = Some((signing, open, line));
            }
        }
        let _ = view.update(cx, |v, _| v.press_sign_in_close());
        sleep(cx, 2.).await;
        let (signing, open, line, _) = state(view, cx);
        log(
            dir,
            format!(
                "sign-in look: closed: signing_in={signing} window_open={open} line={line:?} folder there={}",
                dir.join("web-sign-in").exists()
            ),
        );
        return;
    }
    let started = Instant::now();
    let _ = view.update(cx, |v, cx| v.start_web_sign_in(plugin, "Pretend Tube", cx));
    let mut last = None;
    while started.elapsed() < Duration::from_secs(40) {
        sleep(cx, 0.1).await;
        let (signing, open, line, _) = state(view, cx);
        let a = account();
        let now = (signing, open, line.clone(), a.signed_in);
        if last.as_ref() != Some(&now) {
            log(
                dir,
                format!(
                    "sign-in: {:.1} s: signing_in={signing} window_open={open} line={line:?} signed_in={} changes={}",
                    started.elapsed().as_secs_f32(),
                    a.signed_in,
                    a.changes
                ),
            );
            last = Some(now);
        }
        if a.signed_in && !signing {
            break;
        }
    }
    sleep(cx, 2.5).await;
    log(dir, format!("sign-in: Home after: {:?}", state(view, cx).3));
    // The heart on the account's songs: one the source takes, one it refuses.
    let songs: Vec<needle_core::model::Track> = view
        .update(cx, |v, _| {
            v.cat
                .home
                .iter()
                .flat_map(|(_, h)| h.shelves.iter().flat_map(|s| s.songs.iter()))
                .map(needle_core::catalogue::song_track)
                .collect()
        })
        .unwrap_or_default();
    for track in songs.iter().take(2) {
        let before = view
            .update(cx, |v, _| v.hearted(track, 0))
            .unwrap_or_default();
        let _ = view.update(cx, |v, _| v.press_heart(track, 0));
        let shown = view
            .update(cx, |v, _| v.hearted(track, 0))
            .unwrap_or_default();
        sleep(cx, 1.5).await;
        let (after, toast) = view
            .update(cx, |v, _| {
                (
                    v.hearted(track, 0),
                    v.toast.as_ref().map(|t| t.text.clone()),
                )
            })
            .unwrap_or_default();
        log(
            dir,
            format!(
                "sign-in: heart on {}: before={before} at once={shown} after={after} account says={:?} line={toast:?}",
                track.title,
                needle_core::likes::liked(track)
            ),
        );
    }
    // Signed in a while (pictures: `NEEDLE_E2E_SIGN_IN_HOLD` = seconds).
    if let Some(hold) = std::env::var("NEEDLE_E2E_SIGN_IN_HOLD")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        sleep(cx, hold).await;
    }
    log(
        dir,
        format!(
            "sign-in: the window's folder there after: {}",
            dir.join("web-sign-in").exists()
        ),
    );
    // The made-up cookie values must be nowhere in the logs.
    let mut found = vec![];
    for entry in walkdir_logs(dir) {
        if let Ok(text) = std::fs::read_to_string(&entry)
            && (text.contains("made-up-sid") || text.contains("made-up-sapisid"))
        {
            found.push(entry.display().to_string());
        }
    }
    log(
        dir,
        format!("sign-in: logs holding a cookie value: {found:?}"),
    );
    // Sign out.
    let _ = view.update(cx, |v, cx| v.web_sign_out(plugin, cx));
    let out = Instant::now();
    while account().signed_in && out.elapsed() < Duration::from_secs(10) {
        sleep(cx, 0.1).await;
    }
    sleep(cx, 2.5).await;
    let a = account();
    log(
        dir,
        format!(
            "sign-in: after sign-out ({:.1} s): signed_in={} changes={} error={:?}",
            out.elapsed().as_secs_f32(),
            a.signed_in,
            a.changes,
            a.sign_in_error
        ),
    );
    log(
        dir,
        format!("sign-in: Home after sign-out: {:?}", state(view, cx).3),
    );
    if let Some(hold) = std::env::var("NEEDLE_E2E_SIGN_IN_HOLD")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        sleep(cx, hold).await;
    }
    // A window closed before the done page: back to "Sign in…" with a plain line.
    super::web_sign_in::TEST_STAY.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = view.update(cx, |v, cx| v.start_web_sign_in(plugin, "Pretend Tube", cx));
    sleep(cx, 2.).await;
    let _ = view.update(cx, |v, _| v.press_sign_in_close());
    sleep(cx, 1.5).await;
    let (signing, open, line, _) = state(view, cx);
    log(
        dir,
        format!(
            "sign-in: closed early: signing_in={signing} window_open={open} line={line:?} signed_in={}",
            account().signed_in
        ),
    );
}

/// The log files of a data folder (test builds).
fn walkdir_logs(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![dir.join("e2e.log")];
    if let Ok(entries) = std::fs::read_dir(dir.join("logs")) {
        out.extend(entries.filter_map(|e| e.ok().map(|e| e.path())));
    }
    out
}

/// A whole folder into a playlist (`NEEDLE_E2E_FOLDER` = a folder of made-up files): it is
/// read, its songs go into a new empty playlist, again (all there already), then a new
/// playlist that follows the folder.
async fn folder_run(view: &View, cx: &mut AsyncWindowContext, dir: &std::path::Path, folder: &str) {
    let _ = view.update(cx, |v, cx| {
        v.scan_folder(Some(std::path::PathBuf::from(folder)), cx)
    });
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(30) {
        sleep(cx, 0.5).await;
        let n = view
            .update(cx, |v, _| v.library.count().unwrap_or(0))
            .unwrap_or(0);
        if n >= 3 {
            break;
        }
    }
    // The folder as the library keeps it (the Folders page's own path).
    let (count, roots) = view
        .update(cx, |v, _| {
            (
                v.library.count().unwrap_or(0),
                v.library.roots().unwrap_or_default(),
            )
        })
        .unwrap_or_default();
    log(
        dir,
        format!("folder: songs in the library {count}; roots {roots:?}"),
    );
    let kept = roots.first().cloned().unwrap_or_else(|| folder.to_string());
    let folder = kept.trim_end_matches(['\\', '/']);
    let id = crate::uuid_string();
    let _ = view.update(cx, |v, _| {
        let _ = v.library.save_playlist_as(&needle_core::model::Playlist {
            id: id.clone(),
            name: "Mix".into(),
            ..Default::default()
        });
        v.playlists = v.library.playlists().unwrap_or_default();
    });
    let wait = |view: &View, cx: &mut AsyncWindowContext| {
        view.update(cx, |v, _| {
            (
                v.folders_busy.is_empty(),
                v.toast.as_ref().map(|t| t.text.clone()),
            )
        })
        .unwrap_or_default()
    };
    for round in ["first", "again"] {
        let _ = view.update(cx, |v, _| v.add_folder_to_playlist(folder, &id, "Mix"));
        let busy = !wait(view, cx).0;
        let t = Instant::now();
        while !wait(view, cx).0 && t.elapsed() < Duration::from_secs(10) {
            sleep(cx, 0.05).await;
        }
        let (_, line) = wait(view, cx);
        let songs = view
            .update(cx, |v, _| {
                v.playlists
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.track_ids.len())
            })
            .unwrap_or_default();
        log(
            dir,
            format!(
                "folder: {round}: busy at once={busy} took {:.0} ms line={line:?} songs in Mix={songs:?}",
                t.elapsed().as_secs_f64() * 1000.
            ),
        );
    }
    let _ = view.update(cx, |v, _| v.make_folder_playlist(folder, "", true));
    sleep(cx, 1.5).await;
    let (page, made) = view
        .update(cx, |v, _| {
            let page = format!("{:?}", v.page);
            let made = v
                .playlists
                .iter()
                .find(|p| p.query.is_some())
                .map(|p| (p.name.clone(), p.query.clone()));
            (page, made)
        })
        .unwrap_or_default();
    log(
        dir,
        format!("folder: following playlist: {made:?}; page now {page}"),
    );
}
