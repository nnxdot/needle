//! "Your year in music", the story: seven pages in a column in the window, over a dark scrim
//! in the page's colours. It grows out of the History card and closes back into it. One clock
//! drives each page (its progress bar); every moving part is drawn from that page time, so a
//! pause stops everything at once. The numbers and sentences are the core's
//! (`needle_core::year_story`), the same on every app. See YEAR-STORY.md and
//! design/year-story.html (the drawing wins for looks and motion).
use super::{
    AppView, motion,
    widgets::{content_size, count, glyph},
    year_story_art::{
        self as art, AMBER, Bubbles, Confetti, Curve, DRAWER, DROP, INK, LAND, ODO, OUT, PAPER,
        SLIDE, SPRING, hex, phase, rgb_a, spread,
    },
};
use gpui::{prelude::*, *};
use needle_core::year_story::{FALLBACK_PALETTES, YearStory};
use std::{sync::Arc, time::Instant};

actions!(year_story, [StoryNext, StoryBack, StoryPause, StoryClose]);

/// The story's keys, while it is open (it has the focus).
pub fn bind_keys(cx: &mut App) {
    let context = Some("YearStory");
    cx.bind_keys([
        KeyBinding::new("right", StoryNext, context),
        KeyBinding::new("left", StoryBack, context),
        KeyBinding::new("space", StoryPause, context),
        KeyBinding::new("escape", StoryClose, context),
    ]);
}

/// How far the top song's record slides out of its cover (the drawing's 24, less on the
/// column so the title keeps room).
const PEEK: f32 = 16.;
/// Where the top artist's ring starts: far enough under "Your top artist" that the turning
/// words never come near it (the drawing's 96 left them almost touching).
const PORTRAIT_TOP: f32 = 120.;
/// How long each page shows, in ms. The last one stays until closed.
const PAGE_MS: [f32; 7] = [3600., 4600., 4400., 4600., 4800., 6500., 7000.];
const PAGES: usize = 7;
/// The drawing's width: every size on a page is in these units, times `k`.
const UW: f32 = 282.;
/// The page's height in the same units (the column is 9 by 19.5).
const UH: f32 = UW * 19.5 / 9.;
const OPEN_MS: f32 = 450.;
const CLOSE_MS: f32 = 380.;
const STILL_MS: f32 = 200.;
const HOLD_MS: u64 = 180;
const TITLE: &str = "Bricolage Grotesque";
const TEXT: &str = "Inter";

/// A press on the story, until it is let go.
struct Press {
    at: Point<Pixels>,
    serial: usize,
    /// Held 180 ms: everything paused, the bars and the top row gone.
    held: bool,
    /// Pulled down far enough to follow the pointer.
    pulling: bool,
    /// The pointer's height over the last moments: (y, when).
    samples: Vec<(f32, Instant)>,
    /// How far down it is pulled now (with friction upward).
    pull: f32,
}

/// The open story.
pub struct Story {
    pub data: Arc<YearStory>,
    pub focus: FocusHandle,
    page: usize,
    /// When the page's clock started (moved on by pauses).
    started: Instant,
    paused_at: Option<Instant>,
    /// The bars and the top row: shown (1) or faded out (0) for a hold or Space, over 0.2 s.
    chrome: (f32, f32, Instant),
    opened: Instant,
    /// Closing: when, and the frame it closes from.
    closing: Option<(Instant, Bounds<Pixels>, f32)>,
    /// The page that leaves, the time it left, and its own page time then.
    leaving: Option<(usize, Instant, f32)>,
    /// The page colours: from (as shown when the page changed), and since when.
    colors_from: [Hsla; 3],
    colors_since: Instant,
    press: Option<Press>,
    press_serial: usize,
    /// A pull let go short of closing: from where it springs back, and since when.
    spring_back: Option<(f32, Instant)>,
    bubbles: Option<Bubbles>,
    bubble_resume: Option<Instant>,
    confetti: Option<Confetti>,
    last_frame: Instant,
    /// The pointer, for the share card's glare; and the glare's own place (it follows softly).
    pointer: Option<Point<Pixels>>,
    glare: (f32, f32),
    /// Share pressed: the picture is copied ("Copied" shows for a moment).
    pub copied: Option<Instant>,
    /// The pill's song, its width from and to, and since when (it springs to the new width).
    pill: Option<(String, f32, f32, Instant)>,
    /// The column's frame and the content's frame as last drawn (for the pointer).
    frame: Bounds<Pixels>,
    content: Bounds<Pixels>,
    /// The History card's frame when the story opened, if it was on screen.
    from: Option<Bounds<Pixels>>,
    /// Motion was reduced when it opened: pages only fade.
    still: bool,
}

fn ms_since(t: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(t).as_secs_f32() * 1000.
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_bounds(a: Bounds<Pixels>, b: Bounds<Pixels>, t: f32) -> Bounds<Pixels> {
    let f = |a: Pixels, b: Pixels| px(lerp(f32::from(a), f32::from(b), t));
    Bounds {
        origin: point(f(a.origin.x, b.origin.x), f(a.origin.y, b.origin.y)),
        size: size(
            f(a.size.width, b.size.width),
            f(a.size.height, b.size.height),
        ),
    }
}

/// The story's place in a window of `win`: height = window - 64 (at most 900), 9 by 19.5,
/// narrower if the arrows beside it would not fit.
fn column_frame(win: Size<Pixels>) -> Bounds<Pixels> {
    let (ww, wh) = (f32::from(win.width), f32::from(win.height));
    let mut h = (wh - 64.).clamp(280., 900.);
    let mut w = h * 9. / 19.5;
    let room = ww - 2. * (44. + 20. + 16.);
    if w > room {
        w = room.max(160.);
        h = w * 19.5 / 9.;
    }
    Bounds {
        origin: point(px((ww - w) / 2.), px((wh - h) / 2.)),
        size: size(px(w), px(h)),
    }
}

fn palette(data: &YearStory, page: usize) -> [Hsla; 3] {
    let p = data
        .palettes
        .get(page)
        .copied()
        .unwrap_or(FALLBACK_PALETTES[page.min(6)]);
    [hex(p[0]), hex(p[1]), hex(p[2])]
}

/// Text in Needle's text font, `size` drawing units.
fn words(text: impl Into<SharedString>, size: f32, k: f32) -> Div {
    div()
        .font_family(TEXT)
        .text_size(px(size * k))
        .child(text.into())
}

/// A title in Bricolage Grotesque 800.
fn title(text: impl Into<SharedString>, size: f32, k: f32) -> Div {
    div()
        .font_family(TITLE)
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_size(px(size * k))
        .line_height(px(size * k * 1.04))
        .child(text.into())
}

/// Measure a line of text, in px.
fn measure(window: &Window, text: &str, family: &str, weight: FontWeight, size: f32) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..font(SharedString::from(family.to_string()))
        },
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(
        window
            .text_system()
            .shape_line(text.to_string().into(), px(size), &[run], None)
            .width,
    )
}

/// The drawing's "rise": fade in and come up 18 units, 0.6 s, from `delay`. With motion
/// reduced, a 0.2 s fade only.
fn rise<E: Styled + IntoElement>(el: E, t: f32, delay: f32, k: f32, still: bool) -> E {
    if still {
        return el.opacity(OUT.at(phase(t, 0., STILL_MS)));
    }
    let e = OUT.at(phase(t, delay, 600.));
    el.opacity(e).relative().top(px(18. * k * (1. - e)))
}

/// The drawing's masked rise: the text comes up out of its own line box (clipped), 0.8 s.
fn masked(child: Div, line: f32, t: f32, delay: f32, still: bool) -> Div {
    let (offset, alpha) = if still {
        (0., OUT.at(phase(t, 0., STILL_MS)))
    } else {
        (1.1 * line * (1. - OUT.at(phase(t, delay, 800.))), 1.)
    };
    div()
        .overflow_hidden()
        .flex_none()
        .py(px(line * 0.12))
        .my(px(-line * 0.12))
        .child(child.relative().top(px(offset)).opacity(alpha))
}

/// Hours, at least one, as the story counts them.
pub fn hours(seconds: f64) -> u64 {
    ((seconds / 3600.).round() as u64).max(1)
}

