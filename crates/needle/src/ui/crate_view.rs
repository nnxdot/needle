//! The record crate: the albums as records in a box. The front one stands up to play; the
//! ones behind lean back, smaller and darker. The wheel, the arrow buttons, the arrow keys, or
//! a click on a record behind flips through them; Enter opens the one in front.
use super::{
    AppView, Page, pal,
    widgets::{cover, display, meta},
};
use gpui::{prelude::*, *};

/// Records shown behind the front one.
const BEHIND: usize = 6;

impl AppView {
    /// The arrow keys flip through the crate and Enter opens the album in front, while the
    /// crate shows. True when the key was used.
    pub(super) fn crate_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page != Page::Albums || !self.albums_crate || self.groups.is_empty() {
            return false;
        }
        let last = self.groups.len() - 1;
        match key {
            "left" => self.crate_index = self.crate_index.min(last).saturating_sub(1),
            "right" => self.crate_index = (self.crate_index + 1).min(last),
            "enter" => {
                let page = self.groups[self.crate_index.min(last)].page.clone();
                self.navigate(page, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn crate_view(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let count = self.groups.len();
        if count == 0 {
            return div().into_any_element();
        }
        let front = self.crate_index.min(count - 1);
        // The front record's size: from the width, and no taller than the free height leaves
        // room for (under the stack, never over it) the name, the artist, the buttons and
        // the count, all above the floating player.
        let free = self.list_measure.crate_high.get() - f32::from(self.foot_room()) - 24.;
        // A short room: closer spacing.
        let tight = free > 0. && free < 560.;
        let gap = if tight { 10. } else { 20. };
        // The name, the artist, the buttons and the count, with the gaps between them.
        let under = 31. + 4. + 16. + 34. + 15. + gap * 3.;
        // The records behind stand out by a step that shrinks with the front one (5% of
        // it), above it by `lift`: the stack is about 1.38 times the front record's side.
        let by_height = if free > 0. {
            (free - under) / (1. + 0.05 * BEHIND as f32 + 0.083)
        } else {
            f32::MAX
        };
        let side = (width * 0.34).clamp(220., 380.).min(by_height).max(72.);
        let step = (side * 0.05).clamp(3., 18.);
        let lift = step * 1.66;
        let group = &self.groups[front];
        let page = group.page.clone();
        // Back to front, so the front record is drawn last.
        let behind: Vec<usize> = (front + 1..(front + 1 + BEHIND).min(count)).rev().collect();
        let stack = div()
            .relative()
            .flex_shrink_0()
            .w(px(side + 40.))
            .h(px(side + step * BEHIND as f32 + lift))
            .children(behind.into_iter().map(|i| {
                let depth = (i - front) as f32;
                let size = side * (1. - 0.06 * depth);
                let g = &self.groups[i];
                div()
                    .id(("crate-behind", i))
                    .absolute()
                    .left(px(20. + (side - size) / 2.))
                    .top(px(lift + step * (BEHIND as f32 - depth)))
                    .rounded(px(6.))
                    .shadow_lg()
                    .cursor_pointer()
                    .child(cover(g.artwork.as_deref(), &g.seed, size, cx))
                    // Darker the further back it is.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(6.))
                            .bg(gpui::black().opacity(0.12 + 0.1 * depth)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.crate_index = i;
                        cx.notify();
                    }))
            }))
            .child(
                div()
                    .id("crate-front")
                    .absolute()
                    .left(px(20.))
                    .top(px(step * BEHIND as f32 + lift))
                    .rounded(px(8.))
                    .shadow(vec![BoxShadow {
                        color: gpui::black().opacity(0.55),
                        offset: point(px(0.), px(22.)),
                        blur_radius: px(50.),
                        spread_radius: px(-6.),
                    }])
                    .cursor_pointer()
                    .child(cover(group.artwork.as_deref(), &group.seed, side, cx))
                    .on_click({
                        let page = page.clone();
                        cx.listener(move |this, _, window, cx| {
                            this.navigate(page.clone(), window, cx)
                        })
                    }),
            );
        // The room under the page's header, not the page's whole height: with the header
        // above it, a full-height crate was pushed down under the floating player.
        div()
            .id("crate")
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(gap))
            .pb(self.foot_room())
            // The wheel flips through the records.
            .on_scroll_wheel(cx.listener(move |this, event: &ScrollWheelEvent, _, cx| {
                let delta = match event.delta {
                    ScrollDelta::Lines(lines) => lines.y,
                    ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 60.,
                };
                this.crate_scroll += delta;
                while this.crate_scroll >= 1. {
                    this.crate_scroll -= 1.;
                    this.crate_index = this.crate_index.saturating_sub(1);
                }
                while this.crate_scroll <= -1. {
                    this.crate_scroll += 1.;
                    this.crate_index = (this.crate_index + 1).min(count - 1);
                }
                cx.notify();
            }))
            // Its free height, for the record's size (drawn again when it changed).
            .child({
                let cell = self.list_measure.crate_high.clone();
                canvas(
                    move |bounds, window, _| {
                        let high = f32::from(bounds.size.height);
                        if (cell.get() - high).abs() > 0.5 {
                            cell.set(high);
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            })
            .relative()
            .overflow_hidden()
            .child(stack)
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(
                        display(group.title.clone(), 26.)
                            .max_w(px(side + 120.))
                            .truncate(),
                    )
                    .child(meta(group.subtitle.clone(), cx)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        self.round_pill(
                            "crate-back",
                            "chevron-left",
                            "The record in front of it",
                            false,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.crate_index = this.crate_index.saturating_sub(1);
                            cx.notify();
                        })),
                    )
                    .child(
                        self.pill("crate-play", "play", "Play", true, true, cx)
                            .on_click(cx.listener(move |this, _, _, _| {
                                let reason = match &page {
                                    super::Page::Album { album, .. } => {
                                        format!("From the album {album}")
                                    }
                                    _ => "From your library".into(),
                                };
                                this.play_rule(page.base(), reason);
                            })),
                    )
                    .child(
                        self.round_pill(
                            "crate-next",
                            "chevron-right",
                            "The record behind it",
                            false,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.crate_index = (this.crate_index + 1).min(count - 1);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.5))
                    .text_color(p.ink_3)
                    .child(format!("{} of {}", front + 1, count)),
            )
            .into_any_element()
    }
}
