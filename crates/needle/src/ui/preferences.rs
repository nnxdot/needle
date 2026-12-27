//! Settings navigation. A destination follows its content across window sizes and any
//! optional rows above it, instead of relying on a hard-coded scroll distance.
use super::{
    AppView, Page,
    pages::SETTINGS_TABS,
    pal,
    widgets::{glyph, meta, display},
};
use gpui::{prelude::*, *};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Destination {
    pub key: &'static str,
    pub tab: usize,
    pub name: &'static str,
    pub terms: &'static str,
}

macro_rules! links {
    ($(($tab:literal,$key:literal,$name:literal,$terms:literal)),* $(,)?) => {
        &[$(Destination {key:$key,tab:$tab,name:$name,terms:$terms}),*]
    }
}

pub(super) const LINKS: &[Destination] = links![
    (
        0,
        "output-device",
        "Output device",
        "Speakers, headphones, DAC and system default"
    ),
    (0, "exclusive", "Exclusive output", "WASAPI and sample rate"),
    (
        0,
        "gain",
        "ReplayGain",
        "Volume normalization and album dynamics"
    ),
    (
        0,
        "fade",
        "Crossfade",
        "Song transitions, gapless albums and smart mixes"
    ),
    (
        0,
        "shuffle",
        "Shuffle stays on",
        "Keep shuffle between songs"
    ),
    (0, "autoplay", "Autoplay", "When the queue runs out"),
    (0, "remote", "Window and phone", "Tray and phone remote"),
    (1, "effects", "Effects", "Audio effects and plugins"),
    (
        1,
        "balance",
        "Balance and mono",
        "Headphone crossfeed and left or right channels"
    ),
    (
        2,
        "albums",
        "Album grouping",
        "Compilations and album artists"
    ),
    (
        2,
        "servers",
        "Music servers",
        "Navidrome, Subsonic and Apple Music"
    ),
    (
        2,
        "analysis",
        "Measure songs for radio",
        "Tempo, key and energy analysis"
    ),
    (
        2,
        "artwork",
        "Artwork and lyrics",
        "Online lookups, covers and artist pictures"
    ),
    (
        3,
        "background",
        "Background",
        "Glass, Mica, acrylic, ambient and plain"
    ),
    (
        3,
        "identity",
        "Needle amber and vinyl sleeve",
        "Featured cover on Home, library sleeves, Now playing and album art"
    ),
    (
        3,
        "colors",
        "Colors and film grain",
        "Album colors, accent and texture"
    ),
    (
        3,
        "layout",
        "Layout",
        "Sidebar, player position, song rows and search"
    ),
    (
        3,
        "covers",
        "Cover and controls",
        "Immersive cover, seek bar, video and lyrics"
    ),
    (
        3,
        "fonts",
        "Text and motion",
        "Fonts, titles, reduce motion and layout file"
    ),
    (
        4,
        "connections",
        "Connections",
        "Servers contacted by Needle"
    ),
    (
        4,
        "listening",
        "Listening services",
        "Last.fm, ListenBrainz, AcoustID and scrobbling"
    ),
    (8, "backup", "Back up the library", "Save a database backup"),
    (8, "playlist", "Import a playlist", "M3U and M3U8 files"),
    (
        8,
        "transfer",
        "Move to another computer",
        "Encrypted export and import"
    ),
    (
        8,
        "diagnostics",
        "Diagnostics",
        "Crash reports, logs and welcome guide"
    ),
    (
        9,
        "commands",
        "In-app shortcuts",
        "Keyboard controls while using Needle"
    ),
];

impl Destination {
    pub fn available(self) -> bool {
        self.key != "exclusive" || cfg!(windows)
    }
}

impl AppView {
    pub(super) fn select_settings_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        self.recording_keys = None;
        self.setting_target = None;
        self.settings_scroll_request = None;
        if self.page == Page::Settings && tab == 2 {
            self.load_folder_cards();
        }
        self.settings_tab = tab;
        self.settings_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    pub(super) fn open_preference(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(dest) = LINKS.iter().find(|d| d.key == key && d.available()) {
            self.jump_to_setting(*dest, w, cx);
        }
    }

