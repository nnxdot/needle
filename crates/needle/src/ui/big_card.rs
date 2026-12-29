//! The big player made like the phone player (DESKTOP.md, choice A): one column, round glass
//! buttons at the top (close at the left, More at the right, then the window's three buttons in
//! one pill of glass), the picture, Song | Video, the title at the left with the heart at the
//! right, the lyric line, the seek bar with the two times and the format pill, the main buttons
//! (Play in one of six styles), and one glass pill of tools with the volume. Lyrics, Up next and
//! Stems open as one glass pane at the right; More is a glass pane of its own.
use super::{
    AppView, motion,
    now_playing::Side,
    pal,
    player_tools::Tool,
    widgets::{artwork, cover, faint, glyph},
};
use gpui::{prelude::*, *};
use gpui_component::Sizable;
use needle_core::{audio::Command, audio::Repeat, model::format_duration};

/// Where the player's two choices of its own are kept: the app's own settings (the library's
/// JSON settings, as `desktop.video_glow`). The phone keeps its twins in its own settings
/// (`control_style`, `format_chip`), with the same values; nothing is shared.
const PLAY_STYLE_KEY: &str = "desktop.play_style";
const FORMAT_KEY: &str = "desktop.format_chip";

/// Play's six styles, in Settings' order, with their names (the phone's values and names).
pub const PLAY_STYLES: [(&str, &str); 6] = [
    ("accent", "Accent"),
    ("glass", "Glass"),
    ("wide", "Wide"),
    ("ring", "Ring"),
    ("square", "Soft square"),
    ("trio", "Trio"),
];

/// The round glass buttons and the window pill: their height.
pub const ROUND: f32 = 36.;
/// The parts under the picture are at most this wide.
pub const COLUMN: f32 = 560.;
/// The side pane's width.
pub const PANE: f32 = 400.;
/// Play's size (the phone's 76, scaled to the desktop's buttons).
const PLAY: f32 = 62.;

/// The player's own choices (Settings › Appearance › While music plays).
#[derive(Default)]
pub struct Options {
    loaded: bool,
    /// The Video look's frame runs edge to edge from the window's top this frame (the small
    /// line at the top would lie on it).
    pub video_edge: std::cell::Cell<bool>,
    /// One of `PLAY_STYLES`; "" until read (Accent).
    pub play_style: String,
    /// The format pill between the times.
    pub format_chip: bool,
    /// More is open: its serial (for its fade) and where (true: from the pill at the foot).
    pub more: Option<(usize, bool)>,
    /// The pane's tab the pill slides from, and a serial for each change.
    pub tab_from: (f32, usize),
    /// The top strip and the tools in full screen: 1 shown, 0 resting.
    pub rest: f32,
    /// Where More's round button and the pill's More were drawn (More opens at their corner).
    pub more_top: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    pub more_pill: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// More closing: when, its serial and where (it fades back into its corner).
    pub more_closing: Option<(std::time::Instant, usize, bool)>,
    /// The column's move when the pane opens or closes beside it: the offset it starts from,
    /// when, the column's middle now, and whether the pane was beside it.
    pub shift: (f32, Option<std::time::Instant>, f32, bool),
}

/// A side's place among the pane's tabs.
fn tabs_index(side: Side) -> f32 {
    match side {
        Side::Queue => 1.,
        Side::Stems => 2.,
        _ => 0.,
    }
}

impl Options {
    pub fn style(&self) -> &str {
        if PLAY_STYLES.iter().any(|(id, _)| *id == self.play_style) {
            &self.play_style
        } else {
            "accent"
        }
    }
}

/// The main buttons, in the listener's order (Settings › Appearance › Player buttons): the
/// transport buttons of that list in their order. Shuffle and Repeat, when the list has
/// none, go at the two ends; Previous, Play and Next are always there.
pub fn main_buttons(chosen: &[&str]) -> Vec<&'static str> {
    const TRANSPORT: [&str; 5] = ["shuffle", "previous", "play", "next", "repeat"];
    let mut out: Vec<&'static str> = chosen
        .iter()
        .filter_map(|b| TRANSPORT.iter().find(|t| *t == b).copied())
        .collect();
    for (name, after) in [
        ("play", None),
        ("previous", Some("play")),
        ("next", Some("play")),
    ] {
        if out.contains(&name) {
            continue;
        }
        match (name, after.and_then(|a| out.iter().position(|b| *b == a))) {
            ("previous", Some(at)) => out.insert(at, name),
            ("next", Some(at)) => out.insert(at + 1, name),
            _ => out.push(name),
        }
    }
    if !out.contains(&"shuffle") {
        out.insert(0, "shuffle");
    }
    if !out.contains(&"repeat") {
        out.push("repeat");
    }
    out
}

