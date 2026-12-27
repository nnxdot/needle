//! The list pages in glass (lists-glass.html, the owner's "1"): Songs, an album, a playlist,
//! the artists' and albums' grids and the rest share these parts. The track list is one card
//! of glass; the rows, the header and the pills inside it are flat fills (no glass on glass).
//! Over the page: Play filled in the accent, the other pills and round buttons in Needle's
//! glass (the big player's), and a choice capsule whose chosen part slides.
use super::{AppView, Page, big_card::big_glass, motion, pal, widgets::glyph};
use gpui::{prelude::*, *};
use needle_core::model::Track;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The pills' height (and the round buttons' size beside them).
pub const PILL: f32 = 34.;
/// The card's corners and its padding; a row's corners inside it.
pub const CARD_RADIUS: f32 = 18.;
pub const CARD_PAD: f32 = 4.;
/// The card's inset from the page's sides (the page title's).
pub const CARD_INSET: f32 = 24.;
pub const ROW_RADIUS: f32 = 12.;
/// A row's own side padding inside the card.
pub const ROW_PAD: f32 = 8.;
/// A row's cover in the list.
pub const ROW_COVER: f32 = 42.;

/// The capsules' state: for each capsule, the part last chosen, the part it slides from and a
/// serial for each change; and where each part was last drawn (`usize::MAX`: the holder).
#[derive(Default)]
pub struct Capsules {
    slide: RefCell<HashMap<&'static str, (usize, usize, usize)>>,
    spots: Spots,
}

/// What the list pages measured when last drawn: the track list's and the grid's sizes on
/// screen (for the room under the floating player, and the columns), the row's width when the
/// columns do not fit (the rows then scroll sideways inside the card), and which columns have
/// no value in any row of the page.
#[derive(Default)]
pub struct Measure {
    pub list: Rc<std::cell::Cell<(f32, f32)>>,
    /// The title's least width in the rows: its need (the rows scroll sideways before the
    /// title is cut).
    pub title_min: std::cell::Cell<f32>,
    /// The track list's whole area (its card and the shelf under it), as last drawn.
    pub area: Rc<std::cell::Cell<f32>>,
    /// An album page's "More by": the artist, and their albums in the library.
    pub more_by: RefCell<Option<(String, Vec<needle_core::browse::AlbumSummary>)>>,
    /// The crate's free height, as last drawn.
    pub crate_high: Rc<std::cell::Cell<f32>>,
    pub wide: std::cell::Cell<Option<f32>>,
    pub empty: RefCell<Option<EmptyColumns>>,
}

/// For each column that has a value in some row of the page, the room its longest value
/// needs; and the list that was worked out for. A column not in it has no value anywhere.
pub type EmptyColumns = ((usize, usize, usize), HashMap<String, f32>);

/// Where each part of each capsule was last drawn.
type Spots = Rc<RefCell<HashMap<(&'static str, usize), Bounds<Pixels>>>>;

/// The quality badge's words, from the core's level (`Track::quality_level`): "Hi-Res
/// Lossless" ("Hi-Res" in a narrow place), "Lossless", else the format's name as today.
pub fn badge_text(track: &Track, narrow: bool) -> String {
    match track.quality_level() {
        "hi-res-lossless" if narrow => "Hi-Res".into(),
        "hi-res-lossless" => "Hi-Res Lossless".into(),
        "lossless" => "Lossless".into(),
        _ => track.format.to_uppercase(),
    }
}

/// The quality badge: a small outlined pill with helper B's mark and words
/// (`badge::content`), the exact format on hover. The ONE place the list pages draw it.
pub fn quality_badge(
    id: impl Into<ElementId>,
    track: &Track,
    narrow: bool,
    cx: &App,
) -> Option<Stateful<Div>> {
    let level = super::badge::level(track)?;
    let p = pal(cx);
    let exact: SharedString = super::widgets::quality(track).into();
    Some(
        div()
            .id(id)
            .flex_shrink_0()
            .h(px(20.))
            .px(px(8.))
            .rounded_full()
            .border_1()
            .border_color(p.ink.opacity(if p.dark { 0.2 } else { 0.18 }))
            .flex()
            .items_center()
            .text_size(px(10.5))
            .font_weight(FontWeight::BOLD)
            .text_color(p.ink_2)
            .whitespace_nowrap()
            .map(|el| {
                if narrow {
                    el.child(badge_text(track, narrow))
                } else {
                    el.child(super::badge::content(&level, 10.5, p.ink_2))
                }
            })
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(exact.clone()).build(window, cx)
            }),
    )
}

