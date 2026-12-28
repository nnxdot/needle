use super::{
    AppView, Event, pal,
    widgets::{
        card, faint, glyph, heading, icon, meta, row_label, segmented, setting_row, small_button,
        strong,
    },
};
use anyhow::Result;
use gpui::{prelude::*, *};
use gpui_component::{Disableable, Sizable, button::ButtonVariants, input::Input, switch::Switch};
use needle_core::{
    integrations::{self, SecretKind, SecretSource, ServiceState},
    query,
};

/// Settings sections: name and icon.
pub const SETTINGS_TABS: [(&str, &str); 10] = [
    ("Playback", "speaker"),
    ("Sound", "eq"),
    ("Library", "folder"),
    ("Appearance", "palette"),
    ("Online services", "globe"),
    ("Discord", "discord"),
    ("Stems", "stems"),
    ("Plugins", "plugin"),
    ("Your data", "import"),
    ("Keyboard", "command"),
];

impl AppView {
    fn section_title(&self, title: &str, description: &str, cx: &App) -> Div {
        self.titled(title, description, false, cx)
    }

    /// The first group on a settings page, right under the page title.
    fn lead_title(&self, title: &str, description: &str, cx: &App) -> Div {
        self.titled(title, description, true, cx)
    }

    fn titled(&self, title: &str, description: &str, first: bool, cx: &App) -> Div {
        // The first section of a settings page shares the page's name; don't repeat it.
        let repeat = SETTINGS_TABS
            .get(self.settings_tab)
            .is_some_and(|(tab, _)| *tab == title);
        div()
            .when(!repeat && !first, |el| el.mt(px(26.)))
            .when(repeat, |el| el.mt_1())
            .when(first && !repeat, |el| el.mt(px(8.)))
            .mb_1()
            .flex()
            .flex_col()
            .gap_1()
            .when(!repeat, |el| {
                el.child(heading(title.to_string()).text_size(px(16.)))
            })
            .when(!description.is_empty(), |el| {
                el.child(meta(description.to_string(), cx).w_full())
            })
    }

