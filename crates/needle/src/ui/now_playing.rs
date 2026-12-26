use super::{
    AppView, motion, pal,
    widgets::{artwork, faint, meta},
};
use gpui::{prelude::*, *};
use needle_core::audio::Command;

/// The immersive cover across the top (Settings › Appearance › Immersive cover): the whole
/// square, sharp, as large as the free area (`w` wide, `h` tall at most) lets it be and never
/// above 1.25 times its own pixels; at the top, centred, melting into the player's soft
/// backdrop at its foot and, when it is narrower than the area, at its sides (the backdrop
/// fills the room beside it and under the pane). GPUI cannot fade a picture with a mask, so
/// the cover is drawn as nested copies of itself, the outer ones more see-through. A moving
/// cover is one picture, its foot and sides under a veil of the page's colour.
fn top_cover(
    path: &str,
    moving: bool,
    veil: Hsla,
    w: f32,
    full: f32,
    h: f32,
    scale: f32,
) -> AnyElement {
    /// Nested copies, from the edge in.
    const LAYERS: usize = 64;
    // On whole screen pixels, so the copies' edges and pictures line up exactly.
    let snap = |v: f32| (v * scale).round() / scale.max(0.5);
    let most = (!moving)
        .then(|| cover_pixels(path))
        .flatten()
        .map_or(f32::MAX, |px| px as f32 * 1.25 / scale.max(0.5));
    let side_len = snap(w.min(h).min(most).max(1.));
    let x0 = snap((w - side_len) / 2.);
    let narrower = side_len < w - 1.;
    let frames = moving
        .then(|| super::moving::image(std::path::Path::new(path)))
        .flatten();
    // As wide as the window (`full`): the darker strip at its top runs under the pane too.
    let mut layer = div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(full.max(w)))
        .h(px(side_len))
        .overflow_hidden();
    if let Some(frames) = frames {
        let veil_edge = |angle: f32| {
            linear_gradient(
                angle,
                linear_color_stop(veil.opacity(0.), 0.),
                linear_color_stop(veil, 1.),
            )
        };
        let edge = side_len * 0.18;
        layer = layer
            .child(
                img(frames)
                    // GPUI steps through a moving picture's frames only for an image with an id.
                    .id("immersive-cover")
                    .absolute()
                    .top_0()
                    .left(px(x0))
                    .size(px(side_len))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(side_len * 0.5))
                    .bg(veil_edge(180.)),
            )
            .when(narrower, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(x0))
                        .w(px(edge))
                        .bg(veil_edge(270.)),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(x0 + side_len - edge))
                        .w(px(edge))
                        .bg(veil_edge(90.)),
                )
            });
    } else {
        // The largest copy kept for this size (never one smaller than it is drawn).
        let still: ImageSource = super::thumbs::for_size(path, side_len)
            .unwrap_or_else(|| path.into())
            .into();
        // Nested copies of the cover, each a little smaller (in from the sides, up from the
        // foot): their strengths stack to a smooth ramp, and no two copies meet edge to edge,
        // so there is no seam. Over the blurred copy of the same picture the steps vanish.
        let side = if narrower { side_len * 0.18 } else { 0. };
        let foot = side_len * 0.45;
        let mut shown = 0f32;
        for k in 0..LAYERS {
            let t = (k + 1) as f32 / LAYERS as f32;
            let target = t * t * (3. - 2. * t);
            // The opacity that brings what is shown so far up to the target.
            let alpha = if shown >= 1. {
                0.
            } else {
                1. - (1. - target) / (1. - shown)
            };
            shown = target;
            let inset = snap(side * k as f32 / LAYERS as f32);
            let lift = snap(foot * k as f32 / LAYERS as f32);
            let (x, cw, ch) = (x0 + inset, side_len - 2. * inset, side_len - lift);
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top_0()
                    .w(px(cw))
                    .h(px(ch))
                    .overflow_hidden()
                    .opacity(alpha.clamp(0., 1.))
                    .child(
                        img(still.clone())
                            .absolute()
                            .left(px(x0 - x))
                            .top_0()
                            .size(px(side_len))
                            .object_fit(ObjectFit::Cover),
                    ),
            );
        }
    }
    // At its top, a little darker, so the round buttons read.
    layer
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .h(px(120.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(veil.opacity(0.45), 0.),
                    linear_color_stop(veil.opacity(0.), 1.),
                )),
        )
        .into_any_element()
}

