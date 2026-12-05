//! A benchmark that walks Needle through its pages by itself, for measuring stutters without
//! anyone at the keyboard. Runs when `NEEDLE_BENCH` is set, together with `NEEDLE_FRAME_LOG`
//! (the frame timing file, a GPUI patch), and closes Needle when it is done. Use a copy of a
//! data folder (`--data-dir`), never the real one: it changes pages and settings.

use super::{AppView, Page, Panel};
use gpui::{
    Context, Modifiers, MouseButton, MouseDownEvent, NavigationDirection, Pixels, PlatformInput,
    Window, point, px,
};
use std::time::Duration;

type Start = fn(&mut AppView, &mut Window, &mut Context<AppView>);
type Tick = fn(&mut AppView, u32, &mut Window, &mut Context<AppView>);

/// One step: its name in the log, what it does first, and what it does on each tick.
struct Step {
    name: &'static str,
    start: Start,
    tick: Option<Tick>,
}

const STEP: Duration = Duration::from_secs(4);
const TICK: Duration = Duration::from_millis(16);
const STALL_TICK: Duration = Duration::from_millis(50);
const STALL: Duration = Duration::from_millis(30);

/// Opens `page` as a click in the sidebar does, so Back and Forward have a history.
fn open(view: &mut AppView, page: Page, window: &mut Window, cx: &mut Context<AppView>) {
    view.navigate(page, window, cx);
}

fn scroll_list(view: &mut AppView, tick: u32, cx: &mut Context<AppView>) {
    let y: Pixels = px(-(tick as f32) * 24.);
    view.list_scroll
        .0
        .borrow()
        .base_handle
        .set_offset(point(px(0.), y));
    cx.notify();
}

fn scroll_grid(view: &mut AppView, tick: u32, cx: &mut Context<AppView>) {
    let y: Pixels = px(-(tick as f32) * 24.);
    view.grid_scroll
        .0
        .borrow()
        .base_handle
        .set_offset(point(px(0.), y));
    cx.notify();
}

fn type_search(view: &mut AppView, tick: u32, window: &mut Window, cx: &mut Context<AppView>) {
    // A letter every 150 ms, as a quick typist would, then start again.
    if !tick.is_multiple_of(9) {
        return;
    }
    let text = &"the love song"[..((tick / 9) as usize % 13) + 1];
    view.search
        .update(cx, |s, cx| s.set_value(text, window, cx));
    view.refresh(cx);
    view.update_suggestions(cx);
}