pub fn hours_words(seconds: f64) -> String {
    match hours(seconds) {
        1 => "1 hour".into(),
        n => format!("{} hours", count(n as usize)),
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{} {many}", count(n as usize))
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl Story {
    pub fn new(
        data: Arc<YearStory>,
        from: Option<Bounds<Pixels>>,
        still: bool,
        cx: &mut App,
    ) -> Self {
        let now = Instant::now();
        let colors = palette(&data, 0);
        Self {
            data,
            focus: cx.focus_handle(),
            page: 0,
            started: now,
            paused_at: None,
            chrome: (1., 1., now),
            opened: now,
            closing: None,
            leaving: None,
            colors_from: colors,
            colors_since: now,
            press: None,
            press_serial: 0,
            spring_back: None,
            bubbles: None,
            bubble_resume: None,
            confetti: None,
            last_frame: now,
            pointer: None,
            glare: (0.5, 0.5),
            copied: None,
            pill: None,
            frame: Bounds::default(),
            content: Bounds::default(),
            from,
            still,
        }
    }

    fn page_ms(&self, now: Instant) -> f32 {
        ms_since(self.started, self.paused_at.unwrap_or(now))
    }

    pub fn paused(&self) -> bool {
        self.paused_at.is_some()
    }

    fn pause(&mut self, quiet: bool) {
        let now = Instant::now();
        if self.paused_at.is_none() {
            self.paused_at = Some(now);
        }
        if !quiet {
            self.set_chrome(0.);
        }
    }

    fn resume(&mut self) {
        if let Some(at) = self.paused_at.take() {
            self.started += Instant::now().saturating_duration_since(at);
        }
        self.bubble_resume = None;
        self.set_chrome(1.);
    }

    fn chrome_now(&self, now: Instant) -> f32 {
        let (from, to, since) = self.chrome;
        lerp(from, to, OUT.at(phase(ms_since(since, now), 0., 200.)))
    }

    fn set_chrome(&mut self, to: f32) {
        let now = Instant::now();
        if self.chrome.1 != to {
            self.chrome = (self.chrome_now(now), to, now);
        }
    }

    fn colors_now(&self, now: Instant) -> Colors {
        let to = palette(&self.data, self.page);
        let t = if self.still {
            1.
        } else {
            Curve(0.25, 0.1, 0.25, 1.).at(phase(ms_since(self.colors_since, now), 0., 900.))
        };
        Colors {
            from: self.colors_from,
            to,
            t,
        }
    }

    /// Show page `i` (kept within the story): the old page fades and shrinks a little as the
    /// new one comes in, the colours move to the new page's.
    fn show(&mut self, i: usize) {
        let i = i.min(PAGES - 1);
        let now = Instant::now();
        if self.paused_at.is_some() {
            self.resume();
        }
        if i != self.page {
            self.leaving = Some((self.page, now, self.page_ms(now)));
            let shown = self.colors_now(now);
            self.colors_from = if shown.t < 0.5 { shown.from } else { shown.to };
            self.colors_since = now;
        }
        self.page = i;
        self.started = now;
        // Test runs match their pictures to pages by this line.
        #[cfg(debug_assertions)]
        needle_core::logfile::info(format!("year story: page {}", i + 1));
        self.bubbles = None;
        self.bubble_resume = None;
        self.confetti = None;
    }

    fn next(&mut self) -> bool {
        if self.page + 1 >= PAGES {
            return false;
        }
        self.show(self.page + 1);
        true
    }

    fn back(&mut self) {
        self.show(self.page.saturating_sub(1));
    }

    /// How open the story is (0 to 1, after its curve), and whether it has closed.
    fn openness(&self, now: Instant) -> (f32, bool) {
        if let Some((at, _, _)) = self.closing {
            let ms = if self.still { STILL_MS } else { CLOSE_MS };
            let p = phase(ms_since(at, now), 0., ms);
            return (1. - DRAWER.at(p), p >= 1.);
        }
        let ms = if self.still { STILL_MS } else { OPEN_MS };
        (DRAWER.at(phase(ms_since(self.opened, now), 0., ms)), false)
    }
}

impl AppView {
    /// Open the story for `data`, growing out of the History card when it is on screen.
    pub(super) fn open_story(
        &mut self,
        data: Arc<YearStory>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.year.story.is_some() {
            return;
        }
        let from = self.year.card_frame();
        let still = !motion::enabled(cx);
        // Opened by a key (the command palette): it is there at once; its pages still move.
        let at_once = motion::by_key();
        // The year's top songs play under the story, unless music is playing already.
        if !self.playback.playing {
            let tracks: Vec<_> = data
                .top_songs
                .iter()
                .filter_map(|s| self.library.track(&s.id).ok().flatten())
                .collect();
            if !tracks.is_empty() {
                self.play_tracks(tracks, &format!("Your {} in music", data.year));
            }
        }
        let mut story = Story::new(data, from, still, cx);
        if at_once {
            story.opened -= std::time::Duration::from_millis(OPEN_MS as u64);
        }
        #[cfg(debug_assertions)]
        needle_core::logfile::info("year story: page 1");
        window.focus(&story.focus);
        self.year.story = Some(story);
        self.year.menu = None;
        cx.notify();
    }

    /// Close the story into the card.
    pub(super) fn close_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = self.year.card_frame();
        let Some(story) = self.year.story.as_mut() else {
            return;
        };
        if story.closing.is_some() {
            return;
        }
        if story.paused_at.is_some() {
            story.resume();
        }
        let radius = 24. + (28. - 24.) * (story.press_pull() / 120.).min(1.);
        story.press = None;
        story.from = card;
        let pulled = story.content;
        story.closing = Some((Instant::now(), pulled, radius));
        window.focus(&self.focus);
        cx.notify();
    }

    /// The story as drawn this frame: moves its clock on, then draws it. `None` when closed.
    pub(super) fn year_story_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let now = Instant::now();
        self.year.frames.set(self.year.frames.get() + 1);
        let win = content_size(window);
        let final_frame = column_frame(win);
        // Move the clock on.
        {
            let story = self.year.story.as_mut()?;
            let (_, closed) = story.openness(now);
            if closed {
                self.year.story = None;
                return None;
            }
            let dt = ms_since(story.last_frame, now).min(50.);
            story.last_frame = now;
            if story.closing.is_none()
                && story.paused_at.is_none()
                && story.page + 1 < PAGES
                && story.page_ms(now) >= PAGE_MS[story.page]
            {
                story.next();
            }
            if story
                .bubble_resume
                .is_some_and(|at| now >= at && story.press.is_none())
            {
                story.resume();
            }
            let k = f32::from(final_frame.size.width) / UW;
            if story.page == 5 {
                let genres: Vec<(String, f32)> = story
                    .data
                    .genres
                    .iter()
                    .map(|g| (g.name.clone(), g.share))
                    .collect();
                let still = story.still;
                let bubbles = story
                    .bubbles
                    .get_or_insert_with(|| Bubbles::new(&genres, UW, UH, still));
                if (story.paused_at.is_none() && !still) || bubbles.held.is_some() {
                    bubbles.step(dt);
                }
            }
            if story.page == 6 {
                let t = story.page_ms(now);
                if t >= 1000. && story.confetti.is_none() && !story.still {
                    story.confetti = Some(Confetti::new(UW, 96., now.elapsed().as_nanos() as u64 ^ 0x5eed));
                }
                if story.paused_at.is_none()
                    && let Some(c) = story.confetti.as_mut()
                {
                    c.step(dt);
                }
                // The glare follows the pointer softly.
                let target = match story.pointer {
                    Some(p) if story.content.contains(&p) => {
                        let stage = stage_frame(story.content, k);
                        (
                            ((f32::from(p.x - stage.origin.x)) / f32::from(stage.size.width))
                                .clamp(0., 1.),
                            ((f32::from(p.y - stage.origin.y)) / f32::from(stage.size.height))
                                .clamp(0., 1.),
                        )
                    }
                    _ => (0.5, 0.5),
                };
                let f = 1. - (-dt / 90.).exp();
                story.glare.0 += (target.0 - story.glare.0) * f;
                story.glare.1 += (target.1 - story.glare.1) * f;
            }
            if let Some((_, since)) = story.spring_back
                && ms_since(since, now) >= 350.
            {
                story.spring_back = None;
            }
            if story
                .leaving
                .is_some_and(|(_, at, _)| ms_since(at, now) >= 220.)
            {
                story.leaving = None;
            }
        }
        // The pill: the song that plays.
        let playing = self.playback.current.as_ref().map(|c| c.track.clone());
        {
            let k = f32::from(final_frame.size.width) / UW;
            let story = self.year.story.as_mut()?;
            let id = playing.as_ref().map(|t| t.id.clone()).unwrap_or_default();
            if story.pill.as_ref().map(|p| &p.0) != Some(&id) {
                let width = playing.as_ref().map_or(0., |t| pill_width(t, k, window));
                let shown = story.pill.as_ref().map_or(width, |p| pill_now(p, now));
                story.pill = Some((id, shown, width, now));
            }
        }
        let story = self.year.story.as_ref()?;
        let (open, _) = story.openness(now);

        // Where the column is: growing out of the card, pulled down, or closing into the card.
        let pull = story.press_pull()
            + story.spring_back.map_or(0., |(y0, since)| {
                y0 * (1. - SPRING.at(phase(ms_since(since, now), 0., 350.)))
            });
        let pulled = pulled_frame(final_frame, pull);
        let pull_radius = 24. + 4. * (pull.max(0.) / 120.).min(1.);
        let card = story.from;
        let (frame, content, radius, alpha) = if let Some((_, from_content, from_radius)) =
            story.closing
        {
            let t = open; // 1 → 0
            match (card, story.still) {
                (Some(card), false) => (
                    lerp_bounds(card, from_content, t),
                    from_content,
                    lerp(20., from_radius, t),
                    lerp(0.6, 1., t),
                ),
                _ => (from_content, from_content, from_radius, t),
            }
        } else {
            match (card, story.still) {
                (Some(card), false) => (
                    lerp_bounds(card, pulled, open),
                    pulled,
                    lerp(20., pull_radius, open),
                    1.,
                ),
                (None, false) => {
                    let grown = pulled_frame_scaled(pulled, lerp(0.92, 1., open));
                    (grown, grown, pull_radius, open)
                }
                _ => (pulled, pulled, pull_radius, open),
            }
        };
        let scrim = if story.closing.is_some() {
            open
        } else {
            open * (1. - (pull.max(0.) / f32::from(final_frame.size.height)).min(1.))
        };

        // Keep the frame moving while anything moves.
        let t = story.page_ms(now);
        let moving = open < 1.
            || story.closing.is_some()
            || story.paused_at.is_none() && (story.page + 1 < PAGES || t < PAGE_MS[6])
            || story.bubbles.as_ref().is_some_and(|b| b.held.is_some())
            || story.spring_back.is_some()
            || story.leaving.is_some()
            || story.confetti.as_ref().is_some_and(|c| !c.done())
            || story
                .pill
                .as_ref()
                .is_some_and(|p| ms_since(p.3, now) < 400.)
            || story.copied.is_some_and(|c| ms_since(c, now) < 1700.)
            || ms_since(story.chrome.2, now) < 220.
            || ms_since(story.colors_since, now) < 920.
            || story.page == 6 && story.pointer.is_some();
        if moving {
            window.request_animation_frame();
        } else {
            motion::mark_slow_loop();
        }
        let colors = story.colors_now(now);
        let content_k = f32::from(content.size.width) / UW;
        let view = self.story_column(story, now, content_k, colors, window, cx);
        let story = self.year.story.as_mut()?;
        story.frame = frame;
        story.content = content;

        // The column: its frame clips the content, drawn at the content's place.
        let column = div()
            .absolute()
            .left(frame.origin.x)
            .top(frame.origin.y)
            .w(frame.size.width)
            .h(frame.size.height)
            .rounded(px(radius))
            .overflow_hidden()
            .opacity(alpha)
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.55 * open),
                offset: point(px(0.), px(30.)),
                blur_radius: px(60.),
                spread_radius: px(-24.),
            }])
            .child(
                div()
                    .absolute()
                    .left(content.origin.x - frame.origin.x)
                    .top(content.origin.y - frame.origin.y)
                    .w(content.size.width)
                    .h(content.size.height)
                    .child(view),
            );
        let page = self.year.story.as_ref().map_or(0, |s| s.page);
        let arrows = (page_arrow(true, page > 0, final_frame, cx), page_arrow(false, true, final_frame, cx));
        let focus = self.year.story.as_ref()?.focus.clone();
        Some(
            div()
                .id("year-story")
                .key_context("YearStory")
                .track_focus(&focus)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .font_family(TEXT)
                .text_color(hex(PAPER))
                .on_action(cx.listener(|this, _: &StoryNext, window, cx| {
                    this.story_next(window, cx)
                }))
                .on_action(cx.listener(|this, _: &StoryBack, _, cx| {
                    if let Some(s) = this.year.story.as_mut() {
                        s.back();
                    }
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &StoryPause, _, cx| {
                    if let Some(s) = this.year.story.as_mut() {
                        if s.paused() {
                            s.resume();
                        } else {
                            s.pause(false);
                        }
                    }
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &StoryClose, window, cx| {
                    this.close_story(window, cx)
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::story_down))
                .on_mouse_move(cx.listener(Self::story_move))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::story_up))
                .child(scrim_view(colors, final_frame, scrim))
                .child(column)
                .child(div().opacity(scrim).child(arrows.0).child(arrows.1))
                .into_any_element(),
        )
    }

    fn story_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self
            .year
            .story
            .as_mut()
            .is_some_and(|s| !s.next());
        if last {
            self.close_story(window, cx);
        }
        cx.notify();
    }

    fn story_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.year.story.as_mut() else {
            return;
        };
        if story.closing.is_some() {
            return;
        }
        window.focus(&story.focus);
        if !story.frame.contains(&e.position) {
            // A press on the scrim closes the story.
            self.close_story(window, cx);
            return;
        }
        let now = Instant::now();
        let k = f32::from(story.content.size.width) / UW;
        // A bubble grabbed: the story pauses quietly while it is held.
        if story.page == 5
            && let Some(b) = story.bubbles.as_mut()
        {
            let (x, y) = (
                f32::from(e.position.x - story.content.origin.x) / k,
                f32::from(e.position.y - story.content.origin.y) / k,
            );
            if let Some(i) = b.hit(x, y) {
                b.grab(i, x, y, ms_since(story.opened, now));
                story.bubble_resume = None;
                story.pause(true);
                cx.notify();
                return;
            }
        }
        story.press_serial += 1;
        let serial = story.press_serial;
        story.press = Some(Press {
            at: e.position,
            serial,
            held: false,
            pulling: false,
            samples: vec![(f32::from(e.position.y), now)],
            pull: 0.,
        });
        story.spring_back = None;
        // Held 180 ms (and not pulled): pause everything, hide the bars and the top row.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(HOLD_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(story) = this.year.story.as_mut()
                    && let Some(press) = story.press.as_mut()
                    && press.serial == serial
                    && !press.pulling
                {
                    press.held = true;
                    story.pause(false);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn story_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.year.story.as_mut() else {
            return;
        };
        let now = Instant::now();
        let k = f32::from(story.content.size.width) / UW;
        if story.page == 6 {
            story.pointer = Some(e.position);
            cx.notify();
        }
        if story.page == 5
            && let Some(b) = story.bubbles.as_mut()
            && b.held.is_some()
        {
            if e.pressed_button != Some(MouseButton::Left) {
                b.throw(ms_since(story.opened, now));
                story.bubble_resume = Some(now + std::time::Duration::from_millis(1200));
            } else {
                b.drag(
                    f32::from(e.position.x - story.content.origin.x) / k,
                    f32::from(e.position.y - story.content.origin.y) / k,
                    ms_since(story.opened, now),
                );
            }
            cx.notify();
            return;
        }
        let height = f32::from(story.content.size.height);
        let mut paused_quietly = false;
        if let Some(press) = story.press.as_mut() {
            if e.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let (dx, dy) = (
                f32::from(e.position.x - press.at.x),
                f32::from(e.position.y - press.at.y),
            );
            press.samples.push((f32::from(e.position.y), now));
            if press.samples.len() > 8 {
                press.samples.remove(0);
            }
            if !press.pulling && !press.held && dy > 10. && dy > 1.2 * dx.abs() {
                press.pulling = true;
                paused_quietly = true;
            }
            if press.pulling {
                // Down follows 1:1; up gives a little, with friction.
                press.pull = if dy > 0. {
                    dy
                } else {
                    -24. * (-dy / 24.).ln_1p()
                }
                .min(height);
                cx.notify();
            }
        }
        if paused_quietly {
            story.pause(true);
        }
    }

    fn story_up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.year.story.as_mut() else {
            return;
        };
        let now = Instant::now();
        if let Some(b) = story.bubbles.as_mut()
            && b.held.is_some()
        {
            b.throw(ms_since(story.opened, now));
            story.bubble_resume = Some(now + std::time::Duration::from_millis(1200));
            cx.notify();
            return;
        }
        let Some(press) = story.press.take() else {
            return;
        };
        if press.pulling {
            // Close past 22% of the height, or on a quick flick down; else spring back.
            let recent: Vec<_> = press
                .samples
                .iter()
                .filter(|s| ms_since(s.1, now) < 80.)
                .collect();
            let rested = press.samples.last().is_none_or(|s| ms_since(s.1, now) >= 50.);
            let speed = if recent.len() > 1 && !rested {
                let (a, b) = (recent[0], recent[recent.len() - 1]);
                (b.0 - a.0) / ms_since(a.1, b.1).max(1.)
            } else {
                0.
            };
            let height = f32::from(story.content.size.height);
            // The frame as pulled, so the close starts from there.
            story.press = Some(press);
            let pull = story.press_pull();
            if pull > 0.22 * height || speed > 0.5 {
                self.close_story(window, cx);
            } else {
                story.press = None;
                story.spring_back = Some((pull, now));
                story.resume();
            }
        } else if press.held {
            story.resume();
        } else {
            // A tap: the left third goes back, the rest goes on (closing on the last page).
            let left = f32::from(e.position.x - story.frame.origin.x)
                < f32::from(story.frame.size.width) / 3.;
            if left {
                story.back();
            } else {
                self.story_next(window, cx);
            }
        }
        cx.notify();
    }

    /// The column's content: background, pages, the bars and the top row.
    fn story_column(
        &self,
        story: &Story,
        now: Instant,
        k: f32,
        colors: Colors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = story.page_ms(now);
        let (w, h) = (UW * k, UH * k);
        let mut layers = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .bg(hex(INK))
            .child(aurora(colors, w, h, 0.7, story.still))
            .children(self.year.grain_layer(w, h))
            // The vignette: dark at the foot and, less, at the top.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(h * 0.5))
                    .bg(linear_gradient(
                        0.,
                        linear_color_stop(rgb_a(0x0a0807, 0.9), 0.),
                        linear_color_stop(rgb_a(0x0a0807, 0.), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .h(px(h * 0.3))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb_a(0x0a0807, 0.6), 0.),
                        linear_color_stop(rgb_a(0x0a0807, 0.), 1.),
                    )),
            );
        // The page that leaves: fades and shrinks to 98% (0.2 s).
        if let Some((page, at, frozen)) = story.leaving {
            let p = phase(ms_since(at, now), 0., 200.);
            let scale = if story.still { 1. } else { lerp(1., 0.98, p) };
            layers = layers.child(
                scaled(self.story_page(story, page, frozen, k * scale, window, cx), w, h, scale)
                    .opacity(1. - p),
            );
        }
        // The page that shows: in from 103% (0.32 s).
        let p = OUT.at(phase(t, 0., if story.still { STILL_MS } else { 320. }));
        let scale = if story.still || story.leaving.is_none() {
            1.
        } else {
            lerp(1.03, 1., p)
        };
        let alpha = if story.leaving.is_none() && t > 0. { 1. } else { p };
        layers = layers.child(
            scaled(self.story_page(story, story.page, t, k * scale, window, cx), w, h, scale)
                .opacity(alpha),
        );
        layers
            .child(self.story_chrome(story, now, k, cx))
            .into_any_element()
    }

    /// The seven progress bars, the pill, and the close button. They fade out while the story
    /// is held or paused with Space.
    fn story_chrome(&self, story: &Story, now: Instant, k: f32, cx: &mut Context<Self>) -> Div {
        let t = story.page_ms(now);
        let bars = div()
            .absolute()
            .top(px(14. * k))
            .left(px(14. * k))
            .right(px(14. * k))
            .flex()
            .gap(px(4. * k))
            .children((0..PAGES).map(|j| {
                let fill = if j < story.page {
                    1.
                } else if j == story.page {
                    (t / PAGE_MS[j]).clamp(0., 1.)
                } else {
                    0.
                };
                div()
                    .flex_1()
                    .h(px(3. * k))
                    .rounded(px(2. * k))
                    .bg(rgb_a(PAPER, 0.25))
                    .overflow_hidden()
                    .child(div().h_full().w(relative(fill)).bg(hex(PAPER)))
            }));
        let pill = story.pill.as_ref().and_then(|pill| {
            let item = self.playback.current.as_ref()?;
            let width = pill_now(pill, now);
            let swap = OUT.at(phase(ms_since(pill.3, now), 0., 350.));
            let track = &item.track;
            Some(
                div()
                    .h(px(30. * k))
                    .w(px(width))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb_a(INK, 0.55))
                    .border_1()
                    .border_color(rgb_a(PAPER, 0.14))
                    .overflow_hidden()
                    .pl(px(3. * k))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7. * k))
                            .whitespace_nowrap()
                            .opacity(swap)
                            .relative()
                            .top(px(6. * k * (1. - swap)))
                            .child(
                                div().size(px(24. * k)).rounded_full().overflow_hidden().child(
                                    story_cover(
                                        track.artwork.as_deref(),
                                        &super::widgets::track_seed(track),
                                        24. * k,
                                        12. * k,
                                        cx,
                                    ),
                                ),
                            )
                            .child(
                                words(short(&track.title, 22), 11., k)
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                words(short(track.display_artist(), 14), 11., k)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb_a(PAPER, 0.65)),
                            ),
                    ),
            )
        });
        let close = div()
            .id("story-close")
            .size(px(44.))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(rgb_a(PAPER, 0.08)))
            .child(glyph("close").size(px(18.)).text_color(hex(PAPER)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.close_story(window, cx)));
        div()
            .absolute()
            .inset_0()
            .opacity(story.chrome_now(now))
            .child(bars)
            .child(
                div()
                    .absolute()
                    .top(px(24. * k - 7.))
                    .left(px(12. * k))
                    .right(px(6. * k))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().children(pill))
                    .child(close),
            )
    }

    fn story_page(
        &self,
        story: &Story,
        page: usize,
        t: f32,
        k: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d = &story.data;
        let still = story.still;
        match page {
            0 => self.page_year(d, t, k, still, cx),
            1 => page_hours(d, t, k, still, window),
            2 => page_months(d, t, k, still),
            3 => self.page_artist(d, t, k, still, window, cx),
            4 => page_songs(d, t, k, still, cx),
            5 => page_sound(d, story.bubbles.as_ref(), t, k, still),
            _ => self.page_share(story, t, k, cx),
        }
    }

    /// Page 1: the year rises out of its line over two rows of the year's covers drifting
    /// apart.
    fn page_year(
        &self,
        d: &YearStory,
        t: f32,
        k: f32,
        still: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let covers = story_covers(d);
        // The rows: 54-unit covers, 8 apart, turned -8 degrees (each cover a step higher than
        // the one before), drifting 30 units a second, faded at both ends.
        let band = UW + 120.;
        let step = 62.;
        let drift = if still { 0. } else { t / 1000. * 30. };
        let slope = (8f32).to_radians().tan();
        let mut tiles = vec![];
        for row in 0..3usize {
            let dir = if row % 2 == 1 { -1. } else { 1. };
            let offset = (drift * dir).rem_euclid(step);
            for i in -1..=7i32 {
                let x = i as f32 * step + offset - 60.;
                let center = x + 27.;
                let edge = ((center + 60.) / (band * 0.2))
                    .min((band - center - 60.) / (band * 0.2))
                    .clamp(0., 1.);
                if edge <= 0. {
                    continue;
                }
                let y = 120. + row as f32 * 62. - (center - UW / 2.) * slope;
                let n = (i + row as i32 * 2).rem_euclid(covers.len().max(1) as i32) as usize;
                let (path, seed) = covers.get(n).cloned().unwrap_or_default();
                tiles.push(
                    div()
                        .absolute()
                        .left(px(x * k))
                        .top(px(y * k))
                        .opacity(0.35 * edge)
                        .child(story_cover(path.as_deref(), &seed, 54. * k, 9. * k, cx)),
                );
            }
        }
        let year = d.year.to_string();
        let size = 100.;
        let digits = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(176. * k))
            .flex()
            .justify_center()
            .children(year.chars().enumerate().map(|(i, c)| {
                let delay = [80., 160., 220., 260.].get(i).copied().unwrap_or(260.);
                masked(
                    title(c.to_string(), size, k).line_height(px(size * k)),
                    size * k,
                    t,
                    delay,
                    still,
                )
                .mx(px(-3. * k))
            }));
        let caption: Vec<&str> = "Your year in music".split(' ').collect();
        let n = caption.len();
        let caption = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(296. * k))
            .flex()
            .justify_center()
            .gap(px(5. * k))
            .children(caption.into_iter().enumerate().map(|(i, w)| {
                masked(
                    title(w, 21., k).line_height(px(26. * k)),
                    26. * k,
                    t,
                    520. + spread(i, n, 270.),
                    still,
                )
            }));
        page_box(k)
            .children(tiles)
            .child(digits)
            .child(caption)
            .into_any_element()
    }

    /// Page 4: the top artist's photo inside a turning ring of words, the name rising word by
    /// word.
    fn page_artist(
        &self,
        d: &YearStory,
        t: f32,
        k: f32,
        still: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut page = page_box(k).child(
            div()
                .absolute()
                .top(px(74. * k))
                .left(px(22. * k))
                .right(px(22. * k))
                .child(rise(title("Your top artist", 22., k), t, 0., k, still)),
        );
        let Some(artist) = &d.top_artist else {
            return page.into_any_element();
        };
        // The photo springs in from 60%.
        let grow = if still {
            1.
        } else {
            lerp(0.6, 1., SPRING.at(phase(t, 100., 900.)))
        };
        let shown = if still {
            OUT.at(phase(t, 0., STILL_MS))
        } else {
            (phase(t, 100., 900.) * 3.).min(1.)
        };
        let side = 152. * k * grow;
        let photo: AnyElement = match artist.image.as_deref() {
            Some(path) => story_cover(Some(path), &artist.name, side, side / 2., cx),
            None => self.artist_photo_or(
                &artist.name,
                d.top_songs.first().and_then(|s| s.artwork.as_deref()),
                side,
                cx,
            ),
        };
        let ring_alpha = if still {
            OUT.at(phase(t, 0., STILL_MS))
        } else {
            phase(t, 500., 600.)
        };
        let turn = if still { 0. } else { t / 14000. * std::f32::consts::TAU };
        let portrait = div()
            .absolute()
            .top(px(PORTRAIT_TOP * k))
            .left(px((UW / 2. - 110.) * k))
            .size(px(220. * k))
            .children(art::ring(d.year).map(|ring| {
                svg()
                    .path(ring)
                    .absolute()
                    .inset_0()
                    .size(px(220. * k))
                    .text_color(rgb_a(PAPER, ring_alpha))
                    .with_transformation(Transformation::rotate(radians(turn)))
            }))
            .child(
                div()
                    .absolute()
                    .left(px(110. * k - side / 2.))
                    .top(px(110. * k - side / 2.))
                    .size(px(side))
                    .rounded_full()
                    .overflow_hidden()
                    .opacity(shown)
                    .shadow(vec![BoxShadow {
                        color: hsla(0., 0., 0., 0.6),
                        offset: point(px(0.), px(20. * k)),
                        blur_radius: px(40. * k),
                        spread_radius: px(-10. * k),
                    }])
                    .child(photo),
            );
        // The name: 38, 28 or 22 units by its length, at most three lines, each word rising
        // out of its own line.
        let chars = artist.name.chars().count();
        let size = if chars > 28 {
            22.
        } else if chars > 14 {
            28.
        } else {
            38.
        };
        let line = size * 1.08 * k;
        let lines = wrap_words(
            &artist.name,
            (UW - 40.) * k,
            3,
            |s| measure(window, s, TITLE, FontWeight::EXTRA_BOLD, size * k),
            |s| measure(window, s, TITLE, FontWeight::EXTRA_BOLD, size * k),
        );
        let total: usize = lines.iter().map(Vec::len).sum();
        let mut index = 0;
        let name = div()
            .absolute()
            .top(px((PORTRAIT_TOP + 234.) * k))
            .left(px(20. * k))
            .right(px(20. * k))
            .flex()
            .flex_col()
            .items_center()
            .children(lines.iter().map(|words_in_line| {
                div()
                    .flex()
                    .justify_center()
                    .gap(px(size * k * 0.26))
                    .children(words_in_line.iter().map(|w| {
                        let delay = 450. + spread(index, total, 250.);
                        index += 1;
                        masked(
                            title(w.clone(), size, k)
                                .line_height(px(line))
                                .whitespace_nowrap(),
                            line,
                            t,
                            delay,
                            still,
                        )
                    }))
            }));
        let stat = format!(
            "{}, {}",
            hours_words(artist.seconds),
            plural(artist.plays, "play", "plays")
        );
        let stat_top = (PORTRAIT_TOP + 234.) * k + lines.len() as f32 * line + 12. * k;
        page = page.child(portrait).child(name).child(
            div()
                .absolute()
                .top(px(stat_top))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(rise(
                    words(stat, 13., k)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb_a(PAPER, 0.8)),
                    t,
                    700.,
                    k,
                    still,
                )),
        );
        page.into_any_element()
    }

    /// Page 7: the share picture as a card, landing with a spring; confetti from behind its
    /// top edge on the frame it lands; one light sweep across it; a glare that follows the
    /// pointer. Share copies the picture, Save picture saves it.
    fn page_share(&self, story: &Story, t: f32, k: f32, cx: &mut Context<Self>) -> AnyElement {
        let d = &story.data;
        let still = story.still;
        let (land, fade) = if still {
            (1., OUT.at(phase(t, 0., STILL_MS)))
        } else {
            (LAND.at(phase(t, 100., 900.)), phase(t, 100., 250.))
        };
        let scale = lerp(0.88, 1., land);
        let (cw, ch) = ((UW - 68.) * k, 414. * k);
        let card_k = k * scale;
        let (sw, sh) = (cw * scale, ch * scale);
        // From a turned position: a little to the left and lower.
        let (dx, dy) = ((1. - land) * -22. * k, (1. - land) * 14. * k);
        let card = share_card(d, card_k, sw, sh, cx);
        // One light sweep as it lands (0.9 s).
        let sweep = (!still).then(|| {
            let p = OUT.at(phase(t, 1000., 900.));
            let x = lerp(-0.4, 1.4, p) * sw;
            let band = sw * 0.38;
            (p > 0. && p < 1.).then(|| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(x - band / 2.))
                    .w(px(band))
                    .flex()
                    .child(div().flex_1().h_full().bg(linear_gradient(
                        90.,
                        linear_color_stop(rgb_a(0xffffff, 0.), 0.),
                        linear_color_stop(rgb_a(0xffffff, 0.3), 1.),
                    )))
                    .child(div().flex_1().h_full().bg(linear_gradient(
                        90.,
                        linear_color_stop(rgb_a(0xffffff, 0.3), 0.),
                        linear_color_stop(rgb_a(0xffffff, 0.), 1.),
                    )))
            })
        });
        // No tilt (GPUI has no 3D): a glare that follows the pointer.
        let glare = (!still).then(|| {
            let (gx, gy) = story.glare;
            let side = sw.max(sh) * 1.3;
            art::glow_box(
                rgb_a(0xffffff, 0.16 * fade),
                gx * sw - side / 2.,
                gy * sh - side / 2.,
                side,
                side,
            )
        });
        let stage = div()
            .absolute()
            .left(px(34. * k + (cw - sw) / 2. + dx))
            .top(px(76. * k + (ch - sh) / 2. + dy))
            .w(px(sw))
            .h(px(sh))
            .opacity(fade)
            .rounded(px(20. * card_k))
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.8),
                offset: point(px(0.), px(30. * k)),
                blur_radius: px(50. * k),
                spread_radius: px(-20. * k),
            }])
            .child(
                div()
                    .size_full()
                    .rounded(px(20. * card_k))
                    .overflow_hidden()
                    .child(card)
                    .children(glare)
                    .children(sweep.flatten()),
            );
        let confetti = story
            .confetti
            .as_ref()
            .filter(|c| !c.done())
            .map(|c| confetti_layer(c, k));
        let copied = story.copied.is_some_and(|c| ms_since(c, Instant::now()) < 1600.);
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .flex_1()
                .h(px(48.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .font_weight(FontWeight::BOLD)
                .text_size(px(13. * k.min(1.2)))
                .map(|el| {
                    if primary {
                        el.bg(hex(PAPER)).text_color(hex(INK))
                    } else {
                        el.bg(rgb_a(PAPER, 0.14))
                            .border_1()
                            .border_color(rgb_a(PAPER, 0.2))
                    }
                })
                .active(|s| s.opacity(0.85))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let actions = div()
            .absolute()
            .left(px(34. * k))
            .right(px(34. * k))
            .bottom(px(26. * k))
            .flex()
            .gap(px(10. * k))
            .opacity(if still { 1. } else { phase(t, 400., 300.) })
            .child(
                button("story-share", if copied { "Copied" } else { "Share" }, true).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.share_year_picture();
                        cx.notify();
                    }),
                ),
            )
            .child(button("story-save", "Save picture", false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.save_year_story_picture();
                    cx.notify();
                },
            )));
        page_box(k)
            .children(confetti)
            .child(stage)
            .child(actions)
            .into_any_element()
    }
}