/// A cover file's own size in pixels (its longer side), read from its header once.
fn cover_pixels(path: &str) -> Option<u32> {
    use std::{collections::HashMap, sync::Mutex};
    static KNOWN: Mutex<Option<HashMap<String, Option<u32>>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_with(HashMap::new);
    if let Some(found) = known.get(path) {
        return *found;
    }
    let found = image::ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .and_then(|r| r.into_dimensions().ok())
        .map(|(w, h)| w.max(h));
    if known.len() > 500 {
        known.clear();
    }
    known.insert(path.to_string(), found);
    found
}

/// A larger copy of a source's cover for the immersive cover, when its link names its size
/// (YouTube Music's `…=w544-h544-…`): the same link at 1200 pixels, from the covers' own
/// loader (asked once; `None` until it is here, then the small one shows meanwhile).
fn larger_cover(track: &needle_core::model::Track) -> Option<String> {
    let link = &track.catalogue.as_ref()?.picture;
    let at = link.rfind("=w")?;
    let rest = &link[at + 2..];
    let w_end = rest.find(|c: char| !c.is_ascii_digit())?;
    let after_w = &rest[w_end..];
    let h_digits = after_w.strip_prefix("-h")?;
    let h_end = h_digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(h_digits.len());
    if w_end == 0 || h_end == 0 || rest[..w_end].parse::<u32>().ok()? >= 1200 {
        return None;
    }
    let larger = format!("{}=w1200-h1200{}", &link[..at], &h_digits[h_end..]);
    super::catalogue_ui::cover_path(&larger)
}