/// Trio's three: Play and the button at each side of it, in the row's order.
pub fn trio_of(names: &[&'static str]) -> std::ops::Range<usize> {
    let at = names.iter().position(|b| *b == "play").unwrap_or(0);
    at.saturating_sub(1)..(at + 2).min(names.len())
}

/// The big player's glass: Needle's floating glass, nearly solid. GPUI cannot blur what is
/// under it, so over a bright picture or a video nothing sharp may read through (GLASS-POLISH:
/// a pane that cannot blur needs a dense backing).
pub(super) fn big_glass<E: Styled>(el: E, radius: f32, cx: &App) -> E {
    big_glass_holding(el, radius, super::glass::Holds::Controls, cx)
}

/// `big_glass` for a part that holds `holds` (the side pane holds lists and lyrics).
pub(super) fn big_glass_holding<E: Styled>(
    el: E,
    radius: f32,
    holds: super::glass::Holds,
    cx: &App,
) -> E {
    let p = pal(cx);
    let fill = super::glass::tinted(&p, 1.);
    // True glass: blurred under it, and more see-through (a few controls).
    let (el, fill) = super::glass::true_fill(el, fill, holds, &p);
    // True glass is the player bar's recipe, even. Only panes float with its deep soft
    // shadow: chips, switchers and pills sit flat (a shadow under each read as a smudge).
    if super::glass::true_glass() {
        let lift = match holds {
            super::glass::Holds::Few | super::glass::Holds::Controls => super::glass::Lift::Flat,
            _ => super::glass::Lift::High,
        };
        return super::glass::edge(el.rounded(px(radius)).bg(fill), lift, cx);
    }
    let from =
        motion::mix(fill.opacity(1.), p.glow, if p.dark { 0.22 } else { 0.14 }).opacity(fill.a);
    super::glass::edge(
        el.rounded(px(radius)).bg(linear_gradient(
            90.,
            linear_color_stop(from, 0.),
            linear_color_stop(fill, 0.5),
        )),
        super::glass::Lift::Mid,
        cx,
    )
}

/// Where a button was last drawn (More's two buttons, for More's corner).
fn probe(cell: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement {
    canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
        .absolute()
        .size_full()
}

/// One of the pill's tools as it shows now (see `AppView::tool_face`).
struct ToolFace {
    icon: &'static str,
    label: String,
    /// What it is set to, or its key, after its name.
    value: Option<String>,
    on: bool,
    /// It can act now (Video needs a song with a video).
    ready: bool,
}

/// A bitrate as the format pill shows it: "1,411 kbps", "256 kbps".
pub fn kbps_text(kbps: u32) -> String {
    let digits = kbps.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    format!("{out} kbps")
}

/// Whether a format pill of `chars` characters (10.5 points, the mark before it) fits between
/// the two times under a seek bar `width` wide.
fn badge_fits(chars: usize, width: f32) -> bool {
    chars as f32 * 6.2 + 24. <= width - 2. * 56.
}

/// The id of a tool's row in More.
fn more_id(name: &str) -> &'static str {
    match name {
        "lyrics" => "big-more-lyrics",
        "queue" => "big-more-queue",
        "speakers" => "big-more-speakers",
        "sleep" => "big-more-sleep",
        "speed" => "big-more-speed",
        "sound" => "big-more-sound",
        "loop" => "big-more-loop",
        "video" => "big-more-video",
        _ => "big-more-timing",
    }
}

/// How long More takes to open and to close.
const MORE_MS: f32 = 140.;

/// A tooltip for an icon-only button.
fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |window, cx| gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

impl AppView {
    /// Reads the player's own choices once.
    pub(super) fn load_big_options(&mut self) {
        if self.big_opts.loaded {
            return;
        }
        self.big_opts.loaded = true;
        self.big_opts.play_style = self
            .library
            .get_json::<String>(PLAY_STYLE_KEY)
            .ok()
            .flatten()
            .unwrap_or_default();
        self.big_opts.format_chip = self
            .library
            .get_json::<bool>(FORMAT_KEY)
            .ok()
            .flatten()
            .unwrap_or(true);
    }

    pub(super) fn set_play_style(&mut self, style: &str) {
        self.big_opts.play_style = style.to_string();
        let _ = self.library.set_json(PLAY_STYLE_KEY, &style.to_string());
    }

    pub(super) fn set_format_chip(&mut self, on: bool) {
        self.big_opts.format_chip = on;
        let _ = self.library.set_json(FORMAT_KEY, &on);
    }

    /// A round button of Needle's glass (close, More), `ROUND` across.
    pub(super) fn glass_round(
        &self,
        id: &'static str,
        name: &'static str,
        label: &'static str,
        lit: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        big_glass(div(), ROUND / 2., cx)
            .id(id)
            .relative()
            .size(px(ROUND))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            // In the title bar: the button takes the click, not the window's drag area under it
            // (a left click otherwise moved the window and the button did nothing).
            .occlude()
            .hover(|s| s.opacity(0.86))
            .active(|s| super::glass::press_round(s, ROUND))
            .child(
                glyph(name)
                    .size(px(17.))
                    .text_color(if lit { p.accent } else { p.ink }),
            )
            .tooltip(tip(label))
    }

    /// The window's three buttons in one pill of Needle's glass (choice A). On Windows each
    /// has the system's own area (so its snap menu, hover and click are Windows' own); on Linux
    /// with Needle's frame, a click does it. Close turns red under the mouse.
    pub(super) fn window_pill(&self, window: &Window, cx: &App) -> AnyElement {
        let p = pal(cx);
        let maximized = window.is_maximized();
        let button = |id: &'static str,
                      icon: gpui_component::IconName,
                      area: WindowControlArea,
                      label: &'static str,
                      close: bool| {
            div()
                .id(id)
                .w(px(42.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.ink)
                .when(close, |el| {
                    el.rounded_r(px(ROUND / 2.))
                        .hover(|s| {
                            s.bg(hsla(356. / 360., 0.86, 0.5, 1.))
                                .text_color(gpui::white())
                        })
                        .active(|s| {
                            s.bg(hsla(356. / 360., 0.8, 0.42, 1.))
                                .text_color(gpui::white())
                        })
                })
                .when(!close, |el| {
                    el.when(id == "big-window-min", |el| el.rounded_l(px(ROUND / 2.)))
                        .hover(|s| s.bg(super::glass::hover_fill(&p)))
                        .active(|s| s.bg(super::glass::active_fill(&p)))
                })
                .when(cfg!(target_os = "windows"), |el| {
                    el.window_control_area(area)
                })
                .when(cfg!(target_os = "linux"), |el| {
                    el.on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        match area {
                            WindowControlArea::Min => window.minimize_window(),
                            WindowControlArea::Max => window.zoom_window(),
                            _ => window.remove_window(),
                        }
                    })
                })
                .tooltip(tip(label))
                .child(gpui_component::Icon::new(icon).small())
        };
        div()
            .flex_shrink_0()
            .h_full()
            .flex()
            .items_center()
            .pr(px(12.))
            .child(
                big_glass(div(), ROUND / 2., cx)
                    .id("big-window-pill")
                    .h(px(ROUND))
                    .flex()
                    .items_center()
                    .child(button(
                        "big-window-min",
                        gpui_component::IconName::WindowMinimize,
                        WindowControlArea::Min,
                        "Minimize",
                        false,
                    ))
                    .child(button(
                        "big-window-max",
                        if maximized {
                            gpui_component::IconName::WindowRestore
                        } else {
                            gpui_component::IconName::WindowMaximize
                        },
                        WindowControlArea::Max,
                        if maximized { "Restore" } else { "Maximize" },
                        false,
                    ))
                    .child(button(
                        "big-window-close",
                        gpui_component::IconName::WindowClose,
                        WindowControlArea::Close,
                        "Close",
                        true,
                    )),
            )
            .into_any_element()
    }

    /// Whether Needle draws the window's buttons here (Windows; Linux with Needle's own frame).
    pub(super) fn draws_window_buttons(window: &Window) -> bool {
        cfg!(target_os = "windows")
            || cfg!(target_os = "linux")
                && !matches!(window.window_decorations(), Decorations::Server)
    }

    /// The top strip of the big player (in the title bar, which drags the window): the round
    /// close button, "From …" in the middle (not on an immersive cover), and More.
    pub(super) fn big_top(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let current = self
            .playback
            .current
            .clone()
            .or_else(|| self.last_item.as_ref().map(|(item, _)| item.clone()));
        let on_picture = (self.settings.immersive_cover
            && self.big_look() == "cover"
            && self.player_look() != "vinyl")
            || (self.big_look() == "video" && self.big_opts.video_edge.get());
        div()
            .flex_1()
            .h_full()
            .pl(px(12.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                self.glass_round(
                    "close-big",
                    "chevron-down",
                    if self.immersive {
                        "Leave full screen · Esc"
                    } else {
                        "Close the player · Esc"
                    },
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_big_more();
                    if this.immersive {
                        this.set_immersive(false, window, cx);
                    } else {
                        this.big = false;
                    }
                    cx.notify();
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(p.ink_2)
                    .when(!on_picture, |el| {
                        el.child(
                            current
                                .as_ref()
                                .map(|i| i.reason.clone())
                                .unwrap_or_default(),
                        )
                    }),
            )
            // More is in the tools pill; here, the floating player and full screen.
            .child(
                self.glass_round("big-mini", "mini", "Mini player · Ctrl+M", false, cx)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_big_more();
                        if this.immersive {
                            this.set_immersive(false, window, cx);
                        }
                        this.big = false;
                        this.open_mini(window, cx);
                        cx.notify();
                    })),
            )
            .child(
                self.glass_round(
                    "big-full",
                    if self.immersive {
                        "fullscreen-exit"
                    } else {
                        "fullscreen"
                    },
                    if self.immersive {
                        "Leave full screen · F11"
                    } else {
                        "Full screen · F11"
                    },
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_big_more();
                    let on = !this.immersive;
                    this.set_immersive(on, window, cx);
                    cx.notify();
                })),
            )
    }

    /// Closes More: it goes back into its corner.
    pub(super) fn close_big_more(&mut self) {
        if let Some((serial, from_pill)) = self.big_opts.more.take() {
            self.big_opts.more_closing = Some((std::time::Instant::now(), serial, from_pill));
        }
    }

    pub(super) fn toggle_big_more(&mut self, from_pill: bool) {
        // The press that closed it (a press outside) is also this button's press: no reopen.
        let just_closed = self
            .big_opts
            .more_closing
            .is_some_and(|(at, _, _)| at.elapsed().as_secs_f32() * 1000. < MORE_MS + 120.);
        if self.big_opts.more.is_some() {
            self.close_big_more();
        } else if !just_closed {
            self.menu_serial += 1;
            self.big_opts.more = Some((self.menu_serial, from_pill));
        }
    }

    /// The column's offset while it moves to its new middle when the pane opens or closes beside
    /// it (0.24 s, from where it is, so a quick second press turns it round; none with Reduce
    /// motion). A window being resized does not move it.
    pub(super) fn column_shift(
        &mut self,
        beside: bool,
        middle: f32,
        window: &mut Window,
        cx: &App,
    ) -> f32 {
        const MS: f32 = 240.;
        let (start, at, last, was) = self.big_opts.shift;
        let now_offset = |start: f32, at: Option<std::time::Instant>| match at {
            Some(at) => {
                let t = (at.elapsed().as_secs_f32() * 1000. / MS).min(1.);
                start * (1. - motion::ease_out(t))
            }
            None => 0.,
        };
        let offset = now_offset(start, at);
        if beside != was && last > 0. && motion::enabled(cx) {
            // It was at last + offset; it is laid out at middle now.
            self.big_opts.shift = (
                last + offset - middle,
                Some(std::time::Instant::now()),
                middle,
                beside,
            );
        } else {
            // A move going on goes on; a resize follows the new middle with no move.
            self.big_opts.shift = (start, at, middle, beside);
        }
        let (start, at, _, _) = self.big_opts.shift;
        let offset = now_offset(start, at);
        if offset.abs() > 0.1 {
            window.request_animation_frame();
        }
        offset
    }

    /// The title at the left (bold, one line, ending in "…"), the artist under it (it opens
    /// the artist), the heart at the right, in the accent.
    pub(super) fn big_title(&self, width: f32, size: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let Some(item) = self.playback.current.as_ref() else {
            return div()
                .w(px(width))
                .flex()
                .flex_col()
                .gap_1()
                .child(super::widgets::display("Nothing playing", 26.))
                .child(faint("Pick something from your library.", cx))
                .into_any_element();
        };
        let track = (*item.track).clone();
        // A video of a song shows its song's heart, in the same place (a video has no library
        // row of its own).
        let hearted = needle_core::video::is_video(&track)
            .then(|| needle_core::video::other_version(&track))
            .flatten()
            .unwrap_or_else(|| track.clone());
        let rating = self
            .tracks
            .iter()
            .find(|t| t.id == hearted.id)
            .map_or(hearted.rating, |t| t.rating);
        let favorite = self.hearted(&hearted, rating);
        let heart_track = hearted.clone();
        let title = needle_core::video::shown_title(&track);
        let album = (!track.album.trim().is_empty()
            && track.album != title
            && !needle_core::video::is_video(&track))
        .then(|| self.album_target(&track));
        let id = hearted.id.clone();
        div()
            .w(px(width))
            .flex()
            .items_center()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(super::chrome::full_text(
                        div().id("big-title").min_w_0().truncate().child(
                            super::widgets::display(title.clone(), size)
                                .font_weight(FontWeight::BOLD)
                                .truncate(),
                        ),
                        title,
                    ))
                    // Each artist of the credit opens its own page (the player closes for it).
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .w_full()
                            .child(
                                div()
                                    .id("big-artist")
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(size * 0.53))
                                    .child(self.artist_links(
                                        "big-artist-name",
                                        &track,
                                        track.display_artist().to_string(),
                                        p.ink_2,
                                        cx,
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.big = false;
                                        cx.notify();
                                    })),
                            )
                            .when_some(album, |el, page| {
                                el.child(faint("·", cx)).child(super::chrome::full_text(
                                    div()
                                        .id("big-album")
                                        .min_w_0()
                                        .truncate()
                                        .max_w(px(width * 0.38))
                                        .text_size(px(size * 0.50))
                                        .text_color(p.ink_2)
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(p.accent))
                                        .child(track.album.clone())
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.big = false;
                                            this.navigate(page.clone(), w, cx);
                                        })),
                                    track.album.clone(),
                                ))
                            }),
                    )
                    // The song waits for the network: one quiet line under its name (DESIGN
                    // part 18), gone when it plays again.
                    .when(self.playback.waiting_for_network, |el| {
                        el.child(
                            div()
                                .id("big-network-line")
                                .mt_1()
                                .min_w_0()
                                .text_size(px(13.))
                                .text_color(p.ink_2)
                                .truncate()
                                .child(super::video_ui::NO_NETWORK),
                        )
                    }),
            )
            // Settings › Appearance › Player buttons › Heart: hidden, the title takes its room.
            .when(self.settings.player_heart, |el| {
                el.child(
                    div()
                        .id("big-favorite")
                        .flex_shrink_0()
                        .size(px(40.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(super::glass::hover_fill(&p)))
                        .child(self.heart(&id, favorite, 22., p.accent, cx))
                        .tooltip(tip(if favorite {
                            "Remove from favorites"
                        } else {
                            "Add to favorites"
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.press_heart(&heart_track, rating);
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    /// The line of the lyrics being sung, bold and centred; a press opens the lyrics. None when
    /// the song has no timed lyrics, or the pane or the Lyrics look shows the same words.
    pub(super) fn big_lyric_line(
        &self,
        width: f32,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The look the listener chose, not the Video look a video stands in with: a song and
        // its video show the line, or not, alike (PORT-1123 P1). The pane's tab never decides
        // it: the line's room stays while the Lyrics tab shows the words (below).
        if self.chosen_look() == "lyrics" {
            return None;
        }
        let current = self.playback.current.as_ref()?;
        let lyrics = match &self.lyrics {
            Some((id, Some(l))) if *id == current.track.id && !l.lines.is_empty() => Some(l),
            _ => None,
        };
        // A song with a video (or a video of a song) keeps the line's room when one of the two
        // has no lyrics: a faint note there, so the switch moves nothing.
        let paired = needle_core::video::other_version(&current.track).is_some();
        if lyrics.is_none() && !paired {
            return None;
        }
        // The Lyrics tab shows the same words beside: the line's text hides, its room stays,
        // so a tab moves nothing (the owner: "clicking up next changes the view").
        if side == Side::Lyrics {
            return Some(
                div()
                    .id("big-lyric-line")
                    .w(px(width))
                    .h(px(24.))
                    .into_any_element(),
            );
        }
        let quiet = lyrics.is_none() || !self.playback.lyrics_timed;
        let line = lyrics
            .and_then(|lyrics| self.lyric_line.and_then(|i| lyrics.lines.get(i)))
            .map(|l| l.text.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "♪".into());
        let serial = self.lyric_line.map_or(0, |i| i as u64 + 1);
        Some(
            div()
                .id("big-lyric-line")
                .w(px(width))
                .h(px(24.))
                .flex()
                .justify_center()
                .cursor_pointer()
                .tooltip(tip("Lyrics"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.big_side = Side::Lyrics;
                    cx.notify();
                }))
                .child(motion::fade(
                    div()
                        .max_w_full()
                        .truncate()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if quiet { pal(cx).ink_3 } else { pal(cx).ink })
                        .child(line),
                    ("big-lyric", serial),
                    220,
                    cx,
                    |el, f, _| el.opacity(f),
                ))
                .into_any_element(),
        )
    }

    /// The seek bar in the listener's style, the time played and the time left under it, and
    /// the format in a small pill between them (Song format).
    pub(super) fn big_seek(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let current = self.playback.current.as_ref();
        let position = if current.is_some() {
            self.playback.position
        } else {
            0.
        };
        let duration = current.map_or(0., |c| c.track.duration);
        let left = if duration > 0. && !self.length_unknown() {
            format!("-{}", format_duration((duration - position).max(0.)))
        } else {
            String::new()
        };
        // The quality badge (its level from the core; the exact format on hover), and the
        // bitrate after it when the core knows it ("Lossless · 1,411 kbps"). Where the two would
        // not fit between the times, the kbps go, never the format.
        let format = current.filter(|_| self.big_opts.format_chip).and_then(|c| {
            let badge = super::badge::quality_badge("big-format", &c.track, 10.5, p.ink_2)?
                .cursor_pointer()
                .hover(|s| s.text_color(p.accent))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_tool(
                        Tool::Signal,
                        window.mouse_position() - point(px(0.), px(14.)),
                        cx,
                    )
                }));
            let label = super::badge::level(&c.track).map_or(0, |l| l.label().chars().count());
            let kbps = self
                .playback
                .bitrate
                .map(kbps_text)
                .filter(|k| badge_fits(label + 3 + k.chars().count(), width));
            Some(match kbps {
                Some(k) => badge.child(div().whitespace_nowrap().child(format!("· {k}"))),
                None => badge,
            })
        });
        div()
            .w(px(width))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .child(self.wave_seek_bar("big-seek", current.is_none(), 34., cx)),
            )
            .child(
                div()
                    .relative()
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(faint(format_duration(position), cx).text_size(px(11.5)))
                    .child(faint(left, cx).text_size(px(11.5)))
                    .children(format.map(|badge| {
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .justify_center()
                            .child(badge)
                    })),
            )
            .into_any_element()
    }

    /// Play, in the chosen style, `size` across.
    pub(super) fn big_play(&self, style: &str, size: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let playing = self.shows_playing();
        let (w, h, radius) = match style {
            "wide" => (size * 1.52, size * 0.9, size * 0.45),
            "square" => (size, size, size * 0.34),
            "trio" => (size * 0.9, size * 0.71, size * 0.36),
            _ => (size, size, size / 2.),
        };
        let accent_fill = matches!(style, "accent" | "wide" | "square" | "trio");
        let icon = glyph(if playing { "pause" } else { "transport-play" })
            .size(px(size * 0.42))
            .text_color(match style {
                "ring" => p.accent,
                "glass" => p.ink,
                _ => p.accent_ink,
            });
        let base = div()
            .id("big-play")
            .w(px(w))
            .h(px(h))
            .flex_shrink_0()
            .rounded(px(radius))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer();
        let base = match style {
            "glass" => big_glass(base, radius, cx),
            "ring" => base.border(px(2.)).border_color(p.accent),
            _ => base,
        };
        base.when(accent_fill, |el| {
            el.bg(p.accent).when(style != "trio", |el| {
                el.shadow(vec![BoxShadow {
                    color: p.accent.opacity(0.35),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(-6.),
                }])
            })
        })
        .hover(|s| s.opacity(0.9))
        .active(move |s| s.opacity(0.75))
        .child(icon)
        .tooltip(tip(if playing {
            "Pause · Space"
        } else {
            "Play · Space"
        }))
        .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx)))
        .into_any_element()
    }

    /// One of the main buttons by name (not Play): plain icons, Shuffle and Repeat lit in the
    /// accent with a small dot when on.
    fn big_main_button(&self, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let plain = |id: &'static str, icon: &'static str, size: f32, label: String, on: bool| {
            div()
                .id(id)
                .size(px(44.))
                .flex_shrink_0()
                .rounded_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(super::glass::hover_fill(&p)))
                .active(|s| s.bg(super::glass::active_fill(&p)))
                .child(
                    glyph(icon)
                        .size(px(size))
                        .text_color(if on { p.accent } else { p.ink }),
                )
                .when(on, |el| {
                    el.child(div().mt(px(3.)).size(px(4.)).rounded_full().bg(p.accent))
                })
                .tooltip(tip(label))
        };
        match name {
            "previous" => plain(
                "big-previous",
                "previous",
                28.,
                "Previous · Ctrl+Left".into(),
                false,
            )
            .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Previous)))
            .into_any_element(),
            "next" => plain("big-next", "next", 28., "Next · Ctrl+Right".into(), false)
                .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Next)))
                .into_any_element(),
            "repeat" => {
                let repeat = self.playback.repeat;
                plain(
                    "big-repeat",
                    if repeat == Repeat::One {
                        "repeat-one"
                    } else {
                        "repeat"
                    },
                    19.,
                    match repeat {
                        Repeat::Off => "Repeat is off",
                        Repeat::All => "Repeating the queue",
                        Repeat::One => "Repeating this song",
                    }
                    .into(),
                    repeat != Repeat::Off,
                )
                .on_click(cx.listener(|this, _, _, _| {
                    let next = match this.playback.repeat {
                        Repeat::Off => Repeat::All,
                        Repeat::All => Repeat::One,
                        Repeat::One => Repeat::Off,
                    };
                    this.player.send(Command::Repeat(next));
                }))
                .into_any_element()
            }
            _ => {
                // Shuffle: with "Shuffle stays" a switch; else it shuffles the view.
                let stays = self.settings.shuffle_stays;
                let on = stays && self.playback.shuffle;
                plain(
                    "big-shuffle",
                    "shuffle",
                    19.,
                    if !stays {
                        "Shuffle this view".to_string()
                    } else if on {
                        "Shuffle is on".into()
                    } else {
                        "Shuffle is off".into()
                    },
                    on,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if stays {
                        this.toggle_shuffle(cx)
                    } else {
                        this.play_view(0, true, cx)
                    }
                }))
                .into_any_element()
            }
        }
    }

    /// The main buttons, in the listener's order, Play in the chosen style; Trio puts Play and
    /// its two neighbours in one pill of glass. `width` is the row's room.
    pub(super) fn big_buttons(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let style = self.big_opts.style().to_string();
        let chosen = self.settings.player_buttons();
        let names = main_buttons(&chosen);
        let item = |name: &str, this: &Self, cx: &mut Context<Self>| {
            if name == "play" {
                this.big_play(&style, PLAY, cx)
            } else {
                this.big_main_button(name, cx)
            }
        };
        let mut row = div().w(px(width)).flex().items_center().justify_between();
        if style == "trio" {
            let trio = trio_of(&names);
            for name in &names[..trio.start] {
                row = row.child(item(name, self, cx));
            }
            let mut pill = big_glass(div(), PLAY * 0.45, cx)
                .h(px(PLAY * 0.9))
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(10.));
            for name in &names[trio.clone()] {
                pill = pill.child(item(name, self, cx));
            }
            row = row.child(pill);
            for name in &names[trio.end..] {
                row = row.child(item(name, self, cx));
            }
        } else {
            for name in &names {
                row = row.child(item(name, self, cx));
            }
        }
        row.into_any_element()
    }

    /// One of the pill's tools by its settings name (`model::PLAYER_TOOLS`): its icon, its
    /// name, what it is set to now, whether it is on or open, and whether it can act now.
    fn tool_face(&self, name: &str) -> ToolFace {
        let face = |icon, label: &str, value: Option<String>, on| ToolFace {
            icon,
            label: label.to_string(),
            value,
            on,
            ready: true,
        };
        let side = self.big_side;
        match name {
            "lyrics" => face(
                "lyrics",
                "Lyrics",
                Some("Ctrl+L".into()),
                side == Side::Lyrics,
            ),
            "queue" => face(
                "queue",
                "Up next",
                Some("Ctrl+J".into()),
                side == Side::Queue,
            ),
            "speakers" => match self.current_speaker() {
                Some(s) => face("cast", &format!("Playing on {}", s.name), None, true),
                None => face("cast", "Play on another speaker", None, false),
            },
            "sleep" => match self.playback.sleep {
                Some(s) => face(
                    "moon-fill",
                    "Sleep timer",
                    Some(format!("{} left", super::player_tools::clock(s.remaining))),
                    true,
                ),
                None => face("moon", "Sleep timer", None, false),
            },
            "speed" => {
                let tempo = self.playback.tempo;
                face(
                    "speed",
                    "Speed and pitch",
                    Some(format!("{:.1}×", tempo.speed)),
                    !tempo.is_neutral(),
                )
            }
            "sound" => face("eq", "Equalizer and sound tools", None, false),
            "loop" => {
                let looping = self.playback.loop_range.is_some();
                face(
                    "loop",
                    "A-B loop",
                    Some(
                        if looping {
                            "On"
                        } else if self.loop_start.is_some() {
                            "A set"
                        } else {
                            "Off"
                        }
                        .into(),
                    ),
                    looping || self.loop_start.is_some(),
                )
            }
            "video" => {
                let other = self.other_version();
                let to_video = other.as_ref().map(needle_core::video::is_video);
                ToolFace {
                    ready: other.is_some(),
                    ..face(
                        "video",
                        match to_video {
                            Some(true) => "Switch to the video",
                            Some(false) => "Switch to the song",
                            None => "No video for this song",
                        },
                        None,
                        to_video == Some(false),
                    )
                }
            }
            _ => ToolFace {
                ready: self.playback.current.is_some(),
                ..face("edit", "Time the lyrics", None, false)
            },
        }
    }

    /// The other version of what plays (its video, or the song of a video), where this app
    /// shows videos.
    fn other_version(&self) -> Option<needle_core::model::Track> {
        if !super::video_ui::offered() {
            return None;
        }
        needle_core::video::other_version(&self.playback.current.as_ref()?.track)
    }

    /// A press on one of the pill's tools (in the pill, or in More for one not in it).
    fn run_tool(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mouse = window.mouse_position();
        match name {
            "lyrics" | "queue" => {
                let side = if name == "lyrics" {
                    Side::Lyrics
                } else {
                    Side::Queue
                };
                self.big_side = if self.big_side == side {
                    Side::None
                } else {
                    side
                };
            }
            "speakers" => self.open_speaker_menu(mouse - point(px(0.), px(14.)), cx),
            "sleep" => self.open_tool(Tool::Sleep, mouse - point(px(0.), px(16.)), cx),
            "speed" => self.open_tool(Tool::Speed, mouse, cx),
            "sound" => {
                self.big = false;
                self.navigate(super::Page::Sound, window, cx);
            }
            "loop" => self.step_loop(),
            "video" => {
                if let Some(other) = self.other_version() {
                    self.press_switch(needle_core::video::is_video(&other));
                }
            }
            _ => self.open_timing(window, cx),
        }
        cx.notify();
    }

    /// The one glass pill of tools at the foot: the listener's tools (Settings › Appearance ›
    /// Player buttons; out of the box Lyrics, Up next, Play on, Sleep timer), More always last,
    /// a thin line, and the volume. A tool that is on or open is in the accent; one that
    /// cannot act now (Video, for a song with none) is faint.
    pub(super) fn big_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let tool = |id: SharedString, icon: &'static str, label: String, on: bool| {
            div()
                .id(id)
                .size(px(36.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(super::glass::hover_fill(&p)))
                .active(|s| s.bg(super::glass::active_fill(&p)))
                .child(
                    glyph(icon)
                        .size(px(17.))
                        .text_color(if on { p.accent } else { p.ink }),
                )
                .tooltip(tip(label))
        };
        // Full screen: the tools rest with the top strip.
        let rest = if self.immersive {
            self.big_opts.rest
        } else {
            1.
        };
        let chosen = self.settings.player_tools();
        let tools: Vec<AnyElement> = chosen
            .into_iter()
            .map(|name| {
                let face = self.tool_face(name);
                let label = match &face.value {
                    Some(value) => format!("{} · {value}", face.label),
                    None => face.label.clone(),
                };
                let button = tool(
                    SharedString::from(format!("big-tool-{name}")),
                    face.icon,
                    label,
                    face.on,
                );
                if face.ready {
                    button
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.run_tool(name, window, cx)),
                        )
                        .into_any_element()
                } else {
                    button.opacity(0.4).cursor_default().into_any_element()
                }
            })
            .collect();
        big_glass(div(), 26., cx)
            .opacity(rest)
            .id("big-tools")
            .occlude()
            .h(px(52.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(4.))
            .children(tools)
            .child(
                tool(
                    "big-tool-more".into(),
                    "more",
                    "More".into(),
                    self.big_opts.more.is_some(),
                )
                .relative()
                .child(probe(self.big_opts.more_pill.clone()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_big_more(true);
                    cx.notify();
                })),
            )
            .child(
                div()
                    .mx(px(6.))
                    .w(px(1.))
                    .h(px(22.))
                    .bg(p.ink.opacity(0.18)),
            )
            .child(self.volume_control(96., cx).pr(px(6.)))
            .into_any_element()
    }

    /// The side pane: Lyrics, Up next and Stems as one pane of glass with its tabs and a close
    /// button in its top line (the app's own lyrics, queue and stems).
    pub(super) fn big_pane(
        &self,
        side: Side,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        // Plain words, the open one with a small accent line under it that slides between them
        // (no pill on the glass pane; the owner's approved lyrics drawing, 2026-12-07).
        const TAB: f32 = 72.;
        let tabs = [
            (Side::Lyrics, "Lyrics"),
            (Side::Queue, "Up next"),
            (Side::Stems, "Stems"),
        ];
        let at = tabs.iter().position(|(s, _)| *s == side).unwrap_or(0) as f32;
        let (from, serial) = self.big_opts.tab_from;
        let pill = div()
            .absolute()
            .bottom(px(1.))
            .h(px(3.))
            .w(px(16.))
            .rounded_full()
            .bg(p.accent);
        let pill = motion::animate(pill, ("big-tab-pill", serial), 200, cx, move |el, t| {
            el.left(px((from + (at - from) * t) * TAB + (TAB - 16.) / 2.))
        });
        let holder = div()
            .relative()
            .h(px(32.))
            .flex()
            .child(pill)
            .children(tabs.into_iter().enumerate().map(|(index, (which, name))| {
                let on = side == which;
                div()
                    .id(("big-tab", index))
                    .relative()
                    .w(px(TAB))
                    .h(px(32.))
                    .pb(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.5))
                    .font_weight(if on {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if on { p.ink } else { p.ink_2 })
                    .cursor_pointer()
                    .when(!on, |el| el.hover(|s| s.text_color(p.ink)))
                    .child(name)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.big_side != which {
                            let from = tabs_index(this.big_side);
                            this.big_opts.tab_from = (from, this.big_opts.tab_from.1 + 1);
                            this.big_side = which;
                        }
                        cx.notify();
                    }))
            }));
        let current = self.playback.current.as_ref().map(|c| (*c.track).clone());
        big_glass_holding(div(), 20., super::glass::Holds::Lists, cx)
            .id("big-pane")
            .occlude()
            .overflow_hidden()
            .w(px(width))
            .h(px(height))
            .flex_shrink_0()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            // One clean top row: the tabs at the left edge, the close button at the right edge,
            // on the same line and at the same height.
            .child(
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(holder)
                    .child(
                        div()
                            .id("big-pane-close")
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(super::glass::hover_fill(&p)))
                            .child(glyph("close").size(px(13.)).text_color(p.ink_2))
                            .tooltip(tip("Close"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.big_side = Side::None;
                                cx.notify();
                            })),
                    ),
            )
            // A thin line under the header, edge to edge: the lyrics never slide under the tabs.
            .child(
                div()
                    .h(px(1.))
                    .mx(px(-16.))
                    .flex_shrink_0()
                    .bg(p.ink.opacity(if p.dark { 0.08 } else { 0.07 })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(match side {
                        // A short pane (a small window): the side panel's lyrics, which keep the
                        // sung line in view in less room.
                        // The Lyrics look shows the words already: the pane stays (a tab moves
                        // nothing) and says where they are.
                        Side::Lyrics if self.chosen_look() == "lyrics" => div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(faint("The words are in the player.", cx))
                            .into_any_element(),
                        Side::Lyrics => self
                            .lyrics_view(
                                if height < 420. {
                                    super::lyrics::LyricsKind::Side
                                } else {
                                    super::lyrics::LyricsKind::Big
                                },
                                cx,
                            )
                            .into_any_element(),
                        Side::Stems => div()
                            .child(self.stems_view(current, true, cx))
                            .into_any_element(),
                        _ => self
                            .up_next(height >= 445. && width >= 342., cx)
                            .into_any_element(),
                    }),
            )
            .into_any_element()
    }

    pub(super) fn set_player_immersive_cover(&mut self, checked: bool, cx: &mut Context<Self>) {
        self.settings.immersive_cover = checked;
        self.persist_settings();
        cx.notify();
    }

    pub(super) fn set_cover_style(
        &mut self,
        style: super::cover_light::Style,
        cx: &mut Context<Self>,
    ) {
        if self.cover_style == style {
            return;
        }
        if let Err(error) = self.library.set_json(super::cover_light::KEY, &style) {
            self.fail(error.to_string());
        } else {
            self.cover_style = style;
        }
        cx.notify();
    }

    fn cover_styles(&self, cx: &mut Context<Self>) -> Div {
        use super::cover_light::Style;
        let p = pal(cx);
        let styles = [
            (
                Style::Silk,
                "Silk",
                "silk",
                "Flowing light in the colors of this album",
            ),
            (
                Style::Prism,
                "Prism",
                "prism",
                "Refract the artwork through fluted glass",
            ),
            (
                Style::Glow,
                "Glow",
                "blend",
                "Keep the soft, blurred background",
            ),
        ];
        div()
            .flex()
            .flex_shrink_0()
            .gap(px(3.))
            .p(px(3.))
            .rounded(px(12.))
            .bg(p.ink.opacity(0.05))
            .children(styles.into_iter().map(|(style, name, icon, help)| {
                let selected = style == self.cover_style;
                let ink = if selected { p.accent } else { p.ink_2 };
                div()
                    .id(("cover-light", style as usize))
                    .flex_1()
                    .h(px(29.))
                    .flex()
                    .gap(px(6.))
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .when(selected, |el| el.bg(p.accent_soft))
                    .when(!selected, |el| el.hover(|s| s.bg(p.ink.opacity(0.07))))
                    .child(glyph(icon).size(px(16.)).text_color(ink))
                    .child(name)
                    .tooltip(tip(help))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_cover_style(style, cx)))
            }))
    }

    /// More (the phone's drawing A): the song with its stars; Playlist, Radio, the album, the
    /// artist; the Look row; A-B loop, Speed and pitch, Full screen, the floating player, the
    /// visualizer; then the rare rows.
    pub(super) fn big_more_view(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Open, or still closing (it fades back into its corner).
        let (serial, from_pill, closing) = match (self.big_opts.more, self.big_opts.more_closing) {
            (Some((serial, from_pill)), _) => (serial, from_pill, None),
            (None, Some((at, serial, from_pill)))
                if at.elapsed().as_secs_f32() * 1000. < MORE_MS =>
            {
                window.request_animation_frame();
                (serial, from_pill, Some(at))
            }
            _ => return None,
        };
        let p = pal(cx);
        let track = self.playback.current.as_ref().map(|c| (*c.track).clone());
        let row = |id: &'static str,
                   icon: &'static str,
                   label: String,
                   right: Option<String>,
                   cx: &mut Context<Self>| {
            div()
                .id(id)
                .h(px(34.))
                .px(px(10.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .hover(|s| s.bg(super::glass::hover_fill(&p)))
                .child(glyph(icon).size(px(16.)).text_color(p.ink_2))
                .child(div().flex_1().text_size(px(13.)).child(label))
                .children(right.map(|r| faint(r, cx).text_size(px(12.))))
        };
        let pill = |id: &'static str, icon: &'static str, label: String, _cx: &App| {
            div()
                .id(id)
                .h(px(40.))
                .min_w_0()
                .flex_1()
                .px(px(14.))
                .rounded_full()
                .bg(p.ink.opacity(0.08))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|s| s.bg(p.ink.opacity(0.13)))
                .child(glyph(icon).size(px(17.)).text_color(p.ink))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(label),
                )
        };
        let mut body = div()
            .id("big-more-pane")
            .occlude()
            .w(px(360.))
            .max_h(px(
                (f32::from(window.viewport_size().height) - 120.).max(240.)
            ))
            .overflow_y_scroll()
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(closing.is_none(), |el| {
                el.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.close_big_more();
                    cx.notify();
                }))
            });
        body = big_glass(body, 20., cx);
        // The song, with its stars.
        if let Some(track) = &track {
            let rating = track.rating;
            let id = track.id.clone();
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .rounded(px(10.))
                            .overflow_hidden()
                            .shadow_md()
                            .child(artwork(Some(track), 56., cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(needle_core::video::shown_title(track)),
                            )
                            .child(div().flex().children((1..=5).map(|star| {
                                let id = id.clone();
                                let lit = rating >= star;
                                div()
                                    .id(("big-star", star as usize))
                                    .p(px(2.))
                                    .cursor_pointer()
                                    .child(
                                        glyph(if lit { "star-fill" } else { "star" })
                                            .size(px(17.))
                                            .text_color(if lit { p.accent } else { p.ink_3 }),
                                    )
                                    .tooltip(tip(format!("Rate {star} of 5")))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_rating(
                                            std::slice::from_ref(&id),
                                            if rating == star { 0 } else { star },
                                        );
                                        cx.notify();
                                    }))
                            }))),
                    ),
            );
            // Playlist, Radio, the album, the artist.
            let (album, artist, seed, menu) = (
                self.album_target(track),
                self.artist_target(track),
                track.clone(),
                track.clone(),
            );
            let album_name = track.display_album().to_string();
            let artist_name = track.display_artist().to_string();
            body = body
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            pill("big-more-playlist", "playlist", "Playlist".into(), cx)
                                .tooltip(tip("Add to a playlist"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.close_big_more();
                                    this.open_playing_menu(
                                        menu.clone(),
                                        window.mouse_position(),
                                        cx,
                                    );
                                    if let Some(m) = this.menu.as_mut() {
                                        m.sub = Some("playlists");
                                    }
                                })),
                        )
                        .child(
                            pill("big-more-radio", "radio", "Radio".into(), cx)
                                .tooltip(tip("Start radio"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.close_big_more();
                                    this.start_radio(seed.clone());
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .when(!needle_core::video::is_video(track), |el| {
                            el.child(
                                pill("big-more-album", "albums", album_name.clone(), cx)
                                    .tooltip(tip(format!("Go to the album, {album_name}")))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.close_big_more();
                                        this.big = false;
                                        this.navigate(album.clone(), window, cx);
                                    })),
                            )
                        })
                        .when_some(artist, |el, artist| {
                            el.child(
                                pill("big-more-artist", "artists", artist_name.clone(), cx)
                                    .tooltip(tip(format!("Go to the artist, {artist_name}")))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.close_big_more();
                                        this.big = false;
                                        this.navigate(artist.clone(), window, cx);
                                    })),
                            )
                        }),
                );
        }
        // Use the playing cover to distinguish the sleeve from the full record.
        // Keep Video separate so a video never squeezes the five music choices.
        let look = self.player_look();
        let heading = div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(24.))
            .flex_shrink_0()
            .child(faint("Look", cx).text_size(px(11.5)))
            .child(div().flex_1())
            .when(look == "cover", |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(faint("Immersive cover", cx).text_color(p.ink_2))
                        .child(
                            gpui_component::switch::Switch::new("player-immersive-cover")
                                .small()
                                .checked(self.settings.immersive_cover)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.set_player_immersive_cover(*checked, cx);
                                })),
                        ),
                )
            })
            .when(self.playing_video().is_some(), |el| {
                el.child(
                    div()
                        .id("big-look-video")
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1()
                        .rounded_full()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(if look == "video" { p.accent } else { p.ink_2 })
                        .when(look == "video", |el| el.bg(p.accent.opacity(0.14)))
                        .hover(|s| s.bg(p.ink.opacity(0.10)))
                        .child(glyph("video").size(px(15.)).text_color(if look == "video" {
                            p.accent
                        } else {
                            p.ink_2
                        }))
                        .child("Video")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.choose_player_look("video", cx)),
                        ),
                )
            });
        let choices = [
            ("cover", "Cover", "Show the album cover"),
            (
                "vinyl",
                "Vinyl",
                "Slide a spinning vinyl record out of the cover",
            ),
            ("record", "Record", "Show the turntable"),
            ("lyrics", "Lyrics", "Show lyrics in place of the cover"),
            ("visualizer", "Visualizer", "Show the visualizer"),
        ];
        let looks = div()
            .flex()
            .flex_shrink_0()
            .gap(px(4.))
            .children(choices.into_iter().map(|(id, name, help)| {
                let on = look == id;
                let tone = if on { p.accent_ink } else { p.ink };
                let sleeve = || super::widgets::artwork_rounded(track.as_ref(), 24., 4., cx);
                let disc = |size: f32| {
                    div()
                        .size(px(size))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(0x1a191b))
                        .border_1()
                        .border_color(gpui::white().opacity(0.24))
                        .child(
                            div()
                                .size(px(size * 0.41))
                                .rounded_full()
                                .bg(rgb(0xe2b46c))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().size(px(2.)).rounded_full().bg(rgb(0x161517))),
                        )
                };
                let face = match id {
                    "cover" => sleeve(),
                    "vinyl" => div()
                        .relative()
                        .w(px(40.))
                        .h(px(24.))
                        .child(disc(24.).absolute().right_0())
                        .child(div().absolute().left_0().child(sleeve()))
                        .into_any_element(),
                    "record" => disc(26.).into_any_element(),
                    _ => glyph(if id == "lyrics" { "lyrics" } else { "wave" })
                        .size(px(23.))
                        .text_color(tone)
                        .into_any_element(),
                };
                div()
                    .id(SharedString::from(format!("big-look-{id}")))
                    .flex_1()
                    .min_w_0()
                    .h(px(61.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(if on { p.accent } else { p.ink.opacity(0.10) })
                    .bg(if on { p.accent } else { p.ink.opacity(0.048) })
                    .flex()
                    .flex_col()
                    .gap_1()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(!on, |el| el.hover(|s| s.bg(p.ink.opacity(0.09))))
                    .child(
                        div()
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(face),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(tone)
                            .font_weight(if on {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .whitespace_nowrap()
                            .child(name),
                    )
                    .tooltip(tip(help))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_player_look(id, cx)))
            }));
        body = body.child(heading).child(looks);
        if look == "cover" && self.settings.immersive_cover {
            body = body.child(self.cover_styles(cx));
        }
        // The player's rows.
        // Video quality, while a video's picture shows and it offers more than one (DESIGN
        // part 19): its choices open as the song's menu does its playlists.
        if let Some(value) = self.quality_value()
            && let Some(track) = track.clone()
        {
            body = body.child(
                row(
                    "big-more-quality",
                    "video",
                    "Video quality".into(),
                    Some(value),
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_big_more();
                    this.open_quality_menu(track.clone(), window.mouse_position(), cx);
                })),
            );
        }
        // The pill's tools that are not in it, in Needle's order (what the listener took out
        // of the pill is here, so nothing is lost). One that cannot act now is left out (Video
        // for a song with none, Time the lyrics with nothing playing).
        let pill = self.settings.player_tools();
        for name in needle_core::model::PLAYER_TOOLS
            .into_iter()
            .filter(|t| !pill.contains(t))
        {
            let face = self.tool_face(name);
            if !face.ready {
                continue;
            }
            body = body.child(
                row(more_id(name), face.icon, face.label, face.value, cx).on_click(cx.listener(
                    move |this, _, window, cx| {
                        // The A-B loop steps in place, its state on the row.
                        if name != "loop" {
                            this.close_big_more();
                        }
                        this.run_tool(name, window, cx);
                    },
                )),
            );
        }
        body = body
            .child(
                row(
                    "big-more-full",
                    "fullscreen",
                    "Full screen".into(),
                    Some("F11".into()),
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_big_more();
                    this.set_immersive(true, window, cx);
                })),
            )
            .child(
                row(
                    "big-more-mini",
                    "mini",
                    "Mini player".into(),
                    Some("Ctrl+M".into()),
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_big_more();
                    this.big = false;
                    this.open_mini(window, cx);
                })),
            )
            .child(
                row(
                    "big-more-visualizer",
                    "wave",
                    "Visualizer glow".into(),
                    Some(if self.visualizer { "On" } else { "Off" }.into()),
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.visualizer = !this.visualizer;
                    cx.notify();
                })),
            );
        // The rare rows.
        if let Some(track) = &track {
            body = body.child(div().h(px(1.)).bg(p.ink.opacity(0.12)).my_1());
            if !track.is_streamed() {
                let edit = track.clone();
                body = body.child(
                    row("big-more-tags", "tag", "Edit tags".into(), None, cx).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.close_big_more();
                            this.big = false;
                            this.focused = Some(edit.clone());
                            this.edit_tags(window, cx);
                        }),
                    ),
                );
            }
            if let Some((label, url)) = super::catalogue_ui::track_page(track) {
                body = body.child(
                    row("big-more-open", "external", label, None, cx)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                );
            }
            let menu = track.clone();
            body = body.child(
                row(
                    "big-more-menu",
                    "more",
                    "More for this song".into(),
                    None,
                    cx,
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_big_more();
                    this.open_playing_menu(menu.clone(), window.mouse_position(), cx);
                })),
            );
        }
        // It grows out of its button's corner and goes back into it: from there it moves a
        // little and fades (GPUI does not scale), the same way both ways.
        let toward = if from_pill { 8. } else { -8. };
        let body = match closing {
            Some(at) => {
                let t = 1. - (at.elapsed().as_secs_f32() * 1000. / MORE_MS).min(1.);
                let m = motion::ease_out(t);
                body.opacity(m)
                    .mt(px(toward * (1. - m)))
                    .mr(px(-8. * (1. - m)))
                    .into_any_element()
            }
            None => motion::fade(
                body,
                ("big-more-in", serial),
                MORE_MS as u64,
                cx,
                move |el, f, m| {
                    el.opacity(f)
                        .mt(px(toward * (1. - m)))
                        .mr(px(-8. * (1. - m)))
                },
            ),
        };
        // At its button's corner: below the round button's right edge, or above the pill's.
        let size = window.viewport_size();
        let position = match (
            from_pill,
            self.big_opts.more_top.get(),
            self.big_opts.more_pill.get(),
        ) {
            (false, Some(b), _) => point(b.right(), b.bottom() + px(8.)),
            (true, _, Some(b)) => point(b.right() + px(8.), b.top() - px(8.)),
            (false, None, _) => point(size.width - px(146.), px(48.)),
            (true, _, None) => point(size.width / 2. + px(150.), size.height - px(84.)),
        };
        Some(
            deferred(
                anchored()
                    .anchor(if from_pill {
                        Corner::BottomRight
                    } else {
                        Corner::TopRight
                    })
                    .position(position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// Settings › Appearance › Buttons: the six styles of Play, each a small sketch.
    pub(super) fn play_style_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let chosen = self.big_opts.style().to_string();
        let sketch = |id: &str, active: bool| {
            let dot = |w: f32, h: f32, r: f32| div().w(px(w)).h(px(h)).rounded(px(r));
            let side = || dot(5., 5., 3.).bg(p.ink_3);
            let play = match id {
                "glass" => dot(18., 18., 9.).bg(p.ink.opacity(0.22)),
                "wide" => dot(28., 16., 8.).bg(p.accent),
                "ring" => dot(18., 18., 9.).border(px(1.5)).border_color(p.accent),
                "square" => dot(18., 18., 6.).bg(p.accent),
                "trio" => dot(14., 12., 6.).bg(p.accent),
                _ => dot(18., 18., 9.).bg(p.accent),
            };
            let middle = if id == "trio" {
                div()
                    .px(px(4.))
                    .h(px(18.))
                    .rounded_full()
                    .bg(p.ink.opacity(0.16))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .child(side())
                    .child(play)
                    .child(side())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(side())
                    .child(play)
                    .child(side())
                    .into_any_element()
            };
            div()
                .h(px(26.))
                .flex()
                .items_center()
                .opacity(if active { 1. } else { 0.85 })
                .child(middle)
        };
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .children(PLAY_STYLES.iter().map(|(id, name)| {
                let active = chosen == *id;
                div()
                    .id(SharedString::from(format!("play-style-{id}")))
                    .w(px(72.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if active {
                        p.accent
                    } else {
                        transparent_black()
                    })
                    .when(active, |el| el.bg(p.accent_soft))
                    .hover(|s| s.bg(p.raised))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(sketch(id, active))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(if active { p.ink } else { p.ink_2 })
                            .child(*name),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_play_style(id);
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }
}

/// A small picture of the playing song for the Lyrics look's top: unused today (the column
/// keeps the title under the words).
#[allow(dead_code)]
fn small_cover(path: Option<&str>, seed: &str, cx: &App) -> AnyElement {
    cover(path, seed, 40., cx)
}

#[cfg(test)]
mod tests {
    use super::{badge_fits, kbps_text, main_buttons, trio_of};

    /// The big player's buttons follow the listener's order; Shuffle and Repeat, when the
    /// list has none, sit at the two ends; Trio takes Play and its neighbours in that order.
    #[test]
    fn the_main_buttons_follow_the_order() {
        let out = main_buttons(&["previous", "play", "next", "favorite", "lyrics"]);
        assert_eq!(out, ["shuffle", "previous", "play", "next", "repeat"]);
        let out = main_buttons(&["repeat", "next", "play", "previous", "shuffle"]);
        assert_eq!(out, ["repeat", "next", "play", "previous", "shuffle"]);
        let out = main_buttons(&["play", "sleep"]);
        assert_eq!(out, ["shuffle", "previous", "play", "next", "repeat"]);
        let names = ["shuffle", "previous", "play", "next", "repeat"];
        assert_eq!(trio_of(&names), 1..4);
        let names = ["play", "next", "repeat", "shuffle", "previous"];
        assert_eq!(trio_of(&names), 0..2);
    }

    #[test]
    fn the_bitrate_reads_with_thousands_and_goes_first_when_tight() {
        assert_eq!(kbps_text(1411), "1,411 kbps");
        assert_eq!(kbps_text(256), "256 kbps");
        assert_eq!(kbps_text(12345), "12,345 kbps");
        // "Hi-Res Lossless · 5,644 kbps" fits a wide column, not the narrowest.
        assert!(badge_fits(28, 560.));
        assert!(!badge_fits(28, 260.));
        // The format alone still fits the narrowest column.
        assert!(badge_fits("Hi-Res Lossless".len(), 260.));
    }
}
