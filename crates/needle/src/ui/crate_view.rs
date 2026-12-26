//! A horizontal row of sleeves with the selected record at full size.
use super::{
    AppView, Page, pal,
    widgets::{cover, display, meta},
};
use gpui::{prelude::*, *};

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
        let by_height = if free > 0. { free - under } else { f32::MAX };
        let side = (width * 0.39).clamp(146., 426.).min(by_height).max(72.);
        let group = &self.groups[front];
        let page = group.page.clone();
        // Draw only the nearest two on each side. The nearest is painted last so
        // its visible area and hit target agree, even in a narrow split view.
        let stack = div()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px(side))
            .children([-2isize, 2, -1, 1, 0].into_iter().filter_map(|delta| {
                let i = front.checked_add_signed(delta)?;
                let album = self.groups.get(i)?;
                let depth = delta.unsigned_abs() as f32;
                let size = side * (1. - 0.16 * depth);
                let x = (width - size) * 0.5
                    + delta.signum() as f32
                        * side
                        * match delta.unsigned_abs() {
                            0 => 0.,
                            1 => 0.645,
                            _ => 1.025,
                        };
                let page = album.page.clone();
                Some(
                    div()
                        .id(("crate-sleeve", i))
                        .absolute()
                        .top(px((side - size) * 0.5))
                        .left(px(x))
                        .size(px(size))
                        .rounded(px(10.))
                        .shadow(vec![BoxShadow {
                            color: gpui::black().opacity(0.42),
                            offset: point(px(0.), px(12.)),
                            blur_radius: px(32.),
                            spread_radius: px(-4.),
                        }])
                        .cursor_pointer()
                        .overflow_hidden()
                        .child(cover(album.artwork.as_deref(), &album.seed, size, cx))
                        .when(i != front, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .bg(gpui::black().opacity(0.19 * depth))
                                    .hover(|s| s.bg(gpui::black().opacity(0.05))),
                            )
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if i == front {
                                this.navigate(page.clone(), window, cx);
                            } else {
                                this.crate_index = i;
                                cx.notify();
                            }
                        })),
                )
            }));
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