/// A cover drawn `side` px wide with corners of `radius`. Its picture is asked for in steps of
/// 32 px, so a cover that grows or shrinks (a page coming in, the share card landing) does not
/// ask for a new small copy on every frame.
fn story_cover(path: Option<&str>, seed: &str, side: f32, radius: f32, cx: &App) -> AnyElement {
    let p = super::theme::pal(cx);
    let Some(path) = path else {
        return super::widgets::generated_cover(seed, side, false, &p)
            .rounded(px(radius))
            .into_any_element();
    };
    let ask = ((side / 32.).ceil() * 32.).max(32.);
    let tile = div()
        .size(px(side))
        .flex_none()
        .rounded(px(radius))
        .overflow_hidden()
        .bg(p.raised);
    match super::thumbs::for_square(path, ask) {
        Some(file) => tile
            .child(
                img(file)
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
        None => tile.into_any_element(),
    }
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() > most {
        format!("{}\u{2026}", text.chars().take(most - 1).collect::<String>())
    } else {
        text.to_string()
    }
}

fn pill_width(track: &needle_core::model::Track, k: f32, window: &Window) -> f32 {
    let title = measure(
        window,
        &short(&track.title, 22),
        TEXT,
        FontWeight::SEMIBOLD,
        11. * k,
    );
    let artist = measure(
        window,
        &short(track.display_artist(), 14),
        TEXT,
        FontWeight::MEDIUM,
        11. * k,
    );
    (3. + 24. + 7. + 7. + 10.) * k + title + artist + 2.
}

fn pill_now(pill: &(String, f32, f32, Instant), now: Instant) -> f32 {
    lerp(pill.1, pill.2, SPRING.at(phase(ms_since(pill.3, now), 0., 400.)))
}

impl Story {
    fn press_pull(&self) -> f32 {
        self.press
            .as_ref()
            .filter(|p| p.pulling)
            .map_or(0., |p| p.pull)
    }
}

/// The column pulled down `y`: it follows 1:1 and shrinks a little (`1 - min(y,400)/2000`).
fn pulled_frame(frame: Bounds<Pixels>, y: f32) -> Bounds<Pixels> {
    let scale = 1. - y.clamp(0., 400.) / 2000.;
    let mut b = pulled_frame_scaled(frame, scale);
    b.origin.y += px(y);
    b
}

/// The frame scaled about its middle.
fn pulled_frame_scaled(frame: Bounds<Pixels>, scale: f32) -> Bounds<Pixels> {
    let (w, h) = (
        f32::from(frame.size.width) * scale,
        f32::from(frame.size.height) * scale,
    );
    Bounds {
        origin: point(
            frame.origin.x + px((f32::from(frame.size.width) - w) / 2.),
            frame.origin.y + px((f32::from(frame.size.height) - h) / 2.),
        ),
        size: size(px(w), px(h)),
    }
}

/// The share card's frame in the window, for the glare.
fn stage_frame(content: Bounds<Pixels>, k: f32) -> Bounds<Pixels> {
    Bounds {
        origin: point(content.origin.x + px(34. * k), content.origin.y + px(76. * k)),
        size: size(px((UW - 68.) * k), px(414. * k)),
    }
}

/// A page drawn `scale` times its size, kept centred in the column (`w` by `h`).
fn scaled(page: AnyElement, w: f32, h: f32, scale: f32) -> Div {
    div()
        .absolute()
        .left(px(w * (1. - scale) / 2.))
        .top(px(h * (1. - scale) / 2.))
        .w(px(w * scale))
        .h(px(h * scale))
        .child(page)
}

fn page_box(k: f32) -> Div {
    div().relative().w(px(UW * k)).h(px(UH * k))
}

/// The story's aurora: three soft lights in the page's colours, drifting slowly (40 to 60 s
/// loops), standing still with motion reduced.
/// The page colours as shown: the old page's fading into the new page's (the lights cross-fade).
#[derive(Clone, Copy)]
pub(super) struct Colors {
    from: [Hsla; 3],
    to: [Hsla; 3],
    t: f32,
}

impl Colors {
    pub fn one(colors: [Hsla; 3]) -> Self {
        Self {
            from: colors,
            to: colors,
            t: 1.,
        }
    }

    /// Each set of colours shown, with its strength.
    fn sets(self) -> impl Iterator<Item = ([Hsla; 3], f32)> {
        [(self.from, 1. - self.t), (self.to, self.t)]
            .into_iter()
            .filter(|(_, a)| *a > 0.01)
    }
}

pub(super) fn aurora(colors: Colors, w: f32, h: f32, alpha: f32, still: bool) -> Div {
    static CLOCK: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let secs = CLOCK.get_or_init(Instant::now).elapsed().as_secs_f32();
    let (bw, bh) = (w * 1.8, h * 1.8);
    let (ox, oy) = (-w * 0.4, -h * 0.4);
    let blob = |c: Hsla, x: f32, y: f32, s: f32, period: f32, lag: f32| {
        let (dx, dy) = if still {
            (0., 0.)
        } else {
            // There and back: (0,0) → (10%,-7%) → (-9%,9%), eased.
            let p = ((secs + lag) / period).rem_euclid(2.);
            let p = if p > 1. { 2. - p } else { p };
            let e = 0.5 - 0.5 * (p * std::f32::consts::PI).cos();
            let (x1, y1, x2, y2) = (0.10, -0.07, -0.09, 0.09);
            if e < 0.5 {
                (x1 * e * 2., y1 * e * 2.)
            } else {
                let f = (e - 0.5) * 2.;
                (lerp(x1, x2, f), lerp(y1, y2, f))
            }
        };
        let (sw, sh) = (bw * s, bh * s);
        art::glow_box(
            c,
            ox + bw * x + dx * sw,
            oy + bh * y + dy * sh,
            sw,
            sh,
        )
    };
    div()
        .absolute()
        .inset_0()
        .opacity(alpha)
        .children(colors.sets().flat_map(|(c, a)| {
            [
                blob(c[0].opacity(0.9 * a), 0., 0.05, 0.7, 40., 0.),
                blob(c[1].opacity(0.9 * a), 0.4, 0.35, 0.65, 52., 14.),
                blob(c[2].opacity(0.9 * a), 0.25, -0.1, 0.55, 46., 25.),
            ]
        }))
}

/// The dark scrim over the window, lit by the page's colours.
fn scrim_view(colors: Colors, frame: Bounds<Pixels>, alpha: f32) -> Div {
    let (fx, fy, fw, fh) = (
        f32::from(frame.origin.x),
        f32::from(frame.origin.y),
        f32::from(frame.size.width),
        f32::from(frame.size.height),
    );
    let light = |c: Hsla, x: f32, y: f32, s: f32| art::glow_box(c, x - s / 2., y - s / 2., s, s);
    div()
        .absolute()
        .inset_0()
        .opacity(alpha)
        .bg(rgb_a(0x080605, 0.9))
        .children(colors.sets().flat_map(|(c, a)| {
            [
                light(c[0].opacity(0.26 * a), fx, fy + fh * 0.2, fh * 1.4),
                light(c[1].opacity(0.26 * a), fx + fw, fy + fh * 0.85, fh * 1.3),
            ]
        }))
}

/// A 44 px round arrow beside the column.
fn page_arrow(
    back: bool,
    enabled: bool,
    frame: Bounds<Pixels>,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let x = if back {
        frame.origin.x - px(20. + 44.)
    } else {
        frame.origin.x + frame.size.width + px(20.)
    };
    div()
        .id(if back { "story-back" } else { "story-next" })
        .absolute()
        .left(x)
        .top(frame.origin.y + frame.size.height / 2. - px(22.))
        .size(px(44.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb_a(PAPER, 0.1))
        .border_1()
        .border_color(rgb_a(PAPER, 0.16))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(rgb_a(PAPER, 0.18)))
                .active(|s| s.bg(rgb_a(PAPER, 0.24)))
        })
        .opacity(if enabled { 1. } else { 0.35 })
        .child(
            glyph(if back { "chevron-left" } else { "chevron-right" })
                .size(px(20.))
                .text_color(hex(PAPER)),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, window, cx| {
            if back {
                if let Some(s) = this.year.story.as_mut() {
                    s.back();
                }
                cx.notify();
            } else {
                this.story_next(window, cx);
            }
        }))
        .into_any_element()
}