    pub(super) fn jump_to_setting(
        &mut self,
        dest: Destination,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_settings_tab(dest.tab, cx);
        self.navigate(Page::Settings, w, cx);
        if matches!(dest.key, "output-device" | "autoplay" | "connections") {
            self.settings_open.insert(dest.key);
        }
        let anchor = ScrollAnchor::for_handle(self.settings_scroll.clone());
        self.setting_target = Some((dest, anchor.clone()));
        // The destination can belong to a different page. Scroll only after a frame
        // has actually laid it out; before that ScrollAnchor has no position.
        self.settings_scroll_request = Some(anchor);
        cx.notify();
    }

    pub(super) fn setting_marker(
        &self,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (dest, anchor) = self.setting_target.as_ref()?;
        if dest.key != key || self.page != Page::Settings || self.settings_tab != dest.tab {
            return None;
        }
        let p = pal(cx);
        let tab = dest.tab;
        Some(
            div()
                .id("settings-return")
                .anchor_scroll(Some(anchor.clone()))
                .h(px(44.))
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .text_color(p.accent)
                .hover(|s| s.text_color(p.ink))
                .child(glyph("chevron-left").size(px(15.)))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("Back to {}", SETTINGS_TABS[tab].0)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.select_settings_tab(tab, cx))),
        )
    }
}

// The order here is independent of the tab IDs used by the app's keyboard shortcuts.
const RAIL: [(&str, &[usize]); 3] = [
    ("Listening", &[0, 1, 6]),
    ("Personal", &[2, 3, 9]),
    ("Services and data", &[4, 5, 7, 8]),
];

impl AppView {
    pub(super) fn preferences_rail(
        &self,
        compact: bool,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let tight = self.window_height < 740.;
        let mut rail = div()
            .id("settings-rail")
            .overflow_y_scroll()
            .w(px(width))
            .flex_none()
            .h_full()
            .pt(px(if tight { 15. } else { 23. }))
            .px(px(if compact { 11. } else { 13. }))
            .pb(self.foot_room())
            .border_r_1()
            .border_color(p.line_soft)
            .bg(p.ink.opacity(if p.dark { 0.015 } else { 0.022 }))
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .id("find-a-setting")
                    .flex_none()
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(compact, |el| el.justify_center())
                    .when(!compact, |el| {
                        el.px_3().child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(glyph("search").size(px(15.)).text_color(p.ink_2))
                                .child(meta("Find a setting", cx).text_size(px(13.))),
                        )
                    })
                    .when(compact, |el| {
                        el.child(glyph("search").size(px(16.)).text_color(p.ink_2))
                    })
                    .bg(p.raised.opacity(0.75))
                    .border_1()
                    .border_color(p.line_soft)
                    .rounded(px(13.))
                    .hover(|s| s.bg(p.raised_hover).border_color(p.line))
                    .tooltip(|w, cx| {
                        gpui_component::tooltip::Tooltip::new("Find a setting").build(w, cx)
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, w, cx| this.find_setting(w, cx))),
            );
        for (label, indices) in RAIL {
            rail = if compact {
                rail.child(
                    div()
                        .flex_none()
                        .mx_2()
                        .my(px(if tight { 3. } else { 8. }))
                        .h(px(1.))
                        .bg(p.line_soft),
                )
            } else {
                rail.child(
                    div()
                        .flex_none()
                        .mt(px(if tight { 8. } else { 18. }))
                        .mb(px(3.))
                        .pl_3()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink_3)
                        .child(label.to_uppercase()),
                )
            };
            for &i in indices {
                let (name, icon) = SETTINGS_TABS[i];
                let active = self.settings_tab == i;
                rail = rail.child(
                    div()
                        .id(("settings-tab", i))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(if tight { 31. } else { 39. }))
                        .rounded(px(12.))
                        .cursor_pointer()
                        .text_size(px(13.5))
                        .text_color(p.ink_2)
                        .when(compact, |el| {
                            el.justify_center().tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(name).build(w, cx)
                            })
                        })
                        .when(!compact, |el| el.px_3())
                        .when(active, |el| {
                            el.bg(p.accent_soft)
                                .text_color(p.ink)
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(!active, |el| {
                            el.hover(|s| s.bg(p.raised_hover).text_color(p.ink))
                        })
                        .child(glyph(icon).size(px(16.)).text_color(if active {
                            p.accent
                        } else {
                            p.ink_2
                        }))
                        .when(!compact, |el| el.child(name))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.select_settings_tab(i, cx)),
                        ),
                );
            }
        }
        rail
    }

    pub(super) fn preferences_heading(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let tab = self.settings_tab;
        let p = pal(cx);
        let action = match tab {
            1 => Some(("Audio output", "speaker", Page::Settings)),
            2 => Some(("Fix my library", "wrench", Page::Doctor)),
            4 | 7 => Some(("Sources", "server", Page::Sources)),
            8 => Some(("Import history", "import", Page::Import)),
            _ => None,
        };
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .mb_2()
            .child(
                display(SETTINGS_TABS[tab].0, if width < 540. { 29. } else { 34. })
                    .truncate()
                    .flex_1(),
            )
            .when_some(action, |el, (label, icon, page)| {
                el.child(
                    super::widgets::small_button("section-tool", label)
                        .icon(super::widgets::icon(icon))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if page == Page::Settings {
                                this.open_preference("output-device", w, cx);
                            } else {
                                this.navigate(page.clone(), w, cx);
                            }
                        })),
                )
            });
        if tab != 0 || self.playback.current.is_none() {
            return header;
        }
        header.child(
            div()
                .id("settings-path")
                .px_3()
                .h(px(31.))
                .rounded_full()
                .bg(p.accent_soft)
                .text_color(p.accent)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|el| el.bg(p.accent.opacity(0.24)))
                .child(glyph("signal").size(px(15.)).text_color(p.accent))
                .child("Audio path")
                .on_click(cx.listener(|this, _, w, cx| {
                    let size = w.viewport_size();
                    this.open_tool(
                        super::player_tools::Tool::Signal,
                        point(size.width / 2. + px(164.), size.height / 2. + px(128.)),
                        cx,
                    );
                })),
        )
    }
}

