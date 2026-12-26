//! Desktop-only presentation preferences. Never update a server playlist to pin it locally.
use super::{
    AppView, Page,
    widgets::{display, glyph},
};
use gpui::{prelude::*, *};

impl AppView {
    pub(super) fn toggle_home_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut pins = self.home_pins.clone();
        pins.retain(|key| self.playlists.iter().any(|p| p.id == *key));
        if pins.iter().any(|k| k == id) {
            pins.retain(|k| k != id);
        } else if pins.len() >= 5 {
            self.notify("Unpin a playlist first. Home has room for five.");
            cx.notify();
            return;
        } else {
            pins.insert(0, id.to_owned());
        }
        if self.library.set_json("desktop.home_pins", &pins).is_ok() {
            self.home_pins = pins;
            self.home_slot = 0;
        } else {
            self.notify("Couldn't save your Home pins.");
        }
        cx.notify();
    }

    pub(super) fn home_feature(&self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.featured_home || width < 425. {
            return None;
        }
        let pins: Vec<_> = self
            .home_pins
            .iter()
            .filter_map(|key| self.playlists.iter().find(|p| p.id == *key))
            .take(5)
            .collect();
        let index = self.home_slot.min(pins.len().saturating_sub(1));
        let (title, description, page, art, kind) = if let Some(list) = pins.get(index) {
            let art = list
                .cover
                .as_deref()
                .or_else(|| self.playlist_art.get(&list.id)?.first().map(String::as_str));
            let note = match list.track_ids.len() {
                0 => "Open playlist".to_string(),
                1 => "1 song".to_string(),
                n => format!("{} songs", super::widgets::count(n)),
            };
            (
                list.name.clone(),
                note,
                Page::Playlist(list.id.clone()),
                art,
                "PINNED PLAYLIST",
            )
        } else {
            let home = self.home.as_ref()?;
            let a = home.recent.first().or_else(|| home.added.first())?;
            let page = Page::Album {
                album: a.album.clone(),
                artist: a.artist.clone(),
                query: a.query.clone(),
            };
            let label = if home.recent.is_empty() {
                "RECENTLY ADDED"
            } else {
                "LAST PLAYED ALBUM"
            };
            (
                if a.album.is_empty() {
                    "Unknown album".to_string()
                } else {
                    a.album.clone()
                },
                a.artist.clone(),
                page,
                a.artwork.as_deref(),
                label,
            )
        };
        let hero_height = (width * 0.275).clamp(218., 318.);
        let font = (width * 0.062)
            .clamp(32., 76.)
            .min((width * 1.28 / title.chars().count().max(1) as f32).max(32.));
        // A single high-resolution request per cover, even while the window is resized.
        // Start warming the other pins on the thumbnail worker, never on the UI thread.
        let image = art.and_then(|path| super::thumbs::for_size(path, 1080.));
        if image.is_some() {
            for list in &pins {
                if let Some(path) = list
                    .cover
                    .as_ref()
                    .or_else(|| self.playlist_art.get(&list.id)?.first())
                {
                    let _ = super::thumbs::for_size(path, 1080.);
                }
            }
        }
        let white = gpui::white();
        let cocoa: Hsla = rgb(0x231913).into();
        let gold: Hsla = rgb(0xe2b46c).into();
        let open = page.clone();
        let button =
            |label: &'static str, icon: &'static str, primary: bool, cx: &mut Context<Self>| {
                let action = page.clone();
                let title = title.clone();
                div()
                    .id(label)
                    .rounded_full()
                    .h(px(39.))
                    .px_5()
                    .flex()
                    .gap_2()
                    .items_center()
                    .border_1()
                    .border_color(white.opacity(0.18))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .bg(if primary { gold } else { white.opacity(0.12) })
                    .text_color(if primary { cocoa } else { white })
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(if primary {
                            rgb(0xf2c988).into()
                        } else {
                            white.opacity(0.24)
                        })
                    })
                    .child(glyph(icon).size(px(16.)).text_color(if primary {
                        cocoa
                    } else {
                        white
                    }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        match &action {
                            Page::Playlist(id) => {
                                if let Some(list) =
                                    this.playlists.iter().find(|p| p.id == *id).cloned()
                                {
                                    this.play_playlist(list, !primary, false);
                                }
                            }
                            _ if primary => {
                                this.play_rule(action.base(), format!("From the album {title}"))
                            }
                            _ => this.navigate(action.clone(), window, cx),
                        }
                        cx.notify();
                    }))
            };
        let list_id = pins.get(index).map(|list| list.id.clone());
        let more = list_id.map(|id| {
            div()
                .id("home-options")
                .cursor_pointer()
                .size(px(39.))
                .rounded_full()
                .border_1()
                .border_color(white.opacity(0.22))
                .flex()
                .items_center()
                .justify_center()
                .bg(white.opacity(0.12))
                .hover(|s| s.bg(white.opacity(0.24)))
                .child(glyph("more").text_color(white))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.open_playlist_menu(id.clone(), e.position, cx);
                    }),
                )
        });
        let actions = div()
            .flex()
            .gap_2()
            .items_center()
            .child(button("Play", "play", true, cx))
            .child(if pins.is_empty() {
                button("Open album", "albums", false, cx)
            } else {
                button("Shuffle", "shuffle", false, cx)
            })
            .children(more);
        Some(
            div()
                .relative()
                .w_full()
                .h(px(hero_height))
                .flex_shrink_0()
                .overflow_hidden()
                .text_color(white)
                .bg(rgb(0x805139))
                .children(image.map(|file| {
                    img(file)
                        .absolute()
                        .right_0()
                        .top_0()
                        .h_full()
                        .w(relative(0.84))
                        .object_fit(ObjectFit::Cover)
                }))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(cocoa, 0.165),
                    linear_color_stop(cocoa.opacity(0.04), 0.96),
                )))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(cocoa.opacity(0.01), 0.36),
                    linear_color_stop(cocoa.opacity(0.60), 1.),
                )))
                .child(
                    div()
                        .relative()
                        .h_full()
                        .px_8()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(11.))
                                .text_color(rgb(0xffda9a))
                                .font_weight(FontWeight::BOLD)
                                .child(
                                    glyph(if pins.is_empty() {
                                        "albums"
                                    } else {
                                        "pin-fill"
                                    })
                                    .size(px(15.))
                                    .text_color(rgb(0xffda9a)),
                                )
                                .child(kind),
                        )
                        .child(
                            div()
                                .id("featured-title")
                                .max_w(relative(0.86))
                                .cursor_pointer()
                                .child(display(title, font).truncate())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.navigate(open.clone(), window, cx)
                                })),
                        )
                        .child(
                            div()
                                .max_w(relative(0.72))
                                .truncate()
                                .text_size(px(14.))
                                .text_color(white.opacity(0.86))
                                .child(description),
                        )
                        .child(div().mt_3().child(actions)),
                )
                .when(pins.len() > 1, |el| {
                    el.child(
                        div()
                            .absolute()
                            .right_5()
                            .bottom_4()
                            .flex()
                            .rounded_full()
                            .bg(gpui::black().opacity(0.34))
                            .px_2()
                            .children((0..pins.len()).map(|i| {
                                div()
                                    .id(("home-page", i))
                                    .cursor_pointer()
                                    .h(px(28.))
                                    .px_1()
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .h(px(4.))
                                            .w(px(if index == i { 22. } else { 12. }))
                                            .rounded_full()
                                            .bg(if index == i {
                                                gold
                                            } else {
                                                white.opacity(0.58)
                                            }),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.home_slot = i;
                                        cx.notify();
                                    }))
                            })),
                    )
                })
                .into_any_element(),
        )
    }
}

