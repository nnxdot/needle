//! Settings › Plugins: "Plugins and repositories". A field for the link, then the offer just as
//! the core gives it (name, where it comes from, version, each permission in plain words, the
//! heavy note), with Add and Cancel. The plugin comes turned off. "Update now" looks at every
//! linked plugin's link (the plugin thread also looks once a day); a new version that may do
//! more waits here for a yes.
use super::{
    AppView, Event, pal,
    widgets::{faint, meta, small_button, strong},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Sizable,
    button::ButtonVariants,
    input::{Input, InputState},
};
use needle_core::plugin_link::{self, Offer, repositories};

/// The link form's state.
#[derive(Default)]
pub struct LinkState {
    pub input: Option<Entity<InputState>>,
    pub open: bool,
    pub busy: bool,
    pub offer: Option<Offer>,
    pub error: Option<String>,
    /// Updates that may do more, waiting for a yes.
    pub waiting: Vec<Offer>,
    pub updating: bool,
    repositories: Vec<repositories::Repository>,
    confirming: Option<String>,
    history_load: u64,
    history: std::collections::HashMap<String, Vec<plugin_link::VersionChange>>,
    expanded_history: Option<String>,
}

pub enum LinkMsg {
    History(
        u64,
        std::collections::HashMap<String, Vec<plugin_link::VersionChange>>,
    ),
    Looked(Result<Option<Box<Offer>>, String>),
    Removed(Result<Option<String>, String>),
    Installed(Result<String, String>, bool),
    Updated(String, Vec<Offer>),
}

impl AppView {
    fn plugins_folder(&self) -> std::path::PathBuf {
        self.library.directory.join("plugins")
    }