/// The year's covers (path, seed): the core's, else the top songs' own.
pub fn story_covers(d: &YearStory) -> Vec<(Option<String>, String)> {
    let mut covers: Vec<(Option<String>, String)> = d
        .covers
        .iter()
        .map(|c| (Some(c.clone()), c.clone()))
        .collect();
    if covers.is_empty() {
        covers = d
            .top_songs
            .iter()
            .map(|s| (s.artwork.clone(), format!("{}{}", s.artist, s.title)))
            .collect();
    }
    if covers.is_empty() {
        covers = (0..5).map(|i| (None, format!("needle-{}-{i}", d.year))).collect();
    }
    covers
}

/// Page 2: the hours roll like an odometer, then a year of days fills in week by week.
fn page_hours(d: &YearStory, t: f32, k: f32, still: bool, window: &Window) -> AnyElement {
    let total = hours(d.seconds);
    let number = count(total as usize);
    let size = 120. * k;
    let digit_w = (0..10)
        .map(|n| {
            measure(
                window,
                &n.to_string(),
                TITLE,
                FontWeight::EXTRA_BOLD,
                size,
            )
        })
        .fold(0., f32::max)
        * 0.95;
    let mut column = 0usize;
    let odometer = div()
        .mt(px(22. * k))
        .h(px(size))
        .overflow_hidden()
        .flex()
        .children(number.chars().map(|c| {
            let Some(digit) = c.to_digit(10) else {
                return title(c.to_string(), 120., k)
                    .line_height(px(size))
                    .into_any_element();
            };
            let i = column;
            column += 1;
            let rows = 10 * (i + 1);
            let end = (digit as usize + 10 * i) as f32;
            let at = if still {
                end
            } else {
                end * ODO.at(phase(t, i as f32 * 60., 1800.))
            };
            div()
                .w(px(digit_w))
                .h(px(size))
                .overflow_hidden()
                .child(
                    div()
                        .relative()
                        .top(px(-at * size))
                        .flex()
                        .flex_col()
                        .children((0..rows).map(|n| {
                            title((n % 10).to_string(), 120., k)
                                .line_height(px(size))
                                .h(px(size))
                                .flex()
                                .justify_center()
                        })),
                )
                .into_any_element()
        }));
    let days_line = {
        let days = (d.seconds / 86400.).floor() as u64;
        match days {
            0 => "Less than one day of music.".to_string(),
            1 => "That is 1 day of music.".to_string(),
            n => format!("That is {n} days of music."),
        }
    };
    let chip = |text: String, delay: f32| {
        rise(
            words(text, 12., k)
                .font_weight(FontWeight::SEMIBOLD)
                .px(px(12. * k))
                .py(px(8. * k))
                .rounded_full()
                .bg(rgb_a(PAPER, 0.13))
                .border_1()
                .border_color(rgb_a(PAPER, 0.16)),
            t,
            delay,
            k,
            still,
        )
    };
    // The year's days: a column per week, Monday at the top, amber by how much music.
    let year_days = if d.days.is_empty() { 365 } else { d.days.len() };
    let first = chrono::NaiveDate::from_ymd_opt(d.year, 1, 1)
        .map(|day| {
            use chrono::Datelike;
            day.weekday().num_days_from_monday() as usize
        })
        .unwrap_or(0);
    let weeks = (first + year_days).div_ceil(7);
    let cell = ((UW - 44. + 1.) / weeks as f32 - 1.).min(3.5);
    let grid = div()
        .mt(px(22. * k))
        .flex()
        .gap(px(k))
        .children((0..weeks).map(|week| {
            div().flex().flex_col().gap(px(k)).children((0..7).map(|row| {
                let index = (week * 7 + row) as i64 - first as i64;
                let value = if index >= 0 {
                    d.days.get(index as usize).copied().unwrap_or(0.)
                } else {
                    0.
                };
                let lit = value > 0.;
                let alpha = if !lit || still {
                    1.
                } else {
                    phase(t, 700. + week as f32 * 8., 300.)
                };
                div()
                    .size(px(cell * k))
                    .rounded(px(k))
                    .bg(rgb_a(PAPER, 0.1))
                    .when(index < 0 || index >= year_days as i64, |el| el.opacity(0.))
                    .when(lit, |el| {
                        el.child(
                            div()
                                .size_full()
                                .rounded(px(k))
                                .bg(rgb_a(AMBER, value.clamp(0.2, 1.)))
                                .opacity(alpha),
                        )
                    })
            }))
        }));
    let new_songs = d.new_songs;
    page_box(k)
        .child(
            div()
                .absolute()
                .top(px(74. * k))
                .left(px(22. * k))
                .right(px(22. * k))
                .flex()
                .flex_col()
                .child(rise(title("You listened for", 30., k), t, 0., k, still))
                .child(odometer)
                .child(rise(
                    title(if total == 1 { "hour of music" } else { "hours of music" }, 22., k)
                        .mt(px(10. * k)),
                    t,
                    500.,
                    k,
                    still,
                ))
                .child(rise(
                    words(days_line, 14., k)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb_a(PAPER, 0.78))
                        .mt(px(12. * k)),
                    t,
                    640.,
                    k,
                    still,
                ))
                .child(
                    div()
                        .mt(px(18. * k))
                        .flex()
                        .gap(px(8. * k))
                        .child(chip(plural(d.plays, "play", "plays"), 680.))
                        .when(new_songs > 0, |el| {
                            el.child(chip(plural(new_songs, "new song", "new songs"), 700.))
                        }),
                )
                .child(grid)
                .child(rise(
                    words(
                        format!(
                            "Music on {} of {} days",
                            count(d.days_with_music as usize),
                            year_days
                        ),
                        11.,
                        k,
                    )
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb_a(PAPER, 0.6))
                    .mt(px(6. * k)),
                    t,
                    700.,
                    k,
                    still,
                )),
        )
        .into_any_element()
}

