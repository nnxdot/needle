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
        let hero_height = (width * 0.28).clamp(224., 324.);
        let wide = width >= 630.;
        let selector = pins.len() > 1;
        let margin = if wide && selector {
            (width * 0.105).clamp(96., 135.)
        } else {
            width * 0.075
        };
        let side = (hero_height - 52.).min((width * 0.50 - margin) / 1.64);
        let title_room = if wide {
            width - side * 1.64 - margin - 64.
        } else {
            width - 64.
        };
        let font = (title_room * 1.63 / title.chars().count().max(1) as f32)
            .clamp(30., (hero_height * 0.235).min(76.));
        // Reuse the ambient artwork cache. A single sleeve stays sharp at every size.
        let look = art.and_then(|path| self.cached_look(path));
        let tint = look
            .as_ref()
            .map(|l| l.vivid)
            .unwrap_or_else(|| super::widgets::seed_color(&title));
        let image = look
            .and_then(|l| l.blur)
            .or_else(|| art.and_then(|a| super::thumbs::for_square(a, 42.)));
        // Prewarm the other pins at one bounded size. A fast switch can reuse
        // the thumbnail already shown by the picker while the larger copy loads.
        if wide {
            for list in &pins {
                if let Some(path) = list
                    .cover
                    .as_deref()
                    .or_else(|| self.playlist_art.get(&list.id)?.first().map(String::as_str))
                {
                    let _ = super::thumbs::for_square(path, 280.);
                }
            }
        }
        let sleeve = wide.then(|| {
            let cover = match art.and_then(|a| {
                super::thumbs::for_square(a, 280.).or_else(|| super::thumbs::for_square(a, 42.))
            }) {
                Some(file) => img(file)
                    .size(px(side))
                    .rounded(px(9.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => super::widgets::cover_rounded(None, &title, side, 9., cx),
            };
            let page = page.clone();
            div()
                .id("featured-sleeve")
                .absolute()
                .top(px((hero_height - side) * 0.5))
                .right(px(margin))
                .cursor_pointer()
                .child(vinyl_sleeve(
                    div()
                        .size(px(side))
                        .rounded(px(9.))
                        .shadow_xl()
                        .child(cover)
                        .into_any_element(),
                    side,
                    0.,
                    cx,
                ))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
                )
        });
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
                .bg(linear_gradient(
                    110.,
                    linear_color_stop(hsla(tint.h, 0.25, 0.10, 1.), 0.),
                    linear_color_stop(hsla(tint.h, 0.30, 0.32, 1.), 1.),
                ))
                .children(image.map(|file| {
                    img(file)
                        .absolute()
                        .right_0()
                        .top_0()
                        .h_full()
                        .w_full()
                        .opacity(if wide { 0.47 } else { 0.82 })
                        .object_fit(ObjectFit::Cover)
                }))
                .child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(hsla(tint.h, 0.32, 0.085, 0.96), 0.10),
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
                                .max_w(px(title_room))
                                .tooltip({
                                    let name = title.clone();
                                    move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(name.clone())
                                            .build(window, cx)
                                    }
                                })
                                .cursor_pointer()
                                .child(display(title, font).truncate())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.navigate(open.clone(), window, cx)
                                })),
                        )
                        .child(
                            div()
                                .max_w(px(title_room))
                                .truncate()
                                .text_size(px(14.))
                                .text_color(white.opacity(0.86))
                                .child(description),
                        )
                        .child(div().mt_3().child(actions)),
                )
                .children(sleeve)
                .when(selector, |el| {
                    // The same picker collapses to unobtrusive bars on narrow panes.
                    let slot = if wide {
                        ((hero_height - 34.) / pins.len() as f32).min(54.)
                    } else {
                        25.
                    };
                    el.child(
                        div()
                            .absolute()
                            .right_4()
                            .when(wide, |el| {
                                el.flex_col()
                                    .top(px((hero_height - slot * pins.len() as f32 - 10.) / 2.))
                            })
                            .when(!wide, |el| el.bottom_4())
                            .flex()
                            .p(px(4.))
                            .rounded(px(if wide { 18. } else { 21. }))
                            .bg(gpui::black().opacity(0.30))
                            .border_1()
                            .border_color(white.opacity(0.16))
                            .children(pins.iter().enumerate().map(|(i, list)| {
                                let name = list.name.clone();
                                let picture = list.cover.as_deref().or_else(|| {
                                    self.playlist_art.get(&list.id)?.first().map(String::as_str)
                                });
                                let size = slot - 12.;
                                div()
                                    .id(("home-page", i))
                                    .cursor_pointer()
                                    .size(px(slot))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .tooltip(move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(name.clone())
                                            .build(window, cx)
                                    })
                                    .when(wide, |el| {
                                        el.child(
                                            div()
                                                .rounded(px(10.))
                                                .p(px(2.))
                                                .border_2()
                                                .border_color(if i == index {
                                                    gold
                                                } else {
                                                    white.opacity(0.)
                                                })
                                                .opacity(if i == index { 1. } else { 0.68 })
                                                .hover(|s| s.opacity(1.))
                                                .child(super::widgets::cover_rounded(
                                                    picture, &list.name, size, 6., cx,
                                                )),
                                        )
                                    })
                                    .when(!wide, |el| {
                                        el.child(
                                            div()
                                                .h(px(4.))
                                                .rounded_full()
                                                .w(px(if index == i { 19. } else { 10. }))
                                                .bg(if index == i {
                                                    gold
                                                } else {
                                                    white.opacity(0.56)
                                                }),
                                        )
                                    })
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
