//! The year story's card at the top of History (and on Home in December): wide, dark, the
//! outlined year, fanned covers that spread under the pointer, a light that runs round the
//! edge and across the year when it first shows and when the pointer comes in, then a slow
//! aurora only. A click opens the story; a right-click offers Play top 50, Make a playlist,
//! Save picture and Other years.
use super::{
    AppView, Event, motion,
    year_story::{Story, hours_words, story_covers},
    year_story_art::{
        self as art, AMBER, INK, IN_OUT, OUT, PAPER, TURN_ROOM, hex, paint_edge_light, phase,
        rgb_a, turned_cover,
    },
};
use gpui::{prelude::*, *};
use needle_core::{model::Track, year_story::YearStory};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

const CARD_H: f32 = 172.;
const RADIUS: f32 = 20.;
const LIGHT_MS: f32 = 1600.;
const SHEEN_MS: f32 = 1400.;
const FAN_MS: f32 = 300.;

/// A frame and the number of the window frame it was painted in.
type Painted = Rc<Cell<Option<(Bounds<Pixels>, u64)>>>;

/// The year story: the stories loaded, the card's motion, and the open story.
#[derive(Default)]
pub struct YearState {
    stories: HashMap<i32, Arc<YearStory>>,
    loading: HashSet<i32>,
    /// The years with listening, newest first.
    pub years: Vec<i32>,
    /// A year picked in Other years (else the one that makes sense now).
    picked: Option<i32>,
    /// Open the story for this year once it has loaded.
    open_when_loaded: Option<i32>,
    pub story: Option<Story>,
    /// The right-click menu: where, and its number (for its fade).
    pub menu: Option<(Point<Pixels>, usize)>,
    /// The card's frame as last painted, and in which window frame.
    frame: Painted,
    /// The window frames drawn (counted while the story's layer is drawn).
    pub frames: Cell<u64>,
    /// The light round the edge: when it last started; and whether it ran this session.
    light: Cell<Option<Instant>>,
    lit_once: Cell<bool>,
    /// Pointer over the card: since when (or when it left), and the fan's spread then.
    hover: (bool, Option<Instant>, f32),
    /// The pointer, in the card's own frame.
    pointer: Option<Point<Pixels>>,
    /// Where the turned covers and the grain are kept.
    pub art_dir: PathBuf,
    grain: Option<Option<PathBuf>>,
}

impl YearState {
    /// The card's frame, if it was painted in the last frame (so it is on screen).
    pub fn card_frame(&self) -> Option<Bounds<Pixels>> {
        self.frame
            .get()
            .filter(|(_, frame)| *frame == self.frames.get())
            .map(|(b, _)| b)
    }

    /// The year the card shows: the one picked, else this year (last year in January).
    pub fn year(&self) -> i32 {
        self.picked.unwrap_or_else(|| {
            needle_core::wrapped::default_year(&self.years, chrono::Local::now().date_naive())
        })
    }

    /// The big card (December, for this year's new story), or the small replay card (the
    /// rest of the year, for last year's). Test builds: NEEDLE_TEST_SMALL_YEAR_CARD shows the
    /// small card in December too.
    pub fn big(&self) -> bool {
        #[cfg(debug_assertions)]
        if std::env::var_os("NEEDLE_TEST_SMALL_YEAR_CARD").is_some() {
            return false;
        }
        needle_core::wrapped::year_card_big(chrono::Local::now().date_naive())
    }

    /// Film grain over the story (6%), in tiles.
    pub fn grain_layer(&self, w: f32, h: f32) -> Option<Div> {
        let path = self.grain.clone().flatten()?;
        let tile = 384.;
        let (cols, rows) = ((w / tile).ceil() as usize, (h / tile).ceil() as usize);
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .opacity(0.06)
                .children((0..rows).flat_map(|r| {
                    let path = path.clone();
                    (0..cols).map(move |c| {
                        img(path.clone())
                            .absolute()
                            .left(px(c as f32 * tile))
                            .top(px(r as f32 * tile))
                            .size(px(tile))
                    })
                })),
        )
    }
}

