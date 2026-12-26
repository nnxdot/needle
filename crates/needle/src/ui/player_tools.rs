//! Floating controls and live audio routing details for the player.
use super::{
    AppView, motion, pal,
    theme::MONO_FONT,
    widgets::{glyph, icon_button},
};
use gpui::{prelude::*, *};
use gpui_component::{ActiveTheme, Disableable, Sizable, button::ButtonVariants, switch::Switch};
use needle_core::{
    audio::{Command, SleepKind, SleepTimer},
    tempo::{MAX_PRESETS, MAX_SEMITONES, MAX_SPEED, MIN_PRESETS, MIN_SPEED, Tempo},
};

/// Which tool's pane is open, where, and its number (for the opening motion).
#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Sleep,
    Speed,
    Signal,
}

pub struct ToolPane {
    pub tool: Tool,
    pub position: Point<Pixels>,
    pub serial: usize,
}

/// The sleep timer's chips: their names and what they wait for.
const SLEEP_CHOICES: [(&str, SleepKind); 6] = [
    ("15 min", SleepKind::After(900.)),
    ("30 min", SleepKind::After(1800.)),
    ("45 min", SleepKind::After(2700.)),
    ("1 hour", SleepKind::After(3600.)),
    ("End of song", SleepKind::EndOfSong),
    ("End of album", SleepKind::EndOfAlbum),
];

/// "24:12", or "1:02:05".
pub(super) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.).ceil() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// "1.25×", "1×".
fn speed_name(speed: f32) -> String {
    let text = format!("{speed:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}×")
}

/// "+2 semitones", "−1 semitone", "+0 semitones".
fn pitch_name(semitones: f32) -> String {
    let value = (semitones * 10.).round() / 10.;
    let sign = if value < 0. { "−" } else { "+" };
    let number = format!("{:.1}", value.abs());
    let number = number.trim_end_matches(".0");
    let unit = if value.abs() == 1. {
        "semitone"
    } else {
        "semitones"
    };
    format!("{sign}{number} {unit}")
}

/// The name of the system's own sleep, for "Then sleep the PC".
fn computer_name() -> &'static str {
    if cfg!(windows) { "PC" } else { "computer" }
}

/// Put the computer to sleep, as the Start menu's Sleep does.
pub fn sleep_computer() {
    #[cfg(windows)]
    unsafe {
        // Sleep, not hibernate; wake events stay allowed.
        windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("systemctl")
            .arg("suspend")
            .spawn();
    }
}

impl AppView {
    /// The moon: lit while the sleep timer runs, with the time left on hover.
    pub(super) fn sleep_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let sleep = self.playback.sleep;
        let tip = match sleep {
            Some(s) => format!("Sleep timer · {} left", clock(s.remaining)),
            None => "Sleep timer".into(),
        };
        div()
            .id("sleep-timer")
            .size(px(28.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(sleep.is_some(), |el| el.bg(p.accent.opacity(0.18)))
            .hover(|s| s.bg(p.raised_hover))
            .child(
                glyph(if sleep.is_some() { "moon-fill" } else { "moon" })
                    .size(px(16.))
                    .text_color(if sleep.is_some() { p.accent } else { p.ink_2 }),
            )
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .on_click(cx.listener(|this, _, window, cx| {
                let position = window.mouse_position() - point(px(0.), px(16.));
                this.open_tool(Tool::Sleep, position, cx);
            }))
            .into_any_element()
    }

    /// Speed and pitch: lit when a song plays faster, slower, higher, or lower.
    pub(super) fn speed_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let tempo = self.playback.tempo;
        let changed = !tempo.is_neutral() && self.playback.tempo_available;
        icon_button(
            "speed-pitch",
            "speed",
            if changed {
                format!("Speed and pitch · {}", speed_name(tempo.speed))
            } else {
                "Speed and pitch".into()
            },
        )
        .with_size(px(super::chrome::BAR_ICON))
        .when(changed, |b| b.text_color(p.accent))
        // Resting for this song (it cannot change speed): greyed; it still opens, to say why.
        .when(self.resting(super::resting::Tool::Speed), |b| {
            b.opacity(0.45)
        })
        .on_click(cx.listener(|this, _, window, cx| {
            let position = window.mouse_position() - point(px(0.), px(16.));
            this.open_tool(Tool::Speed, position, cx);
        }))
        .into_any_element()
    }

