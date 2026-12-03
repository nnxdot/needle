//! Apple Music in Settings › Library › Music servers: one row in the shape of a server's (the
//! sign-in, or how the library is doing). Apple Music has no place of its own: its music is in
//! the library (Songs, Albums, Artists, Playlists, Home), marked with its mark (DESIGN part 9).
use super::{
    AppView, pal,
    widgets::{count, faint, meta, small_button},
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants};

/// "just now", "5 min ago", "3 h ago", "2 days ago".
fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

impl AppView {
    /// The Apple Music row in Settings › Library, beside the music servers: its mark, its name,
    /// one line, the control; signed in, Update now and Sign out under it, and the one note.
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
        // Under the row's words, in its text column.
        let under = |el: Div| el.pl(px(32.));
        if !view.signed_in() {
            let detail = if view.signing_in {
                "Finish signing in in Apple's window."
            } else {
                "Not signed in. Your Apple Music library shows with your own songs."
            };
            return am_card(
                detail,
                Some(
                    small_button(
                        "am-sign-in",
                        if view.signing_in {
                            "Signing in…"
                        } else {
                            "Sign in…"
                        },
                    )
                    .primary()
                    .disabled(view.signing_in)
                    .on_click(cx.listener(|_, _, _, cx| {
                        super::apple_music::sign_in();
                        cx.notify();
                    }))
                    .into_any_element(),
                ),
                cx,
            )
            .when_some(view.problem.clone(), |el, problem| {
                el.child(under(meta(problem, cx).text_color(p.danger)))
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
        am_card(&line, None, cx)
            .child(under(
                div()
                    .flex()
                    .gap_2()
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
            ))
            .when_some(view.sync_problem(), |el, problem| {
                el.child(under(meta(problem, cx).w_full().text_color(p.danger)))
            })
            .child(under(
                faint(
                    "Songs play from Apple Music, up to 256 kbps AAC. They cannot be kept on this computer or saved as files.",
                    cx,
                )
                .w_full(),
            ))
            .into_any_element()
    }
}

/// A card that starts as a settings row: Apple Music's mark and name, one line, the control.
fn am_card(line: &str, control: Option<AnyElement>, cx: &App) -> Div {
    super::widgets::card(cx).flex().flex_col().gap_2().child(
        div()
            .flex()
            .items_center()
            .gap_6()
            .child(super::widgets::row_label("Apple Music", line, cx))
            .children(control.map(|c| div().flex_shrink_0().child(c))),
    )
}