/// The cover is still the native player element, including moving covers and fades.
/// Rotate only the highlight and label. The playback clock owns the angle.
pub(super) fn vinyl_sleeve(
    cover: AnyElement,
    side: f32,
    angle: f32,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let d = side * 0.964;
    let white = gpui::white();
    let grooves = (0..22).map(|i| {
        let inset = d * (0.022 + i as f32 * 0.014);
        div()
            .absolute()
            .left(px(inset))
            .top(px(inset))
            .size(px(d - inset * 2.))
            .rounded_full()
            .border_1()
            .border_color(white.opacity(if i % 6 == 0 { 0.15 } else { 0.058 }))
    });
    let sheen = |a: f32| {
        div()
            .absolute()
            .inset_0()
            .rounded_full()
            .bg(linear_gradient(
                a,
                linear_color_stop(white.opacity(0.), 0.46),
                linear_color_stop(white.opacity(0.135), 1.),
            ))
    };
    let label = div()
        .rounded_full()
        .size(px(d * 0.30))
        .bg(rgb(0xe2b46c))
        .border_2()
        .border_color(rgb(0xc99551))
        .flex()
        .items_center()
        .justify_center()
        .child(
            glyph("logo")
                .size(px(d * 0.18))
                .text_color(rgb(0x211b19))
                .with_transformation(Transformation::rotate(radians(angle.to_radians()))),
        );
    let disc = div()
        .absolute()
        .top(px((side - d) * 0.5))
        .size(px(d))
        .rounded_full()
        .bg(rgb(0x0f0e10))
        .border_1()
        .border_color(white.opacity(0.21))
        .shadow_lg()
        .children(grooves)
        .child(sheen(angle))
        .child(sheen(angle + 180.))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(label),
        );
    let disc = super::motion::animate(disc, "sleeve-unfold", 400, cx, move |el, t| {
        el.left(px(side * (0.04 + 0.635 * t)))
    });
    div()
        .relative()
        .w(px(side * 1.64))
        .h(px(side))
        .flex_shrink_0()
        .child(disc)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size(px(side))
                .child(cover),
        )
        .into_any_element()
}
