//! Needle 2.0's player, after the Mac's: one rounded bar floating over the foot of the page,
//! with the transport at its left, a small screen in its middle (the cover, the song, "artist —
//! album", and where it is), and the panels' buttons and the volume at its right. Which
//! buttons show, and in what order, is the listener's choice (Settings › Appearance ›
//! Player buttons); the rest wait in the ••• menu at the bar's end.
use super::{
    AppView, Page, Panel,
    menus::Entry,
    motion, pal,
    player_tools::Tool,
    widgets::{glyph, icon, icon_button},
};
use gpui::{prelude::*, *};
use gpui_component::{
    ActiveTheme, Selectable, Sizable,
    button::{Button, ButtonVariants},
};
use needle_core::{audio::Command, audio::Repeat, model::format_duration};

/// The bar's height and its widest.
pub(super) const HEIGHT: f32 = 64.;
/// The bar narrower than this: no volume line and no quality badge; narrower than `TINY`: no
/// times beside the seek line either.
const NARROW: f32 = 640.;
const TINY: f32 = 520.;

pub(super) const MAX_WIDTH: f32 = 860.;
/// The buttons that sit left of the screen, with the transport.
const TRANSPORT: [&str; 5] = ["shuffle", "previous", "play", "next", "repeat"];
const ICON: f32 = 26.;
/// The buttons out of the box: the rest are in the ••• menu.
const DEFAULT: [&str; 7] = [
    "previous", "play", "next", "favorite", "lyrics", "queue", "volume",
];

/// The buttons chosen, in order. A list never changed (the core's whole list, which every
/// Needle before 2.0 kept) is the short one out of the box.
fn chosen_buttons(settings: &needle_core::model::Settings) -> Vec<&'static str> {
    let list = settings.player_buttons();
    if list == needle_core::model::PLAYER_BUTTONS {
        DEFAULT.to_vec()
    } else {
        list
    }
}

/// A floating pane's fill where nothing blurs behind it. Windows and Linux: tinted glass
/// (`glass::floating_pane`). macOS without Liquid Glass: the look's raised colour, nearly
/// solid, with a thin line and a soft shadow.
pub(super) fn frosted<E: Styled>(el: E, radius: f32, cx: &App) -> E {
    // Windows and Linux: tinted glass, with the cover's colour from the left and the edge
    // light.
    if !cfg!(target_os = "macos") {
        return super::glass::floating_pane(el, radius, cx);
    }
    let p = pal(cx);
    el.rounded(px(radius))
        .bg(p.raised.opacity(0.95))
        .border_1()
        .border_color(if p.dark {
            hsla(0., 0., 1., 0.08)
        } else {
            hsla(0., 0., 0., 0.08)
        })
        .shadow(vec![BoxShadow {
            color: hsla(0., 0., 0., if p.dark { 0.45 } else { 0.18 }),
            offset: point(px(0.), px(10.)),
            blur_radius: px(30.),
            spread_radius: px(0.),
        }])
}

/// The glass TRIAL (branch win-glass-trial, not for a merge): `NEEDLE_GLASS_TRIAL=1` at the
/// start blurs the page under the floating bar (GPUI's backdrop blur, DirectX only) and makes
/// the bar's fill more see-through. Off, or elsewhere: today's look exactly.
pub(super) fn glass_trial() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        cfg!(windows) && std::env::var("NEEDLE_GLASS_TRIAL").is_ok_and(|v| v.trim() == "1")
    })
}

/// The trial's blur under the bar (its spread in pixels) and its fill (dark, light).
const TRIAL_BLUR: f32 = 18.;
const TRIAL_ALPHA: (f32, f32) = (0.5, 0.55);

