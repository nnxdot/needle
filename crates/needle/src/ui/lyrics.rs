use super::{
    AppView, Event, motion, pal,
    widgets::{faint, glyph, meta, small_button},
};
use gpui::{prelude::*, *};
use gpui_component::button::ButtonVariants;
use needle_core::{
    audio::Command,
    media::{self, Lyrics, LyricsSource},
    model::Track,
};

/// Where lyrics show, which sets their size and which scroll position they keep.
#[derive(Clone, Copy, PartialEq)]
pub enum LyricsKind {
    Big,
    Side,
    Mini,
    /// The mini player's cover view: big white lines over the cover's colour.
    MiniCover,
    Immersive,
}

/// The bundled plugin that finds lyrics on NetEase Cloud Music.
const NETEASE: &str = "netease-lyrics";

/// The song whose shape is known whole (a stream's start is asked for again until it is).
static SHAPE_WHOLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Whether the shape of `id` is known whole.
pub(super) fn shape_whole(id: &str) -> bool {
    SHAPE_WHOLE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_deref()
        == Some(id)
}

impl AppView {
    /// Install (if needed) and turn on the NetEase lyrics plugin, then look again.
    fn add_netease(&mut self, cx: &mut Context<Self>) {
        use needle_core::plugins::{self, PluginEvent};
        if let Err(error) = plugins::install_example(&self.library, NETEASE) {
            self.fail(format!("Could not add the NetEase plugin: {error:#}"));
            cx.notify();
            return;
        }
        self.plugins.send(PluginEvent::Reload);
        self.plugins.send(PluginEvent::Enable(NETEASE.into(), true));
        self.notify("NetEase lyrics is on. Looking for lyrics there…");
        // Look again once the plugin has loaded.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(item) = this.playback.current.clone() {
                    this.lookup_media(&item.track);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Look up lyrics, missing album art, and the artist photo for a newly playing track.
    pub(super) fn track_started(&mut self, track: &Track) {
        self.plugins
            .send(needle_core::plugins::PluginEvent::TrackStarted(Box::new(
                track.clone(),
            )));
        self.lookup_media(track);
        self.load_waveform(track);
    }

    /// The song's shape for the waveform seek bar, as far as the core knows it
    /// (`waveform_as_known`): a file's or a whole stream's, measured once and kept; a stream's
    /// start while it downloads (asked again until it is whole). Nothing for a song with no
    /// sound here (an outside player): the bar keeps its quiet waiting form.
    pub(super) fn load_waveform(&mut self, track: &Track) {
        if self
            .waveform
            .as_ref()
            .is_some_and(|(id, _)| *id == track.id)
            && shape_whole(&track.id)
        {
            return;
        }
        if self
            .waveform
            .as_ref()
            .is_some_and(|(id, _)| *id != track.id)
        {
            self.waveform = None;
        }
        let (library, sender, track) = (self.library.clone(), self.sender.clone(), track.clone());
        std::thread::spawn(move || {
            use needle_core::waveform::ShapeKnown;
            let Ok(shape) = library.waveform_as_known(&track) else {
                return;
            };
            if !matches!(shape.known, Some(ShapeKnown::Known | ShapeKnown::Partly))
                || shape.waveform.loudness.is_empty()
            {
                return;
            }
            let until = if shape.known == Some(ShapeKnown::Known) {
                1.
            } else {
                shape.until as f32
            };
            if shape.known == Some(ShapeKnown::Known) {
                *SHAPE_WHOLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(track.id.clone());
            }
            let _ = sender.send(Event::Waveform(
                track.id.clone(),
                shape.waveform.heights(120),
                until,
            ));
        });
    }

    /// Find lyrics and any missing cover for `track`, in the background.
    pub(super) fn lookup_media(&mut self, track: &Track) {
        #[cfg(debug_assertions)]
        {
            let had = self.lyrics.as_ref().is_some_and(|(_, l)| l.is_some());
            let id = track.id.clone();
            super::e2e::note_lyrics(|| format!("lookup {id} (lyrics shown before: {had})"));
        }
        // A switch between a song and its video: the lyrics shown stay (a video shows its
        // song's), with the line where it is; the lookup below only confirms them.
        let pair = self.lyrics.as_ref().is_some_and(|(id, lyrics)| {
            lyrics.is_some()
                && needle_core::video::other_version(track).is_some_and(|other| other.id == *id)
        });
        // Lyrics kept on this device (the listener's own, a file beside the song) show in the
        // item's first frame, not after the lookup thread.
        match kept_lyrics(&self.library, track) {
            Some((lyrics, owner)) => {
                let same = pair
                    && self
                        .lyrics
                        .as_ref()
                        .is_some_and(|(_, shown)| shown.as_ref() == Some(&lyrics));
                self.lyrics = Some((track.id.clone(), Some(lyrics)));
                self.lyrics_owner = owner;
                if !same {
                    self.lyric_line = None;
                }
            }
            None if pair => {
                if let Some((id, _)) = self.lyrics.as_mut() {
                    *id = track.id.clone();
                }
            }
            None => {
                self.lyrics = None;
                self.lyrics_owner.clear();
                self.lyric_line = None;
            }
        }
        let library = self.library.clone();
        let sender = self.sender.clone();
        let online = self.settings.online_media;
        let plugins = self.plugins.clone();
        let track = track.clone();
        std::thread::spawn(move || {
            // A video shows its own lyrics, else its song's, on its song's clock (the core's
            // shift, `lyrics_shift`; timed once that shift is known).
            let found = media::shown_lyrics(&library, &track, online, Some(&plugins))
                .unwrap_or_else(|e| {
                    eprintln!("Lyrics lookup failed: {e:#}");
                    None
                });
            let (lyrics, owner) = match found {
                Some((lyrics, owner)) => (Some(lyrics), owner),
                None => (None, track.id.clone()),
            };
            let _ = sender.send(Event::Lyrics(track.id.clone(), lyrics, owner));
            if online
                && track.artwork.is_none()
                && media::fetch_album_art(&library, &track).unwrap_or(0) > 0
            {
                let _ = sender.send(Event::ArtFetched);
            }
        });
    }

    pub(super) fn fetched_art(&mut self, track: Track) {
        if let Some(path) = track.artwork {
            self.art_override.insert(track.id, path);
        }
    }

    /// Ask for an artist photo. Grids pass `online: false` so scrolling never floods the web
    /// services; the artist page itself may look online.
    pub(super) fn request_artist_image(&mut self, name: &str, online: bool) {
        if name.is_empty() || self.artist_images.contains_key(name) {
            return;
        }
        self.artist_images.insert(name.to_string(), None);
        let library = self.library.clone();
        let sender = self.sender.clone();
        let online = online && self.settings.online_media;
        let name = name.to_string();
        std::thread::spawn(move || {
            let path = media::artist_image(&library, &name, online).ok().flatten();
            let _ = sender.send(Event::ArtistImage(
                name,
                path.map(|p| p.to_string_lossy().into()),
            ));
        });
    }

    /// The Artists page's photos kept on this computer, for every artist of the page, after
    /// those on screen. Never goes online. An artist with none kept is asked again (the
    /// background sweep may have found one since); one known or being asked is not.
    pub(super) fn photos_later(&mut self, names: Vec<String>) {
        let names: Vec<String> = names
            .into_iter()
            .filter(|n| {
                !n.is_empty()
                    && !self.photo_asked.contains_key(n)
                    && !matches!(self.artist_images.get(n), Some(Some(_)))
            })
            .collect();
        for name in &names {
            self.photo_asked.insert(name.clone(), false);
        }
        self.photo_loader.later(names);
    }

    /// The photos of the artists on screen, before any other: those never looked up yet.
    pub(super) fn photos_now(&mut self, names: impl IntoIterator<Item = String>) {
        let names: Vec<String> = names
            .into_iter()
            .filter(|n| {
                !n.is_empty()
                    && !self.artist_images.contains_key(n)
                    && self.photo_asked.get(n) != Some(&true)
            })
            .collect();
        if names.is_empty() {
            return;
        }
        for name in &names {
            self.photo_asked.insert(name.clone(), true);
        }
        self.photo_loader.now(names);
    }

    /// The place that lights lyrics, a little ahead so a line lights as it is heard (the next
    /// frame and the next look come after it): the heard place where the app follows the
    /// core's clock (Windows with videos), else the core's place (up to a poll old).
    pub(super) fn lyrics_place(&self) -> f64 {
        // The leads are real time: at 2× they hold twice as much of the song.
        let rate = if self.playback.playing {
            self.playback.clock.rate.clamp(0.25, 4.)
        } else {
            1.
        };
        match super::video_ui::heard_now() {
            // Never far from the core's place (a clock not started yet, for a new item).
            Some(heard) if (heard - self.playback.position).abs() < 1. => heard + 0.03 * rate,
            _ => self.playback.position + 0.06 * rate,
        }
    }

    /// Where the sound is now, as heard where the app follows the core's clock, else the
    /// core's place: a tap of "Time the lyrics" is stamped there.
    pub(super) fn heard_place(&self) -> f64 {
        super::video_ui::heard_now()
            .filter(|heard| (heard - self.playback.position).abs() < 1.)
            .unwrap_or(self.playback.position)
    }

    /// Keep the sung line in view as playback moves (the lyrics' clock: `lyric_line_at`).
    pub(super) fn follow_lyrics(&mut self) {
        let Some((id, Some(lyrics))) = &self.lyrics else {
            return;
        };
        if self
            .playback
            .current
            .as_ref()
            .is_none_or(|c| &c.track.id != id)
        {
            return;
        }
        // The lyrics' clock (DESIGN part 20): a video's place moved by its pair's shift; no lit
        // line while that shift is not known.
        let line = lyric_line_at(
            lyrics,
            self.lyrics_place(),
            self.playback.lyrics_shift,
            self.playback.lyrics_timed,
        );
        if line != self.lyric_line {
            // The old line fades back as the new one comes up (a change of timed too).
            self.lyric_fade = Some((self.lyric_line, std::time::Instant::now()));
            #[cfg(debug_assertions)]
            if let Some(i) = line {
                let time = lyrics.lines[i].time;
                let (position, shift) = (self.playback.position, self.playback.lyrics_shift);
                let heard = super::video_ui::heard_now();
                super::e2e::note_lyrics(|| {
                    format!(
                        "line {i} at {time:.3}: position {position:.3} shift {shift:.3} heard {} -> {}",
                        heard.map_or("-".into(), |h| format!("{h:.3}")),
                        heard.map_or("-".into(), |h| format!(
                            "{:+.0} ms against the heard place",
                            (h + shift - time) * 1000.
                        ))
                    )
                });
            }
            self.lyric_line = line;
            // Scrolled by hand a moment ago: the lyrics stay where they were put.
            let follow = line.is_some() && self.lyrics_hand.is_none();
            self.lyric_glide = follow;
            self.mini_lyric_glide = follow;
        }
    }

    /// Ease the main window's lyrics (the big player's and the side panel's) a step toward
    /// the sung line; called every frame.
    pub(super) fn glide_lyrics(&mut self, window: &mut Window, cx: &App) {
        // Only lyrics on screen move: hidden ones kept easing toward their last layout, and
        // waited for one they never get, redrawing the window after every line. Lyrics that
        // come into view start from the sung line.
        let big_shown = self.big || self.immersive;
        let side_shown = self.panel_shown == Some(super::Panel::Lyrics);
        if (big_shown, side_shown) != self.lyrics_shown {
            self.lyrics_shown = (big_shown, side_shown);
            self.lyric_glide = self.lyric_line.is_some();
        }
        // Three seconds after a scroll by hand, the lyrics follow the singer again.
        if self
            .lyrics_hand
            .is_some_and(|at| at.elapsed() >= HAND_PAUSE)
        {
            self.lyrics_hand = None;
            self.lyric_glide = self.lyric_line.is_some();
            self.mini_lyric_glide = self.lyric_line.is_some();
        }
        if self.lyrics_hand.is_some() {
            self.lyric_glide = false;
        }
        if (big_shown || side_shown)
            && self
                .lyric_fade
                .is_some_and(|(_, at)| at.elapsed() < LINE_FADE)
        {
            window.request_animation_frame();
        }
        if !self.lyric_glide {
            MAIN_GLIDE.with(|g| g.set(None));
        } else {
            let dt = MAIN_GLIDE.with(glide_step);
            let off = Glide::Done;
            let big = if big_shown {
                glide(&self.lyrics_scroll, self.lyric_line, dt, cx)
            } else {
                off
            };
            let side = if side_shown {
                glide(&self.panel_lyrics_scroll, self.lyric_line, dt, cx)
            } else {
                off
            };
            let moving = big == Glide::Moving || side == Glide::Moving;
            // Lyrics that just opened have no layout for a frame or two: wait for it (up to
            // half a second), or the sung line would stay out of view until the next one.
            let waiting = !moving
                && ((big_shown && big == Glide::NotLaidOut)
                    || (side_shown && side == Glide::NotLaidOut))
                && self.lyric_glide_waits < 30;
            self.lyric_glide_waits = if waiting {
                self.lyric_glide_waits + 1
            } else {
                0
            };
            self.lyric_glide = moving || waiting;
            if self.lyric_glide {
                window.request_animation_frame();
            }
        }
    }

    /// The same for the mini player's lyrics, which scroll on their own. Returns whether
    /// they are still moving.
    pub(super) fn glide_mini_lyrics(&mut self, cx: &App) -> bool {
        if self.mini_lyric_glide {
            let dt = MINI_GLIDE.with(glide_step);
            self.mini_lyric_glide =
                glide(&self.mini_lyrics_scroll, self.lyric_line, dt, cx) == Glide::Moving;
        } else {
            MINI_GLIDE.with(|g| g.set(None));
        }
        self.mini_lyric_glide
            || self
                .lyric_fade
                .is_some_and(|(_, at)| at.elapsed() < LINE_FADE)
    }

    /// Lyrics for the big player, the side panel, the mini player (which keeps its own scroll
    /// position), or the immersive full screen.
    pub(super) fn lyrics_view(&self, kind: LyricsKind, cx: &mut Context<Self>) -> impl IntoElement {
        let big = matches!(kind, LyricsKind::Big | LyricsKind::Immersive);
        let mini = matches!(kind, LyricsKind::Mini | LyricsKind::MiniCover);
        let huge = kind == LyricsKind::Immersive;
        let p = pal(cx);
        let current = self.playback.current.as_ref().map(|c| c.track.id.clone());
        let lyrics: Option<&Lyrics> = match (&self.lyrics, &current) {
            (Some((id, lyrics)), Some(cur)) if id == cur => lyrics.as_ref(),
            _ => None,
        };
        let loading = current.is_some()
            && self
                .lyrics
                .as_ref()
                .is_none_or(|(id, _)| Some(id) != current.as_ref());
        // The side panel has room for larger lines than the mini player.
        let side = kind == LyricsKind::Side;
        let size = if huge {
            40.
        } else if big {
            22.
        } else if side {
            19.
        } else if kind == LyricsKind::MiniCover {
            20.
        } else {
            15.
        };
        let message = |title: &str, detail: &str, cx: &mut Context<Self>| {
            // Keep the actions reachable even when the mini player is very short.
            div()
                .id("lyrics-message")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .child(div().flex_1())
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(if mini { 32. } else { 54. }))
                        .rounded_full()
                        .bg(p.accent.opacity(0.12))
                        .border_1()
                        .border_color(p.accent.opacity(0.16))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            glyph("lyrics")
                                .size(px(if mini { 17. } else { 24. }))
                                .text_color(p.accent),
                        ),
                )
                .child(
                    super::widgets::display(title.to_string(), if mini { 15. } else { 19. })
                        .text_center()
                        .flex_shrink_0(),
                )
                .when(!detail.is_empty(), |el| {
                    el.child(
                        meta(detail.to_string(), cx)
                            .max_w(px(278.))
                            .flex_shrink_0()
                            .text_center()
                            .line_height(relative(1.5))
                            .mb_1(),
                    )
                })
        };
        let Some(lyrics) = lyrics else {
            if current.is_none() {
                return message(
                    "Nothing playing",
                    "Lyrics show here while a song plays.",
                    cx,
                )
                .child(div().flex_1())
                .into_any_element();
            }
            if loading {
                #[cfg(debug_assertions)]
                super::e2e::note_lyrics(|| "drawn: Looking for lyrics…".into());
                return message("Looking for lyrics…", "", cx)
                    .child(div().flex_1())
                    .into_any_element();
            }
            #[cfg(debug_assertions)]
            super::e2e::note_lyrics(|| "drawn: No lyrics for this song".into());
            return message(
                "No lyrics for this song",
                if self.settings.online_media {
                    "No lyrics were found in the file, alongside it or on LRCLIB."
                } else {
                    "No local lyrics found. Turn on online lookups to search LRCLIB."
                },
                cx,
            )
            .when(!mini, |el| {
                el.child(
                    small_button("write-lyrics", "Write lyrics")
                        .primary()
                        .flex_shrink_0()
                        .on_click(cx.listener(|this, _, window, cx| this.open_timing(window, cx))),
                )
            })
            .when(!self.settings.online_media, |el| {
                el.child(
                    small_button("enable-online", "Turn on online lookups")
                        .ghost()
                        // Turn lookups on right here and search again, without leaving the player.
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.online_media = true;
                            this.persist_settings();
                            if let Some(item) = this.playback.current.clone() {
                                this.lookup_media(&item.track);
                            }
                            this.notify("Online lookups are on. Looking for lyrics on LRCLIB…");
                            cx.notify();
                        })),
                )
            })
            // NetEase has timed lyrics for many songs LRCLIB lacks: offer its plugin here.
            .when(
                self.settings.online_media
                    && !mini
                    && !self
                        .plugins
                        .plugins()
                        .iter()
                        .any(|p| p.manifest.id == NETEASE && p.enabled),
                |el| {
                    el.child(
                        small_button("add-netease", "Also look on NetEase")
                            .ghost()
                            .on_click(cx.listener(|this, _, _, cx| this.add_netease(cx))),
                    )
                },
            )
            .child(div().flex_1())
            .into_any_element();
        };
        if lyrics.instrumental {
            return message("Instrumental", "This track has no words.", cx).into_any_element();
        }
        let source = match lyrics.source {
            LyricsSource::Sidecar => "From a file beside the song".to_string(),
            LyricsSource::Embedded => "From the song's tags".to_string(),
            LyricsSource::Lrclib => "From LRCLIB".to_string(),
            LyricsSource::Plugin => format!("From {}", lyrics.provider),
            LyricsSource::Own => "Your own".to_string(),
        };
        // Lines are direct children of the scroll area so the view can scroll to one of them.
        let gap = if huge {
            26.
        } else if big {
            14.
        } else if side {
            12.
        } else {
            8.
        };
        let lines: Vec<AnyElement> = if lyrics.lines.is_empty() {
            lyrics
                .plain
                .lines()
                .map(|l| {
                    div()
                        .min_h(px(size * 1.6))
                        .text_size(px(size))
                        .line_height(relative(1.6))
                        .child(l.to_string())
                        .into_any_element()
                })
                .collect()
        } else {
            let active = self.lyric_line;
            // The lyrics' clock, for the lit word (DESIGN part 20).
            let position = self.lyrics_place() + self.playback.lyrics_shift;
            // A line change: the old line's strength gives way to the new one's (200 ms).
            let fade = self
                .lyric_fade
                .filter(|(_, at)| at.elapsed() < LINE_FADE)
                .map(|(from, at)| {
                    (
                        from,
                        motion::ease_out(at.elapsed().as_secs_f32() / LINE_FADE.as_secs_f32()),
                    )
                });
            // Three clear steps (the owner's approved lyrics drawing, 2026-12-07): the sung line
            // full, the next line strong, the rest quieter, the sung-past faintest.
            let strength = |state: u8| match state {
                0 => 1.,
                1 => {
                    if p.dark {
                        0.28
                    } else {
                        0.36
                    }
                }
                3 => {
                    if p.dark {
                        0.66
                    } else {
                        0.7
                    }
                }
                _ => {
                    if p.dark {
                        0.42
                    } else {
                        0.5
                    }
                }
            };
            let state_of = |line: Option<usize>, i: usize| match line {
                Some(a) if a == i => 0u8,
                Some(a) if i < a => 1,
                Some(a) if i == a + 1 => 3,
                _ => 2,
            };
            // Soft edges: a line fades out as it nears the top or the bottom of the lyrics,
            // so no line is cut in half there (from the last frame's layout).
            let scroll = if mini {
                &self.mini_lyrics_scroll
            } else if side {
                &self.panel_lyrics_scroll
            } else {
                &self.lyrics_scroll
            };
            let view = scroll.bounds();
            let scrolled = f32::from(scroll.offset().y);
            let zone = if huge {
                90.
            } else if mini {
                30.
            } else {
                48.
            };
            let edge = |i: usize| -> f32 {
                let Some(item) = scroll.bounds_for_item(i) else {
                    return 1.;
                };
                let h = f32::from(view.size.height);
                if h <= zone * 2. {
                    return 1.;
                }
                let c = f32::from(item.top() - view.top())
                    + scrolled
                    + f32::from(item.size.height) / 2.;
                ((c / zone).clamp(0., 1.) * ((h - c) / zone).clamp(0., 1.)).max(0.)
            };
            let translated: Option<Vec<String>> = self
                .translation
                .as_ref()
                .filter(|(id, _)| self.translate_lyrics && Some(id) == current.as_ref())
                .map(|(_, lines)| lines.clone());
            lyrics
                .lines
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    let time = line.time;
                    let state = state_of(active, i);
                    let edge = edge(i);
                    // Like Apple Music: the sung line is bold and full strength; the rest fade
                    // back, the sung-past most.
                    // Every line bold: Korean, Japanese and Chinese fall back to fonts with only
                    // a regular and a bold, so a semibold line mixed lighter Latin with heavier
                    // CJK words. The sung line is a little larger.
                    let line_size = if state == 0 && !huge {
                        size * 1.12
                    } else {
                        size
                    };
                    // The time, shown on hover at the right, where there is room for it.
                    let show_time = !mini && !huge;
                    let line_el = div()
                        .id(("lyric", i))
                        .group("lyric-line")
                        .relative()
                        .px(px(10.))
                        .py(px(4.))
                        .when(show_time, |el| el.pr(px(52.)))
                        .rounded(px(12.))
                        .text_size(px(line_size))
                        .line_height(relative(1.3))
                        .font_weight(FontWeight::BOLD)
                        .cursor_pointer()
                        // Light backgrounds need darker faded lines to stay legible (`strength`).
                        .text_color(p.ink.opacity(
                            edge * match fade {
                                Some((from, t)) if motion::enabled(cx) => {
                                    let was = strength(state_of(from, i));
                                    was + (strength(state) - was) * t
                                }
                                _ => strength(state),
                            },
                        ))
                        .when(state == 0 && big && !huge, |el| {
                            el.text_color(p.accent.opacity(edge))
                        })
                        // Pointed at: a soft capsule (a click jumps there) and the line's time.
                        .hover(|s| s.bg(super::glass::hover_fill(&p)))
                        .when(show_time && !lyrics.lines.is_empty(), |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(4. + (line_size * 1.3 - 16.) / 2.))
                                    .right(px(10.))
                                    .h(px(16.))
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink_3)
                                    .opacity(0.)
                                    .group_hover("lyric-line", |s| s.opacity(1.))
                                    .child(needle_core::model::format_duration(time.max(0.))),
                            )
                        });
                    // Karaoke: in the sung line, words light up as they are sung.
                    let end = lyrics.lines.get(i + 1).map_or(line.time + 6., |l| l.time);
                    let karaoke = (state == 0).then(|| line.word_at(position, end)).flatten();
                    let line_el = match karaoke {
                        Some((word, progress)) => {
                            // Highlights paint over the line's colour, so dimming uses fade_out.
                            let dim = if p.dark { 0.62 } else { 0.55 };
                            let mut at = 0;
                            let highlights: Vec<_> = line
                                .words
                                .iter()
                                .enumerate()
                                .map(|(w, part)| {
                                    let range = at..at + part.text.len();
                                    at = range.end;
                                    let fade = match w.cmp(&word) {
                                        std::cmp::Ordering::Less => 0.,
                                        std::cmp::Ordering::Equal => dim * (1. - progress.sqrt()),
                                        std::cmp::Ordering::Greater => dim,
                                    };
                                    (
                                        range,
                                        HighlightStyle {
                                            fade_out: Some(fade),
                                            ..Default::default()
                                        },
                                    )
                                })
                                .collect();
                            line_el.child(
                                StyledText::new(line.text.clone()).with_highlights(highlights),
                            )
                        }
                        // Text straight in the line, so long lines wrap instead of running off.
                        // A break with no words: three soft dots.
                        None => line_el.child(if line.text.trim().is_empty() {
                            "• • •".to_string()
                        } else {
                            line.text.clone()
                        }),
                    };
                    // Translated, under the line, while Translate is on.
                    let line_el = line_el.when_some(
                        translated
                            .as_ref()
                            .and_then(|t| t.get(i))
                            .filter(|t| !t.trim().is_empty())
                            .cloned(),
                        |el, words| {
                            el.child(
                                div()
                                    .text_size(px((size * 0.62).max(12.)))
                                    .font_weight(FontWeight::NORMAL)
                                    .italic()
                                    .text_color(p.ink_3)
                                    .child(words),
                            )
                        },
                    );
                    let line_el = line_el.on_click(
                        // To the line's place on the lyrics' clock (a video: moved back by the
                        // shift, DESIGN part 20).
                        cx.listener(move |this, _, _, _| {
                            // The list stays where the listener clicked (as after a scroll by
                            // hand), then follows the singer again.
                            this.lyrics_hand = Some(std::time::Instant::now());
                            this.player.send(Command::SeekLyrics(time))
                        }),
                    );
                    // Right-click: the line as a picture to share.
                    let words = line.text.clone();
                    let line_el = line_el.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, _, _| {
                            if let Some(item) = this.playback.current.clone()
                                && !words.trim().is_empty()
                            {
                                this.share_lyric(item.track, words.clone());
                            }
                        }),
                    );
                    let line_el = if state == 0 && karaoke.is_none() {
                        // The new line brightens in as it arrives, while the line before it
                        // dims, so the light passes from one to the next.
                        let (dim, ink) = (p.ink.opacity(0.4 * edge), p.ink.opacity(edge));
                        motion::fade(line_el, ("lyric-on", i), 240, cx, move |el, t, _| {
                            el.text_color(motion::mix(dim, ink, t))
                        })
                    } else if state == 1 && active == Some(i + 1) {
                        let past = p.ink.opacity(strength(1) * edge);
                        let ink = p.ink.opacity(edge);
                        motion::fade(line_el, ("lyric-off", i), 240, cx, move |el, t, _| {
                            el.text_color(motion::mix(ink, past, t))
                        })
                    } else {
                        line_el.into_any_element()
                    };
                    // The gap below each line, outside its capsule; the capsule's own padding
                    // hangs into the margin, so the words line up with the rest of the pane.
                    div()
                        .mx(px(-10.))
                        .pb(px((gap - 8f32).max(0.)))
                        .child(line_el)
                        .into_any_element()
                })
                .collect()
        };
        div()
            .id("lyrics")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(if mini {
                &self.mini_lyrics_scroll
            } else if side {
                &self.panel_lyrics_scroll
            } else {
                &self.lyrics_scroll
            })
            .pr_2()
            // Scrolled by hand, the lyrics stop following the singer for a while.
            .on_scroll_wheel(cx.listener(|this, _: &ScrollWheelEvent, _, cx| {
                // Drawn again, so the soft edges follow the scroll.
                cx.notify();
                this.lyrics_hand = Some(std::time::Instant::now());
                this.lyric_glide = false;
                this.mini_lyric_glide = false;
                let wait = HAND_PAUSE + std::time::Duration::from_millis(50);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }))
            // Room above and below so any line can glide to the reading spot.
            .when(!lyrics.lines.is_empty(), |el| {
                // Enough room below for the last lines to move up, not a screenful of nothing.
                el.pt(px(if huge {
                    260.
                } else if big {
                    140.
                } else {
                    48.
                }))
                .pb(px(if huge {
                    320.
                } else if big {
                    140.
                } else {
                    60.
                }))
            })
            .when(lyrics.lines.is_empty(), |el| el.pb_20())
            .children(lines)
            .child(
                div()
                    .mt_6()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(faint(source, cx))
                    // A plugin translates lyrics: Translate shows each line in the listener's
                    // language under it.
                    .when(
                        !mini && !lyrics.lines.is_empty() && self.plugins.translates(),
                        |el| {
                            let lines: Vec<String> =
                                lyrics.lines.iter().map(|l| l.text.clone()).collect();
                            let id = current.clone().unwrap_or_default();
                            el.child(
                                small_button(
                                    "translate-lyrics",
                                    if self.translate_lyrics {
                                        "Original only"
                                    } else {
                                        "Translate"
                                    },
                                )
                                .ghost()
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.translate_lyrics = !this.translate_lyrics;
                                        if this.translate_lyrics
                                            && this
                                                .translation
                                                .as_ref()
                                                .is_none_or(|(t, _)| *t != id)
                                        {
                                            let (plugins, sender, lines, id) = (
                                                this.plugins.clone(),
                                                this.sender.clone(),
                                                lines.clone(),
                                                id.clone(),
                                            );
                                            let language = sys_locale::get_locale()
                                                .and_then(|l| {
                                                    l.split(['-', '_'])
                                                        .next()
                                                        .map(str::to_lowercase)
                                                })
                                                .unwrap_or_else(|| "en".into());
                                            std::thread::spawn(move || {
                                                let _ = sender.send(
                                                    match plugins.translate(&lines, &language) {
                                                        Ok(Some(out)) => Event::Translated(id, out),
                                                        Ok(None) => Event::Notice(
                                                            "No plugin translated the lyrics."
                                                                .into(),
                                                        ),
                                                        Err(e) => Event::Error(format!(
                                                            "Translating: {e:#}"
                                                        )),
                                                    },
                                                );
                                            });
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                        },
                    )
                    .when(!mini, |el| {
                        el.child(
                            small_button(
                                "edit-timing",
                                if lyrics.lines.is_empty() {
                                    "Time these lyrics"
                                } else {
                                    "Edit timing"
                                },
                            )
                            .ghost()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_timing(window, cx)),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// Where `scroll` should be so the sung line sits a third of the way down.
fn lyric_target(scroll: &ScrollHandle, line: usize) -> Option<f32> {
    let item = scroll.bounds_for_item(line)?;
    let view = scroll.bounds();
    let max = f32::from(scroll.max_offset().height);
    Some(f32::from(view.top() + view.size.height * 0.3 - item.top()).clamp(-max, 0.))
}

/// Move `scroll` a step toward the sung line. Returns whether it still has further to go.
/// How a glide went this frame.
#[derive(Clone, Copy, PartialEq)]
enum Glide {
    Moving,
    Done,
    /// The line has no place yet (the lyrics were just opened, or are not shown).
    NotLaidOut,
}

/// The time since the last step of a glide, in seconds (one frame at 60 Hz for the first).
fn glide_step(last: &std::cell::Cell<Option<std::time::Instant>>) -> f32 {
    let now = std::time::Instant::now();
    let dt = last
        .get()
        .map(|at| now.duration_since(at).as_secs_f32())
        .filter(|dt| *dt < 0.1)
        .unwrap_or(1. / 60.);
    last.set(Some(now));
    dt
}

/// How long the lyrics stay where they were scrolled by hand.
const HAND_PAUSE: std::time::Duration = std::time::Duration::from_secs(3);

thread_local! {
    static MAIN_GLIDE: std::cell::Cell<Option<std::time::Instant>> =
        const { std::cell::Cell::new(None) };
    static MINI_GLIDE: std::cell::Cell<Option<std::time::Instant>> =
        const { std::cell::Cell::new(None) };
}

fn glide(scroll: &ScrollHandle, line: Option<usize>, dt: f32, cx: &App) -> Glide {
    let Some(line) = line else {
        return Glide::Done;
    };
    let Some(target) = lyric_target(scroll, line) else {
        return Glide::NotLaidOut;
    };
    let mut offset = scroll.offset();
    let now = f32::from(offset.y);
    // By real time, not per frame, so it moves the same at 60 Hz and at 180 Hz: a settle with
    // a time constant of 90 ms.
    let next = if motion::enabled(cx) {
        let k = 1. - (-dt / 0.09).exp();
        now + (target - now) * k
    } else {
        target
    };
    let done = (target - next).abs() < 0.5;
    offset.y = px(if done { target } else { next });
    scroll.set_offset(offset);
    if done { Glide::Done } else { Glide::Moving }
}

/// The sung line on the lyrics' clock (DESIGN part 20): `place` (the place that lights lyrics,
/// already a little ahead: `lyrics_place`) moved by `shift` (a video's place on its song's
/// clock; 0 for a song). None while the shift is not known (`timed` false): plain text.
pub(super) fn lyric_line_at(
    lyrics: &needle_core::media::Lyrics,
    place: f64,
    shift: f64,
    timed: bool,
) -> Option<usize> {
    timed.then(|| lyrics.line_at(place + shift)).flatten()
}

/// How long a line change fades.
const LINE_FADE: std::time::Duration = std::time::Duration::from_millis(200);

/// Lyrics kept on this device for `track` (the listener's own, a file beside the song; a
/// video's, its song's), read at once, and whose they are. Nothing that waits for the network.
fn kept_lyrics(
    library: &needle_core::database::Library,
    track: &Track,
) -> Option<(needle_core::media::Lyrics, String)> {
    let song = if needle_core::video::is_video(track) {
        needle_core::video::song_of(library, track)?
    } else {
        track.clone()
    };
    media::own_lyrics(library, &song.id)
        .or_else(|| media::local_lyrics(&song))
        .map(|lyrics| (lyrics, song.id))
}

#[cfg(test)]
mod clock_tests {
    use super::lyric_line_at;

    fn lyrics() -> needle_core::media::Lyrics {
        needle_core::media::Lyrics {
            lines: needle_core::media::parse_lrc("[00:10.00]one\n[00:20.00]two\n[00:30.00]three\n"),
            plain: String::new(),
            instrumental: false,
            source: needle_core::media::LyricsSource::Own,
            provider: String::new(),
        }
    }

    /// A song: its own place picks the line.
    #[test]
    fn a_song_picks_by_its_place() {
        let l = lyrics();
        assert_eq!(lyric_line_at(&l, 21., 0., true), Some(1));
        assert_eq!(lyric_line_at(&l, 5., 0., true), None);
    }

    /// A video 19 s ahead of its song: at its 41 s the song is at 22 s, the second line.
    #[test]
    fn a_video_picks_by_its_songs_place() {
        let l = lyrics();
        assert_eq!(lyric_line_at(&l, 41., -19., true), Some(1));
        // Its own place would have picked the last line.
        assert_eq!(lyric_line_at(&l, 41., 0., true), Some(2));
    }

    /// The shift not known yet: no lit line at all.
    #[test]
    fn no_line_while_the_shift_is_not_known() {
        let l = lyrics();
        assert_eq!(lyric_line_at(&l, 21., 0., false), None);
    }
}