impl AppView {
    /// Load the story for `year` (and the years with listening), in the background.
    pub(super) fn load_year_story(&mut self, year: i32) {
        if !self.year.loading.insert(year) {
            return;
        }
        if self.year.grain.is_none() {
            self.year.grain = Some(super::ambient::make_grain(
                &self.library.directory.join("artwork").join("ambient").join("grain.png"),
            ));
            self.year.art_dir = self.library.directory.join("artwork").join("year-story");
        }
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<_> {
                Ok((library.year_story(year)?, library.listening_years()?))
            })();
            // The shapes with words in them, made here so the first frame does not wait.
            let _ = (art::year_outline(year), art::ring(year));
            let _ = sender.send(match result {
                Ok((story, years)) => Event::YearStory(Box::new(story), years),
                Err(e) => Event::Error(format!("Your year in music: {e:#}")),
            });
        });
    }

    /// The card's year, loaded afresh (History opened, or Home in December).
    pub(super) fn load_year_card(&mut self) {
        let year = self.year.year();
        // The card stays as it is until the new numbers come.
        self.year.loading.remove(&year);
        self.load_year_story(year);
    }

    pub(super) fn year_story_loaded(
        &mut self,
        story: YearStory,
        years: Vec<i32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let year = story.year;
        self.year.loading.remove(&year);
        self.year.years = years;
        let story = Arc::new(story);
        self.year.stories.insert(year, story.clone());
        if self.year.open_when_loaded == Some(year) {
            self.year.open_when_loaded = None;
            if story.plays > 0 {
                self.open_story(story, window, cx);
            } else {
                self.notify(format!("No listening in {year} yet. Play some music and come back."));
            }
        }
    }

    /// Open the story for `year` (the card's year if `None`), once its numbers are in.
    pub(super) fn open_year_story(
        &mut self,
        year: Option<i32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let year = year.unwrap_or_else(|| self.year.year());
        if let Some(story) = self.year.stories.get(&year).cloned() {
            if story.plays > 0 {
                self.open_story(story, window, cx);
            } else {
                self.notify(format!("No listening in {year} yet. Play some music and come back."));
            }
            return;
        }
        self.year.open_when_loaded = Some(year);
        self.load_year_story(year);
    }

    // The year's actions (the old year page's): from the card's menu and the story.

    /// The year's most played songs (up to 50, the core's list), as found in the library.
    fn year_top_tracks(&self, year: i32) -> Vec<Track> {
        self.year
            .stories
            .get(&year)
            .and_then(|s| self.library.tracks_by_ids(&s.top_song_ids).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|t| !t.missing)
            .collect()
    }

    fn play_year(&mut self, year: i32) {
        let tracks = self.year_top_tracks(year);
        if tracks.is_empty() {
            self.notify("Your year's songs are still loading. Try again in a moment.");
            return;
        }
        self.play_tracks(tracks, &format!("Your {year} in music"));
    }

    /// Make a playlist: "Top songs of 2026" from the core's top 50. Saving again brings the
    /// same playlist up to date instead of making another.
    fn save_year_playlist(&mut self, year: i32) {
        let Some(story) = self.year.stories.get(&year).cloned() else {
            self.notify("Your year's songs are still loading. Try again in a moment.");
            return;
        };
        let name = needle_core::wrapped::playlist_name(year);
        let before = self
            .playlists
            .iter()
            .find(|p| p.name == name && p.query.is_none() && p.server.is_none())
            .cloned();
        let after = needle_core::model::Playlist {
            id: before
                .as_ref()
                .map_or_else(|| format!("year-{year}"), |p| p.id.clone()),
            name: name.clone(),
            query: None,
            track_ids: story.top_song_ids.clone(),
            updated_at: chrono::Utc::now().timestamp(),
            ..before.clone().unwrap_or_default()
        };
        self.save_playlist_later(before, after, move |this, saved, _, cx| {
            match saved {
                Ok(_) => this.notify(format!("Saved \u{201c}{name}\u{201d}.")),
                Err(e) => this.fail(e),
            }
            cx.notify();
        });
    }

    /// Save picture: the core's share picture (1080 by 1920), where the person chooses.
    pub(super) fn save_year_story_picture(&mut self) {
        let Some(story) = self.shown_story() else {
            return;
        };
        let library = self.library.clone();
        self.background(move || {
            let name = format!("Your {} in music.png", story.year);
            // Test builds: a test run saves to a set path, with no dialog on anyone's screen.
            #[cfg(debug_assertions)]
            let set = std::env::var_os("NEEDLE_TEST_SAVE_TO").map(PathBuf::from);
            #[cfg(not(debug_assertions))]
            let set: Option<PathBuf> = None;
            let Some(path) = set.or_else(|| {
                rfd::FileDialog::new()
                    .set_file_name(&name)
                    .add_filter("PNG picture", &["png"])
                    .save_file()
            }) else {
                return Ok(String::new());
            };
            library.year_story_picture(&story, &path)?;
            Ok(format!(
                "Saved {}.",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
        });
    }

    /// Share: the same picture, copied (paste it anywhere). "Copied" shows on the button.
    pub(super) fn share_year_picture(&mut self) {
        let Some(story) = self.shown_story() else {
            return;
        };
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<Vec<u8>> {
                let path = std::env::temp_dir().join(format!(
                    "needle-year-{}-{}.png",
                    story.year,
                    std::process::id()
                ));
                library.year_story_picture(&story, &path)?;
                let png = std::fs::read(&path)?;
                let _ = std::fs::remove_file(&path);
                Ok(png)
            })();
            let _ = sender.send(match result {
                Ok(png) => Event::YearPicture(png),
                Err(e) => Event::Error(format!("The picture of your year: {e:#}")),
            });
        });
    }

    pub(super) fn year_picture_made(&mut self, png: Vec<u8>, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
            ImageFormat::Png,
            png,
        )));
        match self.year.story.as_mut() {
            Some(story) => story.copied = Some(Instant::now()),
            None => self.notify("Copied the picture of your year. Paste it anywhere."),
        }
    }

    /// The story open, or the card's.
    fn shown_story(&self) -> Option<Arc<YearStory>> {
        self.year
            .story
            .as_ref()
            .map(|s| s.data.clone())
            .or_else(|| self.year.stories.get(&self.year.year()).cloned())
    }

    /// The card for History (`width` is the room it has): the big one in December, else the
    /// small replay card. `None` with no listening in the year.
    pub(super) fn year_card(
        &self,
        id: &'static str,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.year.big() {
            self.year_card_big(id, width, window, cx)
        } else {
            self.year_card_small(id, width, cx)
        }
    }

    /// The small replay card (1 January to 30 November, for last year's story): one row with
    /// the 2x2 cover mosaic, the title, the hours, and a round replay button. Nothing loops.
    fn year_card_small(
        &self,
        id: &'static str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let story = self.year.stories.get(&self.year.year())?.clone();
        if story.plays == 0 {
            return None;
        }
        let covers = story_covers(&story);
        let tile = 23.;
        let mosaic = div()
            .size(px(48.))
            .flex_none()
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .children((0..4).map(|i| {
                let (path, seed) = covers.get(i % covers.len().max(1)).cloned().unwrap_or_default();
                super::widgets::cover_rounded(path.as_deref(), &seed, tile, 0., cx)
            }));
        let colors = story
            .palettes
            .first()
            .copied()
            .unwrap_or(needle_core::year_story::FALLBACK_PALETTES[0]);
        let colors = [hex(colors[0]), hex(colors[1]), hex(colors[2])];
        let frame = self.year.frame.clone();
        let frame_no = self.year.frames.get();
        let replay = div()
            .id((id, 2usize))
            .size(px(36.))
            .flex_none()
            .rounded_full()
            .bg(hex(PAPER))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .active(|s| s.opacity(0.88))
            .child(
                super::widgets::glyph("loop")
                    .size(px(18.))
                    .text_color(hex(INK)),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_year_story(None, window, cx)
            }));
        let card = div()
            .id(id)
            .relative()
            .w(px(width))
            .h(px(64.))
            .flex_none()
            .rounded(px(16.))
            .overflow_hidden()
            .bg(hex(INK))
            .border_1()
            .border_color(rgb_a(AMBER, 0.22))
            .hover(|s| s.border_color(rgb_a(AMBER, 0.4)))
            .text_color(hex(PAPER))
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| frame.set(Some((bounds, frame_no))),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(super::year_story::aurora(
                super::year_story::Colors::one(colors),
                width,
                64.,
                0.5,
                true,
            ))
            .children(self.year.grain_layer(width, 64.))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .pl(px(8.))
                    .pr(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(mosaic)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family("Bricolage Grotesque")
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_size(px(18.))
                                    .line_height(px(20.))
                                    .truncate()
                                    .child(format!("Your {} in music", story.year)),
                            )
                            .child(
                                div()
                                    .font_family("Inter")
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(12.))
                                    .text_color(rgb_a(PAPER, 0.7))
                                    .child(hours_words(story.seconds)),
                            ),
                    )
                    .child(replay),
            )
            .on_click(cx.listener(|this, _, window, cx| this.open_year_story(None, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.menu_serial += 1;
                    this.year.menu = Some((e.position, this.menu_serial));
                    cx.notify();
                }),
            );
        Some(card.into_any_element())
    }

    /// The big card (December): the aurora, the outlined year, the fanned covers, the light.
    pub(super) fn year_card_big(
        &self,
        id: &'static str,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let story = self.year.stories.get(&self.year.year())?.clone();
        if story.plays == 0 {
            return None;
        }
        let now = Instant::now();
        let still = !motion::enabled(cx);
        // The light runs once when the card first shows in a session.
        if !self.year.lit_once.get() {
            self.year.lit_once.set(true);
            if !still {
                self.year.light.set(Some(now));
            }
        }
        let light_ms = self
            .year
            .light
            .get()
            .map(|at| now.saturating_duration_since(at).as_secs_f32() * 1000.);
        let (hovered, hover_at, hover_from) = self.year.hover;
        let fan = match hover_at {
            Some(at) if !still => {
                let p = OUT.at(phase(
                    now.saturating_duration_since(at).as_secs_f32() * 1000.,
                    0.,
                    FAN_MS,
                ));
                let to = if hovered { 1. } else { 0. };
                hover_from + (to - hover_from) * p
            }
            _ => {
                if hovered && !still {
                    1.
                } else {
                    0.
                }
            }
        };
        let fan_moving = hover_at.is_some_and(|at| at.elapsed().as_secs_f32() * 1000. < FAN_MS);
        let light_running = light_ms.is_some_and(|ms| ms < LIGHT_MS.max(SHEEN_MS));
        if fan_moving || light_running {
            window.request_animation_frame();
        }
        let active = window.is_window_active();
        let narrow = width < 640.;
        let year = story.year;
        let colors = story
            .palettes
            .first()
            .copied()
            .unwrap_or(needle_core::year_story::FALLBACK_PALETTES[0]);
        let colors = [hex(colors[0]), hex(colors[1]), hex(colors[2])];

        // The aurora: three soft lights from the year's colours, drifting slowly (on Needle's
        // timer), still when the window is in the background or motion is reduced.
        let drifting = active && !still;
        if drifting {
            motion::mark_slow_loop();
        }
        let aurora = super::year_story::aurora(
            super::year_story::Colors::one(colors),
            width,
            CARD_H,
            0.55,
            !drifting,
        );

        // The outlined year at the right, partly below the card's foot.
        let big = if narrow { 120. } else { 196. };
        let outline = art::year_outline(year).map(|(path, w, h)| {
            let scale = big / 196.;
            let (w, h) = (w * scale, h * scale);
            let foot = if narrow { 26. } else { 50. };
            let top = CARD_H + foot - big * 0.22 - h;
            let left = width + if narrow { 8. } else { 6. } - w;
            (path, left, top, w, h)
        });
        let year_layers = outline.clone().map(|(path, left, top, w, h)| {
            let mut layer = div().absolute().inset_0().child(
                svg()
                    .path(path.clone())
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(w))
                    .h(px(h))
                    .text_color(rgb_a(PAPER, 0.22)),
            );
            // The light across the year: a band moving left to right (1.4 s), soft at its
            // edges (nested windows onto a brighter copy).
            if let Some(ms) = light_ms.filter(|ms| *ms < SHEEN_MS) {
                let p = IN_OUT.at(ms / SHEEN_MS);
                let band = w * 0.3;
                let center = left - band + p * (w + 2. * band);
                for (part, alpha) in [(1., 0.22), (0.66, 0.25), (0.36, 0.38)] {
                    let bw = band * part;
                    let x = center - bw / 2.;
                    layer = layer.child(
                        div()
                            .absolute()
                            .left(px(x))
                            .top_0()
                            .w(px(bw))
                            .h(px(CARD_H))
                            .overflow_hidden()
                            .child(
                                svg()
                                    .path(path.clone())
                                    .absolute()
                                    .left(px(left - x))
                                    .top(px(top))
                                    .w(px(w))
                                    .h(px(h))
                                    .text_color(rgb_a(0xffecc8, alpha)),
                            ),
                    );
                }
            }
            layer
        });

        // The fan: three covers turned and stacked, spreading out under the pointer.
        let covers = story_covers(&story);
        let scale = window.scale_factor();
        let fan_view = (!narrow).then(|| {
            let fan_x = width - 220. - 96.;
            let fan_y = 34.;
            // (cover, rest angle, rest x, rest y, spread angle, spread x, spread y, grow)
            let poses = [
                (2usize, -13., -26., 8., -22., -64., 12., 1.),
                (1, -3., -8., 0., -4., -14., -10., 1.06),
                (0, 9., 16., 6., 17., 44., 10., 1.),
            ];
            let mut stack = div().absolute().left(px(fan_x)).top(px(fan_y)).size(px(96.));
            for (i, a0, x0, y0, a1, x1, y1, g1) in poses {
                let angle: f32 = a0 + (a1 - a0) * fan;
                let (x, y) = (x0 + (x1 - x0) * fan, y0 + (y1 - y0) * fan);
                let grow = 1. + (g1 - 1.) * fan;
                let (path, seed) = covers.get(i % covers.len().max(1)).cloned().unwrap_or_default();
                let side = 96. * grow;
                let turned = turned_cover(
                    &self.year.art_dir,
                    path.as_deref(),
                    &seed,
                    (96. * scale).round() as u32,
                    angle.round() as i32,
                );
                stack = stack.child(match turned {
                    Some(file) => {
                        let room = side * TURN_ROOM;
                        img(file)
                            .absolute()
                            .left(px(48. + x - room / 2.))
                            .top(px(48. + y - room / 2.))
                            .size(px(room))
                            .into_any_element()
                    }
                    None => div()
                        .absolute()
                        .left(px(48. + x - side / 2.))
                        .top(px(48. + y - side / 2.))
                        .child(super::widgets::cover_rounded(
                            path.as_deref(),
                            &seed,
                            side,
                            12.,
                            cx,
                        ))
                        .into_any_element(),
                });
            }
            stack
        });

        // The pointer's soft light.
        let spot = (hovered && !still).then_some(self.year.pointer).flatten().map(|p| {
            let side = 520.;
            art::glow_box(
                rgb_a(0xfff0d7, 0.15 * fan.max(0.3)),
                f32::from(p.x) - side / 2.,
                f32::from(p.y) - side / 2.,
                side,
                side,
            )
        });

        let artist = story
            .top_artist
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let hours = hours_words(story.seconds);
        let line = {
            let mut text = format!("{hours}.");
            let mut highlights = vec![(
                0..hours.len(),
                HighlightStyle {
                    color: Some(hex(PAPER)),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                },
            )];
            if !artist.is_empty() {
                text.push_str(" Most played: ");
                let start = text.len();
                text.push_str(&artist);
                highlights.push((
                    start..text.len(),
                    HighlightStyle {
                        color: Some(hex(PAPER)),
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    },
                ));
            }
            StyledText::new(text).with_highlights(highlights)
        };
        let text_room = if narrow {
            width - 52.
        } else {
            (width - 220. - 96. - 70. - 26.).max(160.)
        };
        let play = div()
            .id((id, 1usize))
            .absolute()
            .left(px(26.))
            .bottom(px(22.))
            .flex()
            .items_center()
            .gap(px(9.))
            .pl(px(14.))
            .pr(px(18.))
            .py(px(10.))
            .rounded_full()
            .bg(hex(PAPER))
            .text_color(hex(INK))
            .font_family("Inter")
            .font_weight(FontWeight::BOLD)
            .text_size(px(13.))
            .cursor_pointer()
            .active(|s| s.opacity(0.88))
            .child(svg().path(art::play_shape()).w(px(9.)).h(px(12.)).text_color(hex(INK)))
            .child("Play your year")
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_year_story(None, window, cx)
            }));

        let frame = self.year.frame.clone();
        let frame_no = self.year.frames.get();
        let edge = light_ms.filter(|ms| *ms < LIGHT_MS).map(|ms| {
            canvas(
                move |bounds, _, _| bounds,
                move |_, bounds, window, _| {
                    paint_edge_light(bounds, RADIUS, ms / LIGHT_MS, window)
                },
            )
            .absolute()
            .inset_0()
        });
        let card = div()
            .id(id)
            .relative()
            .w(px(width))
            .h(px(CARD_H))
            .flex_none()
            .rounded(px(RADIUS))
            .overflow_hidden()
            .bg(hex(INK))
            .border_1()
            .border_color(rgb_a(AMBER, 0.22))
            .text_color(hex(PAPER))
            .cursor_pointer()
            .child(canvas(
                move |bounds, _, _| frame.set(Some((bounds, frame_no))),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0())
            .child(aurora)
            .children(self.year.grain_layer(width, CARD_H))
            .children(spot)
            .children(year_layers)
            .children(fan_view)
            .child(
                div()
                    .absolute()
                    .left(px(26.))
                    .top(px(26.))
                    .font_family("Bricolage Grotesque")
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_size(px(if narrow { 28. } else { 34. }))
                    .line_height(px(36.))
                    .whitespace_nowrap()
                    .child(format!("Your {year} in music")),
            )
            .child(
                div()
                    .absolute()
                    .left(px(26.))
                    .top(px(70.))
                    .w(px(text_room))
                    .font_family("Inter")
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(14.))
                    .text_color(rgb_a(PAPER, 0.72))
                    .truncate()
                    .child(line),
            )
            .child(play)
            .children(edge)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                let now = Instant::now();
                let (was, at, from) = this.year.hover;
                // The fan goes on from where it is.
                let shown = match at {
                    Some(at) => {
                        let p = OUT.at(phase(
                            now.saturating_duration_since(at).as_secs_f32() * 1000.,
                            0.,
                            FAN_MS,
                        ));
                        from + ((if was { 1. } else { 0. }) - from) * p
                    }
                    None => 0.,
                };
                this.year.hover = (*hovered, Some(now), shown);
                // The light runs again when the pointer comes in (not while it runs).
                if *hovered
                    && motion::enabled(cx)
                    && this
                        .year
                        .light
                        .get()
                        .is_none_or(|at| at.elapsed().as_secs_f32() * 1000. >= LIGHT_MS)
                {
                    this.year.light.set(Some(now));
                }
                if !*hovered {
                    this.year.pointer = None;
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if let Some((bounds, _)) = this.year.frame.get() {
                    this.year.pointer = Some(e.position - bounds.origin);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _, window, cx| this.open_year_story(None, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    this.menu_serial += 1;
                    this.year.menu = Some((e.position, this.menu_serial));
                    cx.notify();
                }),
            );
        Some(card.into_any_element())
    }

    /// The card's right-click menu.
    pub(super) fn year_menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        use super::menus::Entry;
        let (position, serial) = self.year.menu?;
        let year = self.year.year();
        let top = self
            .year
            .stories
            .get(&year)
            .map_or(50, |s| s.top_song_ids.len().clamp(1, 50));
        let mut entries = vec![
            Entry::item("play", format!("Play top {top}"), None, move |this, _, cx| {
                this.year.menu = None;
                this.play_year(year);
                cx.notify();
            }),
            Entry::item("playlist", "Make a playlist", None, move |this, _, cx| {
                this.year.menu = None;
                this.save_year_playlist(year);
                cx.notify();
            }),
            Entry::item("import", "Save picture", None, |this, _, cx| {
                this.year.menu = None;
                this.save_year_story_picture();
                cx.notify();
            }),
        ];
        let others: Vec<i32> = self
            .year
            .years
            .iter()
            .copied()
            .filter(|y| *y != year)
            .take(8)
            .collect();
        if !others.is_empty() {
            entries.push(Entry::Separator);
            entries.push(Entry::Label("Other years".into()));
            for other in others {
                entries.push(Entry::item(
                    "history",
                    other.to_string(),
                    None,
                    move |this, window, cx| {
                        this.year.menu = None;
                        this.year.picked = Some(other);
                        this.open_year_story(Some(other), window, cx);
                        cx.notify();
                    },
                ));
            }
        }
        let rows = Self::menu_rows(&entries, None, cx);
        let body = div()
            .id("year-menu")
            .occlude()
            .min_w(px(200.))
            .p_1()
            .map(|el| {
                use gpui_component::ActiveTheme as _;
                let fill = cx.theme().popover;
                super::glass::pane(el, 9., 14., fill, cx)
            })
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.year.menu = None;
                cx.notify();
            }))
            .children(rows);
        let body = motion::fade(body, ("year-menu-in", serial), 140, cx, |el, f, m| {
            el.opacity(f).mt(px(6. * (1. - m)))
        });
        Some(
            deferred(
                anchored()
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(3),
        )
    }
}