/// Page 3: the month you listened most, and twelve bars revealed from the foot, the top month
/// last, then its tag.
fn page_months(d: &YearStory, t: f32, k: f32, still: bool) -> AnyElement {
    // One bar per month the story counts (January to November: the story stays the same
    // all December).
    let months = d.months.len().clamp(1, 12);
    let top = (d.top_month as usize).min(months - 1);
    let most = d.months.iter().cloned().fold(0., f64::max).max(1.);
    let heading = {
        let month = MONTHS[top];
        let text = format!("in {month}.");
        let start = 3;
        StyledText::new(text.clone()).with_highlights(vec![(
            start..start + month.len(),
            HighlightStyle {
                color: Some(hex(AMBER)),
                ..Default::default()
            },
        )])
    };
    let chart_h = 230.;
    let bar_room = chart_h - 18.;
    let letters = "JFMAMJJASOND";
    let chart = div()
        .absolute()
        .left(px(22. * k))
        .right(px(22. * k))
        .bottom(px(64. * k))
        .h(px(chart_h * k))
        .flex()
        .items_end()
        .gap(px(6. * k))
        .children((0..months).map(|i| {
            let value = d.months.get(i).copied().unwrap_or(0.);
            let h = (value / most * 100.).max(2.) as f32 / 100. * bar_room * k;
            let delay = if i == top {
                620.
            } else {
                spread(i, months, 500.) + 100.
            };
            let shown = if still { 1. } else { OUT.at(phase(t, delay, 700.)) };
            let fade = if still {
                OUT.at(phase(t, 0., STILL_MS))
            } else {
                1.
            };
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .gap(px(6. * k))
                .child(
                    div().w_full().h(px(h)).overflow_hidden().opacity(fade).child(
                        div()
                            .relative()
                            .top(px(h * (1. - shown)))
                            .w_full()
                            .h(px(h))
                            .rounded_t(px(6. * k))
                            .rounded_b(px(2. * k))
                            .bg(if i == top {
                                hex(AMBER)
                            } else {
                                rgb_a(PAPER, 0.3)
                            }),
                    ),
                )
                .child(
                    words(letters[i..i + 1].to_string(), 10., k)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb_a(PAPER, 0.6)),
                )
        }));
    // The tag over the top month: it pops in after the bars.
    let tag_x = 22. + (top as f32 + 0.5) / months as f32 * (UW - 44.);
    let pop = if still {
        OUT.at(phase(t, 0., STILL_MS))
    } else {
        DROP.at(phase(t, 1200., 500.))
    };
    let shown = if still {
        pop
    } else {
        phase(t, 1200., 200.)
    };
    let tag_text = hours_words(d.months.get(top).copied().unwrap_or(0.));
    let tag = div()
        .absolute()
        .left(px(tag_x * k - 60. * k))
        .w(px(120. * k))
        .bottom(px(306. * k))
        .flex()
        .flex_col()
        .items_center()
        .opacity(shown)
        .relative()
        .top(px(if still { 0. } else { -12. * k * (1. - pop) }))
        .child(
            words(tag_text, 12., k)
                .font_weight(FontWeight::BOLD)
                .px(px(10. * k))
                .py(px(6. * k))
                .rounded(px(10. * k))
                .bg(hex(PAPER))
                .text_color(hex(INK))
                .whitespace_nowrap(),
        )
        .child(
            svg()
                .path(art::tip())
                .w(px(10. * k))
                .h(px(5. * k))
                .text_color(hex(PAPER)),
        );
    page_box(k)
        .child(
            div()
                .absolute()
                .top(px(74. * k))
                .left(px(22. * k))
                .right(px(22. * k))
                .child(rise(
                    div()
                        .flex()
                        .flex_col()
                        .child(title("You listened most", 30., k))
                        .child(
                            div()
                                .font_family(TITLE)
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_size(px(30. * k))
                                .line_height(px(31. * k))
                                .child(heading),
                        ),
                    t,
                    0.,
                    k,
                    still,
                )),
        )
        .child(tag)
        .child(chart)
        .into_any_element()
}

