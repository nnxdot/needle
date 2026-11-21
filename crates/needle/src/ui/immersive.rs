//! Immersive mode: the playing song across the whole screen, like Apple Music's full screen
//! player. The blurred cover drifts behind a large cover and, when the song has them, large
//! synced lyrics; the controls fade away while the pointer rests and the music plays.
use super::{
    AppView,
    lyrics::LyricsKind,
    motion, pal,
    widgets::{artwork, display, faint, glyph, icon_button, quality},
};
use gpui::{prelude::*, *};
use gpui_component::slider::Slider;
use needle_core::{
    audio::{Command, Repeat},
    model::format_duration,
};
use std::time::{Duration, Instant};

/// How long the pointer rests before the controls fade.
const IDLE: Duration = Duration::from_secs(3);

impl AppView {
    /// Enter or leave immersive mode, taking the window to full screen and back.
    pub(super) fn set_immersive(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.immersive == on {
            return;
        }
        self.immersive = on;
        self.immersive_moved = Instant::now();
        if on {
            // Remember the window's size, to give it back afterwards: leaving full screen can
            // otherwise leave the window as large as the screen.
            self.immersive_restore =
                (!window.is_maximized() && !window.is_fullscreen()).then(|| window.viewport_size());
        }
        // Leaving undoes what entering did, even when the system has not reported full screen
        // yet (entering and leaving quickly): asking the window would say it is not.
        if on {
            self.immersive_toggled = !window.is_fullscreen();
            if self.immersive_toggled {
                window.toggle_fullscreen();
            }
        } else if std::mem::take(&mut self.immersive_toggled) {
            window.toggle_fullscreen();
        }
        if !on && let Some(size) = self.immersive_restore.take() {
            // After the system has taken the window out of full screen.
            cx.spawn_in(window, async move |_, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let _ = cx.update(|window, _| {
                    if !window.is_fullscreen() && !window.is_maximized() {
                        window.resize(size);
                    }
                });
            })
            .detach();
        }
        // Bring the sung line into view as the lyrics appear.
        self.lyric_glide = on && self.lyric_line.is_some();
        window.focus(&self.focus);
        cx.notify();
    }

    /// Whether the playing song has lyrics to show.
    pub(super) fn has_lyrics(&self) -> bool {
        let current = self.playback.current.as_ref().map(|c| &c.track.id);
        matches!(&self.lyrics, Some((id, Some(lyrics)))
            if Some(id) == current && !lyrics.instrumental
                && (!lyrics.lines.is_empty() || !lyrics.plain.trim().is_empty()))
    }

    /// The song's moving cover, an animated WebP or GIF beside its file, looked up once per
    /// song (Settings › Appearance › Moving covers). The computer plays no cover videos.
    pub(super) fn moving_cover(&mut self, track: &needle_core::model::Track) -> Option<String> {
        let mut kept = self.moving_cover.take();
        let found = self.moving_cover_in(&mut kept, track);
        self.moving_cover = kept;
        found
    }

    /// The album page's moving cover: its first song's, kept while the page shows.
    pub(super) fn update_album_moving(&mut self) {
        let first = match self.page {
            super::Page::Album { .. } => self.tracks.first().cloned(),
            _ => None,
        };
        let Some(track) = first else {
            self.album_moving = None;
            return;
        };
        let mut kept = self.album_moving.take();
        let found = self.moving_cover_in(&mut kept, &track);
        self.album_moving = Some((track.id.clone(), found));
    }

    /// A moving cover, looked up once for each song kept in `kept`.
    fn moving_cover_in(
        &mut self,
        kept: &mut Option<(String, Option<String>)>,
        track: &needle_core::model::Track,
    ) -> Option<String> {
        // With Reduce motion on (in Needle or in the system), the cover keeps still.
        if !self.settings.animated_covers
            || self.settings.reduce_motion
            || !super::motion::system_allows_animation()
        {
            return None;
        }
        // A music server's song: its moving cover comes from the server, once per album, on
        // another thread; until then the still cover shows, and this looks again.
        if track.source().is_some() {
            let (found, looked) =
                needle_core::media::server_moving_cover_kept(&self.library, track);
            if !looked && self.moving_cover_asked.insert(track.id.clone()) {
                let (library, track) = (self.library.clone(), track.clone());
                std::thread::spawn(move || {
                    needle_core::media::fetch_server_moving_cover(&library, &track);
                });
            }
            return found
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("webp") || e.eq_ignore_ascii_case("gif")
                    })
                })
                .map(|p| p.to_string_lossy().to_string());
        }
        if kept.as_ref().is_none_or(|(id, _)| *id != track.id) {
            let found = needle_core::media::animated_picture(&self.library, track)
                .map(|p| p.to_string_lossy().to_string());
            *kept = Some((track.id.clone(), found));
        }
        kept.as_ref().and_then(|(_, path)| path.clone())
    }

    pub(super) fn immersive_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let current = self.shown_item();
        let playing = self.playback.playing;
        let repeat = self.playback.repeat;
        let look = self.now_look();
        // A music video's picture fills the screen; the words and controls rest over its foot.
        let video = self.big_look() == "video";
        // Beside the cover: what plays next, or the lyrics.
        let queue_side = self.immersive_queue && w >= 900. && !video;
        let lyrics =
            queue_side || self.immersive_lyrics && self.has_lyrics() && w >= 900. && !video;
        // The visualizer (its button, or the Visualizer look) fills the cover's place, as on
        // the Mac and the phones, over the immersive cover too.
        let light = (self.visualizer || self.big_look() == "visualizer")
            && self.motion_allowed()
            && current.is_some()
            && !video;
        // Settings > Appearance > Immersive cover, for a song with a cover of its own.
        let moving = current.as_ref().and_then(|c| self.moving_cover(&c.track));
        let (cover_layer, cover_side, tone) =
            match (self.settings.immersive_cover && !light && !video)
                .then(|| {
                    moving
                        .clone()
                        .or_else(|| current.as_ref().and_then(|c| c.track.artwork.clone()))
                })
                .flatten()
            {
                Some(path) => {
                    let widest = if lyrics { w * 0.5 } else { w };
                    let (layer, side, tone) = super::now_playing::immersive_cover(
                        &path,
                        moving.is_some(),
                        look.as_ref(),
                        w,
                        h,
                        widest,
                        380.,
                        p.dark,
                        !lyrics,
                    );
                    (Some(layer), Some(side), Some(tone))
                }
                None => (None, None, None),
            };

        // The controls rest out of sight while the music plays and the pointer is still.
        let shown = !playing || self.immersive_moved.elapsed() < IDLE;
        if shown != self.immersive_shown {
            // From the strength they have now: quick to show (the pointer moved), slow to rest.
            let from = self.immersive_strength(self.immersive_shown);
            self.immersive_shown = shown;
            let target = if shown { 1. } else { 0. };
            // With Reduce motion, a short fade both ways.
            let ms = if shown || !motion::enabled(cx) {
                150.
            } else {
                600.
            };
            self.immersive_fade = (from, Instant::now(), ms * (target - from).abs());
        }
        let strength = self.immersive_strength(shown);
        if strength != if shown { 1. } else { 0. } {
            window.request_animation_frame();
        }
        // Look again when the pointer has rested long enough: one wait at a time, and the
        // next render starts another if the pointer moved in the meantime.
        if shown && playing && !self.immersive_waiting {
            self.immersive_waiting = true;
            let wait =
                IDLE.saturating_sub(self.immersive_moved.elapsed()) + Duration::from_millis(50);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.immersive_waiting = false;
                    cx.notify();
                });
            })
            .detach();
        }
        let fade = move |el: Div, _: &'static str, _: &App| el.opacity(strength);
        let video_layer = video.then(|| {
            let stage = self.video_stage(w, h, 0., window, cx);
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(stage)
        });

        let left_w = if lyrics { w * 0.44 } else { w };
        let art = if lyrics {
            (h * 0.46).min(left_w * 0.62)
        } else {
            (h * 0.5).min(w * 0.4)
        }
        .clamp(180., 620.);
        let column_w = cover_side.map_or(art.max(360.), |side| (side - 96.).clamp(300., 480.));

        // The blurred cover, larger than the screen, drifting slowly.
        let backdrop = look
            .as_ref()
            .and_then(|l| l.blur.clone())
            .filter(|_| cover_side.is_none())
            .map(|blur| {
                motion::slow_repeat(
                    img(blur)
                        .absolute()
                        .w(px(w * 1.5))
                        .h(px(h * 1.5))
                        .object_fit(ObjectFit::Cover),
                    40_000,
                    0.5,
                    cx,
                    move |el, t| {
                        el.left(px(-w * (0.1 + 0.15 * t)))
                            .top(px(-h * (0.2 - 0.12 * t)))
                    },
                )
            });
        // Settings › Appearance › Video glow: the video far out of focus behind it (seen where the
        // picture leaves room).
        let glow = (cover_side.is_none())
            .then(|| self.video_glow_layer(w, h, 0.9, window, cx))
            .flatten();
        let backdrop = match &glow {
            Some((_, true)) => None,
            _ => backdrop,
        };
        let tint = tone.unwrap_or_else(|| {
            look.as_ref()
                .map(|l| hsla(l.vivid.h, (l.vivid.s * 0.8).min(0.5), 0.18, 1.))
                .unwrap_or(p.canvas)
        });

        let now = match &current {
            None => div()
                .flex()
                .flex_col()
                .items_center()
                .child(display("Nothing playing", 34.)),
            Some(item) => {
                let track = &item.track;
                div()
                    .w(px(column_w))
                    .flex()
                    .flex_col()
                    .when(!lyrics, |el| el.items_center())
                    .gap_1()
                    .child(
                        display(
                            needle_core::video::shown_title(track),
                            if lyrics { 30. } else { 38. },
                        )
                        .max_w_full()
                        .truncate(),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(if lyrics { 16. } else { 19. }))
                            .text_color(p.ink_2)
                            .child(if needle_core::video::is_video(track) {
                                // A video has no album.
                                track.display_artist().to_string()
                            } else {
                                format!("{} · {}", track.display_artist(), track.display_album())
                            }),
                    )
                    .child(faint(quality(track), cx).mt_1())
            }
        };

        let seek = div()
            .w(px(column_w))
            .flex()
            .items_center()
            .gap_3()
            .child(
                faint(
                    format_duration(if current.is_some() {
                        self.playback.position
                    } else {
                        0.
                    }),
                    cx,
                )
                .w(px(40.))
                .text_right(),
            )
            .child(self.wave_seek_bar("imm-seek", current.is_none(), 30., cx))
            .child(
                faint(
                    current
                        .as_ref()
                        .map(|i| super::widgets::length(i.track.duration))
                        .unwrap_or_else(|| "0:00".into()),
                    cx,
                )
                .w(px(40.)),
            );
        let buttons = div()
            .w(px(column_w))
            .flex()
            .items_center()
            .justify_center()
            .gap_5()
            .child(self.shuffle_button("imm-shuffle", cx))
            .child(
                icon_button("imm-previous", "previous", "Previous")
                    .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Previous))),
            )
            .child(
                div()
                    .id("imm-play")
                    .size(px(64.))
                    .rounded_full()
                    .bg(p.ink)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.88))
                    .child(
                        glyph(if playing { "pause" } else { "play" })
                            .size(px(28.))
                            .text_color(p.canvas),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx))),
            )
            .child(
                icon_button("imm-next", "next", "Next")
                    .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Next))),
            )
            .child(
                icon_button(
                    "imm-repeat",
                    if repeat == Repeat::One {
                        "repeat-one"
                    } else {
                        "repeat"
                    },
                    "Repeat",
                )
                .when(repeat != Repeat::Off, |b| b.text_color(p.accent))
                .on_click(cx.listener(|this, _, _, _| {
                    let next = match this.playback.repeat {
                        Repeat::Off => Repeat::All,
                        Repeat::All => Repeat::One,
                        Repeat::One => Repeat::Off,
                    };
                    this.player.send(Command::Repeat(next));
                })),
            );
        let volume = div()
            .w(px(220.))
            .flex()
            .items_center()
            .gap_2()
            .child(glyph("volume-low").size(px(16.)).text_color(p.ink_2))
            .child(
                Slider::new(&self.volume)
                    .flex_1()
                    .disabled(self.playback.exclusive),
            )
            .child(glyph("volume").size(px(16.)).text_color(p.ink_2));
        let controls = div()
            .flex()
            .flex_col()
            .when(!lyrics, |el| el.items_center())
            .gap_4()
            .child(seek)
            .child(buttons)
            .child(volume);

        let corner = div()
            .absolute()
            .top(px(20.))
            .right(px(24.))
            .flex()
            .gap_2()
            .when(!video, |el| {
                el.child(
                    icon_button(
                        "imm-visualizer",
                        "wave",
                        if light {
                            "Hide the visualizer"
                        } else {
                            "Show the visualizer"
                        },
                    )
                    .when(light, |b| b.text_color(p.accent))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if light {
                            this.visualizer = false;
                            if this.settings.big_look == "visualizer" {
                                this.settings.big_look = "cover".into();
                                this.persist_settings();
                            }
                        } else {
                            this.visualizer = true;
                        }
                        cx.notify();
                    })),
                )
                .child(
                    icon_button(
                        "imm-queue",
                        "queue",
                        if self.immersive_queue {
                            "Hide what plays next"
                        } else {
                            "Show what plays next"
                        },
                    )
                    .when(self.immersive_queue, |b| b.text_color(p.accent))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.immersive_queue = !this.immersive_queue;
                        cx.notify();
                    })),
                )
            })
            .when(self.has_lyrics() && !video, |el| {
                el.child(
                    icon_button(
                        "imm-lyrics",
                        "lyrics",
                        if self.immersive_lyrics {
                            "Hide the lyrics"
                        } else {
                            "Show the lyrics"
                        },
                    )
                    .when(self.immersive_lyrics && !self.immersive_queue, |b| {
                        b.text_color(p.accent)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        // From the queue, the lyrics button shows the lyrics.
                        this.immersive_lyrics = !this.immersive_lyrics || this.immersive_queue;
                        this.immersive_queue = false;
                        this.lyric_glide = this.immersive_lyrics && this.lyric_line.is_some();
                        cx.notify();
                    })),
                )
            })
            .child(
                icon_button("imm-exit", "fullscreen-exit", "Leave full screen · Esc").on_click(
                    cx.listener(|this, _, window, cx| this.set_immersive(false, window, cx)),
                ),
            );

        // Into the song: the video's last frame fades out over the cover, as in the big player
        // (over the immersive cover too: the window's side).
        let fade_out = (!video && !light)
            .then(|| match cover_side {
                Some(side) => self.fade_out_frame(side, h, 0., window, cx),
                None => self.fade_out_frame(art, art, 12., window, cx),
            })
            .flatten();
        let (fade_over_side, fade_out) = if cover_side.is_some() {
            (fade_out, None)
        } else {
            (None, fade_out)
        };
        let cover = if light {
            div().child(self.visualizer_light(art * 1.15, cx))
        } else {
            div()
                .relative()
                .rounded(px(12.))
                .shadow(vec![BoxShadow {
                    color: gpui::black().opacity(0.5),
                    offset: point(px(0.), px(24.)),
                    blur_radius: px(64.),
                    spread_radius: px(-8.),
                }])
                // Settings › Appearance › Moving covers, with Immersive cover off: the moving one
                // once it is prepared, the still one until then.
                .child(
                    moving
                        .as_deref()
                        .and_then(|path| super::widgets::moving_cover("full-cover", path, art))
                        .unwrap_or_else(|| artwork(current.as_ref().map(|i| &i.track), art, cx)),
                )
                .children(fade_out)
        };

        let left = div()
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            // Immersive: the words and controls over the cover's foot.
            .map(|el| match cover_side {
                _ if video => el.w(px(w)).justify_end().items_center().pb(px(48.)),
                Some(side) => el.w(px(side)).justify_end().items_center().pb(px(64.)),
                None => el
                    .w(px(left_w))
                    .justify_center()
                    .when(lyrics, |el| el.items_end().pr(px(w * 0.05)))
                    .when(!lyrics, |el| el.items_center()),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .when(!lyrics || cover_side.is_some(), |el| el.items_center())
                    .gap_6()
                    .when(cover_side.is_none() && !video, |el| el.child(cover))
                    .map(|el| {
                        // Over a video, the words rest with the controls.
                        if video {
                            el.child(fade(now, "imm-now", cx))
                        } else {
                            el.child(now)
                        }
                    })
                    .child(fade(controls, "imm-controls", cx)),
            );

        div()
            .id("immersive")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(tint)
            .text_color(p.ink)
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                this.immersive_moved = Instant::now();
                cx.notify();
            }))
            // Over a video the pointer rests out of sight with the controls.
            .when(video && !shown, |el| el.cursor(CursorStyle::None))
            .children(backdrop)
            .children(glow.map(|(layer, _)| layer))
            .children(cover_layer)
            .children(fade_over_side)
            // Calm the backdrop so text stays readable over any cover.
            .when(cover_side.is_none(), |el| {
                el.child(div().absolute().inset_0().bg(p.canvas.opacity(if p.dark {
                    0.42
                } else {
                    0.5
                })))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(p.canvas.opacity(0.), 0.55),
                    linear_color_stop(p.canvas.opacity(0.55), 1.),
                )))
            })
            .children(video_layer)
            // Under the controls over a video: a shade at the foot, there only with them.
            .when(video, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(strength)
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(gpui::black().opacity(0.), 0.55),
                            linear_color_stop(gpui::black().opacity(0.6), 1.),
                        )),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .child(left)
                    .when(lyrics, |el| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .pl(px(w * 0.04))
                                .pr(px(w * 0.06))
                                .flex()
                                .flex_col()
                                .map(|el| {
                                    if queue_side {
                                        el.justify_center().child(
                                            div()
                                                .max_h(px(h * 0.7))
                                                .w(px((w * 0.4).clamp(340., 520.)))
                                                .flex()
                                                .flex_col()
                                                .child(self.queue(cx)),
                                        )
                                    } else {
                                        el.child(self.lyrics_view(LyricsKind::Immersive, cx))
                                    }
                                }),
                        )
                    }),
            )
            .child(fade(corner, "imm-corner", cx))
            .into_any_element()
    }

    /// How strong the controls are now (0 to 1) on their way to shown (or resting).
    fn immersive_strength(&self, shown: bool) -> f32 {
        let target = if shown { 1. } else { 0. };
        let (from, since, ms) = self.immersive_fade;
        if ms <= 0. {
            return target;
        }
        let t = (since.elapsed().as_secs_f32() * 1000. / ms).min(1.);
        from + (target - from) * motion::ease_out(t)
    }
}