impl AppView {
    /// The floating player, `width` wide at most.
    pub(super) fn floating_player(&self, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let width = width.min(MAX_WIDTH);
        let narrow = width < NARROW;
        let tiny = width < TINY;
        let buttons = self.bar_buttons(narrow);
        let (left, right): (Vec<&str>, Vec<&str>) =
            buttons.iter().partition(|b| TRANSPORT.contains(b));
        let volume = right.contains(&"volume");
        let more = buttons.len() < BUTTONS.len()
            || self.version_entry().is_some()
            || self
                .playback
                .current
                .as_ref()
                .and_then(|c| super::catalogue_ui::track_page(&c.track))
                .is_some();
        // Thin dividers: the buttons, the song, the tools, the volume.
        let line = pal(cx).ink.opacity(0.1);
        let divider = move || {
            div()
                .w(px(1.))
                .h(px(26.))
                .mx(px(3.))
                .flex_shrink_0()
                .bg(line)
        };
        div()
            .id("floating-player")
            .occlude()
            .w(px(width))
            .h(px(HEIGHT))
            .flex_shrink_0()
            .when(!glass_trial(), |el| self.bar_glass(el, cx))
            // The trial: the page under the bar blurred first, then the thinner fill over it
            // (on a layer of its own, so the blur takes only the page), then the bar's parts.
            .when(glass_trial(), |el| {
                el.relative()
                    .child(
                        canvas(
                            |_, _, _| {},
                            |bounds, _, window, _| {
                                window.paint_backdrop_blur(
                                    bounds,
                                    Corners::all(px(HEIGHT / 2.)),
                                    px(TRIAL_BLUR),
                                )
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(self.bar_glass_alpha(div().absolute().inset_0(), Some(TRIAL_ALPHA), cx))
            })
            .flex()
            .items_center()
            .gap(px(if narrow { 4. } else { 6. }))
            .px(px(if narrow { 10. } else { 14. }))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .children(left.iter().filter_map(|b| self.player_button(b, cx))),
            )
            .child(divider())
            .child(self.player_screen(narrow, tiny, cx))
            .child(divider())
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .children(
                        right
                            .iter()
                            .filter(|b| **b != "volume")
                            .filter_map(|b| self.player_button(b, cx)),
                    )
                    .when(more && !volume, |el| el.child(self.player_more(narrow, cx))),
            )
            .when(volume, |el| {
                el.child(divider()).child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .children(self.player_button("volume", cx))
                        .when(more, |el| el.child(self.player_more(narrow, cx))),
                )
            })
    }

    /// The bar's glass: darker than the panes, with a little of the cover's colour, so covers
    /// on the page behind it do not shine through and its words read on any page. No shine,
    /// a thin edge (macOS keeps its own frosted bar).
    fn bar_glass<E: Styled>(&self, el: E, cx: &App) -> E {
        self.bar_glass_alpha(el, None, cx)
    }