    /// The link field, made once there is a window (from the poll).
    pub(super) fn ensure_link_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.links.input.is_none() && self.links.open {
            self.links.input = Some(cx.new(|cx| {
                InputState::new(window, cx).placeholder("https://… plugin or repository URL")
            }));
        }
    }

    pub(super) fn look_at_link(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.links.input else {
            return;
        };
        let link = input.read(cx).value().trim().to_string();
        self.inspect_link(link, None, false, cx);
    }

    fn inspect_link(
        &mut self,
        link: String,
        expected: Option<String>,
        refresh: bool,
        cx: &mut Context<Self>,
    ) {
        if link.is_empty() || self.links.busy {
            return;
        }
        if let Some(old) = self.links.offer.take() {
            plugin_link::forget(&old.token);
        }
        self.links.busy = true;
        self.links.error = None;
        let (folder, sender) = (self.plugins_folder(), self.sender.clone());
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&folder);
            let result = repositories::open(&folder, &link, expected.as_deref(), refresh)
                .map(|offer| offer.map(Box::new))
                .map_err(|e| format!("{e:#}"));
            let _ = sender.send(Event::PluginLink(LinkMsg::Looked(result)));
        });
        cx.notify();
    }

    fn install_offer(&mut self, offer: Offer, update: bool, cx: &mut Context<Self>) {
        self.links.busy = true;
        let (folder, sender) = (self.plugins_folder(), self.sender.clone());
        std::thread::spawn(move || {
            let result = plugin_link::install(&folder, &offer.token).map_err(|e| format!("{e:#}"));
            let _ = sender.send(Event::PluginLink(LinkMsg::Installed(result, update)));
        });
        cx.notify();
    }

    fn update_linked(&mut self, cx: &mut Context<Self>) {
        self.links.updating = true;
        let (folder, sender) = (self.plugins_folder(), self.sender.clone());
        std::thread::spawn(move || {
            let updates = plugin_link::check_updates(&folder, true, chrono::Utc::now().timestamp());
            let mut said = vec![];
            for (name, version) in &updates.applied {
                said.push(format!("{name} is now {version}."));
            }
            for (id, error) in &updates.failed {
                said.push(format!("{id} could not be updated: {error}"));
            }
            if said.is_empty() && updates.waiting.is_empty() {
                said.push("Every plugin from a link is up to date.".into());
            }
            let _ = sender.send(Event::PluginLink(LinkMsg::Updated(
                said.join(" "),
                updates.waiting,
            )));
        });
        cx.notify();
    }

    // Read link records once when entering settings or after an install, off the render thread.
    pub(super) fn load_plugin_history(&mut self) {
        self.links.history_load += 1;
        let ticket = self.links.history_load;
        let (folder, sender) = (self.plugins_folder(), self.sender.clone());
        std::thread::spawn(move || {
            let history = plugin_link::linked(&folder)
                .into_iter()
                .filter_map(|(dir, record)| {
                    Some((dir.file_name()?.to_str()?.to_owned(), record.history))
                })
                .collect();
            let _ = sender.send(Event::PluginLink(LinkMsg::History(ticket, history)));
        });
    }

    pub(super) fn plugin_history(&self, id: &str, cx: &mut Context<Self>) -> Option<Div> {
        let changes = self.links.history.get(id)?;
        if changes.is_empty() {
            return None;
        }
        let p = pal(cx);
        let open = self.links.expanded_history.as_deref() == Some(id);
        let key = id.to_owned();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .items_start()
                .child(
                    small_button(
                        SharedString::from(format!("changes-{id}")),
                        if open {
                            "Hide update history"
                        } else {
                            "Update history"
                        },
                    )
                    .ghost()
                    .icon(super::widgets::icon("history"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.links.expanded_history = (!open).then(|| key.clone());
                        cx.notify();
                    })),
                )
                .when(open, |el| {
                    el.children(changes.iter().take(12).map(|change| {
                        let date =
                            chrono::DateTime::from_timestamp(change.installed_at, 0).map(|d| {
                                d.with_timezone(&chrono::Local)
                                    .format("%e %b %Y")
                                    .to_string()
                            });
                        div()
                            .w_full()
                            .border_l_2()
                            .border_color(p.accent_soft)
                            .pl_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        strong(format!("{} → {}", change.previous, change.version))
                                            .flex_1()
                                            .truncate(),
                                    )
                                    .when_some(date, |el, date| el.child(meta(date, cx))),
                            )
                            .when(!change.notes.is_empty(), |el| {
                                el.child(meta(change.notes.clone(), cx).w_full())
                            })
                    }))
                }),
        )
    }

    pub(super) fn plugin_link_message(&mut self, msg: LinkMsg, cx: &mut Context<Self>) {
        if matches!(
            &msg,
            LinkMsg::Removed(Ok(_)) | LinkMsg::Installed(Ok(_), _) | LinkMsg::Updated(..)
        ) {
            self.load_plugin_history();
        }
        match msg {
            LinkMsg::History(ticket, history) => {
                if ticket == self.links.history_load {
                    self.links.history = history;
                }
            }
            LinkMsg::Looked(result) => {
                self.links.busy = false;
                match result {
                    Ok(Some(offer)) => self.links.offer = Some(*offer),
                    Ok(None) => {
                        self.links.repositories = repositories::list(&self.plugins_folder());
                        self.links.input = None;
                        self.notify("Repository saved.");
                    }
                    Err(error) => self.links.error = Some(error),
                }
            }
            LinkMsg::Removed(result) => {
                self.links.busy = false;
                match result {
                    Ok(id) => {
                        if let Some(id) = id {
                            self.links.waiting.retain(|o| o.id != id);
                            self.plugins
                                .send(needle_core::plugins::PluginEvent::Enable(id, false));
                            self.plugins.send(needle_core::plugins::PluginEvent::Reload);
                        }
                        self.links.repositories = repositories::list(&self.plugins_folder());
                    }
                    Err(e) => self.links.error = Some(e),
                }
            }
            LinkMsg::Installed(result, update) => {
                self.links.busy = false;
                match result {
                    Ok(id) => {
                        self.links.repositories = repositories::list(&self.plugins_folder());
                        self.plugins.send(needle_core::plugins::PluginEvent::Reload);
                        let name = self
                            .links
                            .offer
                            .take()
                            .filter(|o| o.id == id)
                            .map(|o| o.name)
                            .unwrap_or(id.clone());
                        self.links.waiting.retain(|o| o.id != id);
                        if update {
                            self.notify(format!("{name} is updated."));
                        } else {
                            self.links.open = false;
                            self.notify(format!("Added {name}. It is off until you turn it on."));
                        }
                    }
                    Err(error) => self.links.error = Some(error),
                }
            }
            LinkMsg::Updated(said, waiting) => {
                self.links.repositories = repositories::list(&self.plugins_folder());
                self.links.updating = false;
                self.links.waiting = waiting;
                self.plugins.send(needle_core::plugins::PluginEvent::Reload);
                self.notify(said);
            }
        }
        cx.notify();
    }

    /// The buttons beside "Open plugins folder": the link form's opener, and Update now.
    pub(super) fn plugin_link_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let linked = !self.links.history.is_empty();
        let mut out = vec![
            small_button("plugin-link-open", "Add from a link…")
                .primary()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.links.repositories = repositories::list(&this.plugins_folder());
                    this.links.confirming = None;
                    this.links.open = true;
                    this.links.error = None;
                    cx.notify();
                }))
                .into_any_element(),
        ];
        if linked {
            out.push(
                small_button("plugin-link-update", if self.links.updating { "Updating…" } else { "Update now" })
                    .ghost()
                    .disabled(self.links.updating)
                    .tooltip("Look for new versions of the plugins added from a link. Needle also looks once a day.")
                    .on_click(cx.listener(|this, _, _, cx| this.update_linked(cx)))
                    .into_any_element(),
            );
        }
        out
    }

    /// The link form and the offer (when open), and updates waiting for a yes.
    pub(super) fn plugin_link_part(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal(cx);
        let mut out = vec![];
        let waiting: Vec<Offer> = self
            .links
            .waiting
            .iter()
            .cloned()
            .chain(plugin_link::waiting_updates())
            .fold(vec![], |mut all: Vec<Offer>, o| {
                if !all.iter().any(|a| a.id == o.id) {
                    all.push(o);
                }
                all
            });
        for (i, offer) in waiting.into_iter().enumerate() {
            out.push(
                self.offer_card(("plugin-wait", i), offer, true, cx)
                    .into_any_element(),
            );
        }
        if !self.links.open {
            return out;
        }
        let form = super::widgets::card(cx)
            .flex()
            .flex_col()
            .gap_2()
            .child(strong("Plugins and repositories"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(
                        self.links
                            .input
                            .as_ref()
                            .map(|input| Input::new(input).small().flex_1()),
                    )
                    .child(
                        small_button("plugin-link-look", if self.links.busy { "Looking…" } else { "Look" })
                            .primary()
                            .disabled(self.links.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.look_at_link(cx))),
                    )
                    .child(
                        small_button("plugin-link-cancel", "Cancel")
                            .ghost().disabled(self.links.busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(offer) = this.links.offer.take() {
                                    plugin_link::forget(&offer.token);
                                }
                                this.links.open = false;
                                this.links.error = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                faint(
                    "Paste a plugin or repository URL. Repositories are saved here. Review each plugin before installing it.",
                    cx,
                )
                .w_full(),
            )
            .when_some(self.links.error.clone(), |el, error| {
                el.child(meta(error, cx).w_full().text_color(p.danger))
            });
        out.push(form.into_any_element());
        if let Some(offer) = self.links.offer.clone() {
            out.push(
                self.offer_card(
                    "plugin-offer",
                    offer.clone(),
                    offer.installed_version.is_some(),
                    cx,
                )
                .into_any_element(),
            );
        }
        if self.links.offer.is_none() {
            for (i, repo) in self.links.repositories.iter().enumerate() {
                let mut section = super::widgets::card(cx)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(strong(repo.name.clone()));
                if !repo.link.is_empty() {
                    let link = repo.link.clone();
                    let remove = repo.link.clone();
                    section = section.child(meta(repo.link.clone(), cx).w_full()).child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                small_button(("refresh-repo", i), "Refresh")
                                    .ghost()
                                    .disabled(self.links.busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.inspect_link(link.clone(), None, true, cx)
                                    })),
                            )
                            .child(
                                small_button(("remove-repo", i), "Remove repository")
                                    .ghost()
                                    .disabled(self.links.busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_source(remove.clone(), None, cx)
                                    })),
                            ),
                    );
                    if repo.plugins.is_empty() {
                        section = section.child(faint("No plugins listed.", cx));
                    }
                }
                for (j, item) in repo.plugins.iter().enumerate() {
                    let url = item.url.clone();
                    let id = item.id.clone();
                    let source = needle_core::catalogue::ItemSource {
                        id: id.clone(),
                        name: item.name.clone(),
                        mark: item.mark.clone(),
                        kind: needle_core::catalogue::SourceKind::Catalogue,
                    };
                    let mut row = div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .children(super::marks::mark(Some(&source), 18., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(strong(format!("{}  {}", item.name, item.version)))
                                .when(!item.author.is_empty(), |el| {
                                    el.child(faint(item.author.clone(), cx))
                                })
                                .when(!item.description.is_empty(), |el| {
                                    el.child(meta(item.description.clone(), cx).w_full())
                                })
                                .when_some(
                                    item.installed.as_ref().filter(|_| !repo.link.is_empty()),
                                    |el, v| el.child(faint(format!("Installed {v}"), cx)),
                                ),
                        )
                        .child(
                            small_button(
                                ("review-entry", i * 512 + j),
                                if item.installed.is_some() {
                                    "Check version"
                                } else {
                                    "Review"
                                },
                            )
                            .ghost()
                            .disabled(self.links.busy)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.inspect_link(url.clone(), Some(id.clone()), false, cx)
                                },
                            )),
                        );
                    if repo.link.is_empty() {
                        let id = item.id.clone();
                        let url = item.url.clone();
                        let confirming = self.links.confirming.as_ref() == Some(&id);
                        row = row.child(
                            small_button(
                                ("uninstall-link", j),
                                if confirming {
                                    "Confirm uninstall"
                                } else {
                                    "Uninstall"
                                },
                            )
                            .ghost()
                            .disabled(self.links.busy)
                            .tooltip("Remove this plugin and its local files")
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if confirming {
                                        this.remove_source(url.clone(), Some(id.clone()), cx)
                                    } else {
                                        this.links.confirming = Some(id.clone());
                                        cx.notify();
                                    }
                                },
                            )),
                        );
                        if confirming {
                            row = row.child(
                                small_button("cancel-uninstall", "Cancel").ghost().on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.links.confirming = None;
                                        cx.notify();
                                    }),
                                ),
                            );
                        }
                    }
                    section = section.child(row);
                }
                out.push(section.into_any_element());
            }
        }
        out
    }

    fn remove_source(&mut self, link: String, id: Option<String>, cx: &mut Context<Self>) {
        self.links.busy = true;
        self.links.confirming = None;
        self.links.error = None;
        let (folder, sender) = (self.plugins_folder(), self.sender.clone());
        std::thread::spawn(move || {
            let result = match &id {
                Some(id) => repositories::uninstall(&folder, id, &link),
                None => repositories::remove(&folder, &link),
            };
            let _ = sender.send(Event::PluginLink(LinkMsg::Removed(
                result.map(|()| id).map_err(|e| format!("{e:#}")),
            )));
        });
        cx.notify();
    }

    /// What a link offers: name and version, where it is from, what it may do, Add and Cancel.
    fn offer_card(
        &self,
        id: impl Into<ElementId>,
        offer: Offer,
        update: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let source = needle_core::catalogue::ItemSource {
            id: offer.id.clone(),
            name: offer.name.clone(),
            mark: offer.mark.clone(),
            kind: needle_core::catalogue::SourceKind::Catalogue,
        };
        let title = match &offer.installed_version {
            Some(old) if update => format!("{} {} (you have {old})", offer.name, offer.version),
            _ => format!("{}  {}", offer.name, offer.version),
        };
        let texts = if update && !offer.new_permissions.is_empty() {
            offer.new_permissions.clone()
        } else {
            offer.permission_texts.clone()
        };
        let (add, no) = (offer.clone(), offer.token.clone());
        let from = if offer.secure {
            format!("From {}", offer.from)
        } else {
            format!("From {} · not over https", offer.from)
        };
        div()
            .id(id)
            .mt(px(3.))
            .p_4()
            .rounded(px(7.))
            .bg(p.raised.opacity(0.5))
            .border_1()
            .border_color(p.line_soft)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(super::marks::mark(Some(&source), 14., cx))
                    .child(strong(title)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(meta(from, cx).when(!offer.secure, |el| el.text_color(p.danger)))
                    .when(!offer.author.is_empty(), |el| {
                        el.child(faint(format!("By {}", offer.author), cx))
                    }),
            )
            .when(!offer.description.is_empty(), |el| {
                el.child(meta(offer.description.clone(), cx).w_full())
            })
            .when(update && !offer.release_notes.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .pl_3()
                        .border_l_2()
                        .border_color(p.accent_soft)
                        .child(strong("What changed"))
                        .child(meta(offer.release_notes.clone(), cx).w_full()),
                )
            })
            .when(update && !offer.new_permissions.is_empty(), |el| {
                el.child(meta("This version asks for more:", cx))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(texts.into_iter().map(|text| {
                        div()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded_full()
                            .border_1()
                            .border_color(p.line)
                            .text_size(px(11.5))
                            .text_color(p.ink_2)
                            .child(text)
                    })),
            )
            .when(offer.permission_texts.is_empty(), |el| {
                el.child(faint("Needs no permissions.", cx))
            })
            .when(offer.heavy, |el| {
                el.child(faint(needle_core::plugins::HEAVY_DESCRIPTION, cx).w_full())
            })
            // Not from the Needle team: a calm warning before Add (nothing is blocked).
            .when(!offer.verified, |el| {
                el.child(
                    div()
                        .mt_1()
                        .p_3()
                        .rounded(px(7.))
                        .bg(p.ink.opacity(0.045))
                        .border_1()
                        .border_color(p.line_soft)
                        .flex()
                        .items_start()
                        .gap_3()
                        .child(
                            super::widgets::glyph("alert")
                                .size(px(16.))
                                .mt(px(1.))
                                .text_color(p.ink_2),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(strong(needle_core::plugins::UNVERIFIED_TITLE))
                                .child(meta(needle_core::plugins::UNVERIFIED_TEXT, cx).w_full()),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        small_button(
                            SharedString::from(format!("offer-add-{}", offer.id)),
                            if offer.installed_version.as_ref() == Some(&offer.version) {
                                "Reinstall"
                            } else if update {
                                "Update"
                            } else {
                                "Add"
                            },
                        )
                        .primary()
                        .disabled(self.links.busy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.install_offer(add.clone(), update, cx)
                        })),
                    )
                    .child(
                        small_button(
                            SharedString::from(format!("offer-no-{}", offer.id)),
                            if update { "Not now" } else { "Cancel" },
                        )
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            plugin_link::forget(&no);
                            this.links.offer = None;
                            this.links.waiting.retain(|o| o.token != no);
                            cx.notify();
                        })),
                    ),
            )
            .when(!update, |el| {
                el.child(faint(
                    "It comes turned off. Turn it on in the list below.",
                    cx,
                ))
            })
    }
}