/// One part of the big player's column, with (test builds) its place noted for the check that
/// Song and Video put every part at the same place (`e2e::BIG_PLACES`). The wrapper takes its
/// part's own size, so nothing moves.
fn placed(name: &'static str, part: impl IntoElement) -> Div {
    let el = div().flex_shrink_0().relative().child(part);
    #[cfg(debug_assertions)]
    let el = el.child(
        canvas(
            move |bounds, _, _| super::e2e::note_big_place(name, bounds),
            |_, _, _, _| {},
        )
        .absolute()
        .size_full(),
    );
    #[cfg(not(debug_assertions))]
    let _ = name;
    el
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
        #[cfg(debug_assertions)]
        let _part = super::e2e::Part::new("big player");
        self.load_big_options();
        let p = pal(cx);
        #[cfg(debug_assertions)]
        let look_part = super::e2e::Part::new("colours (now_look)");
        let look = self.now_look();
        #[cfg(debug_assertions)]
        drop(look_part);
        let size = super::widgets::content_size(window);
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let big_look = self.big_look();
        // The Video look takes nothing from the song's cover: a plain backdrop (or the Video
        // glow), so the words read on any video.
        let look = look.filter(|_| big_look != "video");
        let tint = look.as_ref().map(|l| l.vivid);
        // The pane's tab changes the pane's content only: an open pane keeps its room on every
        // tab (with the Lyrics look, its Lyrics tab says the words are in the player).
        let side = self.big_side;
        let angle = self.record_angle();
        if big_look == "record" {
            self.arm_angle(window);
        }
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
        let pane_beside = side != Side::None && w >= 870.;
        let sleeves = big_look == "cover"
            && self.sleeve_cover
            && !self.settings.immersive_cover
            && !self.visualizer
            && current.is_some()
            && w >= 780.
            && h >= 610.;
        let pane_width = if w < 1000. {
            (w - 520.).clamp(342., PANE)
        } else if sleeves {
            (w * 0.405).clamp(PANE, 640.)
        } else {
            PANE
        };
        let area_w = if pane_beside { w - pane_width - 36. } else { w };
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
        let art = if sleeves {
            art.min((area_w - 74.) / 1.64)
        } else {
            art
        };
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
                moving.clone().or_else(|| {
                    // The largest cover the app has or can get for it.
                    current
                        .as_ref()
                        .and_then(|c| larger_cover(&c.track).or_else(|| c.track.artwork.clone()))
                })
            })
            .flatten()
            .map(|path| {
                #[cfg(debug_assertions)]
                let _part = super::e2e::Part::new("immersive cover");
                (
                    top_cover(
                        &path,
                        moving.is_some(),
                        p.canvas,
                        area_w,
                        w,
                        imm_h,
                        window.scale_factor(),
                    ),
                    tone_of(tint),
                )
            });
        let top = match tint {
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
        // The backdrop: the blurred cover, under an immersive cover too (it melts into it).
        let backdrop = look.and_then(|l| l.blur).map(|blur| {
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
        #[cfg(debug_assertions)]
        let glow_part = super::e2e::Part::new("video glow");
        let glow = plain
            .then(|| self.video_glow_layer(w, h, backdrop_opacity, window, cx))
            .flatten();
        #[cfg(debug_assertions)]
        drop(glow_part);
        let backdrop = match &glow {
            Some((_, true)) => None,
            _ => backdrop,
        };
        // The picture's place: the pane (a window too narrow for both), the video, the look's
        // stage, the card; on an immersive cover, room (the cover is behind).
        let pane_in_picture = side != Side::None && !pane_beside;
        // The Video look (DESIGN part 17; PORT-1123 P1: Song <-> Video moves no part): the same
        // column as the song's, every part at the same place; only the picture changes. The
        // whole frame, never cut, in the room the cover takes.
        let video_here = big_look == "video" && !pane_in_picture;
        // Settings › Appearance › Immersive cover on a video: edge to edge from the top edge,
        // behind the parts as the immersive cover is, melting at its foot, only when the whole
        // frame fills the free area's width above the parts; else a card, in the cover's room.
        let melt_room_h = (h - below - 16.).max(150.);
        let melt_video = self.settings.immersive_cover
            && video_here
            && melt_room_h * self.video_aspect() >= area_w - 1.;
        // The small line at the top lies on the frame there: it hides.
        self.big_opts.video_edge.set(melt_video);
        #[cfg(debug_assertions)]
        let picture_part = super::e2e::Part::new("picture");
        let picture: AnyElement = if pane_in_picture {
            // The picture's room, as wide as the column.
            let room = (h - title_h - below - 16.).max(150.);
            self.big_pane(side, col, room, cx)
        } else if video_here && melt_video {
            // Edge to edge: the video is a layer from the top edge (`video_top`); its room here
            // stays empty, as an immersive cover's does.
            div().into_any_element()
        } else if video_here {
            // A card: the cover's room keeps its height (the parts stay still); the whole frame
            // takes that height and the width its shape gives, wider than the cover's square
            // and the column too, within the player's side margins (the cover's own limit);
            // when the width limits it, less high, centred in the room.
            self.video_stage((area_w - 96.).max(260.), art, 13., false, window, cx)
        } else if !plain {
            div().into_any_element()
        } else if big_look == "lyrics" {
            // The Lyrics look: the cover and the title small at the top, the words under them.
            let stage = self.look_stage(
                big_look,
                // Room for the small cover and title above the words.
                (art - 64.).max(100.),
                area_w,
                angle,
                current.as_ref().map(|c| &c.track),
                cx,
            );
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_4()
                .children(current.as_ref().map(|c| {
                    let track = &c.track;
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .rounded(px(8.))
                                .overflow_hidden()
                                .shadow_md()
                                .child(artwork(Some(track), 44., cx)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(needle_core::video::shown_title(track)),
                                )
                                .child(faint(track.display_artist().to_string(), cx)),
                        )
                }))
                .child(stage)
                .into_any_element()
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
        // Edge to edge: from the top edge, the whole width, behind the parts.
        let picture = if sleeves && plain && !pane_in_picture && !video_here {
            if self.playback.playing && self.motion_allowed() {
                window.request_animation_frame();
            }
            super::studio::vinyl_sleeve(picture, art, angle, cx)
        } else {
            picture
        };
        let video_top = (video_here && melt_video)
            .then(|| self.video_stage(area_w, melt_room_h, 0., true, window, cx));
        #[cfg(debug_assertions)]
        drop(picture_part);
        #[cfg(debug_assertions)]
        let column_part = super::e2e::Part::new("column");
        let shift = self.column_shift(pane_beside, area_w / 2., window, cx);
        let parts = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(18.))
            .children(switch.map(|chip| {
                placed(
                    "chip",
                    div().w(px(col)).h(px(44.)).mb(px(-10.)).flex().child(chip),
                )
            }))
            .child(placed(
                "title",
                self.big_title(col, if h < 700. { 26. } else { 32. }, cx),
            ))
            .children(lyric.map(|l| placed("lyric", l)))
            .child(placed("seek", self.big_seek(col, cx)))
            .child(placed("buttons", self.big_buttons(col, cx)))
            .child(placed("tools", self.big_tools(cx)));
        let column = div()
            .relative()
            .left(px(shift))
            .w(px(area_w))
            .h_full()
            .flex_shrink_0()
            .flex();
        let column = column
            .flex_col()
            .items_center()
            .gap(px(18.))
            .pb(px(18.))
            .children(video_top.map(|video| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(area_w))
                    .flex()
                    .justify_center()
                    .child(placed("picture-top", video))
            }))
            .child(div().h(px(title_h - 18.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // Nothing here clips: a clip cuts the card's and the pane's soft shadows
                    // into bands (the pane keeps its own content in).
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(placed("picture", picture)),
            )
            .when(self.visualizer && big_look != "visualizer" && plain, |el| {
                el.child(self.visualizer_strip(art, 40., cx))
            })
            .child(parts);
        #[cfg(debug_assertions)]
        drop(column_part);
        #[cfg(debug_assertions)]
        let _pane_part = super::e2e::Part::new("pane");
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
                    .child(self.big_pane(side, pane_width, h - title_h - 26., cx)),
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
            // Vignette: darken toward the edges and fade into the page at the bottom, so the
            // controls always sit on a calm surface.
            .map(|el| {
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
            // The immersive cover over the backdrop it melts into.
            .children(immersive.map(|(layer, _)| layer))
            .children(fade_over_top.map(|frame| div().absolute().top_0().left_0().child(frame)))
            .child(column)
            .children(pane);
        motion::animate(player, ("big-tint", tint_serial), 900, cx, move |el, t| {
            let tone = motion::mix(from, to, t);
            // Immersive: all of it the cover's tone.
            el.bg(linear_gradient(
                180.,
                linear_color_stop(tone, 0.),
                linear_color_stop(canvas, 0.85),
            ))
        })
    }

    /// The big player's own buttons, in the title bar while it is open: the round close and
    /// More buttons (the window's own buttons are the title bar's, in their pill).
    pub(super) fn big_bar(&self, cx: &mut Context<Self>) -> Div {
        self.big_top(cx)
    }

    /// The player estimates one pass, including the current song and any tempo changes.
    pub(super) fn queue_caption(&self) -> String {
        queue_summary(
            self.playback.queue.len(),
            self.player.queue_remaining_seconds(),
        )
    }

    /// The upcoming queue, shared by the big and mini players.
    pub(super) fn up_next(&self, feature: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.playback.queue.len();
        let p = pal(cx);
        let undo = self.player.can_undo_queue();
        let offset = usize::from(feature && count > 0);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .h(px(28.))
                    .child(
                        meta(
                            if count == 0 {
                                "Nothing queued".into()
                            } else {
                                self.queue_caption()
                            },
                            cx,
                        )
                        .truncate(),
                    )
                    .when(undo, |el| {
                        el.child(
                            div()
                                .id("queue-undo")
                                .flex_shrink_0()
                                .cursor_pointer()
                                .text_color(p.accent)
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .hover(|s| s.underline())
                                .child("Undo")
                                .tooltip(|w, cx| {
                                    gpui_component::tooltip::Tooltip::new(
                                        "Restore the previous queue",
                                    )
                                    .build(w, cx)
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.player.undo_queue() {
                                        this.notify("Undo expired.");
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(count == 0, |el| el.child(self.empty_queue(cx)))
            .when(offset == 1, |el| el.child(self.next_cover(cx)))
            .child(
                uniform_list(
                    "big-queue-list",
                    count - offset,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let p = pal(cx);
                        range
                            .map(|row| {
                                let index = row + offset;
                                let item = &this.playback.queue[index];
                                let play = item.track.id.clone();
                                let jump = play.clone();
                                div()
                                    .id(("big-queue-row", index))
                                    .group("up-next")
                                    .h(px(64.))
                                    .w_full()
                                    .px_3()
                                    .rounded(px(13.))
                                    .when(index == 0, |el| el.bg(p.accent.opacity(0.105)))
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.ink.opacity(0.06)))
                                    .child(
                                        div()
                                            .relative()
                                            .flex_shrink_0()
                                            .child(artwork(Some(&item.track), 44., cx))
                                            .child(
                                                div()
                                                    .id(("play-queued", index))
                                                    .absolute()
                                                    .inset_0()
                                                    .rounded(px(5.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .bg(gpui::black().opacity(0.55))
                                                    .opacity(0.)
                                                    .group_hover("up-next", |s| s.opacity(1.))
                                                    .child(
                                                        super::widgets::glyph("play")
                                                            .size(px(18.))
                                                            .text_color(gpui::white()),
                                                    )
                                                    .tooltip(|w, cx| {
                                                        gpui_component::tooltip::Tooltip::new(
                                                            "Play now",
                                                        )
                                                        .build(w, cx)
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, event: &ClickEvent, _, cx| {
                                                            cx.stop_propagation();
                                                            if event.click_count() == 1 {
                                                                this.player.send(Command::JumpTo(
                                                                    play.clone(),
                                                                    index,
                                                                ));
                                                            }
                                                        },
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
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
                                    .child(this.up_next_tools(index, cx))
                                    .tooltip({
                                        let label = format!(
                                            "{} · {}",
                                            item.track.title,
                                            item.track.display_artist()
                                        );
                                        move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(label.clone())
                                                .build(window, cx)
                                        }
                                    })
                                    .on_click(cx.listener(move |this, event: &ClickEvent, _, _| {
                                        if event.click_count() == 2 {
                                            this.player.send(Command::JumpTo(jump.clone(), index));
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

fn queue_summary(count: usize, seconds: f64) -> String {
    let songs = if count == 1 {
        "1 song".to_owned()
    } else {
        format!("{} songs", super::widgets::count(count))
    };
    if seconds < 1. || !seconds.is_finite() {
        return songs;
    }
    let time = needle_core::model::format_duration(seconds);
    format!("{songs} · {time} left")
}

#[cfg(test)]
mod queue_caption_tests {
    use super::queue_summary;

    #[test]
    fn queue_summary_handles_hours_and_unknown_duration() {
        assert_eq!(queue_summary(1, 3612.), "1 song · 1:00:12 left");
        assert_eq!(queue_summary(3, 125.), "3 songs · 2:05 left");
        for seconds in [0., 0.9, -1., f64::NAN, f64::INFINITY] {
            assert_eq!(queue_summary(2, seconds), "2 songs");
        }
    }
}