    /// The bar's glass at today's fill, or (the glass trial) at `alpha` (dark, light).
    fn bar_glass_alpha<E: Styled>(&self, el: E, alpha: Option<(f32, f32)>, cx: &App) -> E {
        if cfg!(target_os = "macos") {
            return frosted(el, HEIGHT / 2., cx);
        }
        let p = pal(cx);
        let base = if p.dark {
            hsla(228. / 360., 0.12, 0.11, alpha.map_or(0.9, |a| a.0))
        } else {
            hsla(0., 0., 0.97, alpha.map_or(0.92, |a| a.1))
        };
        let fill = match self.known_now_look() {
            Some(look) => {
                let tint = look.vivid.opacity(1.);
                motion::mix(base.opacity(1.), tint, if p.dark { 0.12 } else { 0.08 })
                    .opacity(base.a)
            }
            None => base,
        };
        el.rounded(px(HEIGHT / 2.))
            .bg(fill)
            .border_1()
            .border_color(if p.dark {
                hsla(0., 0., 1., 0.1)
            } else {
                hsla(0., 0., 0., 0.08)
            })
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., if p.dark { 0.45 } else { 0.18 }),
                offset: point(px(0.), px(10.)),
                blur_radius: px(30.),
                spread_radius: px(0.),
            }])
    }
    /// The buttons in the bar now: the chosen ones, without the volume in a narrow window.
    fn bar_buttons(&self, narrow: bool) -> Vec<&'static str> {
        chosen_buttons(&self.settings)
            .into_iter()
            .filter(|b| !(narrow && *b == "volume"))
            .collect()
    }
    /// One of the player's buttons by its settings name.
    fn player_button(&self, name: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal(cx);
        let current = self.playback.current.as_ref().map(|i| i.track.clone());
        let element = match name {
            "shuffle" => self
                .shuffle_button("shuffle", cx)
                .small()
                .into_any_element(),
            "previous" => icon_button("previous", "previous", "Previous · Ctrl+Left")
                .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Previous)))
                .into_any_element(),
            "next" => icon_button("next", "next", "Next · Ctrl+Right")
                .on_click(cx.listener(|this, _, _, _| this.player.send(Command::Next)))
                .into_any_element(),
            // Play in the listener's Play style and the accent, as in the big player.
            "play" => {
                let style = self.big_opts.style().to_string();
                div()
                    .mx(px(2.))
                    .child(self.big_play(&style, 40., cx))
                    .into_any_element()
            }
            "repeat" => {
                let repeat = self.playback.repeat;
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
                }))
                .into_any_element()
            }
            "favorite" => self.favorite_button(current?, cx).into_any_element(),
            "lyrics" => Button::new("lyrics-toggle")
                .ghost()
                .with_size(px(ICON))
                .icon(icon("lyrics"))
                .selected(self.settings.show_inspector && self.panel == Panel::Lyrics)
                .tooltip(super::widgets::keys("Lyrics · Ctrl+L"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_panel(Panel::Lyrics);
                    cx.notify();
                }))
                .into_any_element(),
            "queue" => self.queue_button(cx).into_any_element(),
            "speakers" => self.speakers_button(cx).into_any_element(),
            "volume" => self.volume_control(64., cx).into_any_element(),
            "sleep" => self.sleep_button(cx),
            "speed" => self.speed_button(cx),
            "loop" => self.loop_button(cx).into_any_element(),
            "sound" => self.sound_button(cx).into_any_element(),
            "mini" => self.mini_button(cx).into_any_element(),
            _ => return None,
        };
        Some(element)
    }
    /// The quality badge of the song playing, with the source's mark in it: the exact format
    /// and the signal path on hover, Settings on a press. `None` with nothing to show.
    pub(super) fn quality_pill(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let p = pal(cx);
        let current = self.playback.current.as_ref().map(|i| i.track.clone());
        let (path, path_detail, exclusive) = self.signal_path(cx);
        let source_mark = self.playing_mark(cx);
        let level = current.as_ref().and_then(super::badge::level);
        if level.is_none() && (source_mark.is_none() || path.is_empty()) {
            return None;
        }
        let color = if exclusive { p.accent } else { p.ink_2 };
        Some(
            div()
                .id(id)
                .flex_shrink_0()
                .h(px(18.))
                .px(px(7.))
                .rounded(px(9.))
                .border_1()
                .border_color(if exclusive {
                    p.accent
                } else {
                    p.ink.opacity(0.2)
                })
                .flex()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .children(source_mark)
                .children(
                    level
                        .as_ref()
                        .map(|level| super::badge::content(level, 10., color)),
                )
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(path_detail.clone()).build(window, cx)
                })
                .on_click(
                    cx.listener(|this, _, window, cx| this.navigate(Page::Settings, window, cx)),
                ),
        )
    }

    /// The song, straight on the bar's glass: the cover (it opens the big player), the name
    /// (the "Video" sign after it), "artist — album" (they open the album and the artist), and
    /// the seek line in the listener's style with the time played and the time left, and the
    /// quality badge (the source's mark in it). Narrow: no badge; tiny: no times.
    fn player_screen(&self, narrow: bool, tiny: bool, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let current = self.playback.current.as_ref().map(|i| i.track.clone());
        let badge = (!narrow)
            .then(|| self.quality_pill("signal-path", cx))
            .flatten();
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
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .id("open-big")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .active(|s| s.opacity(0.7))
                    .when_some(current.clone(), |el, track| {
                        el.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                this.open_playing_menu(track.clone(), event.position, cx)
                            }),
                        )
                    })
                    .relative()
                    .child(super::widgets::artwork_rounded(
                        current.as_ref(),
                        42.,
                        10.,
                        cx,
                    ))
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
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(1.))
                    .child(match &current {
                        None => div()
                            .text_size(px(12.5))
                            .text_color(p.ink_2)
                            .child("Nothing playing")
                            .into_any_element(),
                        Some(track) => {
                            let album = self.album_target(track);
                            let second = if track.album.is_empty() {
                                track.display_artist().to_string()
                            } else {
                                format!("{} — {}", track.display_artist(), track.album)
                            };
                            // Each artist of the credit opens its own page; " — album" plain.
                            let artists = self.artist_links(
                                "now-artist",
                                track,
                                track.display_artist().to_string(),
                                p.ink_2,
                                cx,
                            );
                            let album_name =
                                (!track.album.is_empty()).then(|| format!(" — {}", track.album));
                            // Lyrics under the player: the line being sung takes the second
                            // row while it is sung (between lines, the artist again).
                            let sung = self.sung_line().flatten();
                            let serial = self.lyric_line.map_or(0, |i| i as u64 + 1);
                            // A music video says so after its name (its cover is its song's).
                            let sign = (super::video_ui::offered()
                                && needle_core::video::is_video(track))
                            .then(|| super::video_ui::video_sign(cx));
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .min_w_0()
                                        .max_w_full()
                                        .child(
                                            div()
                                                .id("now-title")
                                                .min_w_0()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::BOLD)
                                                .truncate()
                                                .map(|el| {
                                                    super::chrome::full_text(
                                                        el,
                                                        needle_core::video::shown_title(track),
                                                    )
                                                })
                                                .cursor_pointer()
                                                .hover(|s| s.underline())
                                                .child(needle_core::video::shown_title(track))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.navigate(album.clone(), window, cx)
                                                    },
                                                )),
                                        )
                                        .children(sign.map(|s| s.flex_shrink_0())),
                                )
                                .child(match sung {
                                    // The song waits for the network: one quiet line in its
                                    // place (DESIGN part 18), gone when the song plays again.
                                    _ if self.playback.waiting_for_network => div()
                                        .id("now-network-line")
                                        .max_w_full()
                                        .text_size(px(11.5))
                                        .text_color(p.ink_2)
                                        .truncate()
                                        .child(super::video_ui::NO_NETWORK)
                                        .into_any_element(),
                                    Some(line) => super::motion::fade(
                                        div()
                                            .max_w_full()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.accent)
                                            .truncate()
                                            .child(line),
                                        ("now-lyric", serial),
                                        220,
                                        cx,
                                        |el, f, _| el.opacity(f),
                                    )
                                    .into_any_element(),
                                    None => div()
                                        .id("now-artist-line")
                                        .max_w_full()
                                        .min_w_0()
                                        .flex()
                                        .overflow_hidden()
                                        .text_size(px(11.5))
                                        .text_color(p.ink_2)
                                        .map(|el| super::chrome::full_text(el, second.clone()))
                                        .child(artists.flex_shrink())
                                        .children(album_name.map(|a| {
                                            div().flex_shrink_0().whitespace_nowrap().child(a)
                                        }))
                                        .into_any_element(),
                                })
                                .into_any_element()
                        }
                    })
                    // The seek line in the listener's style, with both times.
                    .child(
                        div()
                            .mt(px(3.))
                            .h(px(14.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(!tiny, |el| {
                                el.child(time(if current.is_some() {
                                    format_duration(position)
                                } else {
                                    String::new()
                                }))
                            })
                            .child(div().flex_1().min_w_0().flex().items_center().child(
                                self.wave_seek_bar("floating-seek", current.is_none(), 14., cx),
                            ))
                            .when(!tiny, |el| {
                                el.child(time(if known {
                                    format!("-{}", format_duration((duration - position).max(0.)))
                                } else {
                                    String::new()
                                }))
                            })
                            .children(badge),
                    ),
            )
    }
    /// ••• : the buttons not in the bar, as a menu.
    fn player_more(&self, narrow: bool, cx: &mut Context<Self>) -> Button {
        icon_button("player-more", "more", "More")
            .with_size(px(ICON))
            .selected(self.player_menu.is_some())
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.player_menu.take().is_none() {
                    this.menu = None;
                    this.menu_serial += 1;
                    this.player_menu = Some((window.mouse_position(), this.menu_serial, narrow));
                }
                cx.notify();
            }))
    }

    /// The ••• menu's entries: each button not in the bar, as an item that does what it does.
    fn player_menu_entries(&self, position: Point<Pixels>, narrow: bool) -> Vec<Entry> {
        let shown = self.bar_buttons(narrow);
        let playing = self.playback.current.is_some();
        let mut entries = vec![];
        // Song | Video: the other version of what plays.
        if let Some(switch) = self.version_entry() {
            entries.push(switch);
        }
        // "Open in <source>": what plays, on its service's own page.
        entries.extend(super::catalogue_ui::open_in_entry(
            self.playback
                .current
                .as_ref()
                .and_then(|c| super::catalogue_ui::track_page(&c.track)),
        ));
        for &(name, glyph_name, label) in BUTTONS.iter().filter(|b| !shown.contains(&b.0)) {
            let entry = match name {
                "shuffle" if self.settings.shuffle_stays => Entry::item(
                    glyph_name,
                    if self.playback.shuffle {
                        "Turn shuffle off"
                    } else {
                        "Turn shuffle on"
                    },
                    None,
                    |this, _, cx| this.toggle_shuffle(cx),
                ),
                "shuffle" => Entry::item(glyph_name, "Shuffle this view", None, |this, _, cx| {
                    this.play_view(0, true, cx)
                }),
                "previous" => Entry::item(glyph_name, label, Some("Ctrl+Left"), |this, _, _| {
                    this.player.send(Command::Previous)
                }),
                "next" => Entry::item(glyph_name, label, Some("Ctrl+Right"), |this, _, _| {
                    this.player.send(Command::Next)
                }),
                "repeat" => {
                    let repeat = self.playback.repeat;
                    Entry::item(
                        if repeat == Repeat::One {
                            "repeat-one"
                        } else {
                            "repeat"
                        },
                        match repeat {
                            Repeat::Off => "Repeat",
                            Repeat::All => "Repeating the queue",
                            Repeat::One => "Repeating this song",
                        },
                        None,
                        move |this, _, _| {
                            this.player.send(Command::Repeat(match repeat {
                                Repeat::Off => Repeat::All,
                                Repeat::All => Repeat::One,
                                Repeat::One => Repeat::Off,
                            }))
                        },
                    )
                }
                "favorite" if playing => {
                    let favorite = self
                        .playback
                        .current
                        .as_ref()
                        .is_some_and(|i| i.track.rating >= 4);
                    Entry::item(
                        if favorite { "heart-fill" } else { "heart" },
                        if favorite {
                            "Remove from favorites"
                        } else {
                            "Add to favorites"
                        },
                        None,
                        |this, _, _| this.toggle_favorite_playing(),
                    )
                }
                "lyrics" => Entry::item(glyph_name, label, Some("Ctrl+L"), |this, _, _| {
                    this.toggle_panel(Panel::Lyrics)
                }),
                "queue" => Entry::item(glyph_name, label, Some("Ctrl+J"), |this, _, _| {
                    this.toggle_panel(Panel::Queue)
                }),
                "speakers" => Entry::item(
                    glyph_name,
                    match self.current_speaker() {
                        Some(s) => format!("Playing on {}", s.name),
                        None => "Play on another speaker".into(),
                    },
                    None,
                    move |this, _, cx| this.open_speaker_menu(position, cx),
                ),
                "volume" if !self.playback.exclusive => {
                    let muted = self.muted_volume.is_some();
                    Entry::item(
                        if muted { "volume" } else { "volume-off" },
                        if muted { "Unmute" } else { "Mute" },
                        None,
                        |this, window, cx| this.toggle_mute(window, cx),
                    )
                }
                "sleep" => Entry::item(
                    glyph_name,
                    match self.playback.sleep {
                        Some(s) => format!(
                            "Sleep timer · {} left",
                            super::player_tools::clock(s.remaining)
                        ),
                        None => label.into(),
                    },
                    None,
                    move |this, _, cx| this.open_tool(Tool::Sleep, position, cx),
                ),
                "speed" => Entry::item(glyph_name, label, None, move |this, _, cx| {
                    this.open_tool(Tool::Speed, position, cx)
                }),
                "loop" if playing => Entry::item(
                    glyph_name,
                    if self.playback.loop_range.is_some() {
                        "Clear the A–B loop"
                    } else if self.loop_start.is_some() {
                        "Set point B"
                    } else {
                        "A–B loop: set point A"
                    },
                    None,
                    |this, _, _| this.step_loop(),
                ),
                "sound" => Entry::item(glyph_name, label, None, |this, window, cx| {
                    this.navigate(Page::Sound, window, cx)
                }),
                "mini" => Entry::item(glyph_name, label, Some("Ctrl+M"), |this, window, cx| {
                    this.open_mini(window, cx)
                }),
                _ => continue,
            };
            entries.push(entry);
        }
        entries
    }

    pub(super) fn player_menu_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (position, serial, narrow) = self.player_menu?;
        let entries = self.player_menu_entries(position, narrow);
        let rows = Self::menu_rows(&entries, None, cx);
        let body = div()
            .id("player-menu")
            .occlude()
            .w(px(240.))
            .p_1()
            .map(|el| super::glass::pane(el, 9., 14., cx.theme().popover, cx))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.player_menu = None;
                cx.notify();
            }))
            .children(rows);
        let body = motion::fade(body, ("player-menu-in", serial), 140, cx, |el, f, m| {
            el.opacity(f).mb(px(6. * (1. - m)))
        });
        Some(
            deferred(
                anchored()
                    .anchor(Corner::BottomRight)
                    .position(position - point(px(0.), px(14.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(body),
            )
            .with_priority(2),
        )
    }
}

/// A button being dragged in the Player buttons editor (Settings › Appearance › Layout).
#[derive(Clone)]
pub(super) struct DraggedButton(pub &'static str);

struct ButtonGhost(&'static str);

impl Render for ButtonGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        div()
            .size(px(36.))
            .rounded(px(10.))
            .bg(p.raised)
            .border_1()
            .border_color(p.accent.opacity(0.6))
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .child(glyph(button_glyph(self.0)).size(px(18.)).text_color(p.ink))
    }
}

/// Every button the player can show: its settings name, icon, and name for people.
const BUTTONS: [(&str, &str, &str); 15] = [
    ("shuffle", "shuffle", "Shuffle"),
    ("previous", "previous", "Previous"),
    ("play", "play", "Play and pause"),
    ("next", "next", "Next"),
    ("repeat", "repeat", "Repeat"),
    ("favorite", "heart", "Favorite"),
    ("lyrics", "lyrics", "Lyrics"),
    ("queue", "queue", "Queue"),
    ("speakers", "cast", "Speakers"),
    ("volume", "volume", "Volume"),
    ("sleep", "moon", "Sleep timer"),
    ("speed", "speed", "Speed and pitch"),
    ("loop", "loop", "A–B loop"),
    ("sound", "eq", "Equalizer and sound tools"),
    ("mini", "mini", "Mini player"),
];

fn button_glyph(name: &str) -> &'static str {
    BUTTONS
        .iter()
        .find(|b| b.0 == name)
        .map_or("blank", |b| b.1)
}