    /// A settings card that opens with an arrow: its header (icon, name, one line, and what is
    /// set now on the right) and, while open, `body` under a line.
    pub(super) fn expander(
        &self,
        id: &'static str,
        title: &str,
        description: &str,
        trailing: Option<AnyElement>,
        body: impl FnOnce(&mut Context<Self>) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let open = self.settings_open.contains(id);
        card(cx)
            .px_0()
            .py_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(SharedString::from(format!("open-{id}")))
                    .px(px(14.))
                    .py(px(12.))
                    .flex()
                    .items_center()
                    .gap_4()
                    .cursor_pointer()
                    .rounded(px(7.))
                    .hover(|s| s.bg(p.raised.opacity(0.5)))
                    .child(row_label(title, description, cx))
                    .children(trailing)
                    .child(
                        glyph(if open {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        })
                        .size(px(14.))
                        .text_color(p.ink_2),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.settings_open.remove(id) {
                            this.settings_open.insert(id);
                        }
                        cx.notify();
                    })),
            )
            .when(open, |el| {
                el.child(
                    div()
                        .border_t_1()
                        .border_color(p.line_soft)
                        .pl(px(46.))
                        .pr(px(14.))
                        .py(px(12.))
                        .child(body(cx)),
                )
            })
    }

    /// The first group's name on a settings page, right under the page title.
    fn first_title(&self, title: &str) -> Div {
        div().mt(px(8.)).mb_1().child(heading(title.to_string()))
    }

    fn service_line(&self, state: &ServiceState, cx: &App) -> Div {
        let p = pal(cx);
        let text = match (&state.user, state.source, &state.rejected) {
            (_, _, Some(reason)) => format!("Needs signing in again · {reason}"),
            (Some(user), Some(SecretSource::Environment), _) => {
                format!("{user} · set by an environment variable")
            }
            (Some(user), _, _) => format!("Signed in as {user}"),
            (None, Some(SecretSource::Environment), _) => "Set by an environment variable".into(),
            (None, Some(_), _) if state.configured => "Key saved".into(),
            _ => "Not connected".into(),
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(if state.rejected.is_some() {
                        p.danger
                    } else if state.configured {
                        p.success
                    } else {
                        p.line
                    }),
            )
            .child(meta(text, cx))
    }

    /// Settings › Online services › Connections: whether the servers Needle talked to agreed
    /// post-quantum encryption, all in one line; opened, each server on its own.
    fn connections_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let summary = needle_core::tls::summary();
        let seen = needle_core::tls::connections();
        self.expander(
            "connections",
            "Connections",
            &summary,
            None,
            move |cx| {
                if seen.is_empty() {
                    return meta("Needle has not made a secure connection yet.", cx)
                        .into_any_element();
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(seen.into_iter().map(|s| {
                        div()
                            .flex()
                            .flex_col()
                            .child(strong(s.host.clone()))
                            .child(meta(s.line(), cx))
                    }))
                    .into_any_element()
            },
            cx,
        )
    }

    fn services(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let status = self
            .service_status
            .clone()
            // Read on another thread (`refresh_services`); blank for the moment until then.
            .unwrap_or_default();
        let summary = self.scrobble_summary.clone();
        let from_env = |s: &ServiceState| s.source == Some(SecretSource::Environment);
        let lastfm = status.lastfm.clone();
        let listenbrainz = status.listenbrainz.clone();
        let acoustid = status.acoustid.clone();
        let busy = self.service_busy;
        div()
            .flex()
            .flex_col()
            .when_some(status.store_error.clone(), |el, error| {
                el.child(meta(format!("{} could not be read: {error}", needle_core::integrations::STORE_NAME), cx).text_color(p.danger).py_2())
            })
            // Last.fm
            .child(
                card(cx)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_6()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(strong("Last.fm"))
                                    .child(self.service_line(&lastfm, cx)),
                            )
                            .when(!lastfm.configured && self.lastfm_pending.is_none(), |el| {
                                // With Needle's own Last.fm key built in, there is nothing to
                                // fill in: Connect goes straight to Last.fm's page.
                                if status.lastfm_app.configured {
                                    el.child(
                                        small_button("lastfm-connect", if busy { "Opening…" } else { "Connect" })
                                            .primary()
                                            .disabled(busy)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.lastfm_begin(cx);
                                                cx.notify();
                                            })),
                                    )
                                } else {
                                    el.child(self.connect_button("lastfm", cx))
                                }
                            })
                            .when(lastfm.configured && !from_env(&lastfm), |el| {
                                el.child(small_button("lastfm-out", "Sign out").ghost().on_click(cx.listener(|this, _, _, cx| {
                                    this.service_job(|| integrations::lastfm_sign_out().map(|_| "Signed out of Last.fm.".into()));
                                    cx.notify();
                                })))
                            })
                            .child(
                                Switch::new("lastfm-enable")
                                    .checked(self.settings.lastfm_enabled)
                                    .disabled(!lastfm.configured)
                                    .tooltip("Scrobble qualified listens to Last.fm")
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.settings.lastfm_enabled = *checked;
                                        this.persist_settings();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(!lastfm.configured && (self.settings_open.contains("lastfm") || self.lastfm_pending.is_some()), |el| {
                        if let Some(pending) = &self.lastfm_pending {
                            let url = pending.auth_url.clone();
                            el.child(
                                div()
                                    .p_3()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(p.line_soft)
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(meta("Approve Needle in the Last.fm page that just opened, then press Continue.", cx))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(small_button("lastfm-continue", if busy { "Checking…" } else { "Continue" }).primary().disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                                                this.lastfm_continue();
                                                cx.notify();
                                            })))
                                            .child(small_button("lastfm-reopen", "Open the page again").ghost().on_click(move |_, _, cx| cx.open_url(&url)))
                                            .child(small_button("lastfm-cancel", "Cancel").ghost().on_click(cx.listener(|this, _, _, cx| {
                                                this.lastfm_pending = None;
                                                cx.notify();
                                            }))),
                                    ),
                            )
                        } else {
                            el.when(!status.lastfm_app.configured, |el| {
                                el.child(meta("Needs a Last.fm API account: make one at last.fm/api/account/create, then paste its key and shared secret.", cx).line_height(relative(1.45)))
                                    .child(div().flex().gap_2().child(Input::new(&self.lastfm_key).small().flex_1()).child(Input::new(&self.lastfm_secret).small().flex_1()))
                            })
                            .child(
                                div().child(
                                    small_button("lastfm-sign-in", if busy { "Opening…" } else { "Sign in with Last.fm" })
                                        .icon(icon("external"))
                                        .disabled(busy)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.lastfm_begin(cx);
                                            cx.notify();
                                        })),
                                ),
                            )
                        }
                    })
                    .when_some(summary.as_ref().map(|s| s.lastfm.clone()), |el, queue| self.queue_summary(el, "lastfm", queue, cx)),
            )
            .child(setting_row(
                "Fix artist names for scrobbles",
                "Scrobble Apple Music's spelling of an artist (KiiiKiii for 키키). Your files stay as they are.",
                Switch::new("scrobble-corrections").checked(self.settings.scrobble_corrections).on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.settings.scrobble_corrections = *checked;
                    this.persist_settings();
                    cx.notify();
                })),
                cx,
            ))
            // ListenBrainz
            .child(
                card(cx)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_6()
                            .child(div().flex_1().flex().flex_col().gap_1().child(strong("ListenBrainz")).child(self.service_line(&listenbrainz, cx)))
                            .when(!listenbrainz.configured, |el| el.child(self.connect_button("listenbrainz", cx)))
                            .when(listenbrainz.configured && !from_env(&listenbrainz), |el| {
                                el.child(small_button("lb-out", "Sign out").ghost().on_click(cx.listener(|this, _, _, cx| {
                                    this.service_job(|| integrations::listenbrainz_sign_out().map(|_| "Signed out of ListenBrainz.".into()));
                                    cx.notify();
                                })))
                            })
                            .child(
                                Switch::new("listenbrainz-enable")
                                    .checked(self.settings.listenbrainz_enabled)
                                    .disabled(!listenbrainz.configured)
                                    .tooltip("Submit qualified listens to ListenBrainz")
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.settings.listenbrainz_enabled = *checked;
                                        this.persist_settings();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(!listenbrainz.configured && self.settings_open.contains("listenbrainz"), |el| {
                        el.child(meta("Paste the user token from listenbrainz.org/settings.", cx)).child(
                            div()
                                .flex()
                                .gap_2()
                                .child(Input::new(&self.listenbrainz_token).small().flex_1())
                                .child(small_button("lb-sign-in", if busy { "Checking…" } else { "Connect" }).disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                                    let token = this.listenbrainz_token.read(cx).value().trim().to_string();
                                    if token.is_empty() {
                                        return this.fail("Paste your ListenBrainz user token first.");
                                    }
                                    this.service_job(move || integrations::listenbrainz_sign_in(&token).map(|user| format!("Connected to ListenBrainz as {user}.")));
                                    cx.notify();
                                }))),
                        )
                    })
                    .when_some(summary.as_ref().map(|s| s.listenbrainz.clone()), |el, queue| self.queue_summary(el, "listenbrainz", queue, cx)),
            )
            // AcoustID
            .child(
                card(cx)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_6()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(strong("AcoustID"))
                                    .child(meta("Identifies songs by their sound.", cx))
                                    .child(self.service_line(&acoustid, cx)),
                            )
                            .when(!acoustid.configured, |el| el.child(self.connect_button("acoustid", cx)))
                            .when(acoustid.configured && !from_env(&acoustid), |el| {
                                el.child(small_button("acoustid-clear", "Remove key").ghost().on_click(cx.listener(|this, _, _, cx| {
                                    this.service_job(|| integrations::clear_secret(SecretKind::AcoustidKey).map(|_| "AcoustID key removed.".into()));
                                    cx.notify();
                                })))
                            }),
                    )
                    .when(!acoustid.configured && self.settings_open.contains("acoustid"), |el| {
                        el.child(meta("Needs a free application key from acoustid.org.", cx)).child(
                            div()
                                .flex()
                                .gap_2()
                                .child(Input::new(&self.acoustid_key).small().flex_1())
                                .child(small_button("acoustid-save", "Save key").on_click(cx.listener(|this, _, _, cx| {
                                    let key = this.acoustid_key.read(cx).value().trim().to_string();
                                    if key.is_empty() {
                                        return this.fail("Paste your AcoustID application key first.");
                                    }
                                    this.service_job(move || integrations::save_secret(SecretKind::AcoustidKey, &key).map(|_| "AcoustID key saved.".into()));
                                    cx.notify();
                                }))),
                        )
                    }),
            )
            .child(faint(format!("Keys and sessions are stored in {}, never in your library or its exports. Environment variables override them.", needle_core::integrations::STORE_NAME), cx).line_height(relative(1.45)).pt_2())
    }

    /// "Connect" on a service's card: opens its sign-in form under it (and closes it again).
    fn connect_button(&self, id: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.settings_open.contains(id);
        let button = small_button(
            SharedString::from(format!("connect-{id}")),
            if open { "Cancel" } else { "Connect" },
        );
        if open {
            button.ghost()
        } else {
            button.primary()
        }
        .on_click(cx.listener(move |this, _, _, cx| {
            if !this.settings_open.remove(id) {
                this.settings_open.insert(id);
            }
            cx.notify();
        }))
    }

    fn queue_summary(
        &self,
        el: Div,
        service: &'static str,
        queue: integrations::QueueSummary,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        if queue.pending == 0 && queue.failed == 0 && queue.sign_in_required.is_none() {
            return el.when(queue.sent > 0, |el| {
                el.child(faint(format!("{} listens sent", queue.sent), cx))
            });
        }
        let mut parts = vec![];
        if queue.pending > 0 {
            parts.push(format!("{} waiting to send", queue.pending));
        }
        if queue.failed > 0 {
            parts.push(format!("{} failed", queue.failed));
        }
        let details = self
            .scrobble_problems
            .as_ref()
            .filter(|(shown, _)| *shown == service)
            .map(|(_, problems)| problems.clone());
        // The buttons under the text where both do not fit in the card.
        el.child(super::widgets::text_and_button(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(meta(parts.join(" · "), cx).flex_none())
                .when_some(
                    queue.sign_in_required.clone().or(queue.last_error.clone()),
                    |el, error| {
                        el.child(
                            faint(error, cx)
                                .text_color(p.danger)
                                .truncate()
                                .flex_1()
                                .min_w_0(),
                        )
                    },
                ),
            div()
                .flex()
                .items_center()
                .gap_3()
                // What went wrong, song by song: one reason for every listen (a refused
                // sign-in) is not the same as a few that the network dropped.
                .child(
                    small_button(
                        SharedString::from(format!("problems-{service}")),
                        if details.is_some() {
                            "Hide details"
                        } else {
                            "Details"
                        },
                    )
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let open = this
                            .scrobble_problems
                            .as_ref()
                            .is_some_and(|(s, _)| *s == service);
                        this.scrobble_problems = if open {
                            None
                        } else {
                            integrations::scrobble_problems(&this.library, service, 20)
                                .ok()
                                .map(|problems| (service, problems))
                        };
                        cx.notify();
                    })),
                )
                .when(queue.failed > 0, |el| {
                    el.child(
                        small_button(
                            SharedString::from(format!("retry-{service}")),
                            "Retry failed",
                        )
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let library = this.library.clone();
                            this.service_job(move || {
                                let n =
                                    integrations::retry_failed_scrobbles(&library, Some(service))?;
                                // Now, not at the next minute: the answer shows at once.
                                integrations::flush_scrobbles(
                                    &library,
                                    &integrations::Credentials::load(),
                                )?;
                                Ok(format!("Tried {n} failed listens again."))
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        small_button(
                            SharedString::from(format!("clear-{service}")),
                            "Clear failed",
                        )
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let library = this.library.clone();
                            this.service_job(move || {
                                integrations::clear_failed_scrobbles(&library, Some(service))
                                    .map(|n| format!("Cleared {n} failed listens."))
                            });
                            cx.notify();
                        })),
                    )
                }),
        ))
        .when_some(details, |el, problems| {
            el.child(scrobble_problems_view(&problems, cx))
        })
    }

    /// Artists' logos come from fanart.tv: Needle has a key, and a person may use their own,
    /// as on the Mac.
    fn fanart_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let control = if self.fanart_own {
            small_button("fanart-remove", "Remove your key")
                .ghost()
                .disabled(self.service_busy)
                .on_click(cx.listener(|this, _, _, cx| {
                    let library = this.library.clone();
                    this.service_job(move || {
                        integrations::clear_secret(SecretKind::FanartKey)?;
                        // What the last key was given (or refused) is asked again.
                        needle_core::media::forget_fanart(&library)?;
                        Ok("Your fanart.tv key is removed. Needle uses its own.".into())
                    });
                    cx.notify();
                }))
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(180.))
                        .child(Input::new(&self.fanart_key).small()),
                )
                .child(
                    small_button("fanart-save", "Save")
                        .disabled(self.service_busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let key = this.fanart_key.read(cx).value().trim().to_string();
                            if key.is_empty() {
                                return this.fail("Paste your fanart.tv key first.");
                            }
                            this.fanart_key
                                .update(cx, |field, cx| field.set_value("", window, cx));
                            let library = this.library.clone();
                            this.service_job(move || {
                                integrations::save_secret(SecretKind::FanartKey, &key)?;
                                needle_core::media::forget_fanart(&library)?;
                                Ok("fanart.tv key saved.".into())
                            });
                            cx.notify();
                        })),
                )
                .into_any_element()
        };
        setting_row(
            "Artists' logos",
            "From fanart.tv. Needle has a key; yours is optional.",
            control,
            cx,
        )
    }

    fn service_job(&mut self, job: impl FnOnce() -> Result<String> + Send + 'static) {
        self.service_busy = true;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = job();
            let _ = sender.send(match result {
                Ok(message) => Event::Notice(message),
                Err(e) => Event::Error(format!("{e:#}")),
            });
            let _ = sender.send(Event::ServicesChanged);
        });
    }

    fn lastfm_begin(&mut self, cx: &mut Context<Self>) {
        let key = self.lastfm_key.read(cx).value().trim().to_string();
        let secret = self.lastfm_secret.read(cx).value().trim().to_string();
        let credentials = integrations::Credentials::load();
        let key = if key.is_empty() {
            credentials.lastfm_api_key.clone()
        } else {
            key
        };
        let secret = if secret.is_empty() {
            credentials.lastfm_secret.clone()
        } else {
            secret
        };
        if key.is_empty() || secret.is_empty() {
            return self.fail("Enter your Last.fm API key and shared secret first.");
        }
        self.service_busy = true;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(match integrations::lastfm_begin(&key, &secret) {
                Ok(pending) => Event::LastfmPending(pending),
                Err(e) => Event::Error(format!("Last.fm: {e:#}")),
            });
            let _ = sender.send(Event::ServicesChanged);
        });
    }

    fn lastfm_continue(&mut self) {
        let Some(pending) = self.lastfm_pending.clone() else {
            return;
        };
        self.service_busy = true;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let event = match integrations::lastfm_complete(&pending) {
                Ok(user) => Event::LastfmSignedIn(user),
                Err(e) if integrations::is_not_yet_authorized(&e) => {
                    Event::Error("Last.fm hasn't received your approval yet. Approve Needle in the browser, then press Continue.".into())
                }
                Err(e) => Event::Error(format!("Last.fm: {e:#}")),
            };
            let _ = sender.send(event);
            let _ = sender.send(Event::ServicesChanged);
        });
    }

    pub(super) fn settings_view(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let weak = cx.entity().downgrade();
        let device = |id: SharedString,
                      name: String,
                      selected: bool,
                      value: Option<String>,
                      cx: &mut Context<Self>| {
            div()
                .id(id)
                .h(px(36.))
                .px_3()
                .rounded(px(6.))
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .when(selected, |el| el.bg(p.raised))
                .hover(|s| s.bg(p.raised))
                .child(glyph("speaker").size(px(16.)).text_color(if selected {
                    p.accent
                } else {
                    p.ink_3
                }))
                .child(div().flex_1().truncate().text_size(px(13.)).child(name))
                .when(selected, |el| {
                    el.child(glyph("check").size(px(16.)).text_color(p.accent))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.output_device = value.clone();
                    this.configure();
                    cx.notify();
                }))
        };
        let shortcuts = [
            ("Space", "Play or pause"),
            ("Ctrl + ← / →", "Previous or next track"),
            ("← / →", "Seek 10 seconds"),
            ("Ctrl + ↑ / ↓", "Volume"),
            ("↑ / ↓, Shift", "Move or extend the selection"),
            ("Enter", "Play the selection"),
            ("Ctrl + K", "Open the command palette"),
            ("Ctrl + F", "Search"),
            ("Shift + Enter", "Play next"),
            ("Ctrl + Enter", "Add to queue"),
            ("Ctrl + E", "Edit tags"),
            ("Ctrl + D", "Favorite"),
            ("Ctrl + J", "Show the queue"),
            ("Ctrl + L", "Show the lyrics"),
            ("Ctrl + B", "Show or hide the sidebar"),
            ("Ctrl + O", "Add a music folder"),
            ("Ctrl + P", "Big player"),
            ("Ctrl + M", "Mini player"),
            ("F11", "Full screen player"),
            ("Ctrl + 1 – 7", "Sidebar pages"),
            ("Ctrl + ,", "Settings"),
            ("Alt + ← or Backspace", "Go back"),
        ];
        // Playback's list of outputs, under Exclusive output: an opening card, with the one in
        // use on its right.
        let device_name = self
            .current_speaker()
            .map(|s| s.name.clone())
            .or_else(|| self.settings.output_device.clone())
            .unwrap_or_else(|| "System default".into());
        let output_devices = self.expander(
            "output-device",
            "Output device",
            "Choose where Needle plays audio.",
            Some(
                meta(device_name, cx)
                    .max_w(px(if width < 825. { 158. } else { 220. }))
                    .truncate()
                    .into_any_element(),
            ),
            |cx| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(device(
                        "device-default".into(),
                        "System default".into(),
                        self.settings.output_device.is_none(),
                        None,
                        cx,
                    ))
                    .children(self.current_speaker().map(|s| {
                        device(
                            "device-speaker".into(),
                            format!("{} ({} speaker)", s.name, s.kind.label()),
                            true,
                            Some(s.device_name()),
                            cx,
                        )
                    }))
                    .children(self.output_devices.iter().enumerate().map(|(i, name)| {
                        device(
                            format!("device-{i}").into(),
                            name.clone(),
                            self.settings.output_device.as_ref() == Some(name),
                            Some(name.clone()),
                            cx,
                        )
                    }))
                    .child(
                        div().pt_2().child(
                            small_button("refresh-devices", "Look for outputs again")
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.list_output_devices();
                                    cx.notify();
                                })),
                        ),
                    )
                    .into_any_element()
            },
            cx,
        );
        let tab = self.settings_tab;
        let compact = width < 825.;
        let nav_width = if compact { 64. } else { 202. };
        let section_width = (width - nav_width - 1.).clamp(320., 836.);
        let inset = if section_width < 625. { 20. } else { 32. };
        let nav = self.preferences_rail(compact, nav_width, cx);
        let content = div()
            .id("settings-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.settings_scroll)
            .pb(self.foot_room())
            .child(
                div()
                    // A fixed width for a given viewport, so every
                    // section is sized at it. Without one GPUI sizes sections at their narrowest,
                    // counts wrapped paragraphs as one line, and the rows below overlap them.
                    .w(px(section_width))
                    .px(px(inset))
                    .pt(px(if compact{16.}else{22.}))
                    .pb_16()
                    .flex()
                    .flex_col()
                    .child(self.preferences_heading(section_width-2.*inset,cx))
                    // Playback
                    .when(tab == 0, |el| {
                        el
                    // The video picture's Low data mode (DESIGN part 19), where a picture shows:
                    // the page's first row (the owner's choice), a plain row with no heading, and
                    // a group's room under it before "Sound output".
                    .when(super::video_ui::offered(), |el| {
                        el.child(div().mt(px(8.)).child(setting_row(
                            "Low data mode",
                            "Use lower-resolution video to save data.",
                            Switch::new("low-data").checked(needle_core::video_quality::low_data()).on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Err(error) = needle_core::video_quality::set_low_data(&this.library, *checked) {
                                    this.fail(error.to_string());
                                }
                                cx.notify();
                            })),
                            cx,
                        )))
                        .child(self.section_title("Sound output", "", cx))
                    })
                    .when(!super::video_ui::offered(), |el| el.child(self.first_title("Sound output")))
                    // Exclusive output is WASAPI's, so Windows only.
                    .children(self.setting_marker("exclusive",cx))
                    .when(cfg!(windows), |el| el.child(self.rest_wrap(super::resting::Tool::Speakers, setting_row(
                        "Exclusive output",
                        "Each file at its own sample rate. Volume and ReplayGain are bypassed.",
                        Switch::new("exclusive").checked(self.settings.exclusive).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.exclusive = *checked;
                            this.configure();
                            cx.notify();
                        })),
                        cx,
                    ), cx)))
                    .children(self.setting_marker("output-device",cx))
                    .child(output_devices)
                    .children(self.speaker_timing_view(cx))
                    .child(self.section_title("Playing", "", cx))
                    .children(self.setting_marker("gain",cx))
                    .child(setting_row(
                        "ReplayGain",
                        "Evens out loudness using measured or tagged gain, with peak protection.",
                        Switch::new("replay-gain").checked(self.settings.replay_gain).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.replay_gain = *checked;
                            this.configure();
                            cx.notify();
                        })),
                        cx,
                    ))
                    // A part under a choice opens and closes with it (2.1.0 item 7).
                    .children(super::motion::reveal("album-gain", self.settings.replay_gain, cx, |cx| {
                        setting_row(
                            "Keep album dynamics",
                            "Album gain where an album is measured, so quiet songs stay quiet.",
                            Switch::new("album-gain").checked(self.settings.album_gain).on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.album_gain = *checked;
                                this.configure();
                                cx.notify();
                            })),
                            cx,
                        )
                        .into_any_element()
                    }))
                    .children(self.setting_marker("fade",cx))
                    .child(self.rest_wrap(super::resting::Tool::Crossfade, setting_row(
                        "Crossfade",
                        "Overlap songs in a mix. Albums stay gapless.",
                        segmented(
                            "crossfade",
                            &["Off", "2 s", "4 s", "6 s", "8 s", "12 s"],
                            [0., 2., 4., 6., 8., 12.].iter().position(|v| (*v - self.settings.crossfade).abs() < 0.1).unwrap_or(0),
                            cx,
                            {
                                let weak = weak.clone();
                                move |index, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.settings.crossfade = [0., 2., 4., 6., 8., 12.][index];
                                        this.configure();
                                        cx.notify();
                                    });
                                }
                            },
                        ),
                        cx,
                    ), cx))
                    .children(super::motion::reveal("smart-mix", self.settings.crossfade > 0., cx, |cx| {
                        setting_row(
                            "Smart mixes",
                            "The fade starts where the music ends and lasts whole bars.",
                            Switch::new("smart-mix").checked(self.settings.smart_mix).on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.smart_mix = *checked;
                                this.configure();
                                cx.notify();
                            })),
                            cx,
                        )
                        .into_any_element()
                    }))
                    .children(self.setting_marker("shuffle",cx))
                    .child(setting_row(
                        "Shuffle stays on",
                        "Keep the current song playing when you toggle shuffle.",
                        Switch::new("shuffle-stays").checked(self.settings.shuffle_stays).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.shuffle_stays = *checked;
                            if !*checked && this.playback.shuffle {
                                this.player.send(needle_core::audio::Command::SetShuffle(false));
                                this.playback.shuffle = false;
                            }
                            this.configure();
                            cx.notify();
                        })),
                        cx,
                    ))
                    .children(self.setting_marker("autoplay",cx))
                    .child({
                        let rule = self.settings.autoplay_query.trim().to_string();
                        let shown = if rule.is_empty() { "Off".to_string() } else { rule };
                        self.expander(
                            "autoplay",
                            "When the queue runs out",
                            "Keep playing songs that match a rule.",
                            Some(meta(shown, cx).max_w(px(200.)).truncate().into_any_element()),
                            |cx| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(meta("Leave it empty to stop when the queue ends.", cx))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(Input::new(&self.autoplay).small().flex_1())
                                            .child(small_button("save-autoplay", "Save").on_click(cx.listener(|this, _, _, cx| {
                                                let rule = this.autoplay.read(cx).value().trim().to_string();
                                                match query::compile(&rule, chrono::Utc::now().timestamp()) {
                                                    Ok(_) => {
                                                        this.settings.autoplay_query = rule;
                                                        this.configure();
                                                        this.notify("Autoplay rule saved.");
                                                    }
                                                    Err(e) => this.fail(e.to_string()),
                                                }
                                                cx.notify();
                                            }))),
                                    )
                                    .into_any_element()
                            },
                            cx,
                        )
                    })
                    .children(self.setting_marker("remote",cx))
                    .child(self.section_title("Window and phone", "", cx))
                    .child(self.remote_settings(cx))
                    })
                    // Sound: the same tools as the Sound page
                    .when(tab == 1, |el| el.child(self.sound_body(cx)))
                    // Library
                    .when(tab == 2, |el| {
                        el
                    .child(self.lead_title("Music folders", "Needle scans these folders for new music.", cx))
                    .child(self.music_folders(cx))
                    .child(setting_row(
                        "Forget songs that are gone",
                        "Remove missing tracks from the library on rescan. Leave off for removable drives.",
                        Switch::new("forget-missing").checked(self.settings.forget_missing).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.forget_missing = *checked;
                            this.persist_settings();
                            cx.notify();
                        })),
                        cx,
                    ))
                    .children(self.setting_marker("albums",cx))
                    .child(self.section_title("Albums", "Which songs make one album. Your files never change.", cx))
                    .child(setting_row(
                        "Group albums by",
                        if self.settings.album_grouping == "folder" {
                            "Songs in one folder with one album name, when they have no album artist."
                        } else {
                            "Songs with the same album artist and album name."
                        },
                        segmented(
                            "album-grouping",
                            &["Album artist and album", "Folder"],
                            needle_core::grouping::ALBUM_GROUPINGS
                                .iter()
                                .position(|g| *g == self.settings.album_grouping)
                                .unwrap_or(0),
                            cx,
                            {
                                let weak = cx.entity().downgrade();
                                move |index, _, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        this.settings.album_grouping =
                                            needle_core::grouping::ALBUM_GROUPINGS[index].into();
                                        this.regroup_albums();
                                        cx.notify();
                                    });
                                }
                            },
                        ),
                        cx,
                    ))
                    .child(setting_row(
                        "Compilations as one album",
                        "Songs tagged as a compilation, with no album artist, are one album by Various Artists.",
                        Switch::new("compilations-various").checked(self.settings.compilations_various).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.compilations_various = *checked;
                            this.regroup_albums();
                            cx.notify();
                        })),
                        cx,
                    ))
                    .children(self.setting_marker("servers",cx))
                    .child(self.section_title("Music servers", "Navidrome and other Subsonic servers, and Apple Music. Their songs show with your own.", cx))
                    .children(self.music_servers(cx))
                    .child(self.apple_music_row(cx))
                    .children(self.setting_marker("analysis",cx))
                    .child(setting_row(
                        "Measure songs for radio",
                        &match self.measured {
                            Some((done, total)) if done < total => format!("Tempo, key, and energy of each song, for radio. {} of {} measured.", super::widgets::count(done), super::widgets::count(total)),
                            Some((_, total)) => format!("Tempo, key, and energy of each song, for radio. All {} measured.", super::widgets::count(total)),
                            None => "Tempo, key, and energy of each song, for radio, worked out on this computer.".to_string(),
                        },
                        Switch::new("sound-analysis").checked(self.settings.sound_analysis).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.set_measuring(*checked);
                            cx.notify();
                        })),
                        cx,
                    ))
                    })
                    // Appearance: pictures of each choice (appearance.rs).
                    .when(tab == 3, |el| {
                        el.child(self.appearance_page(section_width - 2.*inset, cx))
                    })
                    // Artwork and lyrics
                    .when(tab == 2, |el| {
                        el
                    .children(self.setting_marker("artwork",cx))
                    .child(self.section_title("Artwork and lyrics", "Needle always uses covers, .lrc files, and lyrics tags found with your music.", cx))
                    .child(setting_row(
                        "Look things up online",
                        "Missing covers, artist pictures, and lyrics. Only artist, album, title, and length are sent.",
                        Switch::new("online-media").checked(self.settings.online_media).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.online_media = *checked;
                            this.persist_settings();
                            this.artist_images.retain(|_, v| v.is_some());
                            if let Some(item) = this.playback.current.clone() {
                                this.track_started(&item.track);
                            }
                            cx.notify();
                        })),
                        cx,
                    ))
                    // A hotspot or mobile data: the slow search for artists' pictures waits.
                    .when(self.settings.online_media, |el| {
                        el.child(setting_row(
                            "Fewer lookups on metered connections",
                            if needle_core::network::metered() {
                                "On a metered connection now (a hotspot or mobile data): the search for artist pictures waits for another."
                            } else {
                                "On a hotspot or mobile data, the search for artist pictures waits for another network."
                            },
                            Switch::new("fewer-on-metered").checked(self.settings.fewer_lookups_on_metered).on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.settings.fewer_lookups_on_metered = *checked;
                                this.persist_settings();
                                cx.notify();
                            })),
                            cx,
                        ))
                    })
                    .when(self.settings.online_media, |el| {
                        let progress = self.picture_sweep.progress();
                        let line = if !self.settings.artist_pictures {
                            "Photos, logos, and wide pictures for every artist, found slowly.".to_string()
                        } else if progress.total == 0 {
                            "Finds every artist's photo, logo, and wide picture, one at a time.".to_string()
                        } else if progress.done >= progress.total {
                            format!("All {} artists looked for.", progress.total)
                        } else {
                            format!("{} of {} artists looked for.", progress.done, progress.total)
                        };
                        el.child(setting_row(
                            "Artist pictures",
                            &line,
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(self.settings.artist_pictures && progress.done < progress.total && !progress.hurry, |el| {
                                    el.child(small_button("check-all-artists", "Check all now").on_click(cx.listener(|this, _, _, cx| {
                                        this.picture_sweep.check_all_now();
                                        this.notify("Looking for every artist's pictures now…");
                                        cx.notify();
                                    })))
                                })
                                .child(Switch::new("artist-pictures").checked(self.settings.artist_pictures).on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.settings.artist_pictures = *checked;
                                    this.persist_settings();
                                    cx.notify();
                                }))),
                            cx,
                        ))
                        .child(setting_row(
                            "Find missing album covers",
                            "Looks up every album without a cover. Large libraries take a while.",
                            small_button("fetch-covers", "Find covers").on_click(cx.listener(|this, _, _, _| {
                                let library = this.library.clone();
                                this.notify("Looking for missing album covers in the background…");
                                this.background(move || {
                                    let mut found = 0;
                                    for album in library.albums("")?.into_iter().filter(|a| a.artwork.is_none()) {
                                        if let Some(track) = library.album_tracks(&album.key)?.into_iter().next() {
                                            found += needle_core::media::fetch_album_art(&library, &track).unwrap_or(0).min(1);
                                        }
                                    }
                                    Ok(format!("Found covers for {found} albums."))
                                });
                            })),
                            cx,
                        ))
                        .child(self.fanart_row(cx))
                    })
                    })
                    // Services
                    .when(tab == 4, |el| {
                        el
                    .child(self.lead_title("Needle", "", cx))
                    .child(self.updates_view(cx))
                    .children(self.setting_marker("connections",cx))
                    .child(self.connections_view(cx))
                    .children(self.setting_marker("listening",cx))
                    .child(self.section_title("Listening services", "Optional. Nothing is sent until you connect a service and turn it on.", cx))
                    .child(self.services(cx))
                    })
                    // Discord
                    .when(tab == 5, |el| {
                        el.child(self.section_title("Discord", "Show what you're playing on your Discord profile.", cx))
                            .children(self.discord_settings(cx))
                    })
                    // Stems
                    .when(tab == 6, |el| {
                        el
                    .child(self.section_title("Stems", "Split songs into drums, bass, vocals, and other, on this computer.", cx))
                    .child(self.stems_settings(cx))
                    })
                    // Plugins
                    .when(tab == 7, |el| {
                        el
                    .child(self.section_title("Plugins", "Add features with small scripts. Each plugin lists what it may do.", cx))
                    .child(self.plugins_section(cx))
                    })
                    // Data
                    .when(tab == 8, |el| {
                        el
                    .child(self.section_title("Your data", "Keep a local backup or transfer your listening history to another computer.", cx))
                    .child(self.library_snapshot(cx))
                    .children(self.setting_marker("backup",cx))
                    .child(setting_row(
                        "Back up the library",
                        "Save the library database, including your latest changes. Music files stay separate.",
                        small_button("backup", "Back up…").primary().on_click(cx.listener(|this, _, _, cx| {
                            if !this.can_pick(cx) {
                                return;
                            }
                            let library = this.library.clone();
                            this.background(move || {
                                let Some(path) = rfd::FileDialog::new().set_file_name("needle-library.db").save_file() else {
                                    return Ok(String::new());
                                };
                                library.backup(&path)?;
                                Ok("Library backup saved.".into())
                            });
                        })),
                        cx,
                    ))
                    .children(self.setting_marker("playlist",cx))
                    .child(setting_row(
                        "Import a playlist",
                        "Reads an M3U or M3U8 file. Add its music folder first so the tracks can be matched.",
                        small_button("import-m3u", "Import…").on_click(cx.listener(|this, _, _, cx| {
                            if !this.can_pick(cx) {
                                return;
                            }
                            let library = this.library.clone();
                            this.background(move || {
                                let Some(path) = rfd::FileDialog::new().add_filter("Playlists", &["m3u", "m3u8"]).pick_file() else {
                                    return Ok(String::new());
                                };
                                let p = library.import_playlist(&path)?;
                                Ok(format!("Imported {} tracks into “{}”.", p.track_ids.len(), p.name))
                            });
                        })),
                        cx,
                    ))
                    .children(self.setting_marker("transfer",cx))
                    .child(
                        card(cx)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(row_label("Move to another computer","An encrypted copy of your history, ratings and playlists. Add your music on both computers first.",cx))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .flex_wrap().items_center()
                                    .child(div().flex_grow().flex_basis(px(224.)).min_w_0().child(Input::new(&self.sync_phrase).small()))
                                    .child(small_button("sync-export", "Export…").on_click(cx.listener(|this, _, _, cx| this.sync_transfer(true, cx))))
                                    .child(small_button("sync-import", "Import…").ghost().on_click(cx.listener(|this, _, _, cx| this.sync_transfer(false, cx)))),
                            ),
                    )
                    .children(self.setting_marker("diagnostics",cx))
                    .child(self.section_title("Diagnostics and help","",cx))
                    .children(self.problems_settings(cx))
                    })
                    // Keyboard
                    .when(tab == 9, |el| {
                        el
                    .child(self.lead_title("Shortcuts everywhere", "Select a row and press new keys. Esc cancels. Backspace clears the shortcut.", cx))
                    .child(self.global_shortcut_rows(cx))
                    .children(self.setting_marker("commands",cx))
                    .child(self.section_title("In Needle", "", cx))
                    .child(
                        div().pt_2().flex().flex_col().children(shortcuts.iter().map(|(keys, what)| {
                            div()
                                .py(px(6.))
                                .flex()
                                .items_center()
                                .child(div().w(px(200.)).flex().child(
                                    div()
                                        .px(px(7.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(p.line)
                                        .font_family(super::theme::MONO_FONT)
                                        .text_size(px(11.5))
                                        .max_w_full()
                                        .flex_none()
                                        .child(super::widgets::keys(keys)),
                                ))
                                .child(meta(*what, cx))
                        })),
                    )
                    })
                    .child(
                        // No line on top: the last setting row already ends with one.
                        div()
                            .mt_8()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(faint(format!("Needle {} · {}", env!("CARGO_PKG_VERSION"),
                                if cfg!(feature="glass-preview") {super::updates::GLASS_BUILD}else{"nnx"}), cx))
                            .child(super::widgets::small_button("show-data-folder","Open library data folder")
                                .ghost().on_click(cx.listener(|this,_,_,cx|{
                                    this.open_folder(&this.library.directory.clone(),cx);
                                }))),
                    ),
            );
        div().size_full().flex().child(nav).child(content)
    }

    /// Crash reports and the log file, at the top of Settings › Your data.
    fn problems_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let crash_reports = self.settings.crash_reports;
        vec![
            setting_row(
                "Send crash reports",
                "After a crash, sends the version, the system, and where it failed. No file paths, no name.",
                Switch::new("crash-reports").checked(crash_reports).on_click(cx.listener(|this, checked: &bool, _, cx| {
                    this.settings.crash_reports = *checked;
                    this.persist_settings();
                    cx.notify();
                })),
                cx,
            )
            .into_any_element(),
            setting_row(
                "Log file",
                "What Needle does and any errors, kept on this computer.",
                div()
                    .flex()
                    .gap_2()
                    .child(small_button("log-open", "Open log folder").on_click(cx.listener(|this, _, _, cx| {
                        let folder = needle_core::logfile::log_folder(&this.library.directory);
                        this.open_folder(&folder, cx);
                    })))
                    .child(small_button("log-copy", "Copy error report").ghost().on_click(cx.listener(|this, _, _, cx| {
                        let data = &this.library.directory;
                        let crash = needle_core::logfile::pending(data)
                            .last()
                            .and_then(|f| std::fs::read_to_string(f).ok())
                            .map(|t| format!("

Last crash:
{t}"))
                            .unwrap_or_default();
                        let report = needle_core::logfile::prepare(&format!(
                            "Needle {} on {} {}

Recent log:
{}{crash}",
                            env!("CARGO_PKG_VERSION"),
                            std::env::consts::OS,
                            std::env::consts::ARCH,
                            needle_core::logfile::recent(data, 80)
                        ));
                        cx.write_to_clipboard(ClipboardItem::new_string(report));
                        this.notify("Copied an error report, without file paths or your name. Paste it in an email to dot@nnx.fyi.");
                    }))),
                cx,
            )
            .into_any_element(),
            setting_row(
                "Welcome guide",
                "The short guide Needle shows the first time it opens.",
                small_button("welcome-again", "Show it again").ghost().on_click(cx.listener(|this, _, _, cx| {
                    this.welcome_step = Some(0);
                    cx.notify();
                })),
                cx,
            )
            .into_any_element(),
        ]
    }

    fn sync_transfer(&mut self, export: bool, cx: &mut Context<Self>) {
        if !self.can_pick(cx) {
            return;
        }
        let phrase = self.sync_phrase.read(cx).value().to_string();
        if phrase.chars().count() < 12 {
            return self.fail("Use a passphrase of at least 12 characters.");
        }
        let library = self.library.clone();
        self.background(move || {
            let dialog = rfd::FileDialog::new().add_filter("Needle encrypted library", &["needle"]);
            let path = if export { dialog.set_file_name("library.needle").save_file() } else { dialog.pick_file() };
            let Some(path) = path else {
                return Ok(String::new());
            };
            if export {
                needle_core::sync::export(&library, &path, &phrase)?;
                Ok("Encrypted bundle exported. Audio files and credentials are not included.".into())
            } else {
                let r = needle_core::sync::import(&library, &path, &phrase)?;
                Ok(format!(
                    "Imported {} listens and {} playlists. {} tracks matched; {} need local copies.",
                    r.imported_listens, r.imported_playlists, r.matched_tracks, r.unmatched_tracks
                ))
            }
        });
    }
}

