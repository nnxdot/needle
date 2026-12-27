use super::{
    AppView, Page, Panel, pal,
    widgets::{artwork, faint, glyph, icon, icon_button, quality},
};
use gpui::{prelude::*, *};
use gpui_component::{
    ActiveTheme, Disableable, Selectable, Sizable, TitleBar,
    button::{Button, ButtonVariants},
    input::Input,
    slider::Slider,
};
use needle_core::{audio::Command, audio::Repeat, model::format_duration};

/// The height of the strip with the sung line under the player.
const LYRIC_STRIP: f32 = 22.;

pub(super) const SIDEBAR_GROUPS: &str = "desktop.sidebar_collapsed";

#[derive(Clone, Copy)]
pub(super) enum Group {
    Library = 0,
    Collections = 1,
    Playlists = 2,
}

/// Pinned playlists follow Home's order. Do not reorder the library or server lists.
fn sidebar_lists<'a>(
    lists: &'a [super::Playlist],
    pins: &'a [String],
) -> impl Iterator<Item = &'a super::Playlist> {
    let pinned = pins.iter().enumerate().filter_map(move |(i, id)| {
        if pins[..i].contains(id) {
            return None;
        }
        lists.iter().find(|list| list.id == *id)
    });
    pinned.chain(lists.iter().filter(move |list| !pins.contains(&list.id)))
}

fn selection(p: &super::theme::Palette) -> Background {
    linear_gradient(
        100.,
        linear_color_stop(p.accent.opacity(if p.dark { 0.24 } else { 0.17 }), 0.),
        linear_color_stop(p.accent.opacity(if p.dark { 0.09 } else { 0.055 }), 1.),
    )
}

/// The player bar's small round buttons on the right (loop, volume, sound, speakers, lyrics,
/// mini player, queue): their icons are three quarters of this, about 20 px, so they read
/// from across the room.
pub(super) const BAR_ICON: f32 = 26.;

impl AppView {
    /// The title bar's height: taller with the player in it. Over the big player it keeps its
    /// height, so the player's contents do not move when it opens.
    pub(super) fn title_height(&self, window: &Window) -> f32 {
        let server_frame =
            cfg!(target_os = "linux") && matches!(window.window_decorations(), Decorations::Server);
        if self.settings.layout.player_on_top && !server_frame {
            60.
        } else {
            48.
        }
    }

