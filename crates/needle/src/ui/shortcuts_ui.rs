//! Settings › Keyboard › Shortcuts everywhere: a row for each action with its keys (or "Not
//! set"); click the keys and press new ones ("Press keys…"; Esc stops, Backspace clears). A
//! row whose keys another app holds says so.
use super::{
    AppView,
    hotkeys::{ACTIONS, Chord},
    pal,
    theme::MONO_FONT,
    widgets::meta,
};
use gpui::{prelude::*, *};
use needle_core::audio::Command;

// Editing one action must never silently clear a different shortcut.
fn shortcut_owner(keys: &[(String, String)], action: &str, chord: &Chord) -> Option<&'static str> {
    let (owner, _) = keys
        .iter()
        .find(|(a, k)| a != action && Chord::parse(k).as_ref() == Some(chord))?;
    Some(
        ACTIONS
            .iter()
            .find(|(key, _)| *key == owner)
            .map_or("another command", |(_, name)| *name),
    )
}

impl AppView {
    /// What a key everywhere does.
    pub(super) fn run_hotkey(&mut self, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            "play" => self.toggle_playback(cx),
            "next" => self.player.send(Command::Next),
            "previous" => self.player.send(Command::Previous),
            "favorite" => self.toggle_favorite_playing(),
            "mini" => self.toggle_float(window, cx),
            "volume_up" | "volume_down" => {
                let step = if action == "volume_up" { 0.05 } else { -0.05 };
                let place =
                    (super::widgets::volume_place(self.playback.volume) + step).clamp(0., 1.);
                let volume = super::widgets::volume_gain(place);
                self.playback.volume = volume;
                self.player.send(Command::Volume(volume));
            }
            _ => {}
        }
        cx.notify();
    }

    /// The keys pressed while a row waits for them.
    pub(super) fn record_hotkey(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(action) = self.recording_keys.clone() else {
            return;
        };
        let m = &keystroke.modifiers;
        let key = keystroke.key.as_str();
        if ["control", "alt", "shift", "platform", "function"].contains(&key) {
            return;
        }
        self.shortcut_conflict = None;
        let plain = !(m.control || m.alt || m.shift || m.platform);
        match key {
            "escape" if plain => self.recording_keys = None,
            "backspace" | "delete" if plain => {
                self.recording_keys = None;
                self.settings.global_shortcuts.retain(|(a, _)| *a != action);
                self.keys_changed();
            }
            _ => {
                let chord = Chord {
                    ctrl: m.control,
                    alt: m.alt,
                    shift: m.shift,
                    win: m.platform,
                    key: key.to_lowercase(),
                };
                match Chord::parse(&chord.text()) {
                    Some(chord) => {
                        if let Some(owner) =
                            shortcut_owner(&self.settings.global_shortcuts, &action, &chord)
                        {
                            self.shortcut_conflict = Some(owner);
                            cx.notify();
                            return;
                        }
                        let text = chord.text();
                        self.settings.global_shortcuts.retain(|(a, _)| *a != action);
                        self.settings.global_shortcuts.push((action, text));
                        self.recording_keys = None;
                        self.keys_changed();
                    }
                    None => self.notify("Use Ctrl, Alt, or the Windows key with it, or an F key."),
                }
            }
        }
        cx.notify();
    }

    /// Hold the keys now chosen, and keep them.
    pub(super) fn keys_changed(&mut self) {
        if let Some(keys) = &self.hotkeys {
            keys.set(&self.settings.global_shortcuts);
        }
        self.persist_settings();
    }

    /// The group, for the Keyboard settings page.
    pub(super) fn global_shortcut_rows(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let status = self
            .hotkeys
            .as_ref()
            .map(|k| k.status())
            .unwrap_or_default();
        if !status.supported {
            return div().pt_2().child(meta(
                if cfg!(target_os = "linux") {
                    "On Wayland, choose keys in your desktop's keyboard settings: Needle answers the media keys and playerctl."
                } else {
                    "This system lets no app take keys for itself."
                },
                cx,
            ));
        }
        let cap = |text: String, accent: bool| {
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(7.))
                .bg(if accent { p.accent_soft } else { p.raised })
                .border_1()
                .border_color(if accent { p.accent } else { p.line })
                .text_color(if accent { p.accent } else { p.ink })
                .font_family(MONO_FONT)
                .text_size(px(11.5))
                .child(text)
        };
        let rows = ACTIONS.iter().enumerate().map(|(i, (action, name))| {
            let action = action.to_string();
            let recording = self.recording_keys.as_deref() == Some(action.as_str());
            let keys = self
                .settings
                .global_shortcuts
                .iter()
                .find(|(a, _)| *a == action)
                .and_then(|(_, k)| Chord::parse(k));
            let taken = keys.is_some() && status.taken.contains(&action);
            let shown: AnyElement = if recording {
                cap("Press keys…".into(), true).into_any_element()
            } else if let Some(chord) = &keys {
                div()
                    .flex()
                    .gap(px(6.))
                    .children(chord.caps().into_iter().map(|c| cap(c, false)))
                    .into_any_element()
            } else {
                div()
                    .text_size(px(12.5))
                    .text_color(p.ink_3)
                    .child("Set shortcut")
                    .into_any_element()
            };
            div()
                .id(("global-key", i))
                .py(px(10.)).px_3().rounded(px(11.))
                .when(recording,|el|el.bg(p.accent_soft))
                .when(!recording,|el|el.hover(|s|s.bg(p.raised_hover)))
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(13.)).child(name.to_string()))
                        .when(recording, |el| el.child(div().mt_1().text_size(px(12.))
                            .text_color(if self.shortcut_conflict.is_some(){p.danger}else{p.ink_2})
                            .child(self.shortcut_conflict.map(|owner|format!("Already used by {owner}. Choose other keys or press Esc."))
                                .unwrap_or_else(||"Esc to cancel · Backspace to clear".to_string()))))
                        .when(taken && !recording, |el| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.danger)
                                    .child("Another app uses these keys. Press other keys."),
                            )
                        }),
                )
                .child(shown)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.shortcut_conflict=None;
                    this.recording_keys = if this.recording_keys.as_deref() == Some(action.as_str())
                    {
                        None
                    } else {
                        Some(action.clone())
                    };
                    cx.notify();
                }))
        });
        super::widgets::card(cx)
            .p_1()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows)
    }
}

impl AppView {
    /// The taskbar's buttons follow Play/Pause and Favorite.
    #[cfg(windows)]
    pub(super) fn update_taskbar(&mut self) {
        let favorite = self.playback.current.as_ref().is_some_and(|c| {
            self.tracks
                .iter()
                .find(|t| t.id == c.track.id)
                .map_or(c.track.rating, |t| t.rating)
                >= 4
        });
        let playing = self.playback.playing;
        if let Some(taskbar) = &mut self.taskbar {
            taskbar.update(playing, favorite);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{shortcut_owner, Chord};
    #[test]
    fn shortcut_check_ignores_the_action_being_edited() {
        let existing = vec![("play".to_owned(), "ctrl-alt-space".to_owned())];
        let chord = Chord::parse("ctrl-alt-space").unwrap();
        assert_eq!(shortcut_owner(&existing, "play", &chord), None);
        assert_eq!(
            shortcut_owner(&existing, "next", &chord),
            Some("Play / Pause")
        );
        assert_eq!(
            shortcut_owner(&existing, "next", &Chord::parse("ctrl-alt-a").unwrap()),
            None
        );
    }
}