    pub(super) fn open_tool(
        &mut self,
        tool: Tool,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.tool_pane.as_ref().is_some_and(|t| t.tool == tool) {
            self.tool_pane = None;
        } else {
            self.menu_serial += 1;
            self.tool_pane = Some(ToolPane {
                tool,
                position,
                serial: self.menu_serial,
            });
        }
        cx.notify();
    }

    /// The sleep timer ended: put the computer to sleep, when asked to.
    pub(super) fn watch_sleep_timer(&mut self) {
        if self.playback.sleep_ended > self.sleep_ended_seen {
            self.sleep_ended_seen = self.playback.sleep_ended;
            if self.settings.sleep_computer {
                sleep_computer();
            }
        }
    }

    fn tool_chip(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        on: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        div()
            .id(id)
            .px(px(12.))
            .py(px(5.))
            .rounded_full()
            .text_size(px(13.))
            .cursor_pointer()
            .map(|el| {
                if on {
                    el.bg(p.accent).text_color(p.accent_ink)
                } else {
                    el.bg(p.raised_hover)
                        .text_color(p.ink)
                        .hover(|s| s.bg(p.line))
                }
            })
            .child(label.into())
    }

    fn pane_row(
        &self,
        title: &str,
        line: Option<&str>,
        control: impl IntoElement,
        cx: &App,
    ) -> Div {
        let p = pal(cx);
        div()
            .flex()
            .items_center()
            .gap_3()
            .py(px(9.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.ink)
                            .child(title.to_string()),
                    )
                    .children(line.map(|l| {
                        div()
                            .text_size(px(11.5))
                            .text_color(p.ink_3)
                            .child(l.to_string())
                    })),
            )
            .child(control)
    }

    fn sleep_pane(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let sleep = self.playback.sleep;
        let fade = sleep.map_or(self.settings.sleep_fade, |s| s.fade);
        let chips = SLEEP_CHOICES
            .iter()
            .enumerate()
            .map(|(i, (label, kind))| {
                let kind = *kind;
                let on = sleep.is_some_and(|s| match (s.kind, kind) {
                    (SleepKind::After(a), SleepKind::After(b)) => (a - b).abs() < 1.,
                    (a, b) => a == b,
                });
                self.tool_chip(("sleep-choice", i), *label, on, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The chip that runs turns the timer off.
                        if on {
                            this.player.send(Command::Sleep(None));
                        } else {
                            let fade = this
                                .playback
                                .sleep
                                .map_or(this.settings.sleep_fade, |s| s.fade);
                            this.player
                                .send(Command::Sleep(Some(SleepTimer { kind, fade })));
                        }
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb(px(10.))
                    .child(glyph("moon-fill").size(px(18.)).text_color(p.accent))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink)
                            .child("Sleep timer"),
                    )
                    .child(div().flex_1())
                    .children(sleep.map(|s| {
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(13.))
                            .text_color(p.accent)
                            .child(clock(s.remaining))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .pb(px(10.))
                    .children(chips),
            )
            .child(div().h(px(1.)).bg(p.line_soft))
            .child(
                self.pane_row(
                    "Fade out",
                    Some("Over the last minute"),
                    Switch::new("sleep-fade")
                        .checked(fade)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.sleep_fade = *checked;
                            this.player.send(Command::SleepFade(*checked));
                            this.persist_settings();
                            cx.notify();
                        })),
                    cx,
                ),
            )
            .child(div().h(px(1.)).bg(p.line_soft))
            .child(
                self.pane_row(
                    &format!("Then sleep the {}", computer_name()),
                    None,
                    Switch::new("sleep-computer")
                        .checked(self.settings.sleep_computer)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.settings.sleep_computer = *checked;
                            this.persist_settings();
                            cx.notify();
                        })),
                    cx,
                ),
            )
    }

    /// Send a new speed and pitch, and keep it in this window's settings too (they are saved
    /// whole), unless it is for this song only.
    fn set_tempo(&mut self, tempo: Tempo, song_only: bool, cx: &mut Context<Self>) {
        let tempo = tempo.clamped();
        self.player.send(Command::Tempo(tempo, song_only));
        // Shown at once, before the player says so.
        self.playback.tempo = tempo;
        self.playback.tempo_song_only = song_only;
        if !song_only {
            self.settings.speed = tempo.speed;
            self.settings.pitch = tempo.semitones;
            self.settings.keep_pitch = tempo.keep_pitch;
        }
        cx.notify();
    }

    fn stepper(
        &self,
        id: &'static str,
        value: String,
        down: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        up: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                icon_button((id, 0usize), "minus", "Less")
                    .xsmall()
                    .disabled(!enabled)
                    .on_click(cx.listener(move |this, _, _, cx| down(this, cx))),
            )
            .child(
                div()
                    .min_w(px(96.))
                    .text_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if enabled { p.accent } else { p.ink_3 })
                    .child(value),
            )
            .child(
                icon_button((id, 1usize), "plus", "More")
                    .xsmall()
                    .disabled(!enabled)
                    .on_click(cx.listener(move |this, _, _, cx| up(this, cx))),
            )
    }

    /// The speed buttons. With "Edit" (on the Speed line, `speed_edit_button`) each button can
    /// be picked and moved a step (0.05) with − and +, or removed; "+" adds one (2 to 6 of
    /// them, 1× always there).
    fn speed_chips(&self, available: bool, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let tempo = self.playback.tempo;
        let presets = self.settings.speed_presets();
        let editing = self.speed_edit;
        let mut chips: Vec<AnyElement> = presets
            .iter()
            .enumerate()
            .map(|(i, speed)| {
                let speed = *speed;
                let on = match editing {
                    Some(picked) => picked.is_some_and(|v| (v - speed).abs() < 1e-4),
                    None => available && (tempo.speed - speed).abs() < 0.005,
                };
                self.tool_chip(("speed-choice", i), speed_name(speed), on, cx)
                    .map(|el| match editing {
                        // Editing: a tap picks the button (1× stays as it is).
                        Some(_) if (speed - 1.).abs() > 1e-4 => {
                            el.on_click(cx.listener(move |this, _, _, cx| {
                                this.speed_edit = Some(Some(speed));
                                cx.notify();
                            }))
                        }
                        Some(_) => el.opacity(0.6),
                        None if available => el.on_click(cx.listener(move |this, _, _, cx| {
                            let t = this.playback.tempo;
                            let only = this.playback.tempo_song_only;
                            this.set_tempo(Tempo { speed, ..t }, only, cx);
                        })),
                        None => el,
                    })
                    .into_any_element()
            })
            .collect();
        let text_button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(8.))
                .py(px(5.))
                .rounded_full()
                .text_size(px(13.))
                .text_color(p.ink_3)
                .cursor_pointer()
                .hover(|s| s.text_color(p.ink))
                .child(label)
        };
        if editing.is_some() && presets.len() < MAX_PRESETS {
                    chips.push(
                        self.tool_chip("speed-add", "+", false, cx)
                            .tooltip(|window, cx| {
                                gpui_component::tooltip::Tooltip::new("Add a speed")
                                    .build(window, cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let list = this.settings.speed_presets();
                                if let Some(new) = needle_core::tempo::preset_added(&list) {
                                    let mut list = list;
                                    list.push(new);
                                    this.keep_speed_presets(list);
                                    this.speed_edit = Some(Some(new));
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
        }
        let picked = editing.flatten();
        let nudge = |up: bool| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                let Some(Some(value)) = this.speed_edit else {
                    return;
                };
                let list = this.settings.speed_presets();
                let next = needle_core::tempo::preset_step(&list, value, up);
                let list = list
                    .into_iter()
                    .map(|v| if (v - value).abs() < 1e-4 { next } else { v })
                    .collect();
                this.keep_speed_presets(list);
                this.speed_edit = Some(Some(next));
                cx.notify();
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pb(px(8.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(chips),
            )
            .when_some(picked, |el, value| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(self.stepper(
                            "speed-edit-step",
                            speed_name(value),
                            nudge(false),
                            nudge(true),
                            true,
                            cx,
                        ))
                        .when(presets.len() > MIN_PRESETS, |row| {
                            row.child(text_button("speed-remove", "Remove").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let list: Vec<f32> = this
                                        .settings
                                        .speed_presets()
                                        .into_iter()
                                        .filter(|v| (v - value).abs() > 1e-4)
                                        .collect();
                                    this.keep_speed_presets(list);
                                    this.speed_edit = Some(None);
                                    cx.notify();
                                },
                            )))
                        }),
                )
            })
    }

    /// "Edit" (or "Done") for the speed buttons, on the Speed line: the editor takes no room of
    /// its own.
    fn speed_edit_button(&self, available: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let editing = self.speed_edit.is_some();
        div()
            .id("speed-edit")
            .px(px(8.))
            .py(px(3.))
            .rounded_full()
            .text_size(px(12.5))
            .text_color(if editing { p.accent } else { p.ink_3 })
            .when(available, |el| {
                el.cursor_pointer()
                    .hover(|s| s.text_color(p.ink))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.speed_edit = if this.speed_edit.is_some() {
                            None
                        } else {
                            Some(None)
                        };
                        cx.notify();
                    }))
            })
            .child(if editing { "Done" } else { "Edit" })
    }

    /// Keep the listener's speed buttons (within the core's rules).
    fn keep_speed_presets(&mut self, list: Vec<f32>) {
        self.settings.speed_presets = needle_core::tempo::speed_presets(&list);
        self.persist_settings();
    }

    fn speed_pane(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let tempo = self.playback.tempo;
        let song_only = self.playback.tempo_song_only;
        let resting = self.resting(super::resting::Tool::Speed);
        let available = self.playback.tempo_available && !resting;
        let chips = self.speed_chips(available, cx);
        let step = |delta: f32| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                let t = this.playback.tempo;
                let speed = ((t.speed + delta) * 20.).round() / 20.;
                let only = this.playback.tempo_song_only;
                this.set_tempo(
                    Tempo {
                        speed: speed.clamp(MIN_SPEED, MAX_SPEED),
                        ..t
                    },
                    only,
                    cx,
                );
            }
        };
        let shift = |delta: f32| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                let t = this.playback.tempo;
                let only = this.playback.tempo_song_only;
                this.set_tempo(
                    Tempo {
                        semitones: (t.semitones + delta).clamp(-MAX_SEMITONES, MAX_SEMITONES),
                        ..t
                    },
                    only,
                    cx,
                );
            }
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.ink)
                    .mb(px(8.))
                    .child("Speed and pitch"),
            )
            .when(!available, |el| {
                el.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.ink_3)
                        .mb(px(6.))
                        .child(if resting {
                            super::resting::rest_line(&self.playing_from())
                        } else {
                            "Off while exclusive output is on, so the sound stays untouched.".into()
                        }),
                )
            })
            .child(self.pane_row(
                "Speed",
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(self.speed_edit_button(available, cx))
                    .child(self.stepper(
                        "speed-step",
                        speed_name(tempo.speed),
                        step(-0.05),
                        step(0.05),
                        available,
                        cx,
                    )),
                cx,
            ))
            .child(chips)
            .child(self.pane_row(
                "Pitch",
                None,
                self.stepper(
                    "pitch-step",
                    pitch_name(tempo.semitones),
                    shift(-1.),
                    shift(1.),
                    available,
                    cx,
                ),
                cx,
            ))
            .child(div().h(px(1.)).bg(p.line_soft))
            .child(
                self.pane_row(
                    "Keep the pitch",
                    Some("Faster without the chipmunk voice"),
                    Switch::new("keep-pitch")
                        .checked(tempo.keep_pitch)
                        .disabled(!available)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            let t = this.playback.tempo;
                            let only = this.playback.tempo_song_only;
                            this.set_tempo(
                                Tempo {
                                    keep_pitch: *checked,
                                    ..t
                                },
                                only,
                                cx,
                            );
                        })),
                    cx,
                ),
            )
            .child(
                self.pane_row(
                    "Only for this song",
                    None,
                    Switch::new("tempo-song-only")
                        .checked(song_only)
                        .disabled(!available)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            let t = this.playback.tempo;
                            this.set_tempo(t, *checked, cx);
                        })),
                    cx,
                ),
            )
            // "As recorded" keeps its room at 1.0× too, only faded out and still, so the pane
            // never changes height while the speed is dragged across 1.0× (2.1.0 item 7).
            .child({
                let shown = available && !tempo.is_neutral();
                let button = div().pt(px(4.)).child(
                    super::widgets::small_button("tempo-reset", "As recorded")
                        .ghost()
                        .disabled(!shown)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let only = this.playback.tempo_song_only;
                            this.set_tempo(Tempo::default(), only, cx);
                        })),
                );
                if shown {
                    motion::fade(button, "tempo-reset-in", 160, cx, |el, f, _| el.opacity(f))
                } else {
                    button.opacity(0.).into_any_element()
                }
            })
    }

    /// A snapshot of what the engine knows, updated when the song or device changes.
    pub(super) fn signal_pane(&self, inline: bool, cx: &mut Context<Self>) -> Div {
        use super::widgets::{meta, small_button, strong};
        let p = pal(cx);
        let Some(path) = self.playback.audio_path() else {
            return meta("Play a song to see its audio path.", cx);
        };
        let rate = |n: u32| format!("{}\u{a0}kHz", n as f64 / 1000.);
        let stage = |icon: &'static str, name: &'static str, detail: String| {
            div()
                .flex()
                .gap_3()
                .items_center()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(34.))
                        .rounded_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .bg(p.accent.opacity(0.13))
                        .child(glyph(icon).size(px(17.)).text_color(p.accent)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(strong(name))
                        .child(meta(detail, cx).line_height(px(17.)).line_clamp(3)),
                )
        };
        let mut root = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(super::widgets::display("Audio path", 21.));
        if let Some(player) = path.external_player {
            root = root.child(stage("speaker", "External player", player));
        } else {
            let source = [
                path.format.map(|s| s.to_uppercase()),
                path.source_bits.map(|b| format!("{b}-bit")),
                path.source_rate.map(rate),
                path.bitrate_kbps.map(super::big_card::kbps_text),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            root = root.child(stage(
                "albums",
                "Source",
                if source.is_empty() {
                    "Format unavailable".into()
                } else {
                    source
                },
            ));
            let mut effects = vec![];
            if path.exclusive {
                effects.push("Exclusive output".to_owned());
            } else {
                if let Some(tempo) = path.tempo.filter(|t| !t.is_neutral()) {
                    effects.push(speed_name(tempo.speed));
                    if tempo.semitones.abs() > 0.001 {
                        effects.push(format!("{:+.1} st", tempo.semitones));
                    }
                }
                if self.settings.dsp.eq && !self.resting(super::resting::Tool::Eq) {
                    effects.push("EQ".into());
                }
                if path.replay_gain_enabled {
                    effects.push("ReplayGain".into());
                }
                if let (Some(a), Some(b)) = (path.source_rate, path.output_rate)
                    && a != b
                {
                    effects.push(format!("Resampled to {}", rate(b)));
                }
                if effects.is_empty() {
                    effects.push(
                        if path.tempo.is_some() {
                            "Normal speed"
                        } else {
                            "Shared output"
                        }
                        .into(),
                    );
                }
            }
            root = root.child(stage("eq", "Playback", effects.join(" · ")));
            let device = match (path.output, path.output_rate) {
                (Some(name), Some(hz)) => format!("{name} · {}", rate(hz)),
                (Some(name), None) => name,
                (None, Some(hz)) => rate(hz),
                (None, None) if !self.playback.playing => "Idle until playback starts".to_string(),
                (None, None) => "Waiting for audio output".to_string(),
            };
            root = root.child(stage(
                "speaker",
                if path.network_output {
                    "Network output"
                } else {
                    "Output"
                },
                device,
            ));
        }
        if inline {
            return root;
        }
        root.child(
            div()
                .pt_2()
                .border_t_1()
                .border_color(p.line_soft)
                .flex()
                .justify_between()
                .child(
                    small_button("signal-sound", "Sound")
                        .ghost()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.tool_pane = None;
                            this.big = false;
                            this.navigate(super::Page::Sound, window, cx);
                            cx.notify();
                        })),
                )
                .child(
                    small_button("signal-output", "Output settings").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.tool_pane = None;
                            this.big = false;
                            this.settings_tab = 0;
                            this.navigate(super::Page::Settings, window, cx);
                            cx.notify();
                        },
                    )),
                ),
        )
    }

    /// The open tool's pane, over the player.
    pub(super) fn tool_pane_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let pane = self.tool_pane.as_ref()?;
        let content = match pane.tool {
            Tool::Sleep => self.sleep_pane(cx),
            Tool::Speed => self.speed_pane(cx),
            Tool::Signal => self.signal_pane(false, cx),
        };
        let body = div()
            .id("tool-pane")
            .occlude()
            .w(px(if pane.tool == Tool::Signal {
                328.
            } else {
                290.
            }))
            .p(px(16.))
            .map(|el| super::glass::pane(el, 16., 22., cx.theme().popover, cx))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.tool_pane = None;
                cx.notify();
            }))
            .child(content);
        let body = motion::fade(body, ("tool-pane-in", pane.serial), 140, cx, |el, f, m| {
            el.opacity(f).mt(px(-6. * (1. - m)))
        });
        Some(
            deferred(
                anchored()
                    .position(pane.position)
                    .anchor(Corner::BottomRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_read_plainly() {
        assert_eq!(super::clock(1452.), "24:12");
        assert_eq!(super::clock(3725.), "1:02:05");
        assert_eq!(super::speed_name(1.25), "1.25×");
        assert_eq!(super::speed_name(1.), "1×");
        assert_eq!(super::speed_name(0.5), "0.5×");
        assert_eq!(super::pitch_name(0.), "+0 semitones");
        assert_eq!(super::pitch_name(-1.), "−1 semitone");
        assert_eq!(super::pitch_name(2.5), "+2.5 semitones");
    }
}
