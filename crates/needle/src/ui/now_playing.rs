use super::{
    AppView, motion, pal,
    widgets::{artwork, faint, meta},
};
use gpui::{prelude::*, *};
use needle_core::audio::Command;

/// The immersive cover across the top (Settings › Appearance › Immersive cover): sharp, edge to
/// edge, melting into `tone` below with no hard edge, and a little darker at its top so the
/// round buttons read. In a window much wider than tall it spans 1.35 times its height, in the
/// middle, its sides fading into the tone (a square cover edge to edge would be a thin band).
fn top_cover(path: &str, moving: bool, tone: Hsla, w: f32, h: f32) -> AnyElement {
    let cover_w = w.min(h * 1.35).max(1.);
    let left = (w - cover_w) / 2.;
    let fade = cover_w * 0.25;
    let file: ImageSource = match moving
        .then(|| super::moving::image(std::path::Path::new(path)))
        .flatten()
    {
        Some(frames) => frames.into(),
        None => super::thumbs::for_size(path, cover_w.max(h))
            .unwrap_or_else(|| path.into())
            .into(),
    };
    let side_fade = |at: f32, into_tone: bool| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(at))
            .w(px(fade))
            .bg(linear_gradient(
                90.,
                linear_color_stop(tone.opacity(if into_tone { 0. } else { 1. }), 0.),
                linear_color_stop(tone.opacity(if into_tone { 1. } else { 0. }), 1.),
            ))
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .child(
            img(file)
                // GPUI steps through a moving picture's frames only for an image with an id.
                .id("immersive-cover")
                .absolute()
                .top_0()
                .left(px(left))
                .w(px(cover_w))
                .h(px(h))
                .object_fit(ObjectFit::Cover),
        )
        .when(cover_w < w, |el| {
            el.child(side_fade(left, false))
                .child(side_fade(left + cover_w - fade, true))
        })
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(h * 0.55))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(tone.opacity(0.), 0.),
                    linear_color_stop(tone, 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .h(px(120.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(tone.opacity(0.55), 0.),
                    linear_color_stop(tone.opacity(0.), 1.),
                )),
        )
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Lyrics,
    Queue,
    Stems,
    None,
}

impl AppView {
    /// Grow the big player out of the cover in the bottom-left corner, or shrink it back.
    /// The player keeps its full size inside a growing clip, so nothing re-flows mid-way.
    /// The big player growing from the player bar's cover (or shrinking back), in a space `w`
    /// by `h`. The player itself is `lift` taller and starts that far above the space (under the
    /// title bar), so it is drawn the same as once it is open, when it runs under the title bar.
    pub(super) fn big_reveal(
        &self,
        player: AnyElement,
        w: f32,
        h: f32,
        lift: f32,
        cx: &App,
    ) -> AnyElement {
        let canvas = pal(cx).canvas;
        // Open and still: drawn in its own place, without the opening again (the move from the
        // layer it grew in started the animation a second time).
        if !self.big_moving {
            return div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .bg(canvas)
                .child(
                    div()
                        .absolute()
                        .w(px(w))
                        .h(px(h + lift))
                        .top(px(-lift))
                        .child(player),
                )
                .into_any_element();
        }
        // Where the cover that opened it sits, measured from the body's edges (as last
        // drawn); the player bar's usual place if it was not drawn yet.
        let art = self
            .big_art_edges(w, h)
            .unwrap_or([22., h - 77., w - 78., 21.]);
        let shown = self.big_shown_toward(self.big);
        let edge = move |i: usize| art[i] * (1. - shown);
        let inner = div()
            .absolute()
            .w(px(w))
            .h(px(h + lift))
            .left(px(-edge(0)))
            .top(px(-edge(1) - lift))
            .child(player);
        div()
            .absolute()
            .overflow_hidden()
            .bg(canvas)
            .left(px(edge(0)))
            .top(px(edge(1)))
            .right(px(edge(2)))
            .bottom(px(edge(3)))
            .rounded(px(8. * (1. - shown)))
            .opacity((shown * 1.6).min(1.))
            .child(inner)
            .into_any_element()
    }

