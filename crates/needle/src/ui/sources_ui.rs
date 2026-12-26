//! Music sources in the app: signing in to a server (Settings › Library, or a source
//! plugin's card), and saving a streamed song as a file. A server's songs show with the rest,
//! marked with a small server icon.
use super::{
    AppView, Page, pal,
    widgets::{count, faint, meta, small_button, strong},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Sizable,
    button::ButtonVariants,
    input::{Input, InputState},
    switch::Switch,
};
use needle_core::plugins::{PluginEvent, PluginInfo};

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
    /// Make the text boxes of each sign-in form (called from the poll, which has a window).
    pub(super) fn ensure_source_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for plugin in self.plugins.plugins() {
            let Some(source) = plugin.source.filter(|_| plugin.enabled) else {
                continue;
            };
            for field in source.fields {
                let key = format!("{}/{}", plugin.manifest.id, field.id);
                if let std::collections::hash_map::Entry::Vacant(slot) =
                    self.source_inputs.entry(key)
                {
                    slot.insert(cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(field.placeholder.clone())
                            .masked(field.secret)
                    }));
                }
            }
        }
    }

    fn sign_in_source(&mut self, plugin: &PluginInfo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = &plugin.source else {
            return;
        };
        let mut fields = std::collections::BTreeMap::new();
        for field in &source.fields {
            let key = format!("{}/{}", plugin.manifest.id, field.id);
            if let Some(input) = self.source_inputs.get(&key) {
                fields.insert(field.id.clone(), input.read(cx).value().to_string());
                // A typed password does not stay on screen.
                if field.secret {
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                }
            }
        }
        self.plugins.send(PluginEvent::SourceSignIn {
            plugin: plugin.manifest.id.clone(),
            fields,
        });
        self.notify(format!("Signing in to {}…", source.name));
        cx.notify();
    }

    /// Use the same account controls and cached status as Settings. Merely opening this
    /// page must never probe a provider or retry a song.
    pub(super) fn sources_view(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let plugins = self.plugins.plugins();
        let rows = plugins
            .iter()
            .filter(|s| s.enabled && (s.catalogue.is_some() || s.source.is_some()))
            .map(|s| {
                let id = &s.manifest.id;
                let wait = needle_core::sources::resting(id).and_then(|e| e.retry_after);
                let status = if let Some(seconds) = wait {
                    format!(
                        "Playback paused by provider · Try again in {}:{:02}",
                        seconds / 60,
                        seconds % 60
                    )
                } else if s.error.is_some() {
                    "Source needs attention".to_string()
                } else if s.catalogue.as_ref().is_some_and(|c| c.stream_only) {
                    "Streaming only".to_string()
                } else if s.builtin {
                    "Music server".to_string()
                } else {
                    "Streaming source".to_string()
                };
                let (state, tone) = if wait.is_some() {
                    ("Cooldown", p.accent)
                } else if s.error.is_some()
                    || s.source.as_ref().is_some_and(|src| src.error.is_some())
                {
                    ("Needs attention", p.danger)
                } else if let Some(src) = &s.source {
                    if src.syncing {
                        ("Syncing", p.accent)
                    } else if src.signed_in {
                        ("Signed in", p.success)
                    } else {
                        ("Signed out", p.ink_2)
                    }
                } else {
                    ("Enabled", p.ink_2)
                };
                super::widgets::card(cx)
                    .rounded(px(20.))
                    .bg(linear_gradient(
                        130.,
                        linear_color_stop(p.raised, 0.),
                        linear_color_stop(p.raised.opacity(0.42), 1.),
                    ))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(46.))
                                    .rounded(px(12.))
                                    .bg(p.accent_soft)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        super::widgets::glyph(if s.builtin {
                                            "server"
                                        } else {
                                            "globe"
                                        })
                                        .text_color(p.accent),
                                    ),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        super::widgets::heading(s.manifest.name.clone()).truncate(),
                                    )
                                    .child(
                                        meta(status, cx)
                                            .when(wait.is_some(), |el| el.text_color(p.accent)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .rounded_full()
                                    .px_3()
                                    .py_1()
                                    .bg(tone.opacity(0.12))
                                    .child(div().size(px(6.)).rounded_full().bg(tone))
                                    .child(meta(state, cx).text_color(p.ink)),
                            ),
                    )
                    .when_some(s.error.clone(), |el, error| {
                        el.child(meta(error, cx).text_color(p.danger))
                    })
                    .children(self.source_block(s, cx))
                    .children(self.account_part(s, cx))
            })
            .collect::<Vec<_>>();
        div()
            .id("sources-page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .child(
                div()
                    .w(px(width.min(940.)))
                    .p_8()
                    .pb(self.foot_room() + px(36.))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(super::widgets::page_title("Sources"))
                            .child(small_button("manage-sources", "Manage plugins").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.settings_tab = 7;
                                    this.settings_scroll.set_offset(point(px(0.), px(0.)));
                                    this.navigate(Page::Settings, window, cx);
                                }),
                            )),
                    )
                    .child(meta("Music servers and streaming accounts", cx))
                    .when(rows.is_empty(), |el| {
                        el.child(strong("Enable a source in Plugins to see it here."))
                    })
                    .children(rows),
            )
            .into_any_element()
    }

    /// Settings › Library › Music servers: the servers built into Needle, each with its
    /// sign-in form or how it is doing.
    pub(super) fn music_servers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.plugins
            .plugins()
            .iter()
            .filter(|p| p.builtin)
            .filter_map(|p| self.source_block(p, cx))
            .collect()
    }

    /// Sign-in form, or how the source is doing: in Settings › Library for a server built into
    /// Needle, and inside its plugin's card for one a plugin brings.
    pub(super) fn source_block(
        &self,
        plugin: &PluginInfo,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let source = plugin.source.clone().filter(|_| plugin.enabled)?;
        let builtin = plugin.builtin;
        let p = pal(cx);
        let id = plugin.manifest.id.clone();
        // Not signed in: one card with a button; the form opens under it.
        if plugin.builtin
            && !source.signed_in
            && source.error.is_none()
            && !self.settings_open.contains("server-sign-in")
        {
            return Some(
                super::widgets::setting_row(
                    &source.name,
                    "Not signed in. Your server's songs show with your own.",
                    small_button("server-sign-in-open", "Sign in…")
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings_open.insert("server-sign-in");
                            cx.notify();
                        })),
                    cx,
                )
                .into_any_element(),
            );
        }
        let body = if source.signed_in {
            let status = if source.syncing {
                "Getting the list of songs…".to_string()
            } else {
                let when = source
                    .synced_at
                    .map(|at| format!(" · updated {}", ago(chrono::Utc::now().timestamp() - at)))
                    .unwrap_or_default();
                let songs = if source.songs == 1 {
                    "1 song".to_owned()
                } else {
                    format!("{} songs", count(source.songs))
                };
                if self.page == Page::Sources {
                    format!("{songs}{when}")
                } else {
                    format!("Signed in · {songs}{when}")
                }
            };
            let (kept_songs, kept_bytes) = self.kept_usage.get(&id).copied().unwrap_or((0, 0));
            let (show, sync, out, unkeep) = (id.clone(), id.clone(), id.clone(), id.clone());
            let refresh = id.clone();
            let name = source.name.clone();
            // The source's own switches, such as searching the server as you type.
            let switches = source.switches.iter().map(|switch| {
                let (plugin, key) = (id.clone(), switch.id.clone());
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .child(
                        Switch::new(SharedString::from(format!(
                            "source-switch-{id}-{}",
                            switch.id
                        )))
                        .checked(switch.on)
                        .on_click(cx.listener(
                            move |this, checked: &bool, _, cx| {
                                this.plugins.send(PluginEvent::SourceSwitch {
                                    plugin: plugin.clone(),
                                    id: key.clone(),
                                    on: *checked,
                                });
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(strong(switch.label.clone()))
                            .when(!switch.detail.is_empty(), |el| {
                                el.child(meta(switch.detail.clone(), cx))
                            }),
                    )
            });
            div()
                .flex()
                .flex_col()
                .gap_2()
                .when(self.page==Page::Sources,|el|el.pt_4().border_t_1().border_color(p.line_soft).gap_3())
                .child(strong(status))
                // How the connection to the server is encrypted (post-quantum or not).
                .when(!source.address.is_empty(), |el| {
                    el.child(meta(needle_core::tls::line_for_url(&source.address), cx))
                })
                .children(switches)
                .when(kept_songs > 0, |el| {
                    el.child(
                        super::widgets::text_and_button(
                            meta(
                                format!(
                                    "{} songs kept on this computer ({:.1} GB).",
                                    count(kept_songs),
                                    kept_bytes as f64 / 1e9
                                ),
                                cx,
                            ),

                                small_button(SharedString::from(format!("source-unkeep-{id}")), "Stop keeping them")
                                    .ghost()
                                    .tooltip("They stay until the song cache needs the room")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        match needle_core::sources::forget_kept(&unkeep) {
                                            Ok(n) => this.notify(format!("{n} songs are no longer kept on this computer.")),
                                            Err(error) => this.fail(format!("{error:#}")),
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                })
                // The buttons wrap to a second line where the card has no room for all four.
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .when(source.songs > 0, |el| {
                            el.child(small_button(SharedString::from(format!("source-show-{id}")), "Show songs").primary().on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.navigate(
                                        Page::Source {
                                            plugin: show.clone(),
                                            name: name.clone(),
                                        },
                                        window,
                                        cx,
                                    )
                                }),
                            ))
                        })
                        .child(
                            small_button(SharedString::from(format!("source-sync-{id}")), "Update now")
                                .ghost()
                                .disabled(source.syncing)
                                .tooltip("Get the server's list of songs again")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.plugins.send(PluginEvent::SourceSync(sync.clone()));
                                    cx.notify();
                                })),
                        )
                        .child(
                            small_button(SharedString::from(format!("source-refresh-{id}")), "Refresh everything")
                                .ghost()
                                .disabled(source.syncing)
                                .tooltip("Get every song and cover again, look for moving covers again, and remove songs no longer on the server. Plays and ratings stay.")
                                .on_click(cx.listener({
                                    let refresh = refresh.clone();
                                    move |this, _, _, cx| {
                                        this.plugins.send(PluginEvent::SourceRefresh(refresh.clone()));
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            small_button(SharedString::from(format!("source-out-{id}")), "Sign out")
                                .ghost()
                                .tooltip("Forget the password. Its songs stay, marked missing, until you sign in again.")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.plugins.send(PluginEvent::SourceSignOut(out.clone()));
                                    cx.notify();
                                })),
                        ),
                )
        } else {
            let fields = source.fields.iter().map(|field| {
                let key = format!("{id}/{}", field.id);
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(130.))
                            .flex_none()
                            .text_size(px(13.))
                            .child(field.label.clone()),
                    )
                    // The box itself takes the rest of the row (inside a wrapper it would shrink).
                    .children(
                        self.source_inputs
                            .get(&key)
                            .map(|input| Input::new(input).small().flex_1()),
                    )
            });
            let plugin = plugin.clone();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(strong(format!("Sign in to {}", source.name)))
                .children(fields)
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            small_button(SharedString::from(format!("source-in-{id}")), "Sign in")
                                .primary()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.sign_in_source(&plugin, window, cx)
                                })),
                        )
                        // A form opened from Settings › Library's card closes again.
                        .when(builtin, |el| {
                            el.child(
                                small_button("server-sign-in-close", "Cancel")
                                    .ghost()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open.remove("server-sign-in");
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .child(
                    faint(
                        format!(
                            "Passwords are kept in {}, not in Needle's files.",
                            needle_core::integrations::STORE_NAME
                        ),
                        cx,
                    )
                    .w_full(),
                )
        };
        Some(
            (if self.page==Page::Sources {div()} else { super::widgets::card(cx) })
                .flex()
                .flex_col()
                .gap_3()
                .child(body)
                .when_some(source.error, |el, error| {
                    el.child(meta(error, cx).w_full().text_color(p.danger))
                })
                .child(
                    faint(
                        "Songs stream as you play them. The last 2 GB you played stay on this computer, so they play again without the network.",
                        cx,
                    )
                    .w_full(),
                )
                .into_any_element(),
        )
    }

    /// The server songs among `ids`, or `None` (after saying why) when the library cannot be
    /// read.
    fn streamed_tracks(&mut self, ids: &[String]) -> Option<Vec<needle_core::model::Track>> {
        match self.library.tracks_by_ids(ids) {
            Ok(tracks) => Some(tracks.into_iter().filter(|t| t.is_streamed()).collect()),
            Err(error) => {
                self.fail(format!("{error:#}"));
                None
            }
        }
    }

    /// Count the songs kept on this computer for each source, on another thread (it walks
    /// folders), about every few seconds while Settings is open.
    pub(super) fn refresh_kept_usage(&mut self) {
        if !matches!(self.page, Page::Settings | Page::Sources)
            || self.kept_checked.elapsed().as_secs() < 5
            || self
                .kept_checking
                .swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            return;
        }
        self.kept_checked = std::time::Instant::now();
        let plugins: Vec<String> = self
            .plugins
            .plugins()
            .into_iter()
            .filter(|p| p.source.is_some())
            .map(|p| p.manifest.id)
            .collect();
        let (sender, busy) = (self.sender.clone(), self.kept_checking.clone());
        std::thread::spawn(move || {
            let usage = plugins
                .into_iter()
                .map(|id| {
                    let usage = needle_core::sources::kept_usage(&id);
                    (id, usage)
                })
                .collect();
            let _ = sender.send(super::Event::KeptUsage(usage));
            busy.store(false, std::sync::atomic::Ordering::Release);
        });
    }

    /// Keep server songs on this computer (downloading them), or stop keeping them.
    pub(super) fn keep_streamed(&mut self, ids: &[String], keep: bool) {
        let Some(tracks) = self.streamed_tracks(ids) else {
            return;
        };
        if tracks.is_empty() {
            return;
        }
        let total = tracks.len();
        let songs = if total == 1 {
            tracks[0].title.clone()
        } else {
            format!("{total} songs")
        };
        if !keep {
            for track in &tracks {
                if let Err(error) = needle_core::sources::unkeep(track) {
                    self.fail(format!("{error:#}"));
                    return;
                }
            }
            self.notify(format!("{songs} will no longer be kept on this computer."));
            return;
        }
        self.notify(format!("Downloading {songs} to keep on this computer…"));
        self.background(move || {
            let mut failed = 0;
            for track in &tracks {
                if needle_core::sources::keep(track).is_err() {
                    failed += 1;
                }
            }
            if failed == total {
                anyhow::bail!(
                    "{songs} could not be downloaded. Check the server in Settings › Plugins."
                );
            }
            Ok(if failed > 0 {
                format!(
                    "Kept {} of {total} songs on this computer; {failed} could not be downloaded.",
                    total - failed
                )
            } else {
                format!("{songs} can now play without the network.")
            })
        });
    }

    /// Download streamed songs into the first music folder, where Needle adds them as files.
    pub(super) fn save_streamed(&mut self, ids: &[String]) {
        let Some(tracks) = self.streamed_tracks(ids) else {
            return;
        };
        if tracks.is_empty() {
            return;
        }
        let roots = match self.library.roots() {
            Ok(roots) => roots,
            Err(error) => {
                self.fail(format!("{error:#}"));
                return;
            }
        };
        let Some(root) = roots.into_iter().next() else {
            self.fail("Add a music folder in Settings › Library first, so Needle knows where to save songs.");
            return;
        };
        let library = self.library.clone();
        let total = tracks.len();
        self.notify(if total == 1 {
            format!("Saving {}…", tracks[0].title)
        } else {
            format!("Saving {total} songs…")
        });
        self.background(move || {
            let folder = std::path::PathBuf::from(&root);
            let mut saved = vec![];
            for track in &tracks {
                saved.push(needle_core::sources::save_to(track, &folder)?);
            }
            for path in &saved {
                needle_core::scan::import_one(&library, path)?;
            }
            Ok(if total == 1 {
                format!("Saved {} to {}.", tracks[0].title, root)
            } else {
                format!("Saved {total} songs to {root}.")
            })
        });
    }
}
