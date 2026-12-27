//! Settings › Appearance, kept calm: pictures only where the choice is about how Needle
//! looks (the look and the background), small sketches for the layout choices, and plain
//! rows with a switch for the rest. Color only marks what is chosen.

use super::{
    AppView, Event, motion, pal,
    theme::Palette,
    widgets::{glyph, setting_row, small_button},
};
use anyhow::Result;
use gpui::{prelude::*, *};
use gpui_component::{button::ButtonVariants, switch::Switch};

/// Space between cards.
const GAP: f32 = 12.;

/// The systems with a Glass background: Windows' Mica and Acrylic, Linux's blur (or the
/// cover's glow), macOS's Liquid Glass.
fn glass_offered() -> bool {
    cfg!(windows) || cfg!(target_os = "macos") || cfg!(target_os = "linux")
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

#[derive(Clone, Copy, PartialEq)]
enum Backdrop {
    Plain,
    Ambient,
    Glass,
}

/// A small drawing of Needle's window, `w` wide, on one of the backgrounds: the sidebar,
/// grey blocks for the page, and the player. Only the background has color.
fn mini(w: f32, backdrop: Backdrop, p: &Palette, cover: Option<std::path::PathBuf>) -> Div {
    let h = (w * 0.52).clamp(80., 122.).round();
    let side_w = (w * 0.24).round();
    let pad = (w * 0.05).max(4.);
    let back: Background = match backdrop {
        Backdrop::Plain => p.chrome.into(),
        Backdrop::Ambient => linear_gradient(
            150.,
            linear_color_stop(motion::mix(p.glow, p.chrome, 0.35), 0.),
            linear_color_stop(motion::mix(p.glow, p.chrome, 0.85), 1.),
        ),
        Backdrop::Glass => linear_gradient(
            135.,
            linear_color_stop(motion::mix(hex(0x3a4a5c), p.chrome, 0.35), 0.),
            linear_color_stop(motion::mix(hex(0x4a3a4c), p.chrome, 0.35), 1.),
        ),
    };
    let sheet = match backdrop {
        Backdrop::Plain => p.canvas,
        Backdrop::Ambient => hsla(0., 0., 0., 0.2),
        Backdrop::Glass => p.canvas.opacity(0.5),
    };
    let block = p.ink.opacity(0.12);
    let line = p.ink_3.opacity(0.45);
    // Windows and Linux, Glass and Ambient: the sidebar and the page float as panes. The Mac's
    // glass floats its sidebar only.
    let floats = !cfg!(target_os = "macos") && backdrop != Backdrop::Plain;
    let side_pane = floats || backdrop == Backdrop::Glass;
    let inset = if side_pane { 3. } else { 0. };
    let sheet_inset = if floats { inset } else { 0. };
    let bar_h = (h * 0.1).max(6.);
    let block_w = (w - side_w - pad * 2. - pad * 0.6 * 2.) / 3.;
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .rounded(px(6.))
        .overflow_hidden()
        .bg(back)
        .when_some(cover, |el, file| {
            el.child(
                img(file)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        })
        .child(
            div()
                .absolute()
                .left(px(side_w))
                .top(px(sheet_inset))
                .w(px(w - side_w - sheet_inset))
                .h(px(h - sheet_inset * 2.))
                .when(floats, |el| el.rounded(px(4.)))
                .bg(sheet),
        )
        .child(
            div()
                .absolute()
                .left(px(inset))
                .top(px(inset))
                .w(px(side_w - inset * 2.))
                .h(px(h - inset * 2.))
                .when(side_pane, |el| el.rounded(px(5.)).bg(hsla(0., 0., 1., 0.1)))
                .px(px(side_w * 0.18))
                .py(px(pad))
                .flex()
                .flex_col()
                .gap(px((h * 0.07).max(3.)))
                .children([0.8, 0.6, 0.72].map(|f| {
                    div()
                        .h(px(2.5))
                        .w(px(side_w * 0.64 * f))
                        .rounded(px(1.))
                        .bg(line)
                })),
        )
        .children((0..3).map(|i| {
            div()
                .absolute()
                .left(px(side_w + pad + i as f32 * (block_w + pad * 0.6)))
                .top(px(pad))
                .w(px(block_w))
                .h(px(h - pad * 2. - bar_h - pad * 0.6))
                .rounded(px(3.))
                .bg(block)
        }))
        .child(
            div()
                .absolute()
                .left(px(side_w + pad))
                .top(px(h - pad - bar_h))
                .w(px(w - side_w - pad * 2.))
                .h(px(bar_h))
                .rounded(px(3.))
                .bg(block),
        )
}

/// The one part of the window a layout choice changes.
#[derive(Clone, Copy, PartialEq)]
enum Focus {
    PlayerBottom,
    PlayerTop,
    SidebarHides,
    SidebarStrip,
    Roomy,
    Compact,
    SearchInSidebar,
    SearchPalette,
}

/// A tiny grey sketch of the window, with only the part `focus` is about drawn in ink, so
/// two sketches of a choice differ at a glance without color.
fn sketch(focus: Focus, active: bool, p: &Palette) -> Div {
    use Focus::*;
    let (w, h) = (64., 40.);
    let grey = p.ink_3.opacity(0.25);
    let lit = if active { p.accent } else { p.ink_2 };
    let side_w = match focus {
        SidebarHides => 0.,
        SidebarStrip => 7.,
        _ => 16.,
    };
    let bar_h = 5.;
    let bar_top = if focus == PlayerTop {
        3.
    } else {
        h - 3. - bar_h
    };
    let mut window = div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .rounded(px(4.))
        .overflow_hidden()
        .bg(p.canvas)
        .border_1()
        .border_color(p.line);
    if side_w > 0. {
        let strip = focus == SidebarStrip;
        window = window.child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .w(px(side_w))
                .h(px(h))
                .bg(if strip { lit.opacity(0.35) } else { grey }),
        );
        if focus == SearchInSidebar {
            window = window.child(
                div()
                    .absolute()
                    .left(px(3.))
                    .top(px(4.))
                    .w(px(side_w - 6.))
                    .h(px(4.))
                    .rounded(px(1.))
                    .bg(lit),
            );
        }
    }
    let x = side_w + 4.;
    let page_w = w - x - 4.;
    match focus {
        Roomy | Compact => {
            let (row_h, gap, count) = if focus == Roomy {
                (6., 4., 3)
            } else {
                (2.5, 2.5, 6)
            };
            for i in 0..count {
                window = window.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(5. + i as f32 * (row_h + gap)))
                        .w(px(page_w))
                        .h(px(row_h))
                        .rounded(px(1.))
                        .bg(lit),
                );
            }
        }
        _ => {
            let top = if focus == PlayerTop {
                bar_top + bar_h + 4.
            } else {
                5.
            };
            let bottom = if focus == PlayerTop {
                h - 4.
            } else {
                bar_top - 4.
            };
            window = window.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(top))
                    .w(px(page_w))
                    .h(px(bottom - top))
                    .rounded(px(2.))
                    .bg(grey),
            );
        }
    }
    let player_lit = matches!(focus, PlayerBottom | PlayerTop);
    window = window.child(
        div()
            .absolute()
            .left(px(side_w + 3.))
            .top(px(bar_top))
            .w(px(w - side_w - 6.))
            .h(px(bar_h))
            .rounded(px(1.5))
            .bg(if player_lit { lit } else { grey }),
    );
    if focus == SearchPalette {
        window = window.child(
            div()
                .absolute()
                .left(px(16.))
                .top(px(9.))
                .w(px(32.))
                .h(px(16.))
                .rounded(px(2.))
                .bg(p.raised)
                .border_1()
                .border_color(lit)
                .child(
                    div()
                        .mt(px(3.))
                        .mx(px(3.))
                        .h(px(3.))
                        .rounded(px(1.))
                        .bg(lit),
                ),
        );
    }
    window
}