/// Digits of one width (times, counts), so a column of them lines up.
pub fn even_digits<E: Styled>(mut el: E) -> E {
    el.text_style()
        .get_or_insert_with(Default::default)
        .font_features = Some(FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])));
    el
}

/// The track list's card: the one glass of the list (a faint fill and a faint outline), its
/// rows flat inside it.
pub fn list_card(cx: &App) -> Div {
    let p = pal(cx);
    let (fill, line) = if p.dark {
        (gpui::hsla(0., 0., 1., 0.045), gpui::hsla(0., 0., 1., 0.075))
    } else {
        (gpui::hsla(0., 0., 1., 0.62), gpui::hsla(0., 0., 0., 0.07))
    };
    div()
        .rounded(px(CARD_RADIUS))
        .p(px(CARD_PAD))
        .bg(fill)
        .border_1()
        .border_color(line)
}

/// A row's fills: selected (a clear accent tint), playing (a faint one), both.
pub fn row_fill(p: &super::theme::Palette, selected: bool, playing: bool) -> Option<Hsla> {
    match (selected, playing) {
        (true, _) => Some(p.accent.opacity(if p.dark { 0.24 } else { 0.2 })),
        (false, true) => Some(p.accent.opacity(if p.dark { 0.09 } else { 0.08 })),
        _ => None,
    }
}

/// A tooltip for an icon-only button.
fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

impl AppView {
    /// One of the page's pills: Play filled in the accent, the others Needle's glass. Greyed
    /// and still when `enabled` is false (the caller adds the click only when it is on).
    pub(super) fn pill(
        &self,
        id: impl Into<ElementId>,
        icon: &str,
        label: impl Into<SharedString>,
        accent: bool,
        enabled: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let ink = if accent { p.accent_ink } else { p.ink };
        let base = div()
            .id(id)
            .h(px(PILL))
            .flex_shrink_0()
            .px(px(15.))
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .text_color(ink)
            .when(!icon.is_empty(), |el| {
                el.child(glyph(icon).size(px(13.)).text_color(ink))
            })
            .child(label.into());
        let base = if accent {
            base.rounded_full().bg(p.accent)
        } else {
            big_glass(base, PILL / 2., cx)
        };
        if enabled {
            base.cursor_pointer()
                .hover(|s| s.opacity(0.88))
                .active(|s| s.opacity(0.74))
        } else {
            base.opacity(0.45)
        }
    }