/// Page 5: the top songs fly in from the right, number 1 first and furthest; a record slides
/// out of its cover and turns.
fn page_songs(d: &YearStory, t: f32, k: f32, still: bool, cx: &mut Context<AppView>) -> AnyElement {
    let delays = [160., 300., 380., 430., 460.];
    let rows = d.top_songs.iter().take(5).enumerate().map(|(i, song)| {
        let first = i == 0;
        let from = if first { 180. } else { 120. };
        let p = phase(t, delays[i], 700.);
        let (x, alpha) = if still {
            (0., OUT.at(phase(t, 0., STILL_MS)))
        } else {
            (from * (1. - SLIDE.at(p)) * k, OUT.at(p))
        };
        let seed = format!("{}{}", song.artist, song.title);
        let cover_side = if first { 62. } else { 44. };
        let cover = div()
            .relative()
            .flex_none()
            .size(px(cover_side * k))
            .rounded(px(9. * k))
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.5),
                offset: point(px(0.), px(8. * k)),
                blur_radius: px(16. * k),
                spread_radius: px(-4. * k),
            }])
            .child(story_cover(
                song.artwork.as_deref(),
                &seed,
                cover_side * k,
                9. * k,
                cx,
            ));
        let title_line = words(song.title.clone(), if first { 16. } else { 14. }, k)
            .font_weight(FontWeight::SEMIBOLD)
            .w_full();
        let text = div()
            .flex_1()
            .min_w_0()
            .when(first, |el| el.ml(px(PEEK * k - 2. * k)))
            .child(if first {
                title_line.line_height(px(19. * k)).line_clamp(2)
            } else {
                title_line.truncate()
            })
            .child(
                words(song.artist.clone(), 12., k)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb_a(PAPER, 0.65))
                    .truncate(),
            );
        let row = div()
            .flex()
            .items_center()
            .gap(px(12. * k))
            .relative()
            .left(px(x))
            .opacity(alpha)
            .child(
                title((i + 1).to_string(), if first { 32. } else { 24. }, k)
                    .w(px(24. * k))
                    .flex_none()
                    .text_color(if first {
                        hex(PAPER)
                    } else {
                        rgb_a(PAPER, 0.55)
                    }),
            );
        if first {
            // The record: slides out from under the cover, then turns (1.8 s a turn).
            let out = if still { 1. } else { OUT.at(phase(t, 900., 600.)) };
            let turn = if still {
                0.
            } else {
                (t - 900.).max(0.) / 1800. * std::f32::consts::TAU
            };
            let vinyl = vinyl(56. * k, turn)
                .absolute()
                .left(px((3. + PEEK * out) * k))
                .top(px(3. * k));
            let bars = equalizer(t, k, still);
            row.p(px(10. * k))
                .mx(px(-10. * k))
                .mb(px(14. * k))
                .rounded(px(16. * k))
                .bg(rgb_a(PAPER, 0.1))
                .child(div().relative().flex_none().child(vinyl).child(cover))
                .child(text)
                .child(bars)
        } else {
            row.mb(px(12. * k)).child(cover).child(text).child(
                words(count(song.plays as usize), 12., k)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb_a(PAPER, 0.7))
                    .flex_none(),
            )
        }
    });
    page_box(k)
        .child(
            div()
                .absolute()
                .top(px(74. * k))
                .left(px(22. * k))
                .right(px(22. * k))
                .flex()
                .flex_col()
                .child(rise(title("Your top songs", 30., k), t, 0., k, still))
                .child(div().mt(px(18. * k)).flex().flex_col().children(rows)),
        )
        .into_any_element()
}