    pub(super) fn title_bar(
        &self,
        sidebar: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let width = f32::from(super::widgets::content_size(window).width);
        let narrow = width < 1100.;
        let hidden = self.settings.layout.sidebar_hidden;
        // With the sidebar folded to its strip, the corner is as wide, with the logo alone;
        // the button to unfold it is the strip's first icon. Hidden altogether, a small corner
        // keeps the logo and the button.
        let corner = match (hidden, self.settings.layout.compact_sidebar) {
            (false, _) => sidebar,
            (true, true) => RAIL,
            (true, false) => 92.,
        };
        // macOS draws its window buttons at the top left: the corner makes room for them.
        let corner = match (
            cfg!(target_os = "macos"),
            hidden,
            self.settings.layout.compact_sidebar,
        ) {
            // The buttons alone, above the strip of icons.
            (true, true, true) => MAC_BUTTONS + 8.,
            // The buttons, then the one to show the sidebar.
            (true, true, false) => MAC_BUTTONS + 48.,
            _ => corner,
        };
        // The title bar does not shrink its contents, so size the search field from the room
        // left beside the sidebar column, back button, palette button, and window buttons.
        let search_width = (width
            - corner
            - 32.
            - 36.
            - if narrow { 44. } else { 96. }
            - 170.
            - if width >= 1100. { 202. } else { 0. })
        .clamp(140., 546.);
        // The sidebar corner, back button, search, and palette button; or, as in Apple Music,
        // the player (Settings › Appearance).
        // Over the big player, its own buttons: one bar, with the player showing through.
        let over_big = self.big && !self.big_moving;
        let content = if over_big {
            self.big_bar(cx)
        } else if self.settings.layout.player_on_top && !self.big {
            self.top_player(corner, hidden, width, cx)
        } else {
            div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .child(self.title_corner(corner, hidden, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .px_4()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(self.nav_group(narrow, cx))
                        .map(|el| {
                            if (hidden || width >= 920.) && !self.settings.layout.search_hidden {
                                el.child(self.search_group(
                                    search_width,
                                    narrow,
                                    false,
                                    false,
                                    window,
                                    cx,
                                ))
                            } else {
                                el.child(
                                    div()
                                        .ml_1()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.ink_2)
                                        .truncate()
                                        .child(self.page.title()),
                                )
                            }
                        })
                        .child(div().flex_1())
                        .when(width >= 1100. && !self.big, |el| {
                            el.child(
                                super::big_card::big_glass(div(), 17., cx)
                                    .id("title-playing")
                                    .h(px(34.))
                                    .px_3()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .occlude()
                                    .hover(|s| s.opacity(0.85))
                                    .child(glyph("wave").size(px(16.)).text_color(p.accent))
                                    .child(super::widgets::strong("Now playing"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.big = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                icon_button("title-mini", "mini", "Mini player · Ctrl+M")
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_mini(window, cx)
                                    })),
                            )
                        }),
                )
        };
        // Some Linux desktops (and WSL) draw their own frame with window buttons: then show
        // the bar without Needle's own buttons.
        if cfg!(target_os = "linux") && matches!(window.window_decorations(), Decorations::Server) {
            return div()
                .h(px(48.))
                .flex_shrink_0()
                .flex()
                .when(!over_big, |el| el.bg(p.back))
                .child(content)
                .into_any_element();
        }
        // The window's own buttons in one pill of glass, as in the big player (choice A), in
        // the main window too (owner's point 19); Windows keeps its snap menu and the rest.
        let pill = Self::draws_window_buttons(window).then(|| self.window_pill(window, cx));
        let bar = TitleBar::new();
        let bar = match pill {
            Some(pill) => bar.controls(pill),
            None => bar,
        };
        bar.h(px(self.title_height(window)))
            .pl_0()
            .bg(if over_big {
                transparent_black()
            } else {
                p.back
            })
            .border_b_0()
            // A thin strip that is not a drag area, so Windows offers top-edge resizing.
            .when(!window.is_maximized(), |el| {
                el.child(
                    div()
                        .id("resize-top")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(5.))
                        .occlude(),
                )
            })
            .child(content)
            .into_any_element()
    }

    fn nav_item(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        glyph_name: &'static str,
        page: Page,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.nav_entry(id, name, glyph_name, None, page, cx)
    }

    /// A sidebar entry, with a picture (a playlist's covers) in place of its icon when given.
    fn nav_entry(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        glyph_name: &'static str,
        picture: Option<AnyElement>,
        page: Page,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let glass = p.back.a < 1.;
        // Windows and Linux glass: the chosen and hovered rows are light capsules.
        let capsule = p.glass;
        let active = self.page == page
            || matches!(
                (&self.page, &page),
                (Page::Album { .. }, Page::Albums)
                    | (Page::Artist(_), Page::Artists)
                    | (Page::Folder(_), Page::Folders)
                    | (Page::Source { .. }, Page::Sources)
            );
        if self.settings.layout.sidebar_hidden {
            let name: SharedString = name.into();
            return rail_item(id, glyph_name, picture, name, active, cx).on_click(
                cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
            );
        }
        let playlist = matches!(page, Page::Playlist(_));
        let count =
            (page == Page::Songs && self.total > 0).then(|| super::widgets::count(self.total));
        let radius = if capsule { 12. } else { super::glass::SMALL };
        div()
            .id(id)
            .relative()
            .flex_shrink_0()
            .h(px(if playlist { 39. } else { 34. }))
            .mx_2()
            .px(px(10.))
            .rounded(px(radius))
            .flex()
            .items_center()
            .gap(px(if playlist { 7. } else { 10. }))
            .cursor_pointer()
            .text_size(px(if playlist { 13. } else { 13.5 }))
            .when(active, |el| {
                el.bg(selection(&p))
                    .text_color(p.ink)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(super::motion::animate(
                        div()
                            .absolute()
                            .left(px(1.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(p.accent),
                        "nav-selected",
                        180,
                        cx,
                        move |el, t| {
                            let height = 8. + 10. * t;
                            let centre = if playlist { 19.5 } else { 17. };
                            el.top(px(centre - height / 2.)).h(px(height))
                        },
                    ))
            })
            .when(!active, |el| {
                // On glass, grey text over a see-through layer loses its edges: use full ink
                // and a touch more weight there so labels stay crisp. The hover capsule
                // fades in.
                el.text_color(if glass { p.ink } else { p.ink_2 })
                    .when(glass, |el| el.font_weight(FontWeight::MEDIUM))
                    .hover(move |s| s.text_color(p.ink))
                    .active(move |s| s.bg(super::glass::press_fill(&p)))
                    .map(|el| super::glass::hover_row(el, radius, cx))
            })
            .child(picture.unwrap_or_else(|| {
                let icon = glyph(glyph_name)
                    .size(px(if playlist { 16. } else { 18. }))
                    .text_color(if active { p.accent } else { p.ink_2 });
                if playlist {
                    div()
                        .size(px(28.))
                        .flex_shrink_0()
                        .rounded(px(7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(p.ink.opacity(0.065))
                        .child(icon)
                        .into_any_element()
                } else {
                    icon.into_any_element()
                }
            }))
            .child(div().flex_1().min_w_0().truncate().child(name.into()))
            .children(count.map(|count| {
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(p.ink_2)
                    .child(count)
            }))
            .on_click(
                cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
            )
    }

    pub(super) fn toggle_sidebar_group(&mut self, group: Group, cx: &mut Context<Self>) {
        let index = group as usize;
        let mut next = self.sidebar_collapsed;
        next[index] = !next[index];
        match self.library.set_json(SIDEBAR_GROUPS, &next) {
            Ok(_) => self.sidebar_collapsed = next,
            Err(error) => self.fail(error.to_string()),
        }
        cx.notify();
    }

    fn section(&self, group: Group, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        if self.settings.layout.sidebar_hidden {
            return div()
                .flex_shrink_0()
                .mx(px(14.))
                .my_2()
                .h(px(1.))
                .bg(p.line_soft);
        }
        let label = match group {
            Group::Library => "Library",
            Group::Collections => "Collections",
            Group::Playlists => "Playlists",
        };
        let index = group as usize;
        let closed = self.sidebar_collapsed[index];
        let count = matches!(group, Group::Playlists).then(|| self.playlists.len());
        div()
            .flex_shrink_0()
            .mt(px(13.))
            .mb(px(3.))
            .pl(px(13.))
            .h(px(25.))
            .flex()
            .items_center()
            .child(
                div()
                    .id(("sidebar-group", index))
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink_2)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(p.ink))
                    .child(
                        glyph(if closed {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        })
                        .size(px(14.))
                        .text_color(if closed {
                            p.accent
                        } else {
                            p.ink_2
                        }),
                    )
                    .child(label)
                    .children(count.map(|n| {
                        div()
                            .text_size(px(10.5))
                            .text_color(p.ink_3)
                            .child(n.to_string())
                    }))
                    .tooltip(move |window, cx| {
                        let action = if closed { "Show" } else { "Hide" };
                        gpui_component::tooltip::Tooltip::new(format!("{action} {label}"))
                            .build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_sidebar_group(group, cx);
                    })),
            )
    }

    /// The Collections heading, with a + to add more collections (Rated, Most played, …).
    fn collections_section(&self, cx: &mut Context<Self>) -> Div {
        if self.settings.layout.sidebar_hidden {
            return self.section(Group::Collections, cx);
        }
        let p = pal(cx);
        self.section(Group::Collections, cx)
            .group("collections-head")
            .justify_between()
            .pr(px(14.))
            .child(
                div()
                    .id("add-collection")
                    .size(px(20.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .opacity(0.76)
                    .group_hover("collections-head", |s| s.opacity(1.))
                    .map(|el| super::glass::hover_row(el, 10., cx))
                    .child(glyph("plus").size(px(13.)).text_color(p.ink_2))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new("Add a collection").build(window, cx)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_collections_menu(event.position, cx)
                        }),
                    ),
            )
    }

    pub(super) fn sidebar(
        &self,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let rail = self.settings.layout.sidebar_hidden;
        let floating = self.on_glass();
        // Windows and Linux glass: the sidebar floats as a pane, 8 px in from the window's
        // edges, with round corners and a soft shadow, as on the Mac.
        let pane = self.floating_glass();
        let width = if pane {
            width - super::SIDEBAR_INSET
        } else {
            width
        };
        // Folding or unfolding (Ctrl+B), it moves from the width it had to the new one.
        let (fold, from, since) = self.sidebar_fold;
        self.sidebar_drawn.set(width);
        // The icon strip always keeps every destination within reach.
        let visible = |group: Group| rail || !self.sidebar_collapsed[group as usize];
        let element = div()
            .w(px(width))
            .flex_shrink_0()
            // As a pane it stretches to the row's height, less its margin.
            .when(!pane, |el| el.h_full())
            .relative()
            .flex()
            .flex_col()
            .when(pane, |el| {
                super::glass::edge(
                    el.ml(px(super::SIDEBAR_INSET))
                        .mb(px(super::SIDEBAR_INSET))
                        .pt(px(6.))
                        .rounded(px(super::glass::LARGE))
                        .bg(super::glass::sidebar_fill(&p))
                        .overflow_hidden(),
                    super::glass::Lift::Mid,
                    cx,
                )
            })
            // macOS: the sidebar floats on glass from the window's top to its foot, the window
            // buttons in it.
            // Its rows keep clear of the glass's edges.
            .when(floating, |el| {
                el.pl(px(8.))
                    .pr(px(6.))
                    .pb(px(18.))
                    .child(super::glass::probe(
                        "sidebar",
                        (8., 8., 6., 8.),
                        true,
                        20.,
                        true,
                    ))
            })
            // The search field at the top, as on the Mac (with the sidebar folded, it sits in
            // the title bar).
            .when(
                !rail
                    && (self.settings.layout.player_on_top
                        || f32::from(super::widgets::content_size(window).width) < 920.)
                    && !self.settings.layout.search_hidden
                    && !self.big,
                |el| {
                    el.child(
                        div()
                            .px(px(10.))
                            .pt(px(4.))
                            .pb(px(8.))
                            .child(self.search_group(width - 20., true, false, false, window, cx)),
                    )
                },
            )
            // Everything above the bottom buttons scrolls together, so a short window never
            // pushes Settings and the others out of reach.
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .pt_1()
                    .when(rail, |el| el.gap_1())
                    .when(rail, |el| {
                        el.child(
                            rail_item(
                                "unfold-sidebar",
                                "menu",
                                None,
                                "Unfold the sidebar (Ctrl+B)".into(),
                                false,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sidebar();
                                cx.notify();
                            })),
                        )
                    })
                    .child(self.nav_item("nav-home", "Home", "home", Page::Home, cx))
                    .child(self.nav_item("nav-radio", "Radio", "radio", Page::Radio, cx))
                    .child(
                        self.nav_item("nav-favorites", "Favorites", "heart", Page::Favorites, cx)
                            .drag_over::<super::flow::DraggedTracks>(move |s, _, _, _| {
                                s.bg(p.accent_soft)
                            })
                            .on_drop(cx.listener(
                                |this, dragged: &super::flow::DraggedTracks, _, cx| {
                                    this.set_rating(&dragged.ids, 5);
                                    this.notify(if dragged.ids.len() == 1 {
                                        "Added to favorites.".to_string()
                                    } else {
                                        format!("Added {} songs to favorites.", dragged.ids.len())
                                    });
                                    cx.notify();
                                },
                            )),
                    )
                    .child(self.nav_item("nav-history", "History", "history", Page::History, cx))
                    .child(self.section(Group::Library, cx).when(!rail, |el| {
                        el.justify_between().pr(px(12.)).child(
                            icon_button(
                                "library-tools",
                                "more",
                                "Add music, import or fix your library",
                            )
                            .xsmall()
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.open_library_tools(window.mouse_position(), cx)
                                },
                            )),
                        )
                    }))
                    .when(visible(Group::Library), |el| {
                        el.child(self.nav_item("nav-songs", "Songs", "songs", Page::Songs, cx))
                        .child(self.nav_item("nav-albums", "Albums", "albums", Page::Albums, cx))
                        .child(self.nav_item("nav-artists", "Artists", "artists", Page::Artists, cx))
                        .child(self.nav_item("nav-folders", "Folders", "folder", Page::Folders, cx))
                        .child(self.nav_item("nav-sources", "Sources", "server", Page::Sources, cx))
                    })
                    .child(self.collections_section(cx))
                    .when(visible(Group::Collections), |el| {
                        el.child(self.nav_item(
                            "nav-recent",
                            "Recently added",
                            "recent",
                            Page::Recent,
                            cx,
                        ))
                        .children(
                            self.settings
                                .layout
                                .collections
                                .clone()
                                .into_iter()
                                .filter_map(|key| {
                                    let &(_, name, icon, _) = super::more_collection(&key)?;
                                    Some(self.nav_item(
                                        SharedString::from(format!("nav-collection-{key}")),
                                        name,
                                        icon,
                                        Page::Collection(key),
                                        cx,
                                    ))
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .child(if rail {
                        div()
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_1()
                            .child(self.section(Group::Playlists, cx).w(px(width - 28.)))
                            .child(
                                icon_button("new-playlist", "plus", "New playlist")
                                    .small()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_playlist_editor(None, vec![], None, window, cx);
                                    })),
                            )
                    } else {
                        self.section(Group::Playlists, cx)
                            .justify_between()
                            .pr_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(!self.playlists.is_empty(), |el| {
                                        el.child(
                                            icon_button(
                                                "playlist-search",
                                                "search",
                                                "Find a playlist",
                                            )
                                            .xsmall()
                                            .on_click(
                                                cx.listener(|this, _, window, cx| {
                                                    this.find_playlist(window, cx)
                                                }),
                                            ),
                                        )
                                    })
                                    .child(
                                        icon_button("new-playlist", "plus", "New playlist")
                                            .xsmall()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_playlist_editor(
                                                    None,
                                                    vec![],
                                                    None,
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    ),
                            )
                    })
                    .when(visible(Group::Playlists), |el| {
                        el.child(
                            div()
                                .id("playlists-list")
                                .flex_shrink_0()
                                .pb_2()
                                .when(rail, |el| el.flex().flex_col().gap_1())
                                .when(self.playlists.is_empty() && !rail, |el| {
                                    el.child(
                                        faint(
                                            "Save a search or a set of tracks and it will appear here.",
                                            cx,
                                        )
                                        .px_5()
                                        .py_1()
                                        .line_height(relative(1.45)),
                                    )
                                })
                                .children(sidebar_lists(&self.playlists, &self.home_pins).map(|playlist| {
                                    let glyph_name = if playlist.query.is_some() {
                                        "smart"
                                    } else {
                                        "playlist"
                                    };
                                    self.nav_entry(
                                        SharedString::from(format!("playlist-{}", playlist.id)),
                                        playlist.name.clone(),
                                        glyph_name,
                                        self.playlist_icon(
                                            &playlist.id,
                                            28.,
                                            cx,
                                        ),
                                        Page::Playlist(playlist.id.clone()),
                                        cx,
                                    )
                                    .when(!rail, |el| {
                                        let name = playlist.name.clone();
                                        el.tooltip(move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(name.clone())
                                                .build(window, cx)
                                        })
                                        .when(
                                            self.home_pins.contains(&playlist.id),
                                            |el| {
                                                el.child(
                                                    glyph("pin-fill").size(px(12.)).text_color(p.accent),
                                                )
                                            },
                                        )
                                    })
                                    // A music server's playlist: a small server icon, as its songs have.
                                    .when(
                                        playlist.server.is_some() && self.settings.server_mark && !rail,
                                        |el| {
                                            el.children(
                                                super::marks::playlist_source(playlist)
                                                    .and_then(|s| super::marks::mark(Some(&s), 11., cx))
                                                    .or_else(|| {
                                                        Some(
                                                            glyph("server")
                                                                .flex_shrink_0()
                                                                .size(px(11.))
                                                                .text_color(p.ink_3)
                                                                .into_any_element(),
                                                        )
                                                    }),
                                            )
                                        },
                                    )
                                    .on_mouse_down(MouseButton::Right, {
                                        let id = playlist.id.clone();
                                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                            this.open_playlist_menu(id.clone(), event.position, cx)
                                        })
                                    })
                                    // Songs dropped on it are added; not on a smart playlist, nor
                                    // one read-only on its server.
                                    .when(
                                        super::playlist_saves::takes_songs(playlist),
                                        |el| {
                                            let id = playlist.id.clone();
                                            el.drag_over::<super::flow::DraggedTracks>(
                                                move |s, _, _, _| s.bg(p.accent_soft),
                                            )
                                            .on_drop(cx.listener(
                                                move |this,
                                                      dragged: &super::flow::DraggedTracks,
                                                      _,
                                                      cx| {
                                                    let tracks = this
                                                        .library
                                                        .tracks_by_ids(&dragged.ids)
                                                        .unwrap_or_default();
                                                    this.add_to_playlist(&id, tracks);
                                                    cx.notify();
                                                },
                                            ))
                                        },
                                    )
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .py_2()
                    .relative()
                    .when(rail, |el| el.flex().flex_col().gap_1())
                    .when(pane, |el| {
                        let tint = super::glass::sidebar_fill(&p);
                        el.child(div().absolute().top(px(-15.)).left_0().right_0().h(px(16.))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(tint.opacity(0.), 0.),
                                linear_color_stop(tint, 1.),
                            )))
                    })
                    .child(div().mx(px(16.)).h(px(1.)).mb(px(6.)).bg(p.line_soft))
                    .when_some(self.scan.as_ref().filter(|_| rail), |el, scan| {
                        let cancel = self.cancel.clone();
                        let busy = if scan.scanned == 0 {
                            "Importing… Click to stop".to_string()
                        } else {
                            format!("Importing · {} files. Click to stop", scan.scanned)
                        };
                        el.child(
                            rail_item("importing", "import", None, busy.into(), true, cx).on_click(
                                move |_, _, _| {
                                    cancel.store(true, std::sync::atomic::Ordering::Relaxed)
                                },
                            ),
                        )
                    })
                    .when_some(self.scan.as_ref().filter(|_| !rail), |el, scan| {
                        let cancel = self.cancel.clone();
                        el.child(
                            div()
                                .mx_2()
                                .mb_1()
                                .px(px(10.))
                                .py_2()
                                // On glass a soft capsule, as the rows; the pane's corners
                                // less its inset.
                                .rounded(px(if p.glass {
                                    super::glass::LARGE - 8.
                                } else {
                                    super::glass::SMALL
                                }))
                                .bg(if p.glass {
                                    super::glass::capsule(&p, false)
                                } else {
                                    p.raised
                                })
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(if scan.scanned == 0 {
                                                    "Importing…".to_string()
                                                } else {
                                                    format!("Importing · {} files", scan.scanned)
                                                }),
                                        )
                                        .child(faint(scan.current.clone(), cx).truncate()),
                                )
                                .child(
                                    Button::new("cancel-import")
                                        .ghost()
                                        .xsmall()
                                        .label("Stop")
                                        .on_click(move |_, _, _| {
                                            cancel.store(true, std::sync::atomic::Ordering::Relaxed)
                                        }),
                                ),
                        )
                    })
                    .when(rail, |el| {
                        el.child(
                            rail_item(
                                "add-folder",
                                "folder",
                                None,
                                "Add music folder".into(),
                                false,
                                cx,
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.import_folder(window, cx)),
                            ),
                        )
                    })
                    .when(rail, |el| {
                        el.child(self.nav_item(
                            "nav-doctor",
                            "Fix my library",
                            "wrench",
                            Page::Doctor,
                            cx,
                        ))
                        .child(self.nav_item(
                            "nav-import",
                            "Import",
                            "import",
                            Page::Import,
                            cx,
                        ))
                    })
                    .child(self.nav_item("nav-sound", "Sound", "wave", Page::Sound, cx))
                    .child(self.nav_item(
                        "nav-settings",
                        "Settings",
                        "settings",
                        Page::Settings,
                        cx,
                    )),
            );
        // Only just after the fold: a sidebar drawn again later (after the big player) does
        // not move again.
        if fold == 0 || since.elapsed() > std::time::Duration::from_millis(300) {
            return element.into_any_element();
        }
        // The sidebar is drawn at its new width at once, inside a clip that opens or closes
        // to it: its rows keep their final layout, so no label runs through "S…", "Se…".
        let margin = if pane { super::SIDEBAR_INSET } else { 0. };
        let clip = div()
            .flex_shrink_0()
            .flex()
            .overflow_hidden()
            .when(!pane, |el| el.h_full())
            .child(element);
        super::motion::animate(clip, ("sidebar-fold", fold), 220, cx, move |el, t| {
            el.w(px(margin + from + (width - from) * t))
        })
    }

    pub(super) fn signal_path(&self, cx: &App) -> (String, String, bool) {
        let Some(item) = &self.playback.current else {
            return (String::new(), String::new(), false);
        };
        let track = &item.track;
        let source = quality(track);
        // A source's song whose kind of file its source did not say (a catalogue plugin's
        // search results): "Stream", not an empty start.
        let source = if source.trim().is_empty() && track.is_streamed() {
            "Stream".to_string()
        } else {
            source
        };
        // A song in an outside player: Needle's own output is closed while it plays.
        if let Some(now) = &self.playback.outside {
            let source = if source.is_empty() {
                "AAC".to_string()
            } else {
                source
            };
            return (
                source.clone(),
                format!(
                    "{source} · plays in {}'s own player, outside Needle's sound engine",
                    now.name
                ),
                false,
            );
        }
        if self.playback.output_rate == 0 {
            return (
                source.clone(),
                format!("{source} · the output opens when playback starts"),
                false,
            );
        }
        let rate = self.playback.output_rate as f64 / 1000.;
        let rate = if rate.fract() == 0. {
            format!("{rate:.0} kHz")
        } else {
            format!("{rate:.1} kHz")
        };
        let _ = cx;
        if self.playback.exclusive {
            (
                format!("{source} → Exclusive {rate}"),
                format!(
                    "{source} → no processing → WASAPI exclusive at {rate} → {}. Volume and ReplayGain are bypassed.",
                    self.playback.output
                ),
                true,
            )
        } else {
            let resampled = track.sample_rate as u32 != self.playback.output_rate;
            (
                // Short enough for the chip; the tooltip tells the whole path.
                format!("{source} → {rate}"),
                format!(
                    "{source} →{} {} → Windows mixer at {rate} → {}",
                    if resampled { " resampled →" } else { "" },
                    if self.playback.replay_gain {
                        "ReplayGain and volume"
                    } else {
                        "volume"
                    },
                    self.playback.output
                ),
                false,
            )
        }
    }

    /// Settings > Appearance > Lyrics under the player: the line being sung, in a strip across
    /// the window (at its foot, or under the title bar), on the back layer as the title bar
    /// is; the line is centred in the room right of `indent`. Only for a song with timed
    /// lyrics; a note while no line is sung.
    pub(super) fn player_lyrics(&self, indent: f32, cx: &App) -> Option<AnyElement> {
        let p = pal(cx);
        let line = self.sung_line()?;
        let text = div()
            .w_full()
            .px_6()
            .text_center()
            .truncate()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if line.is_some() { p.ink } else { p.ink_3 })
            .child(line.unwrap_or_else(|| "♪".into()));
        // Each new line fades in.
        let serial = self.lyric_line.map_or(0, |i| i as u64 + 1);
        Some(
            div()
                .id("player-lyrics")
                .h(px(LYRIC_STRIP))
                .flex_shrink_0()
                .pl(px(indent))
                .flex()
                .items_center()
                .bg(p.back)
                .child(super::motion::fade(
                    text,
                    ("player-lyric", serial),
                    220,
                    cx,
                    |el, f, _| el.opacity(f),
                ))
                .into_any_element(),
        )
    }

    /// Settings › Appearance › Lyrics under the player: the line being sung now (none between
    /// lines), or nothing when it is off or the song has no timed lyrics.
    pub(super) fn sung_line(&self) -> Option<Option<String>> {
        if !self.settings.player_lyrics {
            return None;
        }
        let current = self.playback.current.as_ref()?;
        let lyrics = match &self.lyrics {
            Some((id, Some(lyrics))) if *id == current.track.id && !lyrics.lines.is_empty() => {
                lyrics
            }
            _ => return None,
        };
        Some(
            self.lyric_line
                .and_then(|i| lyrics.lines.get(i))
                .map(|l| l.text.trim().to_string())
                .filter(|t| !t.is_empty()),
        )
    }

    pub(super) fn player_bar(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        // With the sung line under it, the bar gives up the room under its controls.
        let lyrics_under = !self.settings.layout.player_on_top && self.sung_line().is_some();
        let current = self.playback.current.as_ref().map(|i| i.track.clone());
        let wide = width > px(1180.);
        let (path, path_detail, exclusive) = self.signal_path(cx);
        // Where the playing song is from: its mark beside the format chip.
        let source_mark = self.playing_mark(cx);
        let floating = self.on_glass();
        div()
            .h(px(match (floating, lyrics_under) {
                (true, _) => 76.,
                (false, true) => 70.,
                (false, false) => 80.,
            }))
            .flex_shrink_0()
            .relative()
            // macOS: the player floats on its own pane of glass, clear of the window's edges, over
            // the page's foot (and takes the pointer there).
            .when(floating, |el| {
                el.occlude()
                    .mx(px(12.))
                    .mb(px(12.))
                    .mt(px(4.))
                    .rounded(px(28.))
                    .child(super::glass::probe(
                        "player",
                        (0., 0., 0., 0.),
                        false,
                        28.,
                        true,
                    ))
            })
            // The playing cover's colour glows in from the left.
            .bg(linear_gradient(
                90.,
                linear_color_stop(
                    super::motion::mix(
                        p.back,
                        p.glow.opacity(p.back.a),
                        if p.dark { 0.2 } else { 0.16 },
                    ),
                    0.,
                ),
                linear_color_stop(p.back, 0.55),
            ))
            // On glass the buttons keep well clear of its round ends.
            .px(px(if floating { 26. } else { 16. }))
            .flex()
            .items_center()
            .gap_4()
            // Now playing (right-click for the song's menu)
            .child(
                div()
                    .w(px(if wide { 380. } else { 250. }))
                    .when_some(current.clone(), |el, track| {
                        el.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                this.open_playing_menu(track.clone(), event.position, cx)
                            }),
                        )
                    })
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .id("open-big")
                            .relative()
                            .cursor_pointer()
                            .rounded(px(4.))
                            .hover(|s| s.opacity(0.85))
                            .active(|s| s.opacity(0.7))
                            .child(artwork(current.as_ref(), 56., cx))
                            .child(self.big_art_probe())
                            .tooltip(|window, cx| {
                                gpui_component::tooltip::Tooltip::new(super::widgets::keys(
                                    "Open the big player · Ctrl+P",
                                ))
                                .build(window, cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.big = true;
                                cx.notify();
                            })),
                    )
                    .child(match &current {
                        None => div()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(p.ink_2)
                                    .child("Nothing playing"),
                            )
                            .child(faint("Double-click a track to start.", cx)),
                        Some(track) => {
                            let album = self.album_target(track);
                            let artist = self.artist_target(track);
                            div()
                                .flex_shrink()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .id("now-title")
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .map(|el| {
                                            full_text(el, needle_core::video::shown_title(track))
                                        })
                                        .cursor_pointer()
                                        .hover(|s| s.underline())
                                        .child(needle_core::video::shown_title(track))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.navigate(album.clone(), window, cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .id("now-artist")
                                        .text_size(px(12.))
                                        .text_color(p.ink_2)
                                        .truncate()
                                        .map(|el| full_text(el, track.display_artist().to_string()))
                                        .cursor_pointer()
                                        .hover(|s| s.underline().text_color(p.ink))
                                        .child(track.display_artist().to_string())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.navigate(artist.clone(), window, cx)
                                        })),
                                )
                        }
                    })
                    .when_some(current.clone(), |el, track| {
                        el.child(self.favorite_button(track, cx))
                    }),
            )
            // Transport
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(self.transport_buttons(38., true, cx))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(620.))
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                faint(
                                    format_duration(if current.is_some() {
                                        self.playback.position
                                    } else {
                                        0.
                                    }),
                                    cx,
                                )
                                .w(px(40.))
                                .text_right(),
                            )
                            .child(self.seek_bar("seek-bar", current.is_none(), cx))
                            .child(
                                faint(
                                    current
                                        .as_ref()
                                        .map(|t| super::widgets::length(t.duration))
                                        .unwrap_or_else(|| "0:00".into()),
                                    cx,
                                )
                                .w(px(40.)),
                            ),
                    ),
            )
            // Output and volume: what is playing and how on top, the controls below it, so
            // the volume slider has room to be a useful length.
            .child(
                div()
                    .w(px(if wide { 380. } else { 300. }))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .justify_center()
                    .gap(px(4.))
                    .when(!path.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .children(source_mark)
                                .child(
                                    div()
                                        .id("signal-path")
                                        .mr_1()
                                        .px_2()
                                        .py(px(1.))
                                        .rounded(px(5.))
                                        .flex()
                                        .items_center()
                                        .gap(px(5.))
                                        .max_w_full()
                                        .text_size(px(11.))
                                        .text_color(if exclusive { p.accent } else { p.ink_2 })
                                        .bg(if exclusive { p.accent_soft } else { p.raised })
                                        .cursor_pointer()
                                        .child(
                                            glyph("signal").size(px(12.)).text_color(
                                                if exclusive { p.accent } else { p.ink_2 },
                                            ),
                                        )
                                        // The quality badge, then where the sound goes
                                        // (the hover keeps the exact format and the path).
                                        .child(
                                            match current.as_ref().and_then(super::badge::level) {
                                                Some(level) => div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.))
                                                    .min_w_0()
                                                    .child(super::badge::content(
                                                        &level,
                                                        11.,
                                                        if exclusive { p.accent } else { p.ink_2 },
                                                    ))
                                                    .children(path.split_once(" → ").map(
                                                        |(_, to)| {
                                                            div()
                                                                .truncate()
                                                                .child(format!("→ {to}"))
                                                        },
                                                    )),
                                                None => div().truncate().child(path.clone()),
                                            },
                                        )
                                        .tooltip(move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(
                                                path_detail.clone(),
                                            )
                                            .build(window, cx)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.navigate(Page::Settings, window, cx)
                                        })),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_1()
                            .child(self.loop_button(cx))
                            .child(self.volume_control(if wide { 150. } else { 110. }, cx))
                            .child(self.sound_button(cx))
                            .child(self.speakers_button(cx))
                            .child(self.lyrics_button(cx))
                            .child(self.mini_button(cx))
                            .child(self.queue_button(cx)),
                    ),
            )
    }

    /// The heart for the song playing.
    pub(super) fn favorite_button(
        &self,
        track: needle_core::model::Track,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let rating = self
            .tracks
            .iter()
            .find(|t| t.id == track.id)
            .map_or(track.rating, |t| t.rating);
        let favorite = self.hearted(&track, rating);
        div()
            .id("now-favorite")
            .size(px(28.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.raised_hover))
            .child(self.heart(
                &track.id,
                favorite,
                15.,
                if favorite { p.accent } else { p.ink_2 },
                cx,
            ))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(if favorite {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                })
                .build(window, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.press_heart(&track, rating);
                cx.notify();
            }))
    }

    /// The A–B loop: set A, then B, and that part repeats; again to clear it.
    pub(super) fn loop_button(&self, cx: &mut Context<Self>) -> Button {
        let p = pal(cx);
        let current = &self.playback.current;
        let looping = self.playback.loop_range.is_some();
        Button::new("ab-loop")
            .ghost()
            .with_size(px(BAR_ICON))
            .icon(icon("loop"))
            .when(looping || self.loop_start.is_some(), |b| {
                b.text_color(p.accent)
            })
            .disabled(current.is_none() || self.resting(super::resting::Tool::AbLoop))
            .tooltip(match self.rest_tip(super::resting::Tool::AbLoop) {
                Some(line) => line,
                None if looping => "A–B loop on · click to clear".into(),
                None if self.loop_start.is_some() => {
                    "Point A set · click again to set B and start looping".into()
                }
                None => "A–B loop · click to set point A".into(),
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.step_loop();
                cx.notify();
            }))
    }

    /// The A–B loop's next step: set A, set B and loop, or clear it.
    pub(super) fn step_loop(&mut self) {
        if self.playback.loop_range.is_some() {
            self.loop_start = None;
            self.player.send(Command::Loop(None));
        } else if let Some(a) = self.loop_start.take() {
            let b = self.playback.position;
            if b > a + 0.5 {
                self.player.send(Command::Loop(Some((a, b))));
                self.notify(format!(
                    "Looping {} – {}",
                    format_duration(a),
                    format_duration(b)
                ));
            } else {
                self.fail("Point B must come after point A.");
            }
        } else {
            self.loop_start = Some(self.playback.position);
            self.notify(format!(
                "Point A set at {}. Click the loop button again at point B.",
                format_duration(self.playback.position)
            ));
        }
    }

    /// Mutes, or puts back the volume from before.
    pub(super) fn toggle_mute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let volume = match self.muted_volume.take() {
            Some(v) => v,
            None => {
                self.muted_volume = Some(self.playback.volume.max(0.05));
                0.
            }
        };
        self.player.send(Command::Volume(volume));
        self.volume.update(cx, |s, cx| {
            s.set_value(super::widgets::volume_place(volume), window, cx)
        });
    }

    /// Opens the equalizer and sound tools (lit while any is on).
    pub(super) fn sound_button(&self, cx: &mut Context<Self>) -> Button {
        let p = pal(cx);
        icon_button("open-sound", "eq", "Equalizer and sound tools")
            .with_size(px(BAR_ICON))
            .when(
                self.settings.dsp.eq || !self.settings.dsp.is_transparent(),
                |b| b.text_color(p.accent),
            )
            .on_click(cx.listener(|this, _, window, cx| this.navigate(Page::Sound, window, cx)))
    }

    /// Chooses the speaker to play on (lit while one is used).
    pub(super) fn speakers_button(&self, cx: &mut Context<Self>) -> Button {
        let p = pal(cx);
        let speaker = self.current_speaker();
        icon_button(
            "open-speakers",
            "cast",
            match &speaker {
                Some(s) => format!("Playing on {}", s.name),
                None => "Play on another speaker".into(),
            },
        )
        .with_size(px(BAR_ICON))
        .ml_1()
        .when(speaker.is_some(), |b| b.text_color(p.accent))
        .on_click(cx.listener(|this, _, window, cx| {
            let position = window.mouse_position() - point(px(0.), px(14.));
            this.open_speaker_menu(position, cx)
        }))
    }

    /// Opens the mini player.
    pub(super) fn mini_button(&self, cx: &mut Context<Self>) -> Button {
        icon_button("open-mini", "mini", "Mini player · Ctrl+M")
            .with_size(px(BAR_ICON))
            .ml_1()
            .on_click(cx.listener(|this, _, window, cx| this.open_mini(window, cx)))
    }

    /// Shuffle, previous, play or pause, next, and repeat; `play` is the play button's size.
    /// Without `all`, only previous, play or pause, and next.
    fn transport_buttons(&self, play: f32, all: bool, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let playing = self.shows_playing();
        let repeat = self.playback.repeat;
        div()
            .flex()
            .items_center()
            .gap_2()
            .when(all, |el| {
                el.child(self.shuffle_button("shuffle", cx).small())
            })
            .child(
                icon_button("previous", "previous", "Previous · Ctrl+Left")
                    .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Previous))),
            )
            .child(
                div()
                    .id("play-pause")
                    .size(px(play))
                    .rounded_full()
                    .bg(p.ink)
                    .text_color(p.canvas)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.88))
                    // Pressed: shrink inside the same space so nothing around it moves.
                    .active(move |s| super::glass::press_round(s, play))
                    .child(
                        glyph(if playing { "pause" } else { "play" })
                            .size(px((play * 0.45).round()))
                            .text_color(p.canvas),
                    )
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(if playing {
                            "Pause · Space"
                        } else {
                            "Play · Space"
                        })
                        .build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_playback(cx))),
            )
            .child(
                icon_button("next", "next", "Next · Ctrl+Right")
                    .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Next))),
            )
            .when(all, |el| {
                el.child(
                    icon_button(
                        "repeat",
                        if repeat == Repeat::One {
                            "repeat-one"
                        } else {
                            "repeat"
                        },
                        match repeat {
                            Repeat::Off => "Repeat is off",
                            Repeat::All => "Repeating the queue",
                            Repeat::One => "Repeating this track",
                        },
                    )
                    .small()
                    .when(repeat != Repeat::Off, |b| b.text_color(p.accent))
                    .on_click(cx.listener(|this, _, _, _| {
                        let next = match this.playback.repeat {
                            Repeat::Off => Repeat::All,
                            Repeat::All => Repeat::One,
                            Repeat::One => Repeat::Off,
                        };
                        this.player.send(Command::Repeat(next));
                    })),
                )
            })
    }

    /// The shuffle button: shuffles the list on screen at once; or, with Shuffle stays on in
    /// Settings, turns shuffle on and off (lit while on), and the song playing goes on.
    pub(super) fn shuffle_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        if self.settings.shuffle_stays {
            let on = self.playback.shuffle;
            icon_button(
                id,
                "shuffle",
                if on {
                    "Shuffle is on"
                } else {
                    "Shuffle is off"
                },
            )
            .when(on, |b| b.text_color(pal(cx).accent))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_shuffle(cx)))
        } else {
            icon_button(id, "shuffle", "Shuffle this view")
                .disabled(self.tracks.is_empty())
                .on_click(cx.listener(|this, _, _, cx| this.play_view(0, true, cx)))
        }
    }

    /// Turns shuffle on or off (Shuffle stays on).
    pub(super) fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        let on = !self.playback.shuffle;
        self.player.send(Command::SetShuffle(on));
        self.playback.shuffle = on;
        cx.notify();
    }

    /// Mute and the volume slider (`slider` points long, or none at 0); the wheel over them
    /// changes it.
    pub(super) fn volume_control(&self, slider: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let volume_glyph = if self.playback.volume <= 0.001 {
            "volume-off"
        } else if super::widgets::volume_place(self.playback.volume) < 0.5 {
            "volume-low"
        } else {
            "volume"
        };
        div()
            .id("volume-area")
            .flex()
            .items_center()
            .gap_1()
            // The wheel over the volume changes it, while Needle is the active window.
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, window, cx| {
                if this.playback.exclusive
                    || this.resting(super::resting::Tool::Volume)
                    || !window.is_window_active()
                {
                    return;
                }
                let steps = match event.delta {
                    // A wheel: one step per notch.
                    ScrollDelta::Lines(lines) => lines.y.signum(),
                    // A touchpad: steps as the fingers travel.
                    ScrollDelta::Pixels(pixels) => {
                        this.volume_scroll += f32::from(pixels.y) / 40.;
                        let whole = this.volume_scroll.trunc();
                        this.volume_scroll -= whole;
                        whole
                    }
                };
                if steps != 0. {
                    this.nudge_volume(steps * 0.05, window, cx);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                icon_button(
                    "mute",
                    volume_glyph,
                    if self.playback.exclusive {
                        "Exclusive output: use your device's volume".to_string()
                    } else if let Some(line) = self.rest_tip(super::resting::Tool::Volume) {
                        // The song's player keeps its own volume: the system's volume works.
                        line
                    } else {
                        "Mute".to_string()
                    },
                )
                .with_size(px(BAR_ICON))
                .disabled(self.playback.exclusive || self.resting(super::resting::Tool::Volume))
                .on_click(cx.listener(|this, _, window, cx| this.toggle_mute(window, cx))),
            )
            .when(slider > 0., |el| {
                let off = self.playback.exclusive || self.resting(super::resting::Tool::Volume);
                el.child(
                    super::widgets::volume_line(
                        self.playback.volume,
                        Slider::new(&self.volume).w(px(slider)).disabled(off),
                        off,
                        cx,
                    )
                    .w(px(slider)),
                )
            })
    }

    /// Opens and closes the lyrics beside the page.
    fn lyrics_button(&self, cx: &mut Context<Self>) -> Button {
        let lyrics_open = self.settings.show_inspector && self.panel == Panel::Lyrics;
        Button::new("lyrics-toggle")
            .ghost()
            .with_size(px(BAR_ICON))
            .ml_1()
            .icon(icon("lyrics"))
            .selected(lyrics_open)
            // Open: in the accent.
            .when(lyrics_open, |b| b.text_color(pal(cx).accent))
            .tooltip(super::widgets::keys("Lyrics · Ctrl+L"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_panel(Panel::Lyrics);
                cx.notify();
            }))
    }

    /// Opens and closes the queue beside the page; songs dropped on it join the queue.
    pub(super) fn queue_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let queue_open = self.settings.show_inspector && self.panel == Panel::Queue;
        div()
            .id("queue-drop")
            .rounded(px(6.))
            .drag_over::<super::flow::DraggedTracks>(move |s, _, _, _| s.bg(p.accent_soft))
            .on_drop(
                cx.listener(|this, dragged: &super::flow::DraggedTracks, _, _| {
                    let tracks = this.library.tracks_by_ids(&dragged.ids).unwrap_or_default();
                    this.enqueue(tracks);
                }),
            )
            .child(
                Button::new("queue-toggle")
                    .ghost()
                    .with_size(px(BAR_ICON))
                    .ml_1()
                    .icon(icon("queue"))
                    .selected(queue_open)
                    .when(queue_open, |b| b.text_color(p.accent))
                    .tooltip(super::widgets::keys("Queue · Ctrl+J"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_panel(Panel::Queue);
                        cx.notify();
                    })),
            )
    }

    /// The search field (unless hidden in Settings) and the command palette button. With
    /// `above`, the field sits at the bottom of the window and its suggestions open upward.
    pub(super) fn search_group(
        &self,
        search_width: f32,
        narrow: bool,
        above: bool,
        palette: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let search_focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let rule = self
            .explanation
            .as_deref()
            .is_some_and(|e| e.starts_with("Matches rule"))
            && !self.search_text(cx).is_empty();
        let field = !self.settings.layout.search_hidden;
        let glass_field = self.on_glass();
        let empty = self.search.read(cx).value().is_empty();
        let compact = search_width < 300.;
        let show_all = !empty && !rule && self.page != Page::Search;
        div()
            .flex()
            .items_center()
            .gap_2()
            .when(field, |el| {
                el.child(
                    self.suggestion_keys(div().id("search-field"), cx)
                        .relative()
                        // One clean field: our own fill, edge, and height; the input inside
                        // draws no box of its own.
                        .h(px(if compact{34.}else{37.}))
                        .rounded(px(if glass_field || p.glass { 19. } else { 12. }))
                        // macOS: a capsule of glass, as in macOS's own toolbars.
                        .when(glass_field, |el| el.glass())
                        .when(!glass_field, |el| {
                            let fill=if search_focused {super::motion::mix(p.raised,p.accent,0.055)}else{p.raised};
                            el.bg(linear_gradient(120.,linear_color_stop(fill.opacity(0.93),0.),linear_color_stop(fill.opacity(0.64),1.)))
                               .when(!search_focused,|el|el.hover(|s|s.bg(p.raised_hover).border_color(p.line)))
                        })
                        .border_1()
                        .border_color(if search_focused {
                            p.accent.opacity(0.88)
                        } else if glass_field {
                            gpui::transparent_black()
                        } else if p.glass {
                            p.ink.opacity(0.14)
                        } else {
                            p.line_soft
                        })
                        .flex()
                        .items_center()
                        .w(px(search_width))
                        .flex_shrink_0()
                        .children(self.suggestion_list(px(search_width.max(420.)), above, cx))
                        .child(
                            Input::new(&self.search)
                                .appearance(false)
                                .cleanable(true)
                                .prefix(glyph("search").size(px(if compact{15.}else{17.})).text_color(if search_focused || !empty {p.accent}else{p.ink_2}))
                                .when(!compact && empty && !search_focused && !rule,|input|input.suffix(
                                    div().px(px(7.)).py(px(1.)).rounded(px(6.)).border_1().border_color(p.line)
                                        .text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(p.ink_2).child(super::widgets::keys("Ctrl + F"))))
                                .when(show_all,|input|input.suffix(div().id("all-music-results")
                                    .flex().items_center().gap_1().px_2().h(px(23.)).rounded_full().cursor_pointer().text_color(p.accent)
                                    .text_size(px(11.5)).font_weight(FontWeight::MEDIUM).bg(p.accent_soft).hover(|s|s.bg(p.accent.opacity(0.21)))
                                    .when(!compact,|el|el.child("Search all"))
                                    .child(glyph(if compact{"globe"}else{"chevron-right"}).size(px(13.)).text_color(p.accent))
                                    .tooltip(|w,cx|gpui_component::tooltip::Tooltip::new("Search all music instead of filtering this list").build(w,cx))
                                    .on_click(cx.listener(|this,_,window,cx|{
                                        cx.stop_propagation();
                                        this.search_all_music(window,cx);
                                    }))))
                                .when(rule, |el| {
                                    el.suffix(
                                        div()
                                            .px(px(6.))
                                            .rounded(px(4.))
                                            .bg(p.accent_soft)
                                            .text_size(px(11.))
                                            .text_color(p.accent)
                                            .child("Rule"),
                                    )
                                }),
                        ),
                )
            })
            .when(palette, |el| {
                el.child(
                    div()
                        .id("open-palette")
                        .occlude()
                        .h(px(28.))
                        .px_2()
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(p.ink_3)
                        .hover(|s| s.bg(p.raised).text_color(p.ink))
                        .flex_shrink_0()
                        // On macOS the shortcut text starts with the same ⌘, so the icon only
                        // stands alone.
                        .when(!cfg!(target_os = "macos") || narrow, |el| {
                            el.child(glyph("command").size(px(14.)).text_color(p.ink_3))
                        })
                        .when(!narrow, |el| el.child(super::widgets::keys("Ctrl K")))
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new(
                                "Command palette: go anywhere, do anything",
                            )
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx))),
                )
            })
    }

    /// Back, Forward, and the command palette in one small rounded group, as on the Mac.
    fn nav_group(&self, narrow: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        div()
            .id("nav-group")
            .occlude()
            .flex_shrink_0()
            .h(px(32.))
            .px(px(4.))
            .rounded(px(16.))
            .bg(if p.dark {
                hsla(0., 0., 1., 0.055)
            } else {
                hsla(0., 0., 0., 0.04)
            })
            .border_1()
            .border_color(if p.dark {
                hsla(0., 0., 1., 0.06)
            } else {
                hsla(0., 0., 0., 0.06)
            })
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                icon_button("back", "chevron-left", "Back · Alt+Left")
                    .small()
                    .disabled(self.back.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx))),
            )
            .child(
                icon_button("forward", "chevron-right", "Forward · Alt+Right")
                    .small()
                    .disabled(self.forward.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.go_forward(window, cx);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("open-palette")
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(px(13.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .text_color(p.ink_3)
                    .hover(|s| s.bg(p.raised_hover).text_color(p.ink))
                    .child(glyph("command").size(px(13.)).text_color(p.ink_2))
                    .when(!narrow, |el| el.child("Ctrl K"))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(
                            "Command palette: go anywhere, do anything · Ctrl+K",
                        )
                        .build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.open_palette(window, cx))),
            )
    }

    /// The title bar's corner above the sidebar: the logo, the name, and the fold button.
    fn title_corner(&self, corner: f32, hidden: bool, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let rail = hidden && self.settings.layout.compact_sidebar;
        let mac = cfg!(target_os = "macos");
        div()
            .w(px(corner))
            .flex_shrink_0()
            .h_full()
            .when(rail && !mac, |el| el.justify_center())
            // The mark sits over the sidebar's rows' icons; the fold button's right edge lines
            // up with the search field under it.
            .when(!rail || mac, |el| el.pl(px(18.)).pr(px(10.)))
            // Room for macOS's window buttons, left of the logo.
            .when(mac, |el| el.pl(px(MAC_BUTTONS)))
            .flex()
            .items_center()
            .gap(px(9.))
            // On macOS a folded sidebar's corner holds only the window buttons.
            .when(!(mac && hidden), |el| {
                el.child(glyph("logo").size(px(25.)).text_color(p.accent))
            })
            // Not on macOS, where the window buttons take the room (the menu bar names it).
            .when(!hidden && !mac, |el| {
                el.child(
                    super::widgets::display("Needle", 21.)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.ink),
                )
            })
            .when(!hidden && mac, |el| el.child(div().flex_1()))
            // Not over the big player, where the sidebar is not shown. A round glass button of
            // the player's family, as tall as the search field's row (owner's point 18).
            .when(!rail && !self.big, |el| {
                const FOLD: f32 = 32.;
                el.child(
                    super::big_card::big_glass(div(), FOLD / 2., cx)
                        .id("toggle-sidebar")
                        .size(px(FOLD))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        // Its own press, not the title bar's (Windows would take it as a drag).
                        .occlude()
                        .hover(|s| s.opacity(0.86))
                        .active(|s| super::glass::press_round(s, FOLD))
                        .child(glyph("panel").size(px(15.)).text_color(p.ink))
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(if hidden {
                                "Show the sidebar (Ctrl+B)"
                            } else {
                                "Fold the sidebar (Ctrl+B)"
                            })
                            .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_sidebar();
                            cx.notify();
                        })),
                )
            })
    }

    /// The title bar with the player in it, as in Apple Music: the controls on the left, the
    /// playing song and its time in the middle, and the volume, lyrics, and queue on the right.
    /// The player in the title bar (Settings › Appearance › Layout), in the floating bar's
    /// family: the transport with Play in the listener's style, the song straight on the bar
    /// (the cover, the name, each artist a link, the seek line in the listener's style with
    /// both times and the quality badge, the heart), the tools in one pill of glass with the
    /// volume after a thin divider. Every button claims its own press; the free parts are
    /// the title bar's (they drag, a double click maximises). As the room runs out, in this
    /// order: the artists, the loop, Sound and Play on, the times and the badge, shuffle,
    /// repeat and the mini player, the volume line, the heart; the name shortens last.
    fn top_player(&self, corner: f32, hidden: bool, width: f32, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let current = self.playback.current.as_ref().map(|i| i.track.clone());
        let buttons = if cfg!(target_os = "macos") {
            0.
        } else {
            WINDOW_BUTTONS
        };
        let room = width - corner - buttons;
        let artists = room >= 1100.;
        let wide = room >= 910.;
        let times = room >= 820.;
        let shorter = room < 740.;
        let tight = room < 640.;
        let bare = room < 600.;
        let line = p.ink.opacity(0.1);
        let divider = move || {
            div()
                .w(px(1.))
                .h(px(26.))
                .mx(px(8.))
                .flex_shrink_0()
                .bg(line)
        };
        let position = if current.is_some() {
            self.playback.position
        } else {
            0.
        };
        let duration = current.as_ref().map_or(0., |t| t.duration);
        let known = duration > 0. && !self.length_unknown();
        let time = |text: String| {
            super::lists::even_digits(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.))
                    .text_color(p.ink_3)
                    .child(text),
            )
        };
        let style = self.big_opts.style().to_string();
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .child(self.title_corner(corner, hidden, cx))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    // macOS Liquid Glass: the buttons on a capsule of glass.
                    .when(self.on_glass(), |el| {
                        el.ml_2().pr_2().py(px(4.)).rounded(px(22.)).glass()
                    })
                    // Each group claims the mouse, or Windows takes presses there (on the
                    // sliders too) as the title bar's, and never reports letting go.
                    .occlude()
                    .child(self.nav_group(!wide, cx))
                    .child(div().w(px(6.)))
                    .child(self.top_transport(!shorter, &style, cx)),
            )
            .child(divider())
            // The song, straight on the bar.
            // The song takes its room first (up to 560 px); the free middle what is left.
            .child(
                div()
                    .flex_basis(px(560.))
                    .flex_shrink()
                    .min_w(px(160.))
                    .max_w(px(560.))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .occlude()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .id("open-big")
                                    .flex_shrink_0()
                                    .when_some(current.clone(), |el, track| {
                                        el.on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, event: &MouseDownEvent, _, cx| {
                                                    this.open_playing_menu(
                                                        track.clone(),
                                                        event.position,
                                                        cx,
                                                    )
                                                },
                                            ),
                                        )
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.85))
                                    .child(super::widgets::artwork_rounded(
                                        current.as_ref(),
                                        40.,
                                        9.,
                                        cx,
                                    ))
                                    .tooltip(|window, cx| {
                                        gpui_component::tooltip::Tooltip::new(super::widgets::keys(
                                            "Open the big player · Ctrl+P",
                                        ))
                                        .build(window, cx)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.big = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .child(match &current {
                                        None => div()
                                            .text_size(px(12.5))
                                            .text_color(p.ink_2)
                                            .child("Nothing playing")
                                            .into_any_element(),
                                        Some(track) => {
                                            let album = self.album_target(track);
                                            let title = needle_core::video::shown_title(track);
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .id("top-now-title")
                                                        .min_w_0()
                                                        .flex_shrink_0()
                                                        .max_w_full()
                                                        .text_size(px(13.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .truncate()
                                                        .map(|el| full_text(el, title.clone()))
                                                        .cursor_pointer()
                                                        .hover(|s| s.underline())
                                                        .child(title)
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.navigate(
                                                                    album.clone(),
                                                                    window,
                                                                    cx,
                                                                )
                                                            },
                                                        )),
                                                )
                                                .when(artists, |el| {
                                                    el.child(
                                                        self.artist_links(
                                                            "top-now-artist",
                                                            track,
                                                            track.display_artist().to_string(),
                                                            p.ink_2,
                                                            cx,
                                                        )
                                                        .flex_shrink()
                                                        .text_size(px(12.)),
                                                    )
                                                })
                                                .into_any_element()
                                        }
                                    })
                                    .child(
                                        div()
                                            .h(px(14.))
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .when(times, |el| {
                                                el.child(time(if current.is_some() {
                                                    format_duration(position)
                                                } else {
                                                    String::new()
                                                }))
                                            })
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .items_center()
                                                    .child(self.wave_seek_bar(
                                                        "top-seek",
                                                        current.is_none(),
                                                        14.,
                                                        cx,
                                                    )),
                                            )
                                            .when(times, |el| {
                                                el.child(time(if known {
                                                    format!(
                                                        "-{}",
                                                        format_duration(
                                                            (duration - position).max(0.)
                                                        )
                                                    )
                                                } else {
                                                    String::new()
                                                }))
                                                .children(self.quality_pill("top-badge", cx))
                                            }),
                                    ),
                            )
                            .when_some(current.clone().filter(|_| !bare), |el, track| {
                                el.child(self.favorite_button(track, cx).occlude())
                            }),
                    ),
            )
            // The free middle: the title bar's (it drags the window).
            .child(div().flex_1().min_w(px(8.)).h_full())
            // The tools in one pill of glass, the volume after a thin divider.
            .child(
                super::big_card::big_glass(div(), 19., cx)
                    .id("top-tools")
                    .occlude()
                    .flex_shrink_0()
                    .h(px(38.))
                    .px(px(8.))
                    .mr_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(wide, |el| el.child(self.loop_button(cx)))
                    .child(self.lyrics_button(cx))
                    .child(self.queue_button(cx))
                    .when(wide, |el| {
                        el.child(self.speakers_button(cx))
                            .child(self.sound_button(cx))
                    })
                    .when(!shorter, |el| el.child(self.mini_button(cx)))
                    .child(
                        div()
                            .w(px(1.))
                            .h(px(18.))
                            .mx(px(6.))
                            .flex_shrink_0()
                            .bg(line),
                    )
                    .child(self.volume_control(if tight { 0. } else { 54. }, cx)),
            )
    }

    /// The top player's transport: shuffle, previous, Play (the listener's style, the accent),
    /// next, repeat; shuffle and repeat in the accent while on.
    fn top_transport(&self, all: bool, style: &str, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let repeat = self.playback.repeat;
        div()
            .flex()
            .items_center()
            .gap_1()
            .when(all, |el| {
                el.child(self.shuffle_button("shuffle", cx).small())
            })
            .child(
                icon_button("previous", "previous", "Previous · Ctrl+Left")
                    .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Previous))),
            )
            .child(div().mx(px(2.)).child(self.big_play(style, 38., cx)))
            .child(
                icon_button("next", "next", "Next · Ctrl+Right")
                    .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Next))),
            )
            .when(all, |el| {
                el.child(
                    icon_button(
                        "repeat",
                        if repeat == Repeat::One {
                            "repeat-one"
                        } else {
                            "repeat"
                        },
                        match repeat {
                            Repeat::Off => "Repeat is off",
                            Repeat::All => "Repeating the queue",
                            Repeat::One => "Repeating this track",
                        },
                    )
                    .small()
                    .when(repeat != Repeat::Off, |b| b.text_color(p.accent))
                    .on_click(cx.listener(|this, _, _, _| {
                        let next = match this.playback.repeat {
                            Repeat::Off => Repeat::All,
                            Repeat::All => Repeat::One,
                            Repeat::One => Repeat::Off,
                        };
                        this.player.send(Command::Repeat(next));
                    })),
                )
            })
    }

    /// With the player in the title bar: the search field and command palette button along
    /// the bottom of the window.
    pub(super) fn search_strip(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let width = f32::from(super::widgets::content_size(window).width);
        div()
            .h(px(48.))
            .flex_shrink_0()
            .px_4()
            .flex()
            .items_center()
            .bg(p.back)
            .child(self.search_group(
                (width - 200.).clamp(140., 520.),
                width < 1100.,
                true,
                true,
                window,
                cx,
            ))
    }

    pub(super) fn toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let toast = self.toast.as_ref()?;
        let p = pal(cx);
        Some(
            div()
                .absolute()
                // Above the player bar (or the search field, with the player on top); in the
                // big player, at the top, clear of its controls.
                .when(self.big, |el| el.top(px(104.)))
                .when(!self.big, |el| {
                    el.bottom(px(if !self.settings.layout.player_on_top {
                        100.
                    } else if self.settings.layout.search_hidden {
                        24.
                    } else {
                        68.
                    }))
                })
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("toast")
                        .occlude()
                        // While the pointer rests on it, it stays (its life goes on after).
                        .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                            if let Some(toast) = &mut this.toast {
                                match (*hovered, toast.hovered.take()) {
                                    (true, _) => toast.hovered = Some(std::time::Instant::now()),
                                    (false, Some(since)) => toast.shown += since.elapsed(),
                                    (false, None) => {}
                                }
                            }
                        }))
                        .max_w(px(560.))
                        .pl_4()
                        .pr_2()
                        .py_2()
                        .map(|el| super::glass::pane(el, 10., 18., cx.theme().popover, cx))
                        .when(toast.error, |el| el.border_color(p.danger.opacity(0.5)))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            glyph(if toast.error { "alert" } else { "info" })
                                .size(px(16.))
                                .text_color(if toast.error { p.danger } else { p.accent }),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                // Wrapped text needs its own width or it is measured as one line.
                                div()
                                    .w_full()
                                    .text_size(px(13.))
                                    .line_height(relative(1.4))
                                    .child(toast.text.clone()),
                            ),
                        )
                        .child(
                            icon_button("dismiss-toast", "close", "Dismiss")
                                .xsmall()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.dismiss_toast(cx);
                                    cx.notify();
                                })),
                        )
                        .map(|el| match toast.leaving {
                            // It fades out where it is, quicker than it came.
                            Some(_) => super::motion::fade(
                                el,
                                ElementId::Name(format!("toast-out-{:?}", toast.entered).into()),
                                super::TOAST_OUT_MS,
                                cx,
                                |el, t, _| el.opacity(1. - t),
                            ),
                            None => super::motion::fade(
                                el,
                                ElementId::Name(format!("toast-{:?}", toast.entered).into()),
                                240,
                                cx,
                                |el, f, m| el.opacity(f).mt(px(8. * (1. - m))),
                            ),
                        }),
                ),
        )
    }
}