impl AppView {
    pub(super) fn library_snapshot(&self, cx: &App) -> Div {
        use super::widgets::{count, cover_rounded};
        let p = pal(cx);
        let covers = self.preview_covers();
        let tracks = self.total;
        let lists = self.playlists.len();
        let summary = format!(
            "{} {}  ·  {} {}",
            count(tracks),
            if tracks == 1 { "song" } else { "songs" },
            count(lists),
            if lists == 1 { "playlist" } else { "playlists" }
        );
        div()
            .mt_2()
            .mb_2()
            .p_4()
            .rounded(px(17.))
            .flex()
            .items_center()
            .gap_4()
            .bg(linear_gradient(
                105.,
                linear_color_stop(p.accent_soft, 0.),
                linear_color_stop(p.raised.opacity(0.5), 1.),
            ))
            .border_1()
            .border_color(p.line_soft)
            .when(!covers.is_empty(), |el| {
                el.child(div().flex_none().flex().items_center().children(
                    covers.iter().enumerate().map(|(i, file)| {
                        div()
                            .when(i > 0, |d| d.ml(px(-24.)))
                            .rounded(px(10.))
                            .border_2()
                            .border_color(p.canvas)
                            .child(cover_rounded(Some(file), "", 49., 8., cx))
                    }),
                ))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(meta(
                        if cfg!(feature = "glass-preview") {
                            "Glass preview library"
                        } else {
                            "This library"
                        },
                        cx,
                    ))
                    .child(display(summary, 19.)),
            )
    }

    pub(super) fn preview_covers(&self) -> Vec<&str> {
        let mut covers = vec![];
        let current = self
            .playback
            .current
            .as_ref()
            .and_then(|c| c.track.artwork.as_deref());
        let albums = self
            .home
            .iter()
            .flat_map(|h| h.recent.iter().chain(&h.added))
            .filter_map(|a| a.artwork.as_deref());
        for path in current.into_iter().chain(albums) {
            if !covers.contains(&path) {
                covers.push(path);
            }
            if covers.len() == 3 {
                break;
            }
        }
        covers
    }
}

#[cfg(test)]
mod tests {
    use super::{LINKS, RAIL, SETTINGS_TABS};
    #[test]
    fn rail_reaches_every_section_once() {
        let mut tabs = RAIL
            .iter()
            .flat_map(|(_, group)| group.iter().copied())
            .collect::<Vec<_>>();
        tabs.sort_unstable();
        assert_eq!(tabs, (0..SETTINGS_TABS.len()).collect::<Vec<_>>());
    }
    #[test]
    fn search_destinations_are_unique_and_in_range() {
        let mut keys = std::collections::HashSet::new();
        for link in LINKS {
            assert!(link.tab < SETTINGS_TABS.len());
            assert!(keys.insert(link.key));
            assert!(!link.name.is_empty());
        }
    }
}