/// A record `side` px wide, its shine turned by `turn` radians.
fn vinyl(side: f32, turn: f32) -> Div {
    let ring = |r: f32, c: u32, w: f32| {
        div()
            .absolute()
            .left(px(side / 2. - r))
            .top(px(side / 2. - r))
            .size(px(r * 2.))
            .rounded_full()
            .border(px(w))
            .border_color(hex(c))
    };
    let reach = side / 2. * std::f32::consts::SQRT_2;
    div()
        .size(px(side))
        .rounded_full()
        .bg(hex(0x0e0e0e))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left(px(side / 2. - reach * 0.46))
                .top(px(side / 2. - reach * 0.46))
                .size(px(reach * 0.92))
                .rounded_full()
                .bg(hex(0x111111)),
        )
        .child(ring(reach * 0.32, 0x1b1b1b, reach * 0.02))
        .child(ring(reach * 0.48, 0x1d1d1d, reach * 0.02))
        .child(
            svg()
                .path(art::shine())
                .absolute()
                .inset_0()
                .size(px(side))
                .text_color(rgb_a(0xffffff, 0.07))
                .with_transformation(Transformation::rotate(radians(turn))),
        )
        .child(
            div()
                .absolute()
                .left(px(side / 2. - reach * 0.11))
                .top(px(side / 2. - reach * 0.11))
                .size(px(reach * 0.22))
                .rounded_full()
                .bg(hex(AMBER)),
        )
}

/// Three small amber bars beside the top song, bouncing (0.9 s).
fn equalizer(t: f32, k: f32, still: bool) -> Div {
    div()
        .flex_none()
        .h(px(16. * k))
        .flex()
        .items_end()
        .gap(px(2. * k))
        .children([0., 300., 600.].map(|lag| {
            let f = if still {
                0.6
            } else {
                let p = ((t + 900. - lag) / 900.).rem_euclid(1.);
                0.5 - 0.5 * (p * std::f32::consts::TAU).cos()
            };
            div()
                .w(px(3. * k))
                .h(px(16. * k * (0.25 + 0.75 * f)))
                .rounded(px(k))
                .bg(hex(AMBER))
        }))
}