impl AppView {
    /// A small picture of a base look, in today's colors (and with the ambient background when
    /// that is on), that switches to it when clicked.
    pub(super) fn theme_card(
        &self,
        mode: String,
        name: String,
        about: String,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let custom = |m: &str| m.starts_with("custom:");
        // Old settings may hold other names for the base looks, so those compare by look.
        let active = if custom(&mode) || custom(&self.settings.theme) {
            self.settings.theme == mode
        } else {
            super::theme::Base::from_name(&self.settings.theme)
                == super::theme::Base::from_name(&mode)
        };
        let ambient = self.ambient_look();
        let tint = if self.settings.music_colors {
            self.playback
                .current
                .as_ref()
                .and_then(|c| c.track.artwork.as_ref())
                .and_then(|a| self.cached_look(a))
                .map(|l| l.vivid)
        } else {
            super::theme::parse_hex(&self.settings.accent_color)
        };
        let mut look = super::theme::look(&mode, tint, ambient, cx);
        if self.fixed_amber {
            look.accent = rgb(if look.dark { 0xe2b46c } else { 0x895008 }).into();
            look.glow = rgb(0xe2b46c).into();
        }
        let bar = |w: f32, color: Hsla| div().h(px(4.)).w(px(w)).rounded(px(2.)).bg(color);
        // The window: the back layer, or with Ambient a wash of the music's color behind it all.
        let window_bg = if ambient {
            linear_gradient(
                150.,
                linear_color_stop(look.glow.opacity(if look.dark { 0.7 } else { 0.45 }), 0.),
                linear_color_stop(look.chrome, 0.9),
            )
        } else {
            linear_gradient(
                180.,
                linear_color_stop(look.chrome, 0.),
                linear_color_stop(look.chrome, 1.),
            )
        };
        let sheet = if ambient {
            look.canvas.opacity(0.7)
        } else {
            look.canvas
        };
        let covers = self.preview_covers();
        let edge = ((width - 78.) / 3.).clamp(16., 43.);
        let tile = |i: usize, shade: f32| {
            if let Some(file) = covers.get(i) {
                return super::widgets::cover_rounded(Some(file), "", edge, 4., cx);
            }
            div()
                .size(px(edge))
                .rounded(px(4.))
                .bg(linear_gradient(
                    135.,
                    linear_color_stop(look.glow.opacity(0.9), 0.),
                    linear_color_stop(super::motion::mix(look.glow, look.chrome, shade), 1.),
                ))
                .into_any_element()
        };
        div()
            .id(SharedString::from(format!("theme-{mode}")))
            .hover(|el| el.opacity(0.88))
            .relative()
            .w(px(width))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .cursor_pointer()
            .child(
                div()
                    .w(px(width))
                    .h(px((width * 0.59).clamp(102., 143.).round()))
                    .rounded(px(10.))
                    .border_2()
                    .border_color(if active { p.accent } else { p.line })
                    .bg(window_bg)
                    .p(px(6.))
                    .flex()
                    .gap(px(6.))
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(30.))
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .pt_1()
                            .child(bar(22., look.accent))
                            .child(bar(18., look.ink_3))
                            .child(bar(20., look.ink_3))
                            .child(bar(16., look.ink_3)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .rounded(px(6.))
                            .bg(sheet)
                            .border_1()
                            .border_color(look.line_soft)
                            .p(px(7.))
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(bar(52., look.ink))
                            .child(bar(34., look.ink_2))
                            .child(
                                div()
                                    .mt(px(3.))
                                    .flex()
                                    .gap(px(5.))
                                    .child(tile(0, 0.3))
                                    .child(tile(1, 0.6))
                                    .child(tile(2, 0.45)),
                            )
                            .child(
                                div()
                                    .mt_auto()
                                    .h(px(12.))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(div().size(px(10.)).rounded_full().bg(look.accent))
                                    .child(
                                        div()
                                            .h(px(3.))
                                            .flex_1()
                                            .rounded_full()
                                            .bg(look.ink_3.opacity(0.26))
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(relative(0.45))
                                                    .rounded_full()
                                                    .bg(look.accent),
                                            ),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .truncate()
                    .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if active { p.ink } else { p.ink_2 })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when(active, |el| {
                        el.child(glyph("check").size(px(14.)).text_color(p.accent))
                    }),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .truncate()
                    .text_color(p.ink_3)
                    .child(about),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.choose_look(&mode, window, cx);
            }))
    }

    pub(super) fn collection_style(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![];
        rows.push(
            setting_row(
                "Needle amber",
                "Keep controls amber as album colors change.",
                Switch::new("fixed-amber")
                    .checked(self.fixed_amber)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.fixed_amber = *checked;
                        let _ = this.library.set_json("desktop.fixed_amber", checked);
                        cx.notify();
                    })),
                cx,
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                "Featured cover on Home",
                "Pin playlists from their menu, or show a recent album.",
                Switch::new("featured-home")
                    .checked(self.featured_home)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.featured_home = *checked;
                        let _ = this.library.set_json("desktop.featured_home", checked);
                        cx.notify();
                    })),
                cx,
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                "Vinyl sleeve",
                "Use Vinyl in Now playing. Turn it off to return to Cover.",
                Switch::new("sleeve-cover")
                    .checked(self.chosen_look() == "cover" && self.player_vinyl)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.choose_player_look(if *checked { "vinyl" } else { "cover" }, cx);
                    })),
                cx,
            )
            .into_any_element(),
        );
        rows.push(
            setting_row(
                "Library sleeves",
                "Show a record behind album covers on album pages and in search results.",
                Switch::new("library-sleeves")
                    .checked(self.library_sleeves)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        match this
                            .library
                            .set_json(super::big_looks::LIBRARY_SLEEVES, checked)
                        {
                            Ok(_) => this.library_sleeves = *checked,
                            Err(error) => this.fail(error.to_string()),
                        }
                        cx.notify();
                    })),
                cx,
            )
            .into_any_element(),
        );
        rows
    }
}

