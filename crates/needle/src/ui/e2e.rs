//! Debug builds only: one end-to-end run of a catalogue plugin in a test copy, the steps a
//! listener takes, each result written with its time to `<library>/e2e.log`. Nothing is
//! pressed with the system's pointer; the steps call what the buttons call.
//!
//! - `NEEDLE_E2E_LINK`: the plugin's list file. It is looked at, added, and turned on.
//! - `NEEDLE_E2E_QUERY`: what Search looks for.
//! - `NEEDLE_E2E_REPLAY=1`: a second start: play the first library song of the plugin again.
//! - `NEEDLE_E2E_PAUSE`: seconds to pause and resume (default 120).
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
        if link.is_none() && !replay {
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
            if replay {
                replay_run(&view, cx, &dir).await;
            } else if let Some(link) = link {
                first_run(&view, cx, &dir, &link, &query, pause).await;
            }
            log(&dir, "END");
        })
        .detach();
    }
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