impl AppView {
    /// A group's name, with room above it to set it apart.
    fn group_title(&self, title: &str, _cx: &App) -> Div {
        div()
            .mt(px(40.))
            .mb(px(10.))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title.to_string())
    }

    /// A choice as a picture with its name: a thin line around it, and the accent line and a
    /// check for the chosen one.
    #[allow(clippy::too_many_arguments)]
    fn pick(
        &self,
        id: &str,
        width: f32,
        active: bool,
        picture: impl IntoElement,
        name: &str,
        about: Option<&str>,
        choose: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        div()
            .id(SharedString::from(format!("pick-{id}")))
            .w(px(width))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .cursor_pointer()
            .child(
                div()
                    .p(px(5.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(if active { p.accent } else { p.line_soft })
                    .hover(|s| s.border_color(if active { p.accent } else { p.line }))
                    .child(picture),
            )
            .child(
                div()
                    .px(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .when(active, |el| el.font_weight(FontWeight::MEDIUM))
                                    .text_color(if active { p.ink } else { p.ink_2 })
                                    .truncate()
                                    .child(name.to_string()),
                            )
                            .when_some(about, |el, about| {
                                el.child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.ink_3)
                                        .truncate()
                                        .child(about.to_string()),
                                )
                            }),
                    )
                    .when(active, |el| {
                        el.child(glyph("check").size(px(14.)).text_color(p.accent))
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                choose(this, window, cx);
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

    /// Two small sketches side by side, for a layout choice in a settings row.
    #[allow(clippy::too_many_arguments)]
    fn sketch_pair(
        &self,
        id: &str,
        second: bool,
        (first_focus, first_name): (Focus, &str),
        (second_focus, second_name): (Focus, &str),
        choose: impl Fn(&mut Self, bool) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let choose = std::rc::Rc::new(choose);
        let option = |index: usize, focus: Focus, name: &str, cx: &mut Context<Self>| {
            let active = (index == 1) == second;
            let choose = choose.clone();
            div()
                .id(SharedString::from(format!("{id}-{index}")))
                .w(px(84.))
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
                .child(sketch(focus, active, &p))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(if active { p.ink } else { p.ink_2 })
                        .child(name.to_string()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    choose(this, index == 1);
                    this.persist_settings();
                    cx.notify();
                }))
        };
        div()
            .flex()
            .gap(px(4.))
            .child(option(0, first_focus, first_name, cx))
            .child(option(1, second_focus, second_name, cx))
    }

    /// Glass is chosen and can show (Windows', Linux's or macOS's glass, with Ambient off).
    fn glass_chosen(&self) -> bool {
        use super::glass::Material;
        glass_offered()
            && !self.ambient_look()
            && Material::from_name(&self.settings.window_material) != Material::Solid
    }

    /// A settings row with a switch.
    fn switch_row(
        &self,
        id: &'static str,
        title: &str,
        about: &str,
        on: bool,
        flip: impl Fn(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        setting_row(
            title,
            about,
            Switch::new(id).checked(on).on_click(cx.listener(
                move |this, checked: &bool, _, cx| {
                    flip(this, *checked, cx);
                    this.persist_settings();
                    cx.notify();
                },
            )),
            cx,
        )
    }

    /// Settings › Appearance, `width` wide.
    pub(super) fn appearance_page(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let s = self.settings.clone();
        let mut page = div().w(px(width)).flex().flex_col();

        // Look: the base looks and themes, as pictures.
        let mut looks: Vec<(String, String, String)> = super::theme::Base::ALL
            .iter()
            .map(|(mode, name, about)| (mode.to_string(), name.to_string(), about.to_string()))
            .collect();
        if let Some(themes) = cx.try_global::<super::themes::Themes>() {
            looks.extend(themes.list.iter().map(|t| {
                let about = if t.read_only {
                    format!("From {}", t.id.split('/').next().unwrap_or_default())
                } else if !t.author.is_empty() {
                    format!("By {}", t.author)
                } else {
                    "Your theme".to_string()
                };
                (t.mode(), t.name.clone(), about)
            }));
        }
        let cols = if width >= 704. && looks.len() > 3 {
            4
        } else if width >= 478. {
            3
        } else {
            2
        };
        let card = ((width - GAP * (cols as f32 - 1.)) / cols as f32).floor();
        let mut cards = looks
            .into_iter()
            .map(|(mode, name, about)| {
                self.theme_card(mode, name, about, card, cx)
                    .into_any_element()
            })
            .peekable();
        let mut look_rows = div().flex().flex_col().gap(px(16.));
        while cards.peek().is_some() {
            look_rows = look_rows.child(
                div()
                    .flex()
                    .gap(px(GAP))
                    .children(cards.by_ref().take(cols)),
            );
        }
        // The first group sits right under the page title.
        page = page
            .child(
                div()
                    .mt(px(8.))
                    .mb(px(14.))
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Theme"),
            )
            .child(look_rows)
            .child(div().mt(px(14.)).child(self.theme_actions(cx)))
            .children(self.theme_editor_view(cx));

        // Background: plain, the music's cover, or the system's glass, as pictures.
        let ambient = self.ambient_look();
        let glass = self.glass_chosen();
        let glass_offered = glass_offered();
        let (allowed, win11) = self.glass_system;
        let cols = if glass_offered { 3.0 } else { 2.0 };
        let card = ((width - GAP * (cols - 1.)) / cols).floor();
        let picture = card - 12.;
        let blur = self
            .playback
            .current
            .as_ref()
            .and_then(|c| c.track.artwork.as_deref())
            .and_then(|path| self.cached_look(path))
            .and_then(|look| look.blur);
        let mut backgrounds = vec![
            self.pick(
                "plain",
                card,
                !ambient && !glass,
                mini(picture, Backdrop::Plain, &p, None),
                "Plain",
                None,
                |this, _, _| {
                    this.settings.ambient = false;
                    if this.settings.theme == "ambient" {
                        this.settings.theme = "dark".into();
                    }
                    this.settings.window_material = "solid".into();
                },
                cx,
            ),
            self.pick(
                "ambient",
                card,
                ambient,
                mini(picture, Backdrop::Ambient, &p, blur),
                "Ambient",
                Some("The cover, blurred"),
                |this, _, _| this.settings.ambient = true,
                cx,
            ),
        ];
        if glass_offered {
            let about = if cfg!(target_os = "macos") {
                "Liquid Glass"
            } else if cfg!(target_os = "linux") {
                // What shows now: the desktop's blur or a clear window where the compositor
                // can show them; otherwise Needle paints the cover's glow.
                match self.material() {
                    super::glass::Material::Acrylic => "Blur",
                    super::glass::Material::Clear => "Clear",
                    _ => "The cover's glow",
                }
            } else if !allowed {
                "Needs transparency on"
            } else if win11 {
                "Mica"
            } else {
                "Acrylic"
            };
            backgrounds.push(self.pick(
                "glass",
                card,
                glass,
                mini(picture, Backdrop::Glass, &p, None),
                "Glass",
                Some(about),
                move |this, _, _| {
                    this.settings.ambient = false;
                    if this.settings.theme == "ambient" {
                        this.settings.theme = "dark".into();
                    }
                    if super::glass::Material::from_name(&this.settings.window_material)
                        == super::glass::Material::Solid
                    {
                        // Linux: the cover glow ("mica" there), which every desktop shows.
                        this.settings.window_material = if cfg!(target_os = "macos") {
                            "glass"
                        } else if (win11 && cfg!(windows)) || cfg!(target_os = "linux") {
                            "mica"
                        } else {
                            "acrylic"
                        }
                        .into();
                    }
                },
                cx,
            ));
        }
        let grain_value = if s.grain <= 0.001 {
            "Off".to_string()
        } else {
            format!("{:.0}%", s.grain * 100.)
        };
        page = page
            .children(self.setting_marker("background", cx))
            .child(self.group_title("Background", cx))
            .child(div().flex().gap(px(GAP)).children(backgrounds))
            .when(glass && !cfg!(target_os = "macos"), |el| {
                el.child(div().mt(px(8.)).children(self.glass_settings(cx)))
            })
            .children(self.setting_marker("identity", cx))
            .child(self.group_title("Home and player", cx))
            .children(self.collection_style(cx))
            .children(self.setting_marker("colors", cx))
            .child(self.group_title("Colors and texture", cx))
            .child(div().mt(px(8.)).child(self.switch_row(
                "music-colors",
                "Colors from the music",
                "Tint Needle with the cover that plays.",
                s.music_colors,
                |this, on, _| this.settings.music_colors = on,
                cx,
            )))
            // The Color row stays where it cannot act, greyed, with the reason (2.1.0 item 10):
            // hidden, nobody knows it is there.
            .child({
                let why_off = if !self.accent_choice_applies(cx) {
                    Some("Set by your theme.")
                } else if s.music_colors {
                    Some("Off while Colors from the music is on: the covers give the colors.")
                } else {
                    None
                };
                self.accent_settings(why_off, cx)
            })
            .child(setting_row(
                "Film grain",
                "A fine texture over the whole window.",
                div()
                    .w(px(220.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(gpui_component::slider::Slider::new(&self.grain_slider).flex_1())
                    .child(
                        div()
                            .w(px(36.))
                            .text_right()
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .child(grain_value),
                    ),
                cx,
            ));

        // Layout: rows, each with two small sketches to choose from.
        let on_top = s.layout.player_on_top;
        let strip = s.layout.compact_sidebar;
        let compact = s.layout.row_height < 50.;
        let searchless = s.layout.search_hidden;
        page = page
            .children(self.setting_marker("layout", cx))
            .child(self.group_title("Layout", cx))
            .child(self.player_buttons_row(cx))
            .child(setting_row(
                "The player",
                "At the foot of the window, or in the title bar.",
                self.sketch_pair(
                    "player",
                    on_top,
                    (Focus::PlayerBottom, "Bottom"),
                    (Focus::PlayerTop, "Top bar"),
                    |this, second| this.settings.layout.player_on_top = second,
                    cx,
                ),
                cx,
            ))
            .child(setting_row(
                "A folded sidebar",
                if cfg!(target_os = "macos") {
                    "What stays when you fold it (⌘B)."
                } else {
                    "What stays when you fold it (Ctrl+B)."
                },
                self.sketch_pair(
                    "sidebar",
                    strip,
                    (Focus::SidebarHides, "Hides"),
                    (Focus::SidebarStrip, "Icons"),
                    |this, second| this.settings.layout.compact_sidebar = second,
                    cx,
                ),
                cx,
            ))
            .child(setting_row(
                "Song rows",
                "Compact fits more songs on screen.",
                self.sketch_pair(
                    "rows",
                    compact,
                    (Focus::Roomy, "Roomy"),
                    (Focus::Compact, "Compact"),
                    |this, second| this.settings.layout.row_height = if second { 44. } else { 57. },
                    cx,
                ),
                cx,
            ))
            .child(setting_row(
                "The search field",
                if cfg!(target_os = "macos") {
                    "In the sidebar, or only with ⌘K."
                } else {
                    "Show search in the toolbar or sidebar, or use Ctrl+K."
                },
                self.sketch_pair(
                    "search",
                    searchless,
                    (Focus::SearchInSidebar, "Visible"),
                    (Focus::SearchPalette, "Ctrl+K"),
                    |this, second| this.settings.layout.search_hidden = second,
                    cx,
                ),
                cx,
            ));

        // While music plays: plain rows.
        page = page
            .children(self.setting_marker("covers",cx))
            .child(self.group_title("Now playing", cx))
            .child(self.switch_row(
                "immersive-cover",
                "Immersive cover",
                "Fill the top of Now playing with album art. Choose Silk, Prism or Glow under More → Look in the player.",
                s.immersive_cover,
                |this, on, _| this.settings.immersive_cover = on,
                cx,
            ))
            .child(self.switch_row(
                "moving-covers",
                "Moving covers",
                "An animated WebP or GIF cover beside the songs moves on its album's page and in the big player.",
                s.animated_covers,
                |this, on, _| this.settings.animated_covers = on,
                cx,
            ))
            // Only where music videos play (Windows).
            .when(super::video_ui::offered(), |el| {
                el.child(self.switch_row(
                    "video-glow",
                    "Video glow",
                    "The playing video, blurred, behind the player.",
                    self.video.glow_on,
                    |this, on, _| this.set_video_glow(on),
                    cx,
                ))
            })
            .child({
                let weak = cx.entity().downgrade();
                let at = needle_core::model::SEEK_STYLES
                    .iter()
                    .position(|n| *n == s.seek_style)
                    .unwrap_or(0);
                setting_row(
                    "Seek bar",
                    "In the big player and full screen.",
                    super::widgets::segmented(
                        "seek-style",
                        &["Shape", "Wave", "Line", "Thick"],
                        at,
                        cx,
                        move |index, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.settings.seek_style =
                                    needle_core::model::SEEK_STYLES[index].into();
                                this.persist_settings();
                                cx.notify();
                            });
                        },
                    ),
                    cx,
                )
            })
            // The big player's Play button, in one of six styles (the phone's).
            .child(setting_row(
                "Buttons",
                "Play, pause, and skip in the big player.",
                self.play_style_row(cx),
                cx,
            ))
            .child(self.switch_row(
                "song-format",
                "Song format",
                "The format between the times under the big player's seek bar.",
                self.big_opts.format_chip,
                |this, on, _| this.set_format_chip(on),
                cx,
            ))
            .child(self.switch_row(
                "player-lyrics",
                "Lyrics under the player",
                "The line being sung, under the player.",
                s.player_lyrics,
                |this, on, _| this.settings.player_lyrics = on,
                cx,
            ))
            .child(self.switch_row(
                "server-mark",
                "Mark where songs are from",
                "A small mark beside a song from a music server, Apple Music, or a plugin.",
                s.server_mark,
                |this, on, _| this.settings.server_mark = on,
                cx,
            ));

        // Text and motion: the title and text fonts (rows that open), and reduce motion.
        let system_still = !motion::system_allows_animation();
        let titles = self.font_row(true, cx);
        let text = self.font_row(false, cx);
        page =
            page.children(self.setting_marker("fonts", cx))
                .child(self.group_title("Text and motion", cx))
                .child(titles)
                .child(text)
                .child(self.switch_row(
                    "reduce-motion",
                    "Reduce motion",
                    if !system_still {
                        "No slides or movement. Short fades stay."
                    } else if cfg!(windows) {
                        "Windows has animations turned off, so Needle keeps still too."
                    } else {
                        "Your system has animations turned off, so Needle keeps still too."
                    },
                    s.reduce_motion || system_still,
                    |this, on, _| {
                        this.settings.reduce_motion = on;
                        motion::set_reduce(on);
                    },
                    cx,
                ))
                .child(setting_row(
                    "Layout file",
                    "Share panel widths and row height as a small JSON file.",
                    div()
                        .flex()
                        .gap_2()
                        .child(small_button("import-layout", "Import").ghost().on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.can_pick(cx) {
                                    return;
                                }
                                let sender = this.sender.clone();
                                std::thread::spawn(move || {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Needle layout", &["json"])
                                        .pick_file()
                                    {
                                        let result = (|| -> Result<needle_core::model::Layout> {
                                            let layout: needle_core::model::Layout =
                                                serde_json::from_slice(&std::fs::read(path)?)?;
                                            layout.validate()?;
                                            Ok(layout)
                                        })();
                                        let _ = sender.send(match result {
                                            Ok(layout) => Event::Layout(layout),
                                            Err(e) => Event::Error(e.to_string()),
                                        });
                                    }
                                });
                            }),
                        ))
                        .child(small_button("export-layout", "Export").ghost().on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.can_pick(cx) {
                                    return;
                                }
                                let layout = this.settings.layout.clone();
                                this.background(move || {
                                    let Some(path) = rfd::FileDialog::new()
                                        .set_file_name("needle-layout.json")
                                        .save_file()
                                    else {
                                        return Ok(String::new());
                                    };
                                    std::fs::write(path, serde_json::to_vec_pretty(&layout)?)?;
                                    Ok("Layout exported.".into())
                                });
                            }),
                        )),
                    cx,
                ));
        page
    }
}