impl AppView {
    /// Window glass: which material, how see-through, and whether the page shows it too.
    /// The rows go straight into the Appearance column (a wrapper box would not stretch).
    pub(super) fn glass_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use super::glass::Material;
        // macOS: Liquid Glass, on or off.
        if cfg!(target_os = "macos") {
            let ambient = self.ambient_look();
            let on = Material::from_name(&self.settings.window_material) == Material::Liquid;
            let detail = if ambient {
                "Ambient background fills the window, so glass is off while it is on."
            } else if super::glass::liquid_glass() {
                "The sidebar and the player float on glass, as in macOS's own apps."
            } else {
                "The sidebar and the player float on frosted glass. Liquid Glass itself needs macOS 26 or newer."
            };
            return vec![
                setting_row(
                    "Liquid Glass",
                    detail,
                    div().when(ambient, |el| el.opacity(0.4)).child(
                        Switch::new("liquid-glass")
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if this.ambient_look() {
                                    return;
                                }
                                this.settings.window_material =
                                    if *checked { "glass" } else { "solid" }.into();
                                this.persist_settings();
                                cx.notify();
                            })),
                    ),
                    cx,
                )
                .into_any_element(),
            ];
        }
        // Glass is Windows' Mica and Acrylic, and Linux's blur.
        if !cfg!(windows) && !cfg!(target_os = "linux") {
            return Vec::new();
        }
        let p = pal(cx);
        let (allowed, win11) = self.glass_system;
        let chosen = Material::from_name(&self.settings.window_material);
        let choices = Material::choices();
        let index = choices
            .iter()
            .position(|(name, _, _)| Material::from_name(name) == chosen)
            .unwrap_or(0);
        // Ambient paints its own background over the whole window, so no glass can show.
        let ambient = self.ambient_look();
        let detail = if ambient {
            "Ambient is on: the cover fills the window behind the glass panes.".to_string()
        } else if !allowed {
            "Windows' Transparency effects setting is off, so Needle stays solid. Turn it on in Windows Settings › Personalization › Colors.".to_string()
        } else if chosen == Material::Mica && !win11 {
            "Mica needs Windows 11, so Needle uses Acrylic here.".to_string()
        } else if cfg!(target_os = "linux")
            && chosen == Material::Acrylic
            && !super::glass::system_blur()
        {
            "Your desktop does not blur windows, so Needle shows the cover glow instead."
                .to_string()
        } else if cfg!(target_os = "linux")
            && chosen == Material::Clear
            && !super::glass::see_through()
        {
            "No compositor is running, so Needle shows the cover glow instead.".to_string()
        } else {
            choices[index].2.to_string()
        };
        let solid = chosen == Material::Solid || !allowed || ambient;
        let mut rows = vec![
            setting_row(
                "Window glass",
                &detail,
                div().when(ambient, |el| el.opacity(0.4)).child(segmented(
                    "window-material",
                    &choices
                        .iter()
                        .map(|(_, label, _)| *label)
                        .collect::<Vec<_>>(),
                    index,
                    cx,
                    {
                        let weak = cx.entity().downgrade();
                        move |i, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if this.ambient_look() {
                                    return;
                                }
                                this.settings.window_material = Material::choices()[i].0.into();
                                this.persist_settings();
                                cx.notify();
                            });
                        }
                    },
                )),
                cx,
            )
            .into_any_element(),
        ];
        if !solid {
            let density = if self.settings.glass_amount >= 0.68 {
                0
            } else if self.settings.glass_amount >= 0.4 {
                1
            } else {
                2
            };
            rows.push(
                setting_row(
                    "Glass density",
                    "Choose a starting point, then fine-tune the transparency below.",
                    segmented(
                        "glass-density",
                        &["Airy", "Balanced", "Frosted"],
                        density,
                        cx,
                        {
                            let weak = cx.entity().downgrade();
                            move |i, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    let amount = [0.82, 0.53, 0.26][i];
                                    this.settings.glass_amount = amount;
                                    this.settings.glass_page = true;
                                    this.glass_slider.update(cx, |slider, cx| {
                                        slider.set_value(amount, window, cx)
                                    });
                                    this.persist_settings();
                                    cx.notify();
                                });
                            }
                        },
                    ),
                    cx,
                )
                .into_any_element(),
            );
            rows.push(
                setting_row(
                    "See-through",
                    "How much shows through the sidebar and around the page.",
                    div()
                        .w(px(220.))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(gpui_component::slider::Slider::new(&self.glass_slider).flex_1())
                        .child(
                            div()
                                .w(px(36.))
                                .text_right()
                                .text_size(px(12.))
                                .text_color(p.ink_2)
                                .child(format!("{:.0}%", self.settings.glass_amount * 100.)),
                        ),
                    cx,
                )
                .into_any_element(),
            );
            rows.push(
                setting_row(
                    "See-through page",
                    "The page lets a little glass through too.",
                    Switch::new("glass-page")
                        .checked(self.settings.glass_page)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.glass_page = *checked;
                            this.persist_settings();
                            cx.notify();
                        })),
                    cx,
                )
                .into_any_element(),
            );
        }
        rows
    }
}