    /// How far open the big player is (0 to 1) on its way to `open` (the side it moves to).
    pub(super) fn big_shown_toward(&self, open: bool) -> f32 {
        let target = if open { 1. } else { 0. };
        if !self.big_moving {
            return target;
        }
        let (from, since, ms) = self.big_from;
        let t = if ms > 0. {
            (since.elapsed().as_secs_f32() * 1000. / ms).min(1.)
        } else {
            1.
        };
        from + (target - from) * motion::ease_out(t)
    }

    /// Notes where the cover that opens the big player is drawn (put inside that cover).
    pub(super) fn big_art_probe(&self) -> impl IntoElement {
        let cell = self.big_art.clone();
        canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .size_full()
    }

    /// The cover's place as distances from the body's left, top, right and bottom edges, in a
    /// body `w` by `h`.
    fn big_art_edges(&self, w: f32, h: f32) -> Option<[f32; 4]> {
        let (art, body) = (self.big_art.get()?, self.body_bounds.get()?);
        let left = f32::from(art.left() - body.left());
        let top = f32::from(art.top() - body.top());
        let right = w - f32::from(art.right() - body.left());
        let bottom = h - f32::from(art.bottom() - body.top());
        Some([left, top, right, bottom])
    }

    pub(super) fn big_player(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use super::big_card::{COLUMN, PANE};
        self.load_big_options();
        let p = pal(cx);
        let look = self.now_look();
        let tint = look.as_ref().map(|l| l.vivid);
        let size = super::widgets::content_size(window);
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let big_look = self.big_look();
        // The Lyrics look shows the words itself: no lyrics beside them too.
        let side = match self.big_side {
            Side::Lyrics if big_look == "lyrics" => Side::None,
            side => side,
        };
        let angle = self.record_angle();
        // The record turns while the music plays; the Lyrics look lights its words as they
        // are sung. Neither needs frames otherwise: the line changes come with playback.
        if big_look == "record" && self.playback.playing && self.motion_allowed()
            || big_look == "lyrics" && self.words_lighting()
        {
            window.request_animation_frame();
        }
        let current = self.shown_item();
        let title_h = self.title_height(window);
        // The pane beside the column when the window has room for both; else it takes the
        // picture's place.
        let pane_beside = side != Side::None && w >= 1000.;
        let area_w = if pane_beside { w - PANE - 36. } else { w };
        let col = (area_w - 64.).clamp(260., COLUMN);
        let switch = self.version_switch("big-version", cx);
        let lyric = self.big_lyric_line(col, side, cx);
        // What sits under the picture: Song | Video, the title, the lyric line, the seek bar,
        // the buttons, the pill of tools and the gaps between them.
        let below = 58.
            + if lyric.is_some() { 36. } else { 0. }
            + 64.
            + 72.
            + 52.
            + 26.
            + if switch.is_some() { 46. } else { 0. }
            + 5. * 18.;
        let art = (h - title_h - below - 16.)
            .min(area_w - 96.)
            .clamp(120., 640.);
        // Settings › Appearance › Immersive cover: the cover sharp at the top, edge to edge,
        // melting into its own colour below; the parts start under it.
        let moving = current.as_ref().and_then(|c| self.moving_cover(&c.track));
        let imm_h = (h * 0.7).max(240.);
        let tone_of = |c: Option<Hsla>| match c {
            Some(c) if p.dark => hsla(c.h, (c.s * 0.8).min(0.5), 0.15, 1.),
            Some(c) => hsla(c.h, (c.s * 0.7).min(0.45), 0.88, 1.),
            None if p.dark => hsla(0., 0., 0.1, 1.),
            None => hsla(0., 0., 0.92, 1.),
        };
        let immersive = (self.settings.immersive_cover && big_look == "cover")
            .then(|| {
                moving
                    .clone()
                    .or_else(|| current.as_ref().and_then(|c| c.track.artwork.clone()))
            })
            .flatten()
            .map(|path| {
                let tone = tone_of(tint);
                (
                    top_cover(&path, moving.is_some(), tone, area_w, imm_h),
                    tone,
                )
            });
        let top = match tint {
            _ if let Some((_, tone)) = &immersive => *tone,
            Some(c) if p.dark => hsla(c.h, (c.s * 0.8).min(0.45), 0.2, 1.),
            Some(c) => hsla(c.h, (c.s * 0.7).min(0.4), 0.86, 1.),
            None => p.raised,
        };
        // Fade the background to the new cover's colour instead of snapping.
        if self.big_tint.2 == 0 {
            self.big_tint = (top, top, 1);
        } else if self.big_tint.1 != top {
            self.big_tint = (self.big_tint.1, top, self.big_tint.2 + 1);
        }
        let (from, to, tint_serial) = self.big_tint;
        let canvas = p.canvas;
        let ambient = self.ambient_look();
        // Ambient: the cover fills the whole screen at full strength.
        let fit = if ambient {
            1.
        } else {
            look.as_ref().map_or(1., |l| l.strength(p.dark))
        };
        let plain = immersive.is_none();
        // Into the song: the video's last frame fades out over the cover (or over the top
        // cover).
        let fade_out = (big_look == "cover")
            .then(|| match plain {
                false => self.fade_out_frame(area_w, imm_h, 0., window, cx),
                true => self.fade_out_frame(art, art, 12., window, cx),
            })
            .flatten();
        let (fade_over_top, fade_out) = if plain {
            (None, fade_out)
        } else {
            (fade_out, None)
        };
        let backdrop = look.and_then(|l| l.blur).filter(|_| plain).map(|blur| {
            img(blur)
                .absolute()
                .top(px(-h * 0.1))
                .left(px(-w * 0.1))
                .w(px(w * 1.2))
                .h(px(h * 1.2))
                .object_fit(ObjectFit::Cover)
                .opacity(
                    if ambient && !p.dark {
                        0.55
                    } else if ambient {
                        1.
                    } else if p.dark {
                        0.85
                    } else {
                        0.55
                    } * fit,
                )
        });
        // Settings › Appearance › Video glow: the playing video far out of focus, in the
        // backdrop's place, under the same veil.
        let backdrop_opacity = if p.dark { 0.85 } else { 0.55 };
        let glow = plain
            .then(|| self.video_glow_layer(w, h, backdrop_opacity, window, cx))
            .flatten();
        let backdrop = match &glow {
            Some((_, true)) => None,
            _ => backdrop,
        };
        // The picture's place: the pane (a window too narrow for both), the video, the look's
        // stage, the card; on an immersive cover, room (the cover is behind).
        let pane_in_picture = side != Side::None && !pane_beside;
        let picture: AnyElement = if pane_in_picture {
            // The picture's room, as wide as the column.
            let room = (h - title_h - below - 16.).max(150.);
            self.big_pane(side, col, room, cx)
        } else if big_look == "video" {
            self.video_stage((area_w - 96.).clamp(260., 1280.), art, 12., window, cx)
        } else if !plain {
            div().into_any_element()
        } else if big_look != "cover" {
            self.look_stage(
                big_look,
                art,
                area_w,
                angle,
                current.as_ref().map(|c| &c.track),
                cx,
            )
        } else {
            div()
                .relative()
                .rounded(px(13.))
                .map(|el| {
                    // The visualizer: a glow that breathes with the music.
                    if self.visualizer {
                        el.shadow(self.visualizer_glow(cx))
                    } else {
                        el.shadow(vec![BoxShadow {
                            color: gpui::black().opacity(if p.dark { 0.5 } else { 0.16 }),
                            offset: point(px(0.), px(18.)),
                            blur_radius: px(48.),
                            spread_radius: px(-6.),
                        }])
                    }
                })
                .child(
                    div().rounded(px(13.)).overflow_hidden().child(
                        // Settings › Appearance › Moving covers: the cover moves here too.
                        moving
                            .as_deref()
                            .and_then(|path| super::widgets::moving_cover("big-cover", path, art))
                            .unwrap_or_else(|| {
                                artwork(current.as_ref().map(|i| &i.track), art, cx)
                            }),
                    ),
                )
                .children(fade_out)
                .into_any_element()
        };
        let column = div()
            .w(px(area_w))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(18.))
            .pb(px(18.))
            .child(div().h(px(title_h - 18.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // The pane in the picture's place stays in its room (the card's shadow is
                    // not cut).
                    .when(pane_in_picture, |el| el.overflow_hidden())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(picture),
            )
            .when(self.visualizer && big_look != "visualizer" && plain, |el| {
                el.child(self.visualizer_strip(art, 40., cx))
            })
            .children(switch)
            .child(self.big_title(col, cx))
            .children(lyric)
            .child(self.big_seek(col, cx))
            .child(self.big_buttons(col, cx))
            .child(self.big_tools(cx));
        let pane = pane_beside.then(|| {
            motion::fade(
                div()
                    // Clear of the round buttons at the window's top.
                    .pt(px(title_h + 8.))
                    .pb(px(18.))
                    .pr(px(18.))
                    .pl(px(18.))
                    .h_full()
                    .flex_shrink_0()
                    .child(self.big_pane(side, PANE, h - title_h - 26., cx)),
                ("big-pane-in", side as usize),
                220,
                cx,
                |el, f, m| el.opacity(f).ml(px(16. * (1. - m))),
            )
        });
        let player = div()
            .id("big-player")
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .children(backdrop)
            .children(glow.map(|(layer, _)| layer))
            .children(immersive.map(|(layer, _)| layer))
            .children(fade_over_top.map(|frame| div().absolute().top_0().left_0().child(frame)))
            // Vignette: darken toward the edges and fade into the page at the bottom, so the
            // controls always sit on a calm surface.
            .when(plain, |el| {
                el.child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(p.canvas.opacity(0.25), 0.),
                    linear_color_stop(p.canvas.opacity(0.8), 1.),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(p.canvas.opacity(0.45), 0.),
                    linear_color_stop(p.canvas.opacity(0.), 0.3),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    270.,
                    linear_color_stop(p.canvas.opacity(0.45), 0.),
                    linear_color_stop(p.canvas.opacity(0.), 0.3),
                )))
            })
            .child(column)
            .children(pane);
        motion::animate(player, ("big-tint", tint_serial), 900, cx, move |el, t| {
            let tone = motion::mix(from, to, t);
            // Immersive: all of it the cover's tone.
            el.bg(linear_gradient(
                180.,
                linear_color_stop(tone, 0.),
                linear_color_stop(if plain { canvas } else { tone }, 0.85),
            ))
        })
    }

    /// The big player's own buttons, in the title bar while it is open: the round close and
    /// More buttons (the window's own buttons are the title bar's, in their pill).
    pub(super) fn big_bar(&self, cx: &mut Context<Self>) -> Div {
        self.big_top(cx)
    }

    /// The upcoming queue as a simple list, shared by the big and mini players.
    pub(super) fn up_next(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.playback.queue.len();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(faint(
                if count == 0 {
                    "Nothing queued".to_string()
                } else {
                    format!("Up next · {count}")
                },
                cx,
            ))
            .child(
                uniform_list(
                    "big-queue-list",
                    count,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        let p = pal(cx);
                        range
                            .map(|index| {
                                let item = &this.playback.queue[index];
                                div()
                                    .id(("big-queue-row", index))
                                    .h(px(48.))
                                    .w_full()
                                    .px_2()
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.ink.opacity(0.06)))
                                    .child(artwork(Some(&item.track), 34., cx))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .truncate()
                                                    .child(item.track.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .when(
                                                        super::video_ui::offered()
                                                            && needle_core::video::is_video(
                                                                &item.track,
                                                            ),
                                                        |el| {
                                                            el.child(super::video_ui::video_sign(
                                                                cx,
                                                            ))
                                                        },
                                                    )
                                                    .child(
                                                        meta(
                                                            item.track.display_artist().to_string(),
                                                            cx,
                                                        )
                                                        .min_w_0()
                                                        .truncate(),
                                                    ),
                                            ),
                                    )
                                    .on_click(cx.listener(move |this, event: &ClickEvent, _, _| {
                                        if event.click_count() == 2 {
                                            this.player.send(Command::Jump(index));
                                        }
                                    }))
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .flex_1(),
            )
    }
}