/// Page 6: the sound line over a bubble for each genre; grab one and throw it.
fn page_sound(d: &YearStory, bubbles: Option<&Bubbles>, t: f32, k: f32, still: bool) -> AnyElement {
    let (line, accent) = (d.sound_line.clone(), d.sound_accent.clone());
    let highlights = if accent.is_empty() {
        vec![]
    } else {
        line.find(&accent)
            .map(|at| {
                vec![(
                    at..at + accent.len(),
                    HighlightStyle {
                        color: Some(hex(AMBER)),
                        ..Default::default()
                    },
                )]
            })
            .unwrap_or_default()
    };
    let dots = bubbles.map(|b| {
        b.list.iter().map(|b| {
            let r = b.r * b.grow * k;
            let label = (b.r / 3.2).clamp(10., 16.) * k;
            div()
                .absolute()
                .left(px(b.x * k - r))
                .top(px(b.y * k - r))
                .size(px(r * 2.))
                .rounded_full()
                .bg(linear_gradient(
                    150.,
                    linear_color_stop(b.color, 0.),
                    linear_color_stop(b.color.opacity(0.2), 1.),
                ))
                .border_1()
                .border_color(rgb_a(0xffffff, 0.35))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_color(hex(0x14100e))
                .child(
                    div()
                        .font_family(TEXT)
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(label))
                        .max_w(px(r * 1.7))
                        .truncate()
                        .child(b.name.clone()),
                )
                .when(b.r > 34., |el| {
                    el.child(
                        words(format!("{}%", b.percent), 11., k).font_weight(FontWeight::SEMIBOLD),
                    )
                })
        })
    });
    page_box(k)
        .children(dots.into_iter().flatten())
        .child(
            div()
                .absolute()
                .top(px(74. * k))
                .left(px(22. * k))
                .right(px(22. * k))
                .child(rise(
                    div()
                        .font_family(TITLE)
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_size(px(30. * k))
                        .line_height(px(31. * k))
                        .child(StyledText::new(line).with_highlights(highlights)),
                    t,
                    0.,
                    k,
                    still,
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(22. * k))
                .right(px(22. * k))
                .bottom(px(40. * k))
                .child(rise(
                    words(d.sound_foot.clone(), 13., k)
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(18. * k))
                        .text_color(rgb_a(PAPER, 0.8)),
                    t,
                    600.,
                    k,
                    still,
                )),
        )
        .into_any_element()
}

/// The confetti, painted on a canvas over the page (behind the card).
fn confetti_layer(c: &Confetti, k: f32) -> AnyElement {
    let shot = c.clone();
    canvas(
        move |_, _, _| shot,
        move |bounds, shot, window, _| shot.paint(bounds.origin, k, window),
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// The share picture as the card shows it: the cover wall, the year, the hours, top artist,
/// top song, sound, the genre shape and the Needle mark. The saved picture is the core's
/// (1080 by 1920), drawn the same way.
fn share_card(d: &YearStory, k: f32, w: f32, h: f32, cx: &mut Context<AppView>) -> Div {
    let colors = palette(d, 6);
    let covers = story_covers(d);
    let wall_h = h * 0.46;
    let gap = 3. * k;
    let big = (w - gap) * 2. / 3.;
    let small = (wall_h - gap) / 2.;
    let tile = |i: usize, side_w: f32, side_h: f32| {
        let (path, seed) = covers.get(i % covers.len().max(1)).cloned().unwrap_or_default();
        div()
            .w(px(side_w))
            .h(px(side_h))
            .overflow_hidden()
            .child(story_cover(path.as_deref(), &seed, side_w.max(side_h), 0., cx))
    };
    let wall = div()
        .absolute()
        .left_0()
        .top_0()
        .w(px(w))
        .h(px(wall_h))
        .flex()
        .gap(px(gap))
        .child(tile(0, big, wall_h))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(gap))
                .child(tile(1, w - big - gap, small))
                .child(tile(2, w - big - gap, small)),
        )
        // The wall fades down into the card.
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(wall_h * 0.45))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgb_a(INK, 0.), 0.),
                    linear_color_stop(rgb_a(INK, 1.), 1.),
                )),
        );
    let artist = d.top_artist.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let song = d.top_songs.first().map(|s| s.title.clone()).unwrap_or_default();
    let sound = d.genres.first().map(|g| g.name.clone()).unwrap_or_default();
    let fact = |label: &'static str, value: String| {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                words(label, 9., k)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb_a(PAPER, 0.6)),
            )
            .child(
                title(value, 14., k)
                    .font_weight(FontWeight::BOLD)
                    .line_height(px(16. * k))
                    .truncate(),
            )
    };
    let total = hours(d.seconds);
    let radar = art::radar(&d.genres.iter().map(|g| g.share).collect::<Vec<_>>());
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .bg(hex(INK))
        .child(aurora(Colors::one(colors), w, h, 0.6, true))
        .child(wall)
        .child(
            div()
                .absolute()
                .left(px(16. * k))
                .right(px(16. * k))
                .top(px(h * 0.38))
                .flex()
                .flex_col()
                .child(title(d.year.to_string(), 58., k).line_height(px(52. * k)))
                .child(
                    div()
                        .mt(px(10. * k))
                        .flex()
                        .items_end()
                        .gap(px(4. * k))
                        .child(
                            title(count(total as usize), 22., k)
                                .line_height(px(22. * k))
                                .text_color(hex(AMBER)),
                        )
                        .child(
                            words(
                                if total == 1 { "hour of music" } else { "hours of music" },
                                12.,
                                k,
                            )
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb_a(PAPER, 0.75)),
                        ),
                )
                .child(
                    div()
                        .mt(px(14. * k))
                        .pr(px(56. * k))
                        .flex()
                        .flex_col()
                        .gap(px(9. * k))
                        .child(fact("Top artist", artist))
                        .child(fact("Top song", song))
                        .child(fact("Sound", sound)),
                ),
        )
        .children(radar.map(|(ring, shape)| {
            let side = px(52. * k);
            div()
                .absolute()
                .right(px(14. * k))
                .bottom(px(52. * k))
                .size(side)
                .child(
                    svg()
                        .path(ring)
                        .absolute()
                        .size(side)
                        .text_color(rgb_a(PAPER, 0.25)),
                )
                .child(
                    svg()
                        .path(shape)
                        .absolute()
                        .size(side)
                        .text_color(rgb_a(AMBER, 0.55)),
                )
        }))
        .child(
            div()
                .absolute()
                .left(px(16. * k))
                .bottom(px(14. * k))
                .flex()
                .items_center()
                .gap(px(6. * k))
                .child(glyph("logo").size(px(18. * k)).text_color(hex(AMBER)))
                .child(words("Needle", 11., k).font_weight(FontWeight::BOLD)),
        )
}

/// Break `text` into at most `most` lines of whole words no wider than `width`; the last line
/// keeps what is left, cut with an ellipsis.
fn wrap_words(
    text: &str,
    width: f32,
    most: usize,
    measure_word: impl Fn(&str) -> f32,
    measure_line: impl Fn(&str) -> f32,
) -> Vec<Vec<String>> {
    let mut lines: Vec<Vec<String>> = vec![];
    let mut line: Vec<String> = vec![];
    for word in text.split_whitespace() {
        let mut candidate = line.join(" ");
        if !candidate.is_empty() {
            candidate.push(' ');
        }
        candidate.push_str(word);
        if line.is_empty() || measure_line(&candidate) <= width {
            line.push(word.to_string());
        } else {
            lines.push(std::mem::take(&mut line));
            line.push(word.to_string());
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > most {
        let rest: Vec<String> = lines.drain(most - 1..).flatten().collect();
        lines.push(rest);
    }
    // A word (or a last line) too wide is cut to fit.
    for line in &mut lines {
        while line.len() > 1 && measure_line(&line.join(" ")) > width {
            line.pop();
            if let Some(last) = line.last_mut() {
                last.push('\u{2026}');
            }
        }
        if line.len() == 1 && measure_word(&line[0]) > width {
            let mut chars: Vec<char> = line[0].chars().collect();
            let cut = |chars: &[char]| format!("{}\u{2026}", chars.iter().collect::<String>());
            while chars.len() > 1 && measure_word(&cut(&chars)) > width {
                chars.pop();
            }
            line[0] = cut(&chars);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{column_frame, hours_words, wrap_words};
    use gpui::{px, size};

    #[test]
    fn hours_read_naturally() {
        assert_eq!(hours_words(3600.), "1 hour");
        assert_eq!(hours_words(60.), "1 hour");
        assert_eq!(hours_words(412. * 3600.), "412 hours");
    }

    #[test]
    fn the_column_keeps_its_shape_and_room() {
        let f = column_frame(size(px(1280.), px(800.)));
        assert_eq!(f32::from(f.size.height), 736.);
        assert!((f32::from(f.size.width) - 736. * 9. / 19.5).abs() < 0.01);
        let tall = column_frame(size(px(1920.), px(1200.)));
        assert_eq!(f32::from(tall.size.height), 900.);
        // A narrow window keeps room for the arrows.
        let narrow = column_frame(size(px(420.), px(1000.)));
        assert!(f32::from(narrow.size.width) <= 420. - 160.);
    }

    #[test]
    fn long_names_wrap_into_three_lines_at_most() {
        let measure = |s: &str| s.chars().count() as f32 * 10.;
        let lines = wrap_words(
            "Orquesta Sinfónica Nacional de Radio y Televisión Española de la Gran Ciudad",
            150.,
            3,
            measure,
            measure,
        );
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert!(measure(&line.join(" ")) <= 150.);
        }
        assert_eq!(wrap_words("Mara Quinn", 150., 3, measure, measure).len(), 1);
    }
}