impl AppView {
    /// Settings' album rule changed: keep it, and give every song its album again, in the
    /// background; the pages show the new albums when it is done.
    fn regroup_albums(&mut self) {
        self.persist_settings();
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let _ = sender.send(match library.apply_album_rule() {
                Ok(0) => Event::Notice(String::new()),
                Ok(n) => Event::Notice(format!(
                    "{} songs are on other albums now.",
                    super::widgets::count(n)
                )),
                Err(e) => Event::Error(format!("{e:#}")),
            });
        });
    }

    /// Discord Rich Presence: one switch. Needle finds Discord by itself.
    fn discord_settings(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use needle_core::discord::Field;
        let p = pal(cx);
        let on = self.settings.discord_presence;
        let weak = cx.entity().downgrade();
        // One row of choices for a part of the card.
        let choice = |id: &'static str,
                      title: &'static str,
                      options: &'static [(&'static str, &'static str)],
                      current: &str,
                      set: fn(&mut AppView, String),
                      cx: &mut Context<Self>| {
            let weak = weak.clone();
            let selected = options.iter().position(|(v, _)| *v == current).unwrap_or(0);
            setting_row(
                title,
                "",
                segmented(
                    id,
                    &options.iter().map(|(_, label)| *label).collect::<Vec<_>>(),
                    selected,
                    cx,
                    move |i, _, cx| {
                        let value = options[i].0.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            set(this, value);
                            this.discord_refresh = true;
                            this.persist_settings();
                            cx.notify();
                        });
                    },
                ),
                cx,
            )
        };
        const TITLE: &[(&str, &str)] =
            &[("song", "Song"), ("artist", "Artist"), ("needle", "Needle")];
        const TOP: &[(&str, &str)] = &[("artist", "Artist"), ("song", "Song"), ("album", "Album")];
        const MIDDLE: &[(&str, &str)] = &[
            ("song", "Song"),
            ("artist", "Artist"),
            ("album", "Album"),
            ("none", "Nothing"),
        ];
        const BOTTOM: &[(&str, &str)] = &[
            ("album", "Album"),
            ("song", "Song"),
            ("artist", "Artist"),
            ("none", "Nothing"),
        ];
        let title = choice(
            "discord-title",
            "Listening to …",
            TITLE,
            &self.settings.discord_title,
            |t, v| t.settings.discord_title = v,
            cx,
        );
        let top = choice(
            "discord-top",
            "First line",
            TOP,
            &self.settings.discord_top,
            |t, v| t.settings.discord_top = v,
            cx,
        );
        let middle = choice(
            "discord-middle",
            "Second line",
            MIDDLE,
            &self.settings.discord_middle,
            |t, v| t.settings.discord_middle = v,
            cx,
        );
        let bottom = choice(
            "discord-bottom",
            "Third line",
            BOTTOM,
            &self.settings.discord_bottom,
            |t, v| t.settings.discord_bottom = v,
            cx,
        );
        let switch = |id: &'static str,
                      title: &'static str,
                      detail: &'static str,
                      checked: bool,
                      set: fn(&mut AppView, bool),
                      cx: &mut Context<Self>| {
            setting_row(
                title,
                detail,
                Switch::new(id).checked(checked).on_click(cx.listener(
                    move |this, checked: &bool, _, cx| {
                        set(this, *checked);
                        this.discord_refresh = true;
                        this.persist_settings();
                        cx.notify();
                    },
                )),
                cx,
            )
        };
        let covers = switch(
            "discord-covers",
            "Look up covers",
            "Finds the cover in Apple's iTunes catalog, as Discord needs a picture from the web. Off: no lookups.",
            self.settings.discord_covers,
            |t, v| t.settings.discord_covers = v,
            cx,
        );
        let logo = switch(
            "discord-logo",
            "Show the Needle logo",
            "A small badge on the cover, or the picture when there is none.",
            self.settings.discord_logo,
            |t, v| t.settings.discord_logo = v,
            cx,
        );
        let paused = switch(
            "discord-paused",
            "Show while paused",
            "Keep the song on your profile, marked Paused.",
            self.settings.discord_paused,
            |t, v| t.settings.discord_paused = v,
            cx,
        );
        const IDLE: [(u32, &str); 5] = [
            (5, "5 min"),
            (10, "10 min"),
            (30, "30 min"),
            (60, "1 hour"),
            (0, "Never"),
        ];
        let idle_now = IDLE
            .iter()
            .position(|(m, _)| *m == self.settings.discord_idle_minutes)
            .unwrap_or(1);
        let idle = setting_row(
            "Clear when nothing plays",
            "The status goes after this long paused or stopped.",
            segmented(
                "discord-idle",
                &IDLE.map(|(_, label)| label),
                idle_now,
                cx,
                {
                    let weak = cx.entity().downgrade();
                    move |index, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.settings.discord_idle_minutes = IDLE[index].0;
                            this.discord_refresh = true;
                            this.persist_settings();
                            cx.notify();
                        });
                    }
                },
            ),
            cx,
        );
        // A preview of the card with the song that is playing (or an example).
        let track = self.playback.current.as_ref().map(|c| (*c.track).clone());
        let (song, artist, album) = match &track {
            Some(t) => (
                t.title.clone(),
                t.display_artist().to_string(),
                t.album.clone(),
            ),
            None => (
                "Song name".to_string(),
                "Artist".to_string(),
                "Album".to_string(),
            ),
        };
        let text = |name: &str| match Field::from_name(name) {
            Field::Song => Some(song.clone()),
            Field::Artist => Some(artist.clone()),
            Field::Album => Some(album.clone()).filter(|a| !a.is_empty()),
            Field::Needle => Some("Needle".to_string()),
            Field::Nothing => None,
        };
        let has_picture = self.settings.discord_covers || self.settings.discord_logo;
        let picture = if self.settings.discord_covers
            && track.as_ref().is_some_and(|t| t.artwork.is_some())
        {
            div()
                .rounded(px(8.))
                .child(super::widgets::artwork(track.as_ref(), 72., cx))
                .into_any_element()
        } else if self.settings.discord_logo {
            div()
                .size(px(72.))
                .rounded(px(8.))
                .bg(gpui::rgb(0x1e1b18))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    super::widgets::glyph("logo")
                        .size(px(40.))
                        .text_color(gpui::rgb(0xe2b46c)),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let preview = div()
            .my_4()
            .p_3()
            .w(px(360.))
            .rounded(px(10.))
            .bg(p.raised)
            .border_1()
            .border_color(p.line_soft)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.ink_2)
                    .child(format!(
                        "Listening to {}",
                        text(&self.settings.discord_title).unwrap_or_else(|| "Needle".into())
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .when(has_picture, |el| el.child(picture))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(text(&self.settings.discord_top).map(|t| {
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(t)
                            }))
                            .children(text(&self.settings.discord_middle).map(|t| {
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.ink_2)
                                    .truncate()
                                    .child(t)
                            }))
                            .when(has_picture, |el| {
                                el.children(text(&self.settings.discord_bottom).map(|t| {
                                    div()
                                        .text_size(px(13.))
                                        .text_color(p.ink_2)
                                        .truncate()
                                        .child(t)
                                }))
                            }),
                    ),
            );
        // Rows go straight into the settings column: a wrapper box would not stretch, and
        // wrapped descriptions inside it would overlap what comes next.
        let mut rows = vec![
            switch(
                "discord-presence",
                "Show what you're playing on Discord",
                "Your Discord profile shows what plays, with a time bar.",
                on,
                |t, v| t.settings.discord_presence = v,
                cx,
            )
            .into_any_element(),
        ];
        rows.push(
            meta(
                if on {
                    "Activity preview"
                } else {
                    "Preview only · Sharing is off"
                },
                cx,
            )
            .mt_4()
            .into_any_element(),
        );
        rows.push(preview.into_any_element());
        if on {
            rows.extend([
                title.into_any_element(),
                top.into_any_element(),
                middle.into_any_element(),
                bottom.into_any_element(),
                covers.into_any_element(),
                logo.into_any_element(),
                paused.into_any_element(),
                idle.into_any_element(),
            ]);
        }
        rows
    }
}