fn button_label(name: &str) -> &'static str {
    BUTTONS.iter().find(|b| b.0 == name).map_or("", |b| b.2)
}

/// `list` with `name` moved (or added) just before `before`, or at the end without one.
fn place(list: &[&'static str], name: &'static str, before: Option<&'static str>) -> Vec<String> {
    let mut out: Vec<&'static str> = list.iter().copied().filter(|b| *b != name).collect();
    let at = before
        .and_then(|b| out.iter().position(|x| *x == b))
        .unwrap_or(out.len());
    out.insert(at, name);
    out.into_iter().map(String::from).collect()
}

impl AppView {
    /// Settings › Appearance › Layout › Player buttons: a small copy of the player bar to drag
    /// buttons in, along, and out of, with the unused ones below it.
    pub(super) fn player_buttons_row(&self, cx: &mut Context<Self>) -> Div {
        let chosen = chosen_buttons(&self.settings);
        let count = chosen.len();
        self.expander(
            "player-buttons",
            "Player buttons",
            "Which buttons the player shows, in which order. The rest are in its ••• menu.",
            Some(
                div()
                    .text_size(px(12.5))
                    .text_color(pal(cx).ink_2)
                    .child(format!("{count} buttons"))
                    .into_any_element(),
            ),
            move |cx| {
                let p = pal(cx);
                let unused: Vec<&'static str> = BUTTONS
                    .iter()
                    .map(|b| b.0)
                    .filter(|b| !chosen.contains(b))
                    .collect();
                let chip = |name: &'static str, in_bar: bool, cx: &mut Context<AppView>| {
                    let list = chosen.clone();
                    div()
                        .id(SharedString::from(format!(
                            "button-{}-{name}",
                            if in_bar { "bar" } else { "spare" }
                        )))
                        .size(px(36.))
                        .rounded(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_grab()
                        .bg(if in_bar {
                            gpui::transparent_black()
                        } else {
                            p.raised
                        })
                        .hover(|s| s.bg(p.raised_hover))
                        .drag_over::<DraggedButton>(move |s, _, _, _| {
                            s.border_l_2().border_color(p.accent)
                        })
                        .child(glyph(button_glyph(name)).size(px(18.)).text_color(p.ink))
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(button_label(name))
                                .build(window, cx)
                        })
                        .on_drag(DraggedButton(name), |drag: &DraggedButton, _, _, cx| {
                            cx.new(|_| ButtonGhost(drag.0))
                        })
                        .when(in_bar, |el| {
                            el.on_drop(cx.listener(move |this, dragged: &DraggedButton, _, cx| {
                                this.settings.player_buttons = place(&list, dragged.0, Some(name));
                                this.persist_settings();
                                cx.notify();
                            }))
                        })
                };
                let bar_list = chosen.clone();
                let spare_list = chosen.clone();
                div()
                    .px(px(14.))
                    .pb(px(14.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .id("player-buttons-bar")
                            .h(px(52.))
                            .px(px(10.))
                            .map(|el| frosted(el, 26., cx))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .drag_over::<DraggedButton>(move |s, _, _, _| s.border_color(p.accent))
                            .on_drop(cx.listener(move |this, dragged: &DraggedButton, _, cx| {
                                this.settings.player_buttons = place(&bar_list, dragged.0, None);
                                this.persist_settings();
                                cx.notify();
                            }))
                            .children(
                                chosen
                                    .iter()
                                    .filter(|b| TRANSPORT.contains(b))
                                    .map(|b| chip(b, true, cx)),
                            )
                            // Where the song shows.
                            .child(
                                div()
                                    .flex_1()
                                    .mx_2()
                                    .h(px(32.))
                                    .rounded(px(8.))
                                    .bg(if p.dark {
                                        hsla(0., 0., 1., 0.045)
                                    } else {
                                        hsla(0., 0., 0., 0.035)
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.5))
                                    .text_color(p.ink_3)
                                    .child("The song"),
                            )
                            .children(
                                chosen
                                    .iter()
                                    .filter(|b| !TRANSPORT.contains(b))
                                    .map(|b| chip(b, true, cx)),
                            )
                            .when(count < BUTTONS.len(), |el| {
                                el.child(
                                    div()
                                        .size(px(36.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(glyph("more").size(px(18.)).text_color(p.ink_3)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("player-buttons-spare")
                            .min_h(px(52.))
                            .p(px(8.))
                            .rounded(px(12.))
                            .border_1()
                            .border_dashed()
                            .border_color(p.line)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .drag_over::<DraggedButton>(move |s, _, _, _| {
                                s.border_color(p.accent).bg(p.accent_soft)
                            })
                            .on_drop(cx.listener(move |this, dragged: &DraggedButton, _, cx| {
                                // Play and pause always stays.
                                if dragged.0 == "play" {
                                    return;
                                }
                                this.settings.player_buttons = spare_list
                                    .iter()
                                    .filter(|b| **b != dragged.0)
                                    .map(|b| b.to_string())
                                    .collect();
                                this.persist_settings();
                                cx.notify();
                            }))
                            .children(unused.iter().map(|b| chip(b, false, cx)))
                            .when(unused.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(p.ink_3)
                                        .child("Drag a button here to take it out of the player."),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.ink_3)
                                    .child("Drag to move a button, add one, or take one out. The ones below are in the ••• menu."),
                            )
                            .child(
                                super::widgets::small_button(
                                    "player-buttons-reset",
                                    "Put back Needle's buttons",
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.settings.player_buttons =
                                            DEFAULT.iter().map(|b| b.to_string()).collect();
                                        this.persist_settings();
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            },
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn buttons_move_and_join() {
        let list = ["shuffle", "play", "next"];
        assert_eq!(
            super::place(&list, "next", Some("shuffle")),
            ["next", "shuffle", "play"]
        );
        assert_eq!(
            super::place(&list, "lyrics", None),
            ["shuffle", "play", "next", "lyrics"]
        );
        assert_eq!(
            super::place(&list, "shuffle", Some("next")),
            ["play", "shuffle", "next"]
        );
    }

    #[test]
    fn an_unchanged_list_is_the_short_one() {
        let mut settings = needle_core::model::Settings::default();
        assert_eq!(super::chosen_buttons(&settings), super::DEFAULT);
        settings.player_buttons = vec!["play".into(), "sleep".into(), "mini".into()];
        assert_eq!(super::chosen_buttons(&settings), ["play", "sleep", "mini"]);
        // Every button can be named in the editor.
        for name in needle_core::model::PLAYER_BUTTONS
            .iter()
            .chain(needle_core::model::MORE_BUTTONS.iter())
        {
            assert!(super::BUTTONS.iter().any(|b| b.0 == *name), "{name}");
        }
    }
}