    /// A round button of Needle's glass beside the pills, with a tooltip.
    pub(super) fn round_pill(
        &self,
        id: impl Into<ElementId>,
        icon: &str,
        label: impl Into<SharedString>,
        lit: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        big_glass(div(), PILL / 2., cx)
            .id(id)
            .size(px(PILL))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.opacity(0.86))
            .active(|s| super::glass::press_round(s, PILL))
            .child(
                glyph(icon)
                    .size(px(15.))
                    .text_color(if lit { p.accent } else { p.ink }),
            )
            .tooltip(tip(super::widgets::keys(&label.into())))
    }

    /// A toggle pill: Needle's glass, a small accent dot and the accent's words when on.
    pub(super) fn toggle_pill(
        &self,
        id: &'static str,
        label: &'static str,
        on: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        big_glass(div(), PILL / 2., cx)
            .id(id)
            .h(px(PILL))
            .flex_shrink_0()
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .cursor_pointer()
            .text_color(if on { p.ink } else { p.ink_2 })
            .hover(|s| s.opacity(0.88))
            .active(|s| s.opacity(0.74))
            .when(on, |el| {
                el.child(div().size(px(7.)).rounded_full().bg(p.accent))
            })
            .child(label)
    }

    /// A choice capsule of Needle's glass: the chosen part a filled pill in the accent that
    /// slides to the part chosen next (0.2 s; at once with Reduce motion).
    pub(super) fn choice_capsule(
        &self,
        id: &'static str,
        options: &[&'static str],
        selected: usize,
        cx: &App,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Div {
        let p = pal(cx);
        let on_select = Rc::new(on_select);
        let (from, serial) = {
            let mut slide = self.capsules.slide.borrow_mut();
            let entry = slide.entry(id).or_insert((selected, selected, 0));
            if entry.0 != selected {
                *entry = (selected, entry.0, entry.2 + 1);
            }
            (entry.1, entry.2)
        };
        let spots = self.capsules.spots.clone();
        // The pill is drawn in the chosen part itself (so it is always exactly under its word);
        // while it slides it starts where the part chosen before was, by the two parts' places.
        let shift = {
            let spots = spots.borrow();
            match (spots.get(&(id, from)), spots.get(&(id, selected))) {
                (Some(a), Some(b)) if from != selected => Some((
                    f32::from(a.origin.x - b.origin.x),
                    f32::from(a.size.width - b.size.width),
                )),
                _ => None,
            }
        };
        let probe = |key: usize| {
            let spots = spots.clone();
            canvas(
                move |bounds, _, _| {
                    spots.borrow_mut().insert((id, key), bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        let pill = |width: Option<f32>| {
            let pill = div()
                .absolute()
                .top_0()
                .bottom_0()
                .rounded_full()
                .bg(p.accent);
            match (shift, width) {
                (Some((dx, dw)), Some(w)) => motion::animate(
                    pill,
                    (SharedString::from(format!("capsule-{id}")), serial),
                    200,
                    cx,
                    move |el, t| {
                        el.left(px(dx * (1. - t)))
                            .w(px((w + dw * (1. - t)).max(0.)))
                    },
                ),
                _ => pill.left_0().right_0().into_any_element(),
            }
        };
        let width_of = |index: usize| {
            spots
                .borrow()
                .get(&(id, index))
                .map(|b| f32::from(b.size.width))
        };
        big_glass(div(), PILL / 2., cx)
            .relative()
            .flex_shrink_0()
            .h(px(PILL))
            .p(px(3.))
            .flex()
            .gap(px(2.))
            .children(options.iter().enumerate().map(|(index, label)| {
                let on = index == selected;
                let on_select = on_select.clone();
                div()
                    .id((id, index))
                    .relative()
                    .h(px(PILL - 8.))
                    .px(px(12.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(if on { p.accent_ink } else { p.ink_2 })
                    .when(!on, |el| el.hover(|s| s.text_color(p.ink)))
                    .child(probe(index))
                    .when(on, |el| el.child(pill(width_of(index))))
                    // Over the pill.
                    .child(div().relative().child(*label))
                    .on_click(move |_, window, cx| on_select(index, window, cx))
            }))
    }

    /// The round Columns button: the columns menu (the list header's right click).
    pub(super) fn columns_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        self.round_pill("list-columns", "columns", "Columns", false, cx)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                // Below the button, clear of its tooltip.
                let position = window.mouse_position() + point(px(-200.), px(22.));
                this.open_header_menu(position, cx)
            }))
    }
}

/// Whether an artist's name reads as several joined ("A, B & C"), only to decide whether its
/// menu offers "Split into separate artists". A stand-in for the core's `parts_of` (not
/// public yet): the split itself is always the core's.
pub fn looks_joined(name: &str) -> bool {
    [", ", " & ", " and ", " x ", " X ", " + "]
        .iter()
        .any(|join| name.contains(join))
}

impl AppView {
    /// A song's artists as links, each name its own (the core's names for the credit,
    /// `artists::names_of`); the separators plain text. One artist: one link, as before
    /// (`artist_target`). A name with a source's id opens the source's artist page for a song
    /// from a source; else the library's artist page by its name.
    pub(super) fn artist_links(
        &self,
        id: &'static str,
        track: &Track,
        shown: String,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> Div {
        let names = needle_core::artists::names_of(track);
        let link = |key: usize, text: String, page: Option<Page>, cx: &mut Context<Self>| {
            div()
                .id((id, key))
                .min_w_0()
                .truncate()
                .text_color(color)
                .child(text)
                .when_some(page, |el, page| {
                    el.cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(page.clone(), window, cx)
                        }))
                })
        };
        if names.len() <= 1 {
            return div()
                .min_w_0()
                .flex()
                .child(link(0, shown, self.artist_target(track), cx));
        }
        let outside = self.artist_target(track);
        let last = names.len() - 1;
        div()
            .min_w_0()
            .flex()
            .overflow_hidden()
            .children(names.into_iter().enumerate().map(|(i, name)| {
                let source_id = track
                    .artists
                    .iter()
                    .find(|a| a.name == name)
                    .map(|a| a.id.clone())
                    .filter(|id| !id.is_empty());
                let page = match (&outside, source_id) {
                    _ if super::artist::placeholder(&name) => None,
                    (
                        Some(Page::Catalogue {
                            source,
                            kind: super::catalogue_ui::CatKind::Artist,
                            ..
                        }),
                        Some(artist),
                    ) => Some(Page::Catalogue {
                        source: source.clone(),
                        kind: super::catalogue_ui::CatKind::Artist,
                        id: artist,
                        title: name.clone(),
                    }),
                    _ => Some(Page::Artist(name.clone())),
                };
                let el = link(i, name, page, cx);
                let el = if i < last { el.flex_shrink_0() } else { el };
                div()
                    .min_w_0()
                    .flex()
                    .when(i < last, |d| d.flex_shrink_0())
                    .child(el)
                    .when(i < last, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_color(color)
                                .opacity(0.8)
                                .child(", "),
                        )
                    })
            }))
    }

    /// The joined credit a library artist came from (a part of "A, B & C"), as the last
    /// artist list split it: from their songs' credits.
    pub(super) fn joined_credit_of(&self, name: &str) -> Option<String> {
        let tracks = self
            .library
            .search(&format!("artist contains {}", super::quote(name)))
            .ok()?;
        tracks.iter().take(200).find_map(|t| {
            needle_core::artists::credits(&t.artist)
                .into_iter()
                .find(|credit| {
                    if credit.eq_ignore_ascii_case(name) {
                        return false;
                    }
                    let probe = Track {
                        artist: credit.clone(),
                        ..Default::default()
                    };
                    needle_core::artists::names_of(&probe)
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(name))
                })
        })
    }
}