impl AppView {
    /// The Titles or Text row: closed, the font's name in that font; open, every font as a
    /// sample to choose, and a field for a font on this computer.
    fn font_row(&self, titles: bool, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let fonts: &'static [(&'static str, &'static str, &'static str)] = if titles {
            &super::theme::DISPLAY_FONTS
        } else {
            &super::theme::TEXT_FONTS
        };
        let current = if titles {
            self.settings.display_font.clone()
        } else {
            self.settings.text_font.clone()
        };
        let current = if current == "bahnschrift" {
            "poster".to_string()
        } else {
            current
        };
        let name = super::theme::font_name(fonts, &current);
        let family: SharedString = if titles {
            super::theme::display_font().into()
        } else {
            super::theme::text_font().into()
        };
        let own = if titles {
            self.own_font.clone()
        } else {
            self.own_text_font.clone()
        };
        self.expander(
            if titles { "title-font" } else { "text-font" },
            if titles { "Titles" } else { "Text" },
            if titles {
                "The font of page titles and big names."
            } else {
                "The font of lists, menus, and everything else."
            },
            Some(
                div()
                    .font_family(family)
                    .text_size(px(14.))
                    .text_color(p.ink_2)
                    .child(name)
                    .into_any_element(),
            ),
            move |cx| {
                let p = pal(cx);
                let set = move |this: &mut AppView, key: String, cx: &mut Context<AppView>| {
                    if titles {
                        super::theme::set_display_font(&key);
                        this.settings.display_font = key;
                    } else {
                        super::theme::set_text_font(&key, cx);
                        this.settings.text_font = key;
                    }
                    this.persist_settings();
                    cx.notify();
                };
                div()
                    .px(px(14.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(fonts.iter().map(|(key, label, family)| {
                        let active = current == *key;
                        let key = key.to_string();
                        div()
                            .id(SharedString::from(format!(
                                "font-{}-{key}",
                                if titles { "t" } else { "x" }
                            )))
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .when(active, |el| el.bg(p.accent_soft))
                            .hover(|s| s.bg(p.raised))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(SharedString::from(*family))
                                    .text_size(px(if titles { 22. } else { 15. }))
                                    .when(
                                        titles
                                            && !["Instrument Serif", "DM Serif Display"]
                                                .contains(family),
                                        |el| el.font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .text_color(p.ink)
                                    .truncate()
                                    .child(if titles {
                                        // The greeting Home shows now, in each font.
                                        super::home::greeting_now()
                                    } else {
                                        "Harbor Lights · Mara Quinn · 3:48"
                                    }),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(12.))
                                    .text_color(if active { p.accent } else { p.ink_3 })
                                    .child(*label),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| set(this, key.clone(), cx)))
                    }))
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(32.))
                                    .px_2()
                                    .rounded(px(8.))
                                    .bg(p.raised)
                                    .border_1()
                                    .border_color(p.line_soft)
                                    .flex()
                                    .items_center()
                                    .child(
                                        gpui_component::input::Input::new(&own).appearance(false),
                                    ),
                            )
                            .child(
                                super::widgets::small_button(
                                    if titles {
                                        "own-title-font"
                                    } else {
                                        "own-text-font"
                                    },
                                    "Use this font",
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let field = if titles {
                                            &this.own_font
                                        } else {
                                            &this.own_text_font
                                        };
                                        let typed = field.read(cx).value().trim().to_string();
                                        if typed.is_empty() {
                                            return;
                                        }
                                        let found = cx
                                            .text_system()
                                            .all_font_names()
                                            .into_iter()
                                            .find(|f| f.eq_ignore_ascii_case(&typed));
                                        match found {
                                        Some(family) => set(this, format!("own:{family}"), cx),
                                        None => this.fail(format!(
                                            "No font named {typed} is installed on this computer."
                                        )),
                                    }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            },
            cx,
        )
    }
}
