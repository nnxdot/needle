//! Settings › Plugins: "Add a plugin from a link". A field for the link, then the offer just as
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
use needle_core::plugin_link::{self, Offer};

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
}

pub enum LinkMsg {
    Looked(Result<Box<Offer>, String>),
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
                InputState::new(window, cx).placeholder("https://… the plugin's list file")
            }));
        }
    }

    pub(super) fn look_at_link(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.links.input else {
            return;
        };
        let link = input.read(cx).value().trim().to_string();
        if link.is_empty() {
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
            let result = plugin_link::look(&folder, &link)
                .map(Box::new)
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

    pub(super) fn plugin_link_message(&mut self, msg: LinkMsg, cx: &mut Context<Self>) {
        match msg {
            LinkMsg::Looked(result) => {
                self.links.busy = false;
                match result {
                    Ok(offer) => self.links.offer = Some(*offer),
                    Err(error) => self.links.error = Some(error),
                }
            }
            LinkMsg::Installed(result, update) => {
                self.links.busy = false;
                match result {
                    Ok(id) => {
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
        let linked = !plugin_link::linked(&self.plugins_folder()).is_empty();
        let mut out = vec![
            small_button("plugin-link-open", "Add from a link…")
                .ghost()
                .on_click(cx.listener(|this, _, _, cx| {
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
            .child(strong("Add a plugin from a link"))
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
                            .ghost()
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
                    "Needle shows what the plugin is and what it may do. Nothing is added or run until you say yes.",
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
                self.offer_card("plugin-offer", offer, false, cx)
                    .into_any_element(),
            );
        }
        out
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
                            if update { "Update" } else { "Add" },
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