/// The fill and line of Needle's own fields and menu fields (flat, for use on glass).
fn field_colors(p: &super::theme::Palette) -> (Hsla, Hsla) {
    if p.dark {
        (gpui::hsla(0., 0., 1., 0.06), gpui::hsla(0., 0., 1., 0.09))
    } else {
        (gpui::hsla(0., 0., 0., 0.04), gpui::hsla(0., 0., 0., 0.09))
    }
}

/// A text field in Needle's look: a soft rounded fill with a faint line, the accent's line
/// while it is typed in.
pub fn text_field(
    state: &Entity<gpui_component::input::InputState>,
    height: f32,
    window: &Window,
    cx: &App,
) -> Div {
    let p = pal(cx);
    let (fill, line) = field_colors(&p);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    div()
        .h(px(height))
        .px(px(12.))
        .rounded(px(10.))
        .bg(fill)
        .border_1()
        .border_color(if focused { p.accent.opacity(0.6) } else { line })
        .flex()
        .items_center()
        .child(gpui_component::input::Input::new(state).appearance(false))
}

/// A quiet pill: a flat soft fill (for use on glass), its icon and words.
pub fn quiet_pill(
    id: impl Into<ElementId>,
    icon: &str,
    label: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let p = pal(cx);
    let (fill, _) = field_colors(&p);
    div()
        .id(id)
        .h(px(30.))
        .flex_shrink_0()
        .px(px(12.))
        .rounded_full()
        .bg(fill)
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(p.ink_2)
        .cursor_pointer()
        .hover(|s| s.bg(super::glass::hover_fill(&p)).text_color(p.ink))
        .active(|s| s.opacity(0.8))
        .when(!icon.is_empty(), |el| {
            el.child(glyph(icon).size(px(13.)).text_color(p.ink_2))
        })
        .child(label.into())
}