impl AppView {
    /// Swatches for the interface color. Where they cannot act now (`why_off`: colors from the
    /// music are on, or the theme sets its own), the row stays, greyed and still, and its line
    /// says why.
    pub(super) fn accent_settings(
        &self,
        why_off: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let off = why_off.is_some();
        setting_row(
            "Color",
            why_off.unwrap_or("Tints the buttons, highlights, and surfaces."),
            div()
                .when(off, |el| el.opacity(0.4))
                .flex()
                .gap_2()
                .children(
                    super::theme::ACCENTS
                        .iter()
                        .enumerate()
                        .map(|(i, (hex, name))| {
                            let selected = self.settings.accent_color == *hex;
                            let look = super::theme::look(
                                &self.settings.theme,
                                super::theme::parse_hex(hex),
                                false,
                                cx,
                            );
                            let hex = hex.to_string();
                            div()
                                .id(("accent", i))
                                .size(px(26.))
                                .rounded_full()
                                .p(px(3.))
                                .border_2()
                                .border_color(if selected {
                                    p.ink
                                } else {
                                    gpui::transparent_black()
                                })
                                .child(div().size_full().rounded_full().bg(look.accent))
                                .tooltip({
                                    let name = name.to_string();
                                    move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(name.clone())
                                            .build(window, cx)
                                    }
                                })
                                .when(!off, |el| {
                                    el.cursor_pointer().on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.settings.accent_color = hex.clone();
                                            this.persist_settings();
                                            cx.notify();
                                        },
                                    ))
                                })
                                .into_any_element()
                        }),
                ),
            cx,
        )
    }
}