fn steps() -> Vec<Step> {
    vec![
        Step {
            name: "home",
            start: |v, w, cx| open(v, Page::Home, w, cx),
            tick: None,
        },
        Step {
            name: "songs",
            start: |v, w, cx| open(v, Page::Songs, w, cx),
            tick: None,
        },
        Step {
            name: "songs scroll",
            start: |_, _, _| {},
            tick: Some(|v, t, _, cx| scroll_list(v, t, cx)),
        },
        Step {
            name: "albums",
            start: |v, w, cx| open(v, Page::Albums, w, cx),
            tick: None,
        },
        Step {
            name: "albums scroll",
            start: |_, _, _| {},
            tick: Some(|v, t, _, cx| scroll_grid(v, t, cx)),
        },
        Step {
            name: "artists",
            start: |v, w, cx| open(v, Page::Artists, w, cx),
            tick: None,
        },
        Step {
            name: "artists scroll",
            start: |_, _, _| {},
            tick: Some(|v, t, _, cx| scroll_grid(v, t, cx)),
        },
        Step {
            name: "album page",
            start: |v, w, cx| {
                let track = v
                    .library
                    .search_page("", 0, 1)
                    .ok()
                    .and_then(|p| p.tracks.into_iter().next());
                if let Some(track) = track {
                    open(v, super::album_page(&track), w, cx);
                }
            },
            tick: None,
        },
        Step {
            name: "artist page",
            start: |v, w, cx| {
                let track = v
                    .library
                    .search_page("", 0, 1)
                    .ok()
                    .and_then(|p| p.tracks.into_iter().next());
                if let Some(track) = track {
                    open(v, Page::Artist(track.artist), w, cx);
                }
            },
            tick: None,
        },
        Step {
            name: "songs sorted",
            start: |v, w, cx| {
                open(v, Page::Songs, w, cx);
                v.sort = super::Sort::Asc("title");
                v.refresh(cx);
            },
            tick: None,
        },
        Step {
            // Blocks the UI thread for 80 ms on purpose: the stall watcher must note it.
            name: "stall self-test",
            start: |_, _, _| std::thread::sleep(Duration::from_millis(80)),
            tick: None,
        },
        Step {
            name: "history",
            start: |v, w, cx| open(v, Page::History, w, cx),
            tick: None,
        },
        Step {
            name: "settings",
            start: |v, w, cx| open(v, Page::Settings, w, cx),
            tick: None,
        },
        Step {
            name: "search typing",
            start: |v, w, cx| open(v, Page::Songs, w, cx),
            tick: Some(type_search),
        },
        Step {
            name: "queue panel",
            start: |v, w, cx| {
                v.search.update(cx, |s, cx| s.set_value("", w, cx));
                v.refresh(cx);
                v.settings.show_inspector = true;
                v.panel = Panel::Queue;
            },
            tick: None,
        },
        Step {
            name: "lyrics panel",
            start: |v, _, _| v.panel = Panel::Lyrics,
            tick: None,
        },
        Step {
            name: "big player",
            start: |v, _, _| {
                v.settings.show_inspector = false;
                v.big = true;
            },
            tick: None,
        },
        Step {
            name: "full screen",
            start: |v, w, cx| {
                v.big = false;
                v.set_immersive(true, w, cx);
            },
            tick: None,
        },
        Step {
            // The playing song's album: its row shows the bouncing bars.
            name: "playing album",
            start: |v, w, cx| {
                v.set_immersive(false, w, cx);
                if let Some(item) = v.playback.current.clone() {
                    open(v, super::album_page(&item.track), w, cx);
                }
            },
            tick: None,
        },
        Step {
            name: "player on top",
            start: |v, w, cx| {
                open(v, Page::Songs, w, cx);
                v.settings.layout.player_on_top = true;
            },
            tick: Some(|v, t, _, cx| scroll_list(v, t, cx)),
        },
        Step {
            name: "big player on top",
            start: |v, _, cx| {
                v.big = true;
                cx.notify();
            },
            tick: None,
        },
        Step {
            // No search field: Ctrl+F opens the command palette instead.
            name: "search hidden",
            start: |v, w, cx| {
                v.big = false;
                v.settings.layout.search_hidden = true;
                w.dispatch_action(Box::new(super::FocusSearch), cx);
            },
            tick: None,
        },
        Step {
            name: "folded sidebar",
            start: |v, w, cx| {
                gpui::frame_log_note(|| format!("palette open after Ctrl+F: {}", v.palette.open));
                gpui::frame_log_note(|| {
                    format!(
                        "playlist pictures: {} of {} playlists have covers",
                        v.playlist_art.values().filter(|c| !c.is_empty()).count(),
                        v.playlists.len()
                    )
                });
                v.palette.open = false;
                v.settings.layout.search_hidden = false;
                v.settings.layout.player_on_top = false;
                open(v, Page::Songs, w, cx);
                v.toggle_sidebar();
            },
            tick: Some(|v, t, _, cx| scroll_list(v, t, cx)),
        },
        Step {
            // Folded with the compact sidebar off: no sidebar at all.
            name: "sidebar hidden",
            start: |v, _, _| v.settings.layout.compact_sidebar = false,
            tick: None,
        },
        Step {
            name: "mini player",
            start: |v, w, cx| v.open_mini(w, cx),
            tick: None,
        },
        Step {
            name: "mini cover view",
            start: |v, _, cx| {
                let Some(mini) = v.mini else {
                    return;
                };
                let on = mini.update(cx, |root, window, cx| {
                    let root = root.downcast::<gpui_component::Root>().ok()?;
                    let view = root
                        .read(cx)
                        .view()
                        .clone()
                        .downcast::<super::mini::MiniView>()
                        .ok()?;
                    view.update(cx, |m, cx| {
                        m.set_art(true, window);
                        cx.notify();
                        Some(m.cover_view())
                    })
                });
                gpui::frame_log_note(|| format!("mini cover view on: {:?}", on.ok().flatten()));
            },
            tick: None,
        },
        Step {
            name: "playlist editor",
            start: |v, w, cx| {
                gpui::frame_log_note(|| format!("mini player opened: {}", v.mini.is_some()));
                if let Some(mini) = v.mini.take() {
                    let _ = mini.update(cx, |_, window, _| window.remove_window());
                }
                v.open_playlist_editor(None, vec![], None, w, cx);
            },
            tick: None,
        },
        Step {
            name: "back to songs",
            start: |v, w, cx| {
                gpui::frame_log_note(|| format!("playlist editor opened: {}", v.editor.is_some()));
                v.editor = None;
                v.settings.layout.compact_sidebar = true;
                v.toggle_sidebar();
                open(v, Page::Songs, w, cx);
            },
            tick: None,
        },
    ]
}