/// A menu field in Needle's look: the chosen value and a small chevron; a click opens
/// Needle's own menu of the choices (`open_pick`).
pub fn menu_field(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    height: f32,
    cx: &App,
) -> Stateful<Div> {
    let p = pal(cx);
    let (fill, line) = field_colors(&p);
    div()
        .id(id)
        .h(px(height))
        .w_full()
        .px(px(12.))
        .rounded(px(10.))
        .bg(fill)
        .border_1()
        .border_color(line)
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(13.))
        .text_color(p.ink)
        .cursor_pointer()
        .hover(|s| s.bg(super::glass::hover_fill(&p)))
        .child(div().flex_1().min_w_0().truncate().child(value.into()))
        .child(glyph("chevron-down").size(px(13.)).text_color(p.ink_3))
}

/// Needle's menu of a menu field's choices.
pub struct PickMenu {
    pub position: Point<Pixels>,
    pub serial: usize,
    pub items: Vec<&'static str>,
    pub chosen: usize,
    pub then: PickThen,
}

/// What a menu field does with the choice made.
pub type PickThen = Rc<dyn Fn(&mut AppView, usize, &mut Window, &mut Context<AppView>)>;

impl AppView {
    /// Open a menu field's choices under the pointer; `then` takes the one chosen.
    pub(super) fn open_pick(
        &mut self,
        position: Point<Pixels>,
        items: Vec<&'static str>,
        chosen: usize,
        then: impl Fn(&mut AppView, usize, &mut Window, &mut Context<AppView>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.menu_serial += 1;
        self.pick_menu = Some(PickMenu {
            position,
            serial: self.menu_serial,
            items,
            chosen,
            then: Rc::new(then),
        });
        cx.notify();
    }

    pub(super) fn pick_menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        use super::menus::Entry;
        let menu = self.pick_menu.as_ref()?;
        let entries: Vec<Entry> = menu
            .items
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let then = menu.then.clone();
                Entry::item(
                    if i == menu.chosen { "check" } else { "blank" },
                    *label,
                    None,
                    move |this, window, cx| {
                        this.pick_menu = None;
                        then(this, i, window, cx);
                        cx.notify();
                    },
                )
            })
            .collect();
        let rows = Self::menu_rows(&entries, None, cx);
        let body = div()
            .id("pick-menu")
            .occlude()
            .min_w(px(200.))
            .max_h(px(360.))
            .overflow_y_scroll()
            .p_1()
            .map(|el| {
                use gpui_component::ActiveTheme as _;
                let fill = cx.theme().popover;
                super::glass::pane(el, 9., 14., fill, cx)
            })
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.pick_menu = None;
                cx.notify();
            }))
            .children(rows);
        let body = motion::fade(body, ("pick-menu-in", menu.serial), 140, cx, |el, f, m| {
            el.opacity(f).mt(px(6. * (1. - m)))
        });
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(3),
        )
    }
}