/// Why listens did not reach a service: each reason with how many listens it holds back and when
/// it last happened, then the latest listens held back, song by song.
fn scrobble_problems_view(problems: &integrations::ScrobbleProblems, cx: &App) -> Div {
    let p = pal(cx);
    let when = |seconds: i64| {
        if seconds <= 0 {
            "some time ago".to_string()
        } else {
            chrono::DateTime::from_timestamp(seconds, 0)
                .map(|t| {
                    t.with_timezone(&chrono::Local)
                        .format("%-d %b %Y, %H:%M")
                        .to_string()
                })
                .unwrap_or_default()
        }
    };
    if problems.reasons.is_empty() {
        return div().pt_2().child(faint("Nothing went wrong lately.", cx));
    }
    let mut list = div()
        .flex()
        .flex_col()
        .gap_2()
        .pt_2()
        .child(meta("Why", cx));
    for r in &problems.reasons {
        list = list.child(
            div()
                .flex()
                .flex_col()
                .child(div().text_sm().text_color(p.ink).child(r.error.clone()))
                .child(faint(
                    format!(
                        "{} listen{} · {} · last {}",
                        r.listens,
                        if r.listens == 1 { "" } else { "s" },
                        if r.failed {
                            "refused for good"
                        } else {
                            "will be tried again"
                        },
                        when(r.latest)
                    ),
                    cx,
                )),
        );
    }
    list = list.child(div().pt_2().child(meta("Latest", cx)));
    for item in &problems.recent {
        let song = if item.title.is_empty() {
            "A song no longer in your library".to_string()
        } else {
            format!("{} — {}", item.title, item.artist)
        };
        list = list.child(
            div()
                .flex()
                .flex_col()
                .child(div().text_sm().text_color(p.ink).truncate().child(song))
                .child(
                    faint(
                        format!(
                            "{} · {} · {}",
                            when(item.played),
                            if item.failed {
                                "refused".to_string()
                            } else {
                                format!(
                                    "{} attempt{} so far",
                                    item.attempts,
                                    if item.attempts == 1 { "" } else { "s" }
                                )
                            },
                            item.error
                        ),
                        cx,
                    )
                    .truncate(),
                ),
        );
    }
    list
}