impl AppView {
    /// Starts the benchmark when `NEEDLE_BENCH` is set.
    pub(super) fn maybe_bench(&self, window: &mut Window, cx: &mut Context<Self>) {
        if std::env::var_os("NEEDLE_FRAME_LOG").is_some() {
            // Stalls: a timer on the UI thread that should wake every 50 ms notes each time it
            // woke more than 30 ms late, as the thread was busy (drawing, or other work).
            cx.spawn(async move |_, cx| {
                loop {
                    let asked = std::time::Instant::now();
                    cx.background_executor().timer(STALL_TICK).await;
                    let late = asked.elapsed().saturating_sub(STALL_TICK);
                    if late > STALL {
                        gpui::frame_log_note(|| format!("UI thread busy {late:.0?}"));
                    }
                }
            })
            .detach();
        }
        // For screenshots: an artist's page, opened once the window is up.
        if let Ok(name) = std::env::var("NEEDLE_SHOW_ARTIST") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = view.update_in(cx, |v, window, cx| open(v, Page::Artist(name), window, cx));
                // And scrolled down this far (NEEDLE_SHOW_SCROLL, in pixels), once it has drawn.
                let down = std::env::var("NEEDLE_SHOW_SCROLL")
                    .ok()
                    .and_then(|s| s.parse::<f32>().ok());
                if let Some(down) = down {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = view.update(cx, |v, cx| {
                        v.artist_scroll.set_offset(point(px(0.), px(-down)));
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        // For screenshots: a page, once the window is up (NEEDLE_SHOW_PAGE: "home", "songs", or
        // "settings:2" for a tab of Settings).
        if let Ok(page) = std::env::var("NEEDLE_SHOW_PAGE") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = view.update_in(cx, |v, window, cx| match page.split_once(':') {
                    Some(("settings", tab)) => {
                        // "settings:3:900": Appearance, scrolled down 900 pixels.
                        let (tab, down) = tab.split_once(':').unwrap_or((tab, "0"));
                        v.settings_tab = tab.parse().unwrap_or(0);
                        open(v, Page::Settings, window, cx);
                        let down: f32 = down.parse().unwrap_or(0.);
                        v.settings_scroll.set_offset(point(px(0.), px(-down)));
                        // NEEDLE_SHOW_FOLDER: "ask" asks to stop reading the first music
                        // folder; "remove" stops reading it (use a copy of a data folder).
                        if let Ok(how) = std::env::var("NEEDLE_SHOW_FOLDER")
                            && let Some(root) = v.library.roots().unwrap_or_default().first()
                        {
                            if how == "remove" {
                                v.remove_folder(root.clone(), cx);
                            } else {
                                v.folder_asked = Some(root.clone());
                            }
                        }
                        // NEEDLE_SHOW_OPEN: settings cards to open, such as "output-device,lastfm".
                        if let Ok(open) = std::env::var("NEEDLE_SHOW_OPEN") {
                            for id in open.split(',') {
                                v.settings_open
                                    .insert(Box::leak(id.trim().to_string().into_boxed_str()));
                            }
                        }
                    }
                    // "fix:0" to "fix:3": Fix my library, on that tool.
                    Some(("fix", tab)) => {
                        v.doctor.tab = tab.parse().unwrap_or(0);
                        open(v, Page::Doctor, window, cx);
                    }
                    // "genres:cloud" or "genres:bubbles" (":plays" after, by plays): the genre map
                    // in that view.
                    Some(("genres", how)) => {
                        let (kind, by) = how.split_once(':').unwrap_or((how, ""));
                        v.genre_view = match kind {
                            "cloud" => 1,
                            "bubbles" => 2,
                            _ => 0,
                        };
                        v.genre_by_plays = by == "plays";
                        open(v, Page::MoodMap, window, cx);
                    }
                    // "search-decades:": the Search page before typing, Browse on its decades
                    // (for this run only; the kept choice stays as it is).
                    Some(("search-decades", _)) => {
                        v.browse_decades = true;
                        open(v, Page::Search, window, cx);
                        cx.notify();
                    }
                    // "search:harbor": the Search page, with that typed ("search:" before
                    // typing); "search-songs:harbor" on its Songs chip.
                    Some((how @ ("search" | "search-songs"), text)) => {
                        if text.is_empty() {
                            open(v, Page::Search, window, cx);
                        } else {
                            v.search
                                .update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
                            v.page = Page::Search;
                            v.search_tab = if how == "search-songs" {
                                super::search_page::SearchTab::Songs
                            } else {
                                Default::default()
                            };
                            v.run_find(cx);
                            // Scrolled down NEEDLE_SHOW_SCROLL pixels once the sources answered.
                            if let Some(down) = std::env::var("NEEDLE_SHOW_SCROLL")
                                .ok()
                                .and_then(|s| s.parse::<f32>().ok())
                            {
                                let scroll = v.page_scroll.clone();
                                cx.spawn(async move |view, cx| {
                                    cx.background_executor().timer(Duration::from_secs(4)).await;
                                    let _ = view.update(cx, |_, cx| {
                                        scroll.set_offset(point(px(0.), px(-down)));
                                        cx.notify();
                                    });
                                })
                                .detach();
                            }
                        }
                        cx.notify();
                    }
                    // "long-album": an album page that holds every song, scrolled down
                    // NEEDLE_SHOW_SCROLL pixels (for the header that folds).
                    _ if page == "long-album" => {
                        let page = Page::Album {
                            album: "Every song".into(),
                            artist: "Mara Quinn".into(),
                            query: "play_count >= 0".into(),
                        };
                        open(v, page, window, cx);
                        if let Some(down) = std::env::var("NEEDLE_SHOW_SCROLL")
                            .ok()
                            .and_then(|s| s.parse::<f32>().ok())
                        {
                            let scroll = v.list_scroll.clone();
                            cx.spawn(async move |view, cx| {
                                cx.background_executor().timer(Duration::from_secs(2)).await;
                                let _ = view.update(cx, |_, cx| {
                                    scroll
                                        .0
                                        .borrow()
                                        .base_handle
                                        .set_offset(point(px(0.), px(-down)));
                                    cx.notify();
                                });
                            })
                            .detach();
                        }
                    }
                    // "source:sample-catalogue/album/sa1/Sample Sessions": a source's page.
                    Some(("source", what)) => {
                        let parts: Vec<&str> = what.splitn(4, '/').collect();
                        if let [source, kind, id, title] = parts.as_slice() {
                            let kind = match *kind {
                                "playlist" => super::catalogue_ui::CatKind::Playlist,
                                "artist" => super::catalogue_ui::CatKind::Artist,
                                _ => super::catalogue_ui::CatKind::Album,
                            };
                            let page = Page::Catalogue {
                                source: source.to_string(),
                                kind,
                                id: id.to_string(),
                                title: title.to_string(),
                            };
                            open(v, page, window, cx)
                        }
                    }
                    // "album-of:Salt and Satellites": the album page of a library song of it.
                    Some(("album-of", title)) => {
                        let rule = format!("album = {}", super::quote(title));
                        if let Some(track) = v
                            .library
                            .search_page(&rule, 0, 1)
                            .ok()
                            .and_then(|p| p.tracks.into_iter().next())
                        {
                            open(v, super::album_page(&track), window, cx)
                        }
                    }
                    // "playlist:Road trip": a playlist's page, by its name.
                    Some(("playlist", name)) => {
                        if let Some(list) = v.playlists.iter().find(|p| p.name == name) {
                            let page = Page::Playlist(list.id.clone());
                            open(v, page, window, cx)
                        }
                    }
                    // "album:Hana Mori/Bloom Season": one album's page.
                    Some(("album", which)) => {
                        let (artist, album) = which.split_once('/').unwrap_or(("", which));
                        let track = needle_core::model::Track {
                            album_artist: artist.into(),
                            album: album.into(),
                            ..Default::default()
                        };
                        open(v, super::album_page(&track), window, cx)
                    }
                    _ if page == "home" => open(v, Page::Home, window, cx),
                    _ if page == "albums" => open(v, Page::Albums, window, cx),
                    _ if page == "artists" => open(v, Page::Artists, window, cx),
                    _ if page == "history" => open(v, Page::History, window, cx),
                    _ if page == "numbers" => open(v, Page::Numbers, window, cx),
                    _ if page == "crate" => {
                        v.albums_crate = true;
                        v.crate_index = 3;
                        open(v, Page::Albums, window, cx)
                    }
                    _ if page == "mood" => open(v, Page::MoodMap, window, cx),
                    _ if page == "radio" => open(v, Page::Radio, window, cx),
                    _ if page == "server" => open(
                        v,
                        Page::Source {
                            plugin: needle_core::subsonic::ID.into(),
                            name: "Navidrome".into(),
                        },
                        window,
                        cx,
                    ),
                    // History, with the year story opened over it once its numbers are in.
                    _ if page == "year" => {
                        open(v, Page::History, window, cx);
                        v.open_year_story(None, window, cx);
                        // With NEEDLE_TEST_SAVE_TO: Save picture, to that path.
                        if std::env::var_os("NEEDLE_TEST_SAVE_TO").is_some() {
                            cx.spawn_in(window, async move |view, cx| {
                                cx.background_executor().timer(Duration::from_secs(4)).await;
                                let _ = view.update(cx, |v, _| v.save_year_story_picture());
                            })
                            .detach();
                        }
                    }
                    _ => open(v, Page::Songs, window, cx),
                });
            })
            .detach();
        }
        // For screenshots: a song in Up next held and moved, as a drag in progress
        // (NEEDLE_SHOW_QUEUE_DRAG = "x,y,down": pressed at x,y in the window, moved down that
        // far, never let go). Input made inside this window only; the system's pointer stays.
        if let Ok(how) = std::env::var("NEEDLE_SHOW_QUEUE_DRAG") {
            let n: Vec<f32> = how
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            if let [x, y, down] = n.as_slice() {
                let (x, y, down) = (*x, *y, *down);
                cx.spawn_in(window, async move |_, cx| {
                    cx.background_executor().timer(Duration::from_secs(6)).await;
                    let _ = cx.update(|window, cx| {
                        window.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                button: MouseButton::Left,
                                position: point(px(x), px(y)),
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                    });
                    for step in 1..=12 {
                        cx.background_executor()
                            .timer(Duration::from_millis(40))
                            .await;
                        let at = y + down * step as f32 / 12.;
                        let _ = cx.update(|window, cx| {
                            window.dispatch_event(
                                PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                    position: point(px(x - 6.), px(at)),
                                    pressed_button: Some(MouseButton::Left),
                                    modifiers: Modifiers::default(),
                                }),
                                cx,
                            );
                        });
                    }
                })
                .detach();
            }
        }
        // For screenshots: Search with these words (NEEDLE_SHOW_SEARCH), once the window is up.
        if let Ok(words) = std::env::var("NEEDLE_SHOW_SEARCH") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = view.update_in(cx, |v, window, cx| {
                    open(v, Page::Search, window, cx);
                    v.search
                        .update(cx, |s, cx| s.set_value(words.clone(), window, cx));
                    v.run_find(cx);
                });
            })
            .detach();
        }
        // For screenshots: play the first music video a catalogue source finds
        // (NEEDLE_SHOW_VIDEO = "source/words").
        if let Ok(what) = std::env::var("NEEDLE_SHOW_VIDEO")
            && let Some((source, words)) = what.split_once('/')
        {
            let (source, words) = (source.to_string(), words.to_string());
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let Ok(host) = view.update(cx, |v, _| v.plugins.clone()) else {
                    return;
                };
                let found = cx
                    .background_executor()
                    .spawn(async move {
                        needle_core::catalogue::source(&host, &source)
                            .and_then(|s| {
                                s.search(&words, &[needle_core::catalogue::Kind::Video], 0)
                                    .ok()
                            })
                            .map(|r| r.videos)
                            .unwrap_or_default()
                    })
                    .await;
                if let Some(first) = found.first().cloned() {
                    let _ = view.update(cx, |v, _| {
                        v.play_videos(std::slice::from_ref(&first), 0, "From Lantern")
                    });
                }
            })
            .detach();
        }
        // For screenshots: play what a catalogue source finds (NEEDLE_SHOW_PLAY_SOURCE =
        // "source/words"), songs that are not in the library.
        if let Ok(what) = std::env::var("NEEDLE_SHOW_PLAY_SOURCE")
            && let Some((source, words)) = what.split_once('/')
        {
            let (source, words) = (source.to_string(), words.to_string());
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = view.update(cx, |v, _| {
                    let (host, sender) = (v.plugins.clone(), v.sender.clone());
                    std::thread::spawn(move || {
                        let result = match needle_core::catalogue::source(&host, &source) {
                            Some(s) => s
                                .search(&words, &[needle_core::catalogue::Kind::Song], 0)
                                .map(|r| r.songs)
                                .map_err(|e| format!("{e:#}")),
                            None => Err("not on".into()),
                        };
                        let _ = sender.send(super::Event::Catalogue(
                            super::catalogue_ui::Msg::Play(result, "From the test".into()),
                        ));
                    });
                });
            })
            .detach();
        }
        // For screenshots: the pointer moved over a place in this window, no press
        // (NEEDLE_SHOW_HOVER = "x,y,seconds"): a hover, sent to this window only.
        if let Ok(how) = std::env::var("NEEDLE_SHOW_HOVER") {
            let n: Vec<f32> = how
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            if let [x, y, after] = n.as_slice() {
                let (x, y, after) = (*x, *y, *after);
                cx.spawn_in(window, async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(after))
                        .await;
                    for dx in [0., 4., 8.] {
                        let _ = cx.update(|window, cx| {
                            window.dispatch_event(
                                PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                    position: point(px(x + dx), px(y)),
                                    pressed_button: None,
                                    modifiers: Modifiers::default(),
                                }),
                                cx,
                            );
                        });
                        cx.background_executor()
                            .timer(Duration::from_millis(60))
                            .await;
                    }
                })
                .detach();
            }
        }
        // For screenshots: one click inside this window (NEEDLE_SHOW_CLICK = "x,y,seconds").
        if let Ok(how) = std::env::var("NEEDLE_SHOW_CLICK") {
            let n: Vec<f32> = how
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            if let [x, y, after] = n.as_slice() {
                let (x, y, after) = (*x, *y, *after);
                cx.spawn_in(window, async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs_f32(after))
                        .await;
                    let at = point(px(x), px(y));
                    let _ = cx.update(|window, cx| {
                        window.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                button: MouseButton::Left,
                                position: at,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                        window.dispatch_event(
                            PlatformInput::MouseUp(gpui::MouseUpEvent {
                                button: MouseButton::Left,
                                position: at,
                                modifiers: Modifiers::default(),
                                click_count: 1,
                            }),
                            cx,
                        );
                    });
                })
                .detach();
            }
        }
        // For screenshots: the page scrolled down this far once it has drawn
        // (NEEDLE_SHOW_PAGE_SCROLL, in pixels; Home, Search and the pages that scroll as one).
        if let Some(down) = std::env::var("NEEDLE_SHOW_PAGE_SCROLL")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
        {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(6)).await;
                let _ = view.update(cx, |v, cx| {
                    v.page_scroll.set_offset(point(px(0.), px(-down)));
                    cx.notify();
                });
            })
            .detach();
        }
        // For screenshots: Settings › Plugins › Add a plugin from a link, with this link looked at
        // (NEEDLE_SHOW_LINK).
        if let Ok(link) = std::env::var("NEEDLE_SHOW_LINK") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = view.update(cx, |v, cx| {
                    v.links.open = true;
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = view.update_in(cx, |v, window, cx| {
                    if let Some(input) = v.links.input.clone() {
                        input.update(cx, |s, cx| s.set_value(link.clone(), window, cx));
                        v.look_at_link(cx);
                    }
                });
            })
            .detach();
        }
        // For screenshots: the command palette, open over the page (NEEDLE_SHOW_PALETTE).
        if std::env::var_os("NEEDLE_SHOW_PALETTE").is_some() {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = view.update_in(cx, |v, window, cx| v.open_palette(window, cx));
            })
            .detach();
        }
        // For screenshots: a right-click menu, once the page is up (NEEDLE_SHOW_MENU: "track"
        // for the first song's, "track:playlists" with Add to playlist open, or
        // "playlist:Road trip" for a sidebar playlist's).
        if let Ok(which) = std::env::var("NEEDLE_SHOW_MENU") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let _ = view.update(cx, |v, cx| {
                    let at = point(px(460.), px(300.));
                    match which.split_once(':') {
                        Some(("playlist", name)) => {
                            if let Some(id) = v
                                .playlists
                                .iter()
                                .find(|p| p.name == name)
                                .map(|p| p.id.clone())
                            {
                                v.open_playlist_menu(id, point(px(150.), px(420.)), cx);
                            }
                        }
                        Some(("track", "playlists")) => {
                            v.open_menu(0, at, cx);
                            if let Some(menu) = v.menu.as_mut() {
                                menu.sub = Some("playlists");
                            }
                        }
                        _ => v.open_menu(0, at, cx),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        // For screenshots: the playlist editor ("new"), or a smart playlist's editor with its
        // first rule's field list open ("dropdown") (NEEDLE_SHOW_EDITOR).
        if let Ok(how) = std::env::var("NEEDLE_SHOW_EDITOR") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = view.update_in(cx, |v, window, cx| {
                    v.open_playlist_editor(None, vec![], None, window, cx);
                    if how == "dropdown"
                        && let Some(editor) = v.editor.as_mut()
                    {
                        editor.show_field_list(window, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        // For screenshots: the small floating player (NEEDLE_SHOW_FLOAT).
        if std::env::var_os("NEEDLE_SHOW_FLOAT").is_some() {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = view.update_in(cx, |v, window, cx| v.toggle_float(window, cx));
            })
            .detach();
        }
        // For screenshots: the mini player (NEEDLE_SHOW_MINI; see `mini::show_for_pictures`).
        if std::env::var_os("NEEDLE_SHOW_MINI").is_some() {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let _ = view.update_in(cx, |v, window, cx| v.open_mini(window, cx));
            })
            .detach();
        }
        // For screenshots: the side panel's tab (NEEDLE_SHOW_PANEL: details, queue, lyrics).
        if let Ok(tab) = std::env::var("NEEDLE_SHOW_PANEL") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = view.update(cx, |v, cx| {
                    v.panel = match tab.as_str() {
                        "queue" => Panel::Queue,
                        "lyrics" => Panel::Lyrics,
                        _ => Panel::Details,
                    };
                    cx.notify();
                });
            })
            .detach();
        }
        // For screenshots: play what a rule finds (NEEDLE_SHOW_PLAY), from NEEDLE_SHOW_SEEK
        // seconds into the first song, with why it plays (NEEDLE_SHOW_WHY, "From Albums").
        if let Ok(rule) = std::env::var("NEEDLE_SHOW_PLAY") {
            let why = std::env::var("NEEDLE_SHOW_WHY").unwrap_or_else(|_| "From Albums".into());
            let seek = std::env::var("NEEDLE_SHOW_SEEK")
                .ok()
                .and_then(|s| s.parse::<f64>().ok());
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = view.update(cx, |v, _| v.play_rule(rule, why));
                if let Some(at) = seek {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = view.update(cx, |v, _| {
                        v.player.send(needle_core::audio::Command::Seek(at));
                    });
                }
            })
            .detach();
        }
        // For screenshots: the big player, once the window is up ("moving": held as it is while
        // it grows, over the page and under the usual title bar).
        // For screenshots: full screen (NEEDLE_SHOW_IMMERSIVE: "queue" shows what plays next).
        if let Ok(how) = std::env::var("NEEDLE_SHOW_IMMERSIVE") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = view.update_in(cx, |v, window, cx| {
                    if how == "queue" {
                        v.big_side = super::now_playing::Side::Queue;
                    }
                    v.set_immersive(true, window, cx);
                });
            })
            .detach();
        }
        if let Ok(how) = std::env::var("NEEDLE_SHOW_BIG") {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = view.update(cx, |v, cx| {
                    v.big = true;
                    if how == "moving" {
                        v.big_was = true;
                        v.big_moving = true;
                    }
                    // "visualizer": with the visualizer on.
                    v.visualizer = how == "visualizer";
                    // "alone": with no pane beside it; "lyrics": with the lyrics pane open.
                    if how == "alone" {
                        v.big_side = super::now_playing::Side::None;
                    }
                    if how == "lyrics" {
                        v.big_side = super::now_playing::Side::Lyrics;
                    }
                    // "queue": with the Up next pane open.
                    if how == "queue" {
                        v.big_side = super::now_playing::Side::Queue;
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        // The test run of video quality (DESIGN part 19), test builds only (NEEDLE_SHOW_QUALITY):
        // the big player's More at 7 s, its Video quality choices at 11 s, and the choice 480
        // at 15 s (a change of picture while the video plays).
        if std::env::var_os("NEEDLE_SHOW_QUALITY").is_some() {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(7)).await;
                let _ = view.update(cx, |v, cx| {
                    v.toggle_big_more(true);
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = view.update_in(cx, |v, window, cx| {
                    v.close_big_more();
                    if let Some(track) = v.playing_video().cloned() {
                        let width = window.viewport_size().width;
                        v.open_quality_menu(
                            track,
                            gpui::point(width - gpui::px(420.), gpui::px(300.)),
                            cx,
                        );
                    }
                });
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = view.update(cx, |v, cx| {
                    v.menu = None;
                    let _ = needle_core::video_quality::set_choice(&v.library, 480);
                    cx.notify();
                });
            })
            .detach();
        }
        // For pictures and numbers: the window this size ("760x1000"), right after the start
        // (NEEDLE_SHOW_SIZE; the test window otherwise opens at the size the data folder kept).
        if let Some((sw, sh)) = std::env::var("NEEDLE_SHOW_SIZE").ok().and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
        }) {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let _ =
                    view.update_in(cx, |_, window, _| window.resize(gpui::size(px(sw), px(sh))));
            })
            .detach();
        }
        // The glass trial's numbers (NEEDLE_GLASS_BENCH, with NEEDLE_FRAME_LOG): Songs, still
        // for 3 s; 10 s of scrolling up and down under the bar; 5 s still; then the app ends.
        if std::env::var_os("NEEDLE_GLASS_BENCH").is_some() {
            cx.spawn_in(window, async move |view, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = view.update_in(cx, |v, window, cx| open(v, Page::Songs, window, cx));
                gpui::frame_log_phase("glass settle");
                cx.background_executor().timer(Duration::from_secs(3)).await;
                gpui::frame_log_phase("glass scroll");
                let ticks = (10_000 / TICK.as_millis()) as u32;
                for tick in 0..ticks {
                    cx.background_executor().timer(TICK).await;
                    // Up and down over 720 px, 24 px a tick.
                    let at = (tick * 24) % 1440;
                    let y = if at > 720 { 1440 - at } else { at };
                    let _ = view.update(cx, |v, cx| {
                        v.list_scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(point(px(0.), px(-(y as f32))));
                        cx.notify();
                    });
                }
                gpui::frame_log_phase("glass idle");
                cx.background_executor().timer(Duration::from_secs(5)).await;
                gpui::frame_log_phase("end");
                let _ = cx.update(|_, cx| cx.quit());
            })
            .detach();
        }
        if std::env::var_os("NEEDLE_BENCH").is_none() {
            return;
        }
        cx.spawn_in(window, async move |view, cx| {
            gpui::frame_log_phase("startup");
            cx.background_executor().timer(Duration::from_secs(8)).await;
            for step in steps() {
                gpui::frame_log_phase(step.name);
                if view
                    .update_in(cx, |v, window, cx| {
                        (step.start)(v, window, cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
                let ticks = (STEP.as_millis() / TICK.as_millis()) as u32;
                for tick in 0..ticks {
                    cx.background_executor().timer(TICK).await;
                    if let Some(on_tick) = step.tick {
                        let _ = view.update_in(cx, |v, window, cx| on_tick(v, tick, window, cx));
                    }
                }
            }
            // The mouse's side buttons: back and forward again, with the pages noted.
            let page = |cx: &mut gpui::AsyncWindowContext| {
                view.update(cx, |v, _| format!("{:?}", v.page))
                    .unwrap_or_default()
            };
            // A history of its own: Home, then Songs; Back goes to Home, Forward to Songs.
            let _ = view.update_in(cx, |v, window, cx| {
                open(v, Page::Home, window, cx);
                open(v, Page::Songs, window, cx);
            });
            cx.background_executor().timer(STEP / 4).await;
            let before = page(cx);
            for direction in [NavigationDirection::Back, NavigationDirection::Forward] {
                let _ = cx.update(|window, cx| {
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Navigate(direction),
                            position: point(px(400.), px(300.)),
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                });
                cx.background_executor().timer(STEP / 4).await;
                let now = page(cx);
                gpui::frame_log_note(|| format!("mouse {direction:?}: {before} -> {now}"));
            }
            gpui::frame_log_phase("end");
            let _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
    }
}

/// Notes in the frame log (`NEEDLE_FRAME_LOG`) when the work it guards took over 8 ms of the
/// UI thread: `let _slow = Slow::new("open");` at the top of a function.
pub(super) struct Slow(&'static str, std::time::Instant);

impl Slow {
    pub(super) fn new(name: &'static str) -> Self {
        Self(name, std::time::Instant::now())
    }
}

impl Drop for Slow {
    fn drop(&mut self) {
        let took = self.1.elapsed();
        if took > Duration::from_millis(8) {
            gpui::frame_log_note(|| format!("slow {}: {took:.1?}", self.0));
        }
    }
}

/// Test builds: how many times the page under was drawn afresh (`PageUnder::render`), for the
/// loading wave's check (a frame the wave alone asks for reuses the page).
#[cfg(debug_assertions)]
pub(super) static PAGE_UNDER_RENDERS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Test builds: a made-up download for the seek bar's loading wave (`NEEDLE_SHOW_WAVE`: the
/// seconds after the start when it begins, say "3"). The playing item's sound is "loading"
/// (the core's `sound_loading`) and its shape comes in parts, as a stream's does: 30 %, then
/// 14 % more every 0.85 s until whole; the download ends 0.4 s later. No request is made. The
/// frame log (`NEEDLE_FRAME_LOG`) gets the steps "wave" and "after", each with how often the
/// page under was drawn afresh. True when the shape changed (the window draws again).
#[cfg(debug_assertions)]
pub(super) fn fake_sound_loading(v: &mut AppView) -> bool {
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    static START: OnceLock<Option<(Instant, f32)>> = OnceLock::new();
    static LAST: Mutex<(f32, u8)> = Mutex::new((-1., 0));
    let Some((start, delay)) = *START.get_or_init(|| {
        std::env::var("NEEDLE_SHOW_WAVE")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .map(|d| (Instant::now(), d))
    }) else {
        return false;
    };
    let Some(item) = v.playback.current.clone() else {
        return false;
    };
    let t = start.elapsed().as_secs_f32() - delay;
    if t < 0. {
        return false;
    }
    let step = (t / 0.85).floor();
    let until = (0.30 + 0.14 * step).min(1.);
    let whole_at = ((1. - 0.30) / 0.14_f32 - 0.001).ceil() * 0.85;
    let loading = t < whole_at + 0.4;
    v.playback.sound_loading = loading;
    // No real asks for this item's shape while it runs.
    v.waveform_asked = Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    // The frame log's steps: the wave, then 3 s after it, then the rest.
    let phase = if loading {
        1
    } else if t < whole_at + 3.4 {
        2
    } else if t < whole_at + 13.4 {
        3
    } else {
        4
    };
    if phase != last.1 {
        let renders = PAGE_UNDER_RENDERS.swap(0, Ordering::Relaxed);
        gpui::frame_log_note(|| format!("page under drawn afresh {renders} times (step before)"));
        gpui::frame_log_phase(match phase {
            1 => "wave",
            2 => "after the wave (3 s)",
            3 => "still (10 s)",
            _ => "done",
        });
        last.1 = phase;
    }
    if until == last.0 {
        return false;
    }
    last.0 = until;
    // A made-up shape (the demo's), nothing past what is known.
    let heights = (0..120)
        .map(|i| {
            let i = i as f32;
            if (i + 0.5) / 120. >= until {
                return 0.;
            }
            let a = (i * 0.31).sin() * 0.18 + (i * 0.07 + 1.).sin() * 0.22 + (i * 1.9).sin() * 0.08;
            (0.62 + a).clamp(0.28, 1.)
        })
        .collect();
    // The item's real shape (whole, from its file) came at the start: this one starts anew.
    if until <= 0.30 {
        v.shape_motion = Default::default();
        v.shape_motion.set_loading(loading);
    }
    v.shape_motion.shape(&item.track.id, until);
    v.waveform = Some((item.track.id.clone(), heights));
    true
}
