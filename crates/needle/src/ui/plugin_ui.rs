use super::{
    AppView, pal,
    widgets::{faint, meta, small_button, strong},
};
use gpui::{prelude::*, *};
use gpui_component::{button::ButtonVariants, switch::Switch};
use needle_core::{
    audio::{Command, QueueItem},
    plugins::{self, HostAction, PluginEvent},
};

impl AppView {
    /// Carry out something a plugin asked for.
    pub(super) fn plugin_action(
        &mut self,
        action: HostAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = |this: &Self, ids: Vec<String>| -> Vec<QueueItem> {
            this.library
                .tracks_by_ids(&ids)
                .unwrap_or_default()
                .into_iter()
                .filter(|t| !t.missing)
                .map(|track| QueueItem {
                    track: track.into(),
                    reason: "Chosen by a plugin".into(),
                })
                .collect()
        };
        match action {
            HostAction::Notify(text) => self.notify(text),
            HostAction::Ask {
                id,
                plugin,
                question,
            } => self.plugin_asks(id, plugin, question, window, cx),
            HostAction::Play(ids) => {
                let items = items(self, ids);
                if !items.is_empty() {
                    self.player.send(Command::Play(items));
                }
            }
            HostAction::Enqueue(ids) => self.player.send(Command::Enqueue(items(self, ids))),
            HostAction::PlayNext(ids) => self.player.send(Command::PlayNext(items(self, ids))),
            HostAction::Toggle => self.player.send(Command::Toggle),
            HostAction::Next => self.player.send(Command::Next),
            HostAction::Previous => self.player.send(Command::Previous),
            HostAction::ServerSongs { generation, tracks } => {
                self.server_songs_found(generation, tracks)
            }
            HostAction::LibraryChanged => {
                self.playlists = self.library.playlists().unwrap_or_default();
                self.refresh(cx);
            }
            HostAction::EffectParam {
                plugin,
                effect,
                param,
                value,
            } => {
                let mut changed = false;
                for slot in self
                    .settings
                    .dsp
                    .effects
                    .iter_mut()
                    .filter(|s| s.plugin == plugin && s.effect == effect)
                {
                    slot.params.insert(param.clone(), value);
                    // The slider is made again, at the new value, when Sound is drawn next.
                    self.sound.forget_slider(&slot.uid, &param);
                    changed = true;
                }
                if changed {
                    self.player.send(Command::Dsp(self.settings.dsp.clone()));
                    cx.notify();
                }
            }
            HostAction::EffectOn { plugin, effect, on } => {
                let mut found = false;
                for slot in self
                    .settings
                    .dsp
                    .effects
                    .iter_mut()
                    .filter(|s| s.plugin == plugin && s.effect == effect)
                {
                    slot.on = on;
                    found = true;
                }
                if !found && on {
                    self.settings
                        .dsp
                        .effects
                        .push(needle_core::effects::EffectSlot::new(&plugin, &effect));
                }
                if found || on {
                    self.player.send(Command::Dsp(self.settings.dsp.clone()));
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn run_plugin_command(
        &mut self,
        plugin: String,
        command: String,
        track_ids: Vec<String>,
    ) {
        self.plugins.send(PluginEvent::Run {
            plugin,
            command,
            track_ids,
        });
    }

    pub(super) fn plugins_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        // Sources built into Needle are set up in Settings › Library, not here.
        let list: Vec<_> = self
            .plugins
            .plugins()
            .into_iter()
            .filter(|p| !p.builtin)
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(small_button("plugins-open", "Open plugins folder").on_click(cx.listener(|this, _, _, cx| {
                        let folder = this.plugins.folder().to_path_buf();
                        this.open_folder(&folder, cx);
                    })))
                    .child(small_button("plugins-reload", "Reload").ghost().on_click(cx.listener(|this, _, _, cx| {
                        this.plugins.send(PluginEvent::Reload);
                        this.load_plugin_history();
                        this.notify("Plugins reloaded.");
                        cx.notify();
                    })))
                    .child(small_button("plugins-examples", "Add example plugins").ghost().on_click(cx.listener(|this, _, _, cx| {
                        match plugins::install_examples(&this.library) {
                            Ok(0) => this.notify("The example plugins are already installed."),
                            Ok(n) => {
                                this.plugins.send(PluginEvent::Reload);
                                this.notify(format!("Added {n} example plugins. Turn one on to try it."));
                            }
                            Err(e) => this.fail(format!("{e:#}")),
                        }
                        cx.notify();
                    })))
                    .children(self.plugin_link_buttons(cx)),
            )
            .children(self.plugin_link_part(cx))
            .when(list.is_empty(), |el| {
                el.child(div().mt_3().p_5().rounded(px(18.)).bg(p.raised.opacity(0.58)).flex().items_center().gap_4()
                    .child(super::widgets::glyph("plugin").size(px(28.)).text_color(p.accent))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap_1()
                        .child(strong("No plugins installed"))
                        .child(meta("Add from a link or try the examples.",cx).w_full())))
            })
            .children({
                // Official plugins first, then the ones people added, each under a heading.
                let mut list = list;
                list.sort_by_key(|plugin| !plugin.official);
                let mut card = |i: usize, plugin: plugins::PluginInfo| {
                let id = plugin.manifest.id.clone();
                let enabled = plugin.enabled;
                div()
                    .id(("plugin", i))
                    .p_4()
                    .rounded(px(16.))
                    .bg(p.raised.opacity(0.5))
                    .border_1()
                    .border_color(if plugin.error.is_some() { p.danger.opacity(0.4) } else { p.line_soft })
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .gap_4()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(strong(format!(
                                                "{}{}",
                                                plugin.manifest.name,
                                                if plugin.manifest.version.is_empty() { String::new() } else { format!("  {}", plugin.manifest.version) }
                                            )))
                                            // Not from the Needle team: a small quiet label.
                                            .when(!plugin.verified, |el| {
                                                el.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px(7.))
                                                        .rounded_full()
                                                        .border_1()
                                                        .border_color(p.line)
                                                        .text_size(px(11.))
                                                        .text_color(p.ink_3)
                                                        .child(needle_core::plugins::UNVERIFIED_LABEL),
                                                )
                                            }),
                                    )
                                    .when(!plugin.manifest.description.is_empty(), |el| el.child(meta(plugin.manifest.description.clone(), cx).w_full()))
                                    .when(!plugin.manifest.author.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .id(("plugin-author", i))
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(faint(format!("By {}", plugin.manifest.author), cx))
                                                .when(plugin.verified, |el| {
                                                    el.child(
                                                        super::widgets::glyph("check")
                                                            .size(px(13.))
                                                            .text_color(p.accent),
                                                    )
                                                    .tooltip(|window, cx| {
                                                        gpui_component::tooltip::Tooltip::new(
                                                            "Verified: from the Needle team",
                                                        )
                                                        .build(window, cx)
                                                    })
                                                })
                                                .when(plugin.official && !plugin.verified, |el| {
                                                    el.child(faint("· changed by you", cx))
                                                }),
                                        )
                                    }),
                            )
                            .child(Switch::new(("plugin-on", i)).checked(enabled).on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.plugins.send(PluginEvent::Enable(id.clone(), *checked));
                                cx.notify();
                            }))),
                    )
                    .child(
                        // Its permissions, its web sign-in's site among them.
                        div().flex().flex_wrap().gap_2().children(plugin.manifest.permission_texts().into_iter().map(|permission| {
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded_full()
                                .border_1()
                                .border_color(p.line)
                                .text_size(px(11.5))
                                .text_color(p.ink_2)
                                .child(permission)
                        })).when(plugin.lyrics, |el| {
                            el.child(
                                div()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(p.accent_soft)
                                    .text_size(px(11.5))
                                    .text_color(p.accent)
                                    .child("Finds lyrics"),
                            )
                        }),
                    )
                    .when(plugin.manifest.permissions.is_empty(), |el| el.child(faint("Needs no permissions.", cx)))
                    .when(!enabled && !plugin.manifest.permissions.is_empty(), |el| el.child(faint("Turning it on allows everything listed above.", cx)))
                    .when(!enabled && plugin.manifest.heavy, |el| el.child(faint(plugins::HEAVY_DESCRIPTION, cx).w_full()))
                    .when(enabled && !plugin.effects.is_empty(), |el| el.child(faint(format!("Adds to Sound › Effects: {}.", plugin.effects.join(", ")), cx).w_full()))
                    .when_some(plugin.error.clone(), |el, error| el.child(meta(error, cx).w_full().text_color(p.danger)))
                    .children(self.source_block(&plugin, cx))
                    .children(self.account_part(&plugin, cx))
                    .children(self.plugin_history(&plugin.manifest.id,cx))
                    .when_some(plugin.update.clone(), |el, version| {
                        let (take, keep) = (plugin.manifest.id.clone(), plugin.manifest.id.clone());
                        el.child(
                            div()
                                .p_3()
                                .rounded(px(8.))
                                .bg(p.raised)
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    meta(
                                        format!("Version {version} is out. You changed this plugin, so Needle left it alone. Updating keeps your changed files next to it as .mine files."),
                                        cx,
                                    )
                                    .flex_1()
                                    .min_w_0()
                                    .w_full(),
                                )
                                .child(small_button(("plugin-update", i), "Update").on_click(cx.listener(move |this, _, _, cx| {
                                    this.plugins.send(PluginEvent::TakeUpdate(take.clone()));
                                    cx.notify();
                                })))
                                .child(small_button(("plugin-keep", i), "Keep mine").ghost().on_click(cx.listener(move |this, _, _, cx| {
                                    this.plugins.send(PluginEvent::KeepChanged(keep.clone()));
                                    cx.notify();
                                }))),
                        )
                    })
                    .when(enabled, |el| {
                        el.child(div().flex().gap_2().children(plugin.commands.iter().filter(|c| !c.for_tracks).enumerate().map(|(j, command)| {
                            let (plugin, command_id) = (command.plugin.clone(), command.id.clone());
                            small_button(SharedString::from(format!("plugin-run-{i}-{j}")), command.title.clone()).on_click(cx.listener(move |this, _, _, _| {
                                this.run_plugin_command(plugin.clone(), command_id.clone(), vec![]);
                            }))
                        })))
                    })
                };
                let mut out: Vec<AnyElement> = vec![];
                let mut heading = None;
                for (i, plugin) in list.into_iter().enumerate() {
                    if heading != Some(plugin.official) {
                        heading = Some(plugin.official);
                        out.push(
                            div()
                                .mt_2()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink_3)
                                .child(if plugin.official { "Official" } else { "Community" })
                                .into_any_element(),
                        );
                    }
                    out.push(card(i, plugin).into_any_element());
                }
                out
            })
            .child(faint("Plugins are small scripts (Rhai or JavaScript) in their own folders. Each one lists what it may do, and nothing runs until you turn it on. Learn to write one at needle.nnx.fyi/plugins.", cx).w_full())
    }
}
