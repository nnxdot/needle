//! Apple Music in Settings › Library › Music servers (the sign-in row, or how the library is
//! doing), and the Apple Music page: its songs as Needle's song list, its albums and playlists,
//! and its home shelves.
use super::{
    AppView, Page, pal,
    widgets::{count, faint, meta, small_button, strong},
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants};
use needle_core::apple_music::source as am;

/// The Apple Music page's choices.
const TABS: [&str; 4] = ["Songs", "Albums", "Playlists", "For you"];

/// "just now", "5 min ago", "3 h ago", "2 days ago".
fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

fn apple_music_page() -> Page {
    Page::Source {
        plugin: am::ID.into(),
        name: am::NAME.into(),
    }
}

impl AppView {
    /// The Apple Music row in Settings › Library, beside the music servers.
    pub(super) fn apple_music_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let view = super::apple_music::view();
        // Not on this system, not set up in this build, or no network: one line, and only
        // what can work.
        if let Some(line) = view.blocked() {
            let again = (view.on_system && view.token == super::am_token::TokenState::NoNetwork)
                .then(|| {
                    small_button("am-try-again", "Try again").on_click(cx.listener(
                        |_, _, _, cx| {
                            super::apple_music::check_again();
                            cx.notify();
                        },
                    ))
                });
            return super::widgets::setting_row("Apple Music", line, div().children(again), cx)
                .into_any_element();
        }
        if !view.signed_in() {
            let detail = if view.signing_in {
                "Finish signing in in Apple's window."
            } else {
                "Not signed in. Your Apple Music library shows with your own songs."
            };
            return super::widgets::card(cx)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_6()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .children(super::marks::mark(
                                            Some(&apple_source()),
                                            14.,
                                            cx,
                                        ))
                                        .child(strong("Apple Music")),
                                )
                                .child(meta(detail, cx)),
                        )
                        .child(
                            small_button(
                                "am-sign-in",
                                if view.signing_in {
                                    "Signing in…"
                                } else {
                                    "Sign in"
                                },
                            )
                            .primary()
                            .disabled(view.signing_in)
                            .on_click(cx.listener(|_, _, _, cx| {
                                super::apple_music::sign_in();
                                cx.notify();
                            })),
                        ),
                )
                .when_some(view.problem.clone(), |el, problem| {
                    el.child(meta(problem, cx).text_color(p.danger))
                })
                .into_any_element();
        }
        let status = view.status.clone().unwrap_or_default();
        let line = if status.syncing {
            "Getting your Apple Music library…".to_string()
        } else {
            let when = status
                .last_sync
                .map(|at| format!(" · updated {}", ago(chrono::Utc::now().timestamp() - at)))
                .unwrap_or_default();
            format!("Signed in. {} songs{when}.", count(status.songs))
        };
        super::widgets::card(cx)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(super::marks::mark(Some(&apple_source()), 14., cx))
                    .child(strong("Apple Music")),
            )
            .child(meta(line, cx))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        small_button("am-show", "Show library").on_click(cx.listener(
                            |this, _, window, cx| this.navigate(apple_music_page(), window, cx),
                        )),
                    )
                    .child(
                        small_button("am-sync", "Update now")
                            .ghost()
                            .disabled(status.syncing)
                            .tooltip("Get your Apple Music library again")
                            .on_click(cx.listener(|_, _, _, cx| {
                                super::apple_music::update_now();
                                cx.notify();
                            })),
                    )
                    .child(
                        small_button("am-out", "Sign out")
                            .ghost()
                            .tooltip("Its songs stay, marked missing, until you sign in again.")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(error) = super::apple_music::sign_out() {
                                    this.fail(format!("{error:#}"));
                                }
                                cx.notify();
                            })),
                    ),
            )
            .when_some(view.sync_problem(), |el, problem| {
                el.child(meta(problem, cx).w_full().text_color(p.danger))
            })
            .child(
                faint(
                    "Songs play from Apple Music, up to 256 kbps AAC. They cannot be kept on this computer or saved as files.",
                    cx,
                )
                .w_full(),
            )
            .into_any_element()
    }

    /// The Apple Music page's strip under its title: how it is doing, and its four choices.
    pub(super) fn source_strip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_apple_music_page() {
            return None;
        }
        let view = super::apple_music::view();
        let status = view.status.clone().unwrap_or_default();
        let line = if !view.signed_in() {
            "Not signed in. Sign in in Settings › Library.".to_string()
        } else if status.syncing {
            "Getting your Apple Music library…".to_string()
        } else {
            status
                .last_sync
                .map(|at| format!("Updated {}", ago(chrono::Utc::now().timestamp() - at)))
                .unwrap_or_else(|| "Not updated yet".into())
        };
        let weak = cx.entity().downgrade();
        Some(
            div()
                .px_6()
                .pb_3()
                .flex()
                .items_center()
                .gap_3()
                .child(super::widgets::segmented(
                    "am-tabs",
                    &TABS,
                    self.cat.source_tab,
                    cx,
                    move |index, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.cat.source_tab = index;
                            match index {
                                1 | 2 => this.load_source_library(am::ID),
                                3 => {
                                    this.cat.home_asked = None;
                                    this.load_catalogue_home();
                                }
                                _ => {}
                            }
                            cx.notify();
                        });
                    },
                ))
                .child(div().flex_1())
                .child(faint(line, cx))
                .when(view.signed_in(), |el| {
                    el.child(
                        small_button("am-page-sync", "Update now")
                            .ghost()
                            .disabled(status.syncing)
                            .on_click(cx.listener(|this, _, _, cx| {
                                super::apple_music::update_now();
                                this.load_source_library(am::ID);
                                cx.notify();
                            })),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn is_apple_music_page(&self) -> bool {
        matches!(&self.page, Page::Source { plugin, .. } if plugin == am::ID)
    }

    /// The Apple Music page on Albums, Playlists or For you (Songs is Needle's own list).
    pub(super) fn source_tab_body(&self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_apple_music_page() || self.cat.source_tab == 0 {
            return None;
        }
        let content = (width - 48.).max(200.);
        if self.cat.source_tab == 3 {
            let shelves: Vec<AnyElement> = self
                .catalogue_home_shelves(Some(am::ID), cx)
                .into_iter()
                .collect();
            let body = if shelves.is_empty() {
                div()
                    .px_6()
                    .child(meta(
                        "Nothing here yet. Play some music in Apple Music.",
                        cx,
                    ))
                    .into_any_element()
            } else {
                div().children(shelves).into_any_element()
            };
            return Some(
                div()
                    .id("am-for-you")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(40.) + self.foot_room())
                    .child(body)
                    .into_any_element(),
            );
        }
        let Some(library) = self.cat.library.get(am::ID) else {
            let line = self
                .cat
                .library_error
                .get(am::ID)
                .map(|e| super::catalogue_ui::plain_error(am::NAME, e))
                .unwrap_or_else(|| "Loading…".into());
            return Some(div().px_6().child(meta(line, cx)).into_any_element());
        };
        let tiles: Vec<AnyElement> = if self.cat.source_tab == 1 {
            library
                .albums
                .iter()
                .enumerate()
                .map(|(i, a)| self.album_tile(40_000 + i, a, cx).into_any_element())
                .collect()
        } else {
            library
                .playlists
                .iter()
                .enumerate()
                .map(|(i, l)| self.playlist_tile(41_000 + i, l, cx).into_any_element())
                .collect()
        };
        if tiles.is_empty() {
            let none = if self.cat.source_tab == 1 {
                "No albums in your Apple Music library."
            } else {
                "No playlists in your Apple Music library."
            };
            return Some(div().px_6().child(meta(none, cx)).into_any_element());
        }
        let columns = ((content + 20.) / (150. + 20.)).floor().max(1.) as usize;
        let mut rows = vec![];
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            let row: Vec<AnyElement> = tiles.by_ref().take(columns).collect();
            rows.push(div().flex().gap(px(20.)).children(row));
        }
        Some(
            div()
                .id("am-grid")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_6()
                .pb(px(40.) + self.foot_room())
                .flex()
                .flex_col()
                .gap_6()
                .children(rows)
                .into_any_element(),
        )
    }
}

fn apple_source() -> needle_core::catalogue::ItemSource {
    needle_core::catalogue::ItemSource {
        id: am::ID.into(),
        name: am::NAME.into(),
        mark: None,
        kind: needle_core::catalogue::SourceKind::BuiltIn,
    }
}