/// A name that may be cut short with an ellipsis: its tip shows it in full.
pub(super) fn full_text(el: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    el.tooltip(move |window, cx| {
        gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
    })
}

/// The sidebar folded to a strip of icons, as in Apple Music.
pub(super) const RAIL: f32 = 60.;

/// The room Needle's own window buttons take at the title bar's right, on Windows and Linux.
/// (the glass pill: three 42 px buttons and its 12 px margin).
const WINDOW_BUTTONS: f32 = 138.;

/// macOS: the room its window buttons take at the title bar's left (they end near 70 px; see
/// `traffic_light_position`), with a clear gap after them.
const MAC_BUTTONS: f32 = 92.;

/// One icon of the folded sidebar: its name shows as a tip, and the page shown is marked by
/// a soft square and a short accent bar at the strip's edge.
fn rail_item(
    id: impl Into<ElementId>,
    glyph_name: &'static str,
    picture: Option<AnyElement>,
    name: SharedString,
    active: bool,
    cx: &App,
) -> Stateful<Div> {
    let p = pal(cx);
    let glass = p.back.a < 1.;
    div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .size(px(40.))
        .mx_auto()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        // Windows and Linux glass: a light capsule marks the page, as in the sidebar's rows.
        .when(p.glass, |el| {
            el.rounded_full()
                .when(active, |el| {
                    el.bg(selection(&p)).child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(13.))
                            .h(px(14.))
                            .w(px(3.))
                            .rounded_full()
                            .bg(p.accent),
                    )
                })
                .when(!active, |el| {
                    el.active(move |s| s.bg(super::glass::press_fill(&p)))
                        .map(|el| super::glass::hover_row(el, 20., cx))
                })
        })
        .when(!p.glass, |el| {
            el.rounded(px(8.))
                .when(active, |el| {
                    el.bg(p.accent_soft).child(
                        div()
                            .absolute()
                            .left(px(-(RAIL - 40.) / 2.))
                            .top(px(11.))
                            .w(px(3.))
                            .h(px(18.))
                            .rounded(px(2.))
                            .bg(p.accent),
                    )
                })
                .when(!active, |el| {
                    el.hover(|s| s.bg(p.raised.opacity(0.6)))
                        .active(|s| s.bg(p.raised))
                })
        })
        .child(picture.unwrap_or_else(|| {
            glyph(glyph_name)
                .size(px(18.))
                .text_color(if active {
                    p.accent
                } else if glass {
                    p.ink
                } else {
                    p.ink_2
                })
                .into_any_element()
        }))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(super::widgets::keys(&name)).build(window, cx)
        })
}

#[cfg(test)]
mod sidebar_tests {
    use super::sidebar_lists;
    use needle_core::model::Playlist;

    #[test]
    fn pins_lead_the_sidebar_without_reordering_the_library() {
        let lists = ["a", "b", "c", "d"].map(|id| Playlist {
            id: id.into(),
            ..Default::default()
        });
        let pins = ["c", "missing", "b", "c"].map(String::from);
        let order = |pins: &[String]| {
            sidebar_lists(&lists, pins)
                .map(|list| list.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(order(&pins), ["c", "b", "a", "d"]);
        assert_eq!(order(&[]), ["a", "b", "c", "d"]);
    }
}
