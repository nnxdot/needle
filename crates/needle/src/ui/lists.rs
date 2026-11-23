//! The list pages in glass (lists-glass.html, the owner's "1"): Songs, an album, a playlist,
//! the artists' and albums' grids and the rest share these parts. The track list is one card
//! of glass; the rows, the header and the pills inside it are flat fills (no glass on glass).
//! Over the page: Play filled in the accent, the other pills and round buttons in Needle's
//! glass (the big player's), and a choice capsule whose chosen part slides.
use super::{AppView, big_card::big_glass, motion, pal, widgets::glyph};
use gpui::{prelude::*, *};
use needle_core::model::Track;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// The pills' height (and the round buttons' size beside them).
pub const PILL: f32 = 34.;
/// The card's corners and its padding; a row's corners inside it.
pub const CARD_RADIUS: f32 = 18.;
pub const CARD_PAD: f32 = 6.;
pub const ROW_RADIUS: f32 = 12.;
/// A row's own side padding inside the card.
pub const ROW_PAD: f32 = 10.;
/// A row's cover in the list.
pub const ROW_COVER: f32 = 42.;

/// The capsules' state: for each capsule, the part last chosen, the part it slides from and a
/// serial for each change; and where each part was last drawn (`usize::MAX`: the holder).
#[derive(Default)]
pub struct Capsules {
    slide: RefCell<HashMap<&'static str, (usize, usize, usize)>>,
    spots: Spots,
}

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
            .child(glyph(icon).size(px(13.)).text_color(ink))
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
        // Where the parts were drawn, from the holder's left edge.
        let place = {
            let spots = spots.borrow();
            let holder = spots.get(&(id, usize::MAX)).copied();
            move |index: usize| {
                let (holder, spot) = (holder?, spots.get(&(id, index))?);
                Some((
                    f32::from(spot.origin.x - holder.origin.x),
                    f32::from(spot.size.width),
                ))
            }
        };
        let slider = match (place(from), place(selected)) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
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
        let pill = slider.map(|((x0, w0), (x1, w1))| {
            motion::animate(
                div()
                    .absolute()
                    .top(px(3.))
                    .h(px(PILL - 8.))
                    .rounded_full()
                    .bg(p.accent),
                (SharedString::from(format!("capsule-{id}")), serial),
                200,
                cx,
                move |el, t| el.left(px(x0 + (x1 - x0) * t)).w(px(w0 + (w1 - w0) * t)),
            )
        });
        big_glass(div(), PILL / 2., cx)
            .relative()
            .flex_shrink_0()
            .h(px(PILL))
            .p(px(3.))
            .flex()
            .gap(px(2.))
            .child(probe(usize::MAX))
            .children(pill)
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
                    // Before the parts were measured: the chosen part's own fill.
                    .when(on && slider.is_none(), |el| el.bg(p.accent))
                    .text_color(if on { p.accent_ink } else { p.ink_2 })
                    .when(!on, |el| el.hover(|s| s.text_color(p.ink)))
                    .child(probe(index))
                    .child(*label)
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
