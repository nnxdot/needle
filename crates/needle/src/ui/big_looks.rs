//! Now playing looks. Vinyl is a desktop presentation of Cover. Record is the
//! separate full turntable. Video temporarily overrides the selected look.
use super::{AppView, lyrics::LyricsKind, pal};
use gpui::{prelude::*, *};
use needle_core::model::{BIG_LOOKS, Track};

/// How fast the record's sheen turns: once in 12 seconds, as Android's record.
const DEGREES_A_SECOND: f32 = 30.;

const PLAYER_VINYL: &str = "desktop.player_vinyl";
pub(super) const LIBRARY_SLEEVES: &str = "desktop.library_sleeves";

/// Preview 5 shared one switch and defaulted it on. Only a saved,
/// active choice qualifies as an opt-in. Keep the legacy key read-only.
pub(super) fn sleeve_preferences(
    library: &needle_core::database::Library,
    immersive: bool,
) -> (bool, bool) {
    let get = |key: &str| library.get_json::<bool>(key).ok().flatten();
    sleeve_defaults(
        get(PLAYER_VINYL),
        get(LIBRARY_SLEEVES),
        get("desktop.sleeve_cover"),
        immersive,
    )
}

fn sleeve_defaults(
    player: Option<bool>,
    library: Option<bool>,
    old: Option<bool>,
    immersive: bool,
) -> (bool, bool) {
    (
        player.unwrap_or(old == Some(true) && !immersive),
        library.or(old).unwrap_or(true),
    )
}

fn selected_look(look: &'static str, vinyl: bool, video: bool) -> &'static str {
    if video {
        "video"
    } else if look == "cover" && vinyl {
        "vinyl"
    } else {
        look
    }
}

impl AppView {
    pub(super) fn player_look(&self) -> &'static str {
        selected_look(self.chosen_look(), self.player_vinyl, self.video_look())
    }

    /// Keep the shared setting compatible with mobile. The desktop-only
    /// preference distinguishes the two ways to show a square cover.
    pub(super) fn choose_player_look(&mut self, id: &str, cx: &mut Context<Self>) {
        if id == "video" {
            self.back_to_video_look();
        } else {
            let cover = matches!(id, "cover" | "vinyl");
            if !cover && !BIG_LOOKS.contains(&id) {
                return;
            }
            if cover && self.player_vinyl != (id == "vinyl") {
                let active = id == "vinyl";
                if let Err(error) = self.library.set_json(PLAYER_VINYL, &active) {
                    self.fail(error.to_string());
                    cx.notify();
                    return;
                }
                self.player_vinyl = active;
            }
            if self.video_look() {
                self.leave_video_look();
            }
            let look = if cover { "cover" } else { id };
            if self.settings.big_look != look {
                self.settings.big_look = look.into();
                self.persist_settings();
            }
        }
        cx.notify();
    }

    /// The look the big player shows now: Video while a music video's picture shows (unless
    /// the listener chose another look for it), else the chosen one, or the cover when it
    /// cannot show (no lyrics for the Lyrics look; Reduce motion for the visualizer). The Video
    /// look never changes the setting: a song after a video has the listener's own look.
    /// The look the listener chose (not the Video look a video stands in with): what decides
    /// the parts round the picture, the same for a song and its video (PORT-1123 P1).
    pub(super) fn chosen_look(&self) -> &'static str {
        BIG_LOOKS
            .iter()
            .copied()
            .find(|l| *l == self.settings.big_look)
            .unwrap_or("cover")
    }

    pub(super) fn big_look(&self) -> &'static str {
        if self.video_look() {
            return "video";
        }
        let chosen = self.chosen_look();
        match chosen {
            "lyrics" if !self.has_lyrics() => "cover",
            "visualizer" if !self.motion_allowed() => "cover",
            look => look,
        }
    }

    /// The sung line lights word by word now (timed words, music playing, the line not yet
    /// over): only then does the Lyrics look draw every frame.
    pub(super) fn words_lighting(&self) -> bool {
        let Some((id, Some(lyrics))) = &self.lyrics else {
            return false;
        };
        if !self.playback.playing
            || self
                .playback
                .current
                .as_ref()
                .is_none_or(|c| &c.track.id != id)
        {
            return false;
        }
        let Some(line) = self
            .lyric_line
            .and_then(|i| lyrics.lines.get(i).map(|l| (i, l)))
        else {
            return false;
        };
        let (i, line) = line;
        let end = lyrics.lines.get(i + 1).map_or(line.time + 6., |l| l.time);
        // The lyrics' clock (DESIGN part 20); no lit word while it is not known.
        let position = self.lyrics_place() + self.playback.lyrics_shift;
        self.playback.lyrics_timed
            && !line.words.is_empty()
            && position < end
            && line.word_at(position, end).is_some()
    }

    pub(super) fn motion_allowed(&self) -> bool {
        !self.settings.reduce_motion && super::motion::system_allows_animation()
    }

    /// The record's angle now: it turns while the music plays and stops where it is when it
    /// pauses (and keeps still with Reduce motion).
    pub(super) fn record_angle(&mut self) -> f32 {
        // Under the hand, where the hand turned it.
        if let Some(held) = self.held_record_angle() {
            return held;
        }
        let turning = self.playback.playing && self.motion_allowed();
        let (base, since) = self.record_spin;
        match (turning, since) {
            (true, None) => {
                self.record_spin = (base, Some(std::time::Instant::now()));
                base
            }
            (true, Some(at)) => (base + at.elapsed().as_secs_f32() * DEGREES_A_SECOND) % 360.,
            (false, Some(at)) => {
                let angle = (base + at.elapsed().as_secs_f32() * DEGREES_A_SECOND) % 360.;
                self.record_spin = (angle, None);
                angle
            }
            (false, None) => base,
        }
    }

    /// What stands where the cover does in the big player, for a look other than the cover.
    pub(super) fn look_stage(
        &self,
        look: &str,
        art: f32,
        room: f32,
        angle: f32,
        track: Option<&Track>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match look {
            "record" => self.record_disc(track, art, angle, cx),
            "visualizer" => div()
                .w(px((room - 120.).clamp(300., 960.)))
                .h(px(art))
                .flex()
                .items_center()
                .justify_center()
                .child(self.visualizer_light(art * 1.15, cx))
                .into_any_element(),
            // The words stay in their place: they scroll inside it, never over the song's name.
            _ => div()
                .w(px((room - 120.).clamp(420., 1000.)))
                .h(px(art + 60.))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(self.lyrics_view(LyricsKind::Immersive, cx))
                .into_any_element(),
        }
    }

    /// The cover as a record, as on Android: the whole cover round, fine dark grooves over it,
    /// a soft sheen, the hole, and the cream arm resting on it at the top right. The cover
    /// itself cannot turn here (pictures do not rotate in this toolkit), so the sheen turns.
    fn record_disc(
        &self,
        track: Option<&Track>,
        size: f32,
        angle: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let white = gpui::white();
        let black = gpui::black();
        let cover = track
            .and_then(|t| t.artwork.as_deref())
            .and_then(|path| super::thumbs::for_size(path, size))
            .map(|file| {
                img(file)
                    .absolute()
                    .inset_0()
                    .size(px(size))
                    .rounded_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                let tone = track.map_or(p.accent, |t| {
                    super::widgets::seed_color(&super::widgets::track_seed(t))
                });
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .bg(tone)
                    .into_any_element()
            });
        // Rings from near the edge to the label, as Android draws them.
        let grooves = (0..14).map(move |i| {
            let k = 0.95 - i as f32 * 0.045;
            let inset = size * (1. - k) / 2.;
            div()
                .absolute()
                .top(px(inset))
                .left(px(inset))
                .size(px(size * k))
                .rounded_full()
                .border_1()
                .border_color(black.opacity(0.16))
        });
        // The sheen: light from one side and less from the other, turning with the record.
        let light = |turn: f32, strength: f32| {
            div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(linear_gradient(
                    angle + turn,
                    linear_color_stop(white.opacity(0.), 0.5),
                    linear_color_stop(white.opacity(strength), 1.),
                ))
        };
        let centred = |el: Div| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(el)
        };
        // The arm turns about its pivot (drawn in the middle of its own square): on the record
        // while it plays, swung off it while paused (DJ mode: `record_deck`).
        let turn = self.deck_ui.arm_now;
        let reach = size * 0.8;
        let (pivot_x, pivot_y) = super::record_deck::PIVOT;
        let arm = |name: &'static str, color: Hsla, drop: f32| {
            div()
                .absolute()
                .top(px(size * pivot_y - reach / 2. + drop))
                .left(px(size * pivot_x - reach / 2.))
                .child(
                    super::widgets::glyph(name)
                        .size(px(reach))
                        .text_color(color)
                        .with_transformation(Transformation::rotate(radians(turn.to_radians()))),
                )
        };
        // Where the record is, for the mouse's angle round its middle.
        let bounds = self.deck_ui.bounds.clone();
        let place = canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
            .absolute()
            .inset_0();
        let cream = rgb(0xF2E8D6);
        div()
            .id("record")
            .size(px(size))
            .flex_shrink_0()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .bg(hsla(0., 0., 0.05, 1.))
                    .shadow(vec![BoxShadow {
                        color: black.opacity(0.55),
                        offset: point(px(0.), px(18.)),
                        blur_radius: px(48.),
                        spread_radius: px(-6.),
                    }]),
            )
            .child(cover)
            .children(grooves)
            .child(light(135., 0.14))
            .child(light(315., 0.08))
            .child(centred(
                div()
                    .size(px(size * 0.094))
                    .rounded_full()
                    .bg(black.opacity(0.55)),
            ))
            .child(centred(
                div()
                    .size(px((size * 0.028).max(5.)))
                    .rounded_full()
                    .bg(rgb(0x0F0E0D)),
            ))
            .child(arm("record-arm-pivot", black.opacity(0.3), 6.))
            .child(arm("record-arm-pivot", cream.into(), 0.))
            .child(arm("record-arm-pivot-dot", rgb(0x1B1816).into(), 0.))
            .child(place)
            .when(self.playback.scratch, |el| el.cursor_grab())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.record_down(event.position, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.record_moved(event.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.record_up(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| this.record_up(cx)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod sleeve_tests {
    use super::{selected_look, sleeve_defaults};

    #[test]
    fn default_cover_is_immersive_and_an_explicit_opt_out_survives() {
        use needle_core::model::Settings;
        let fresh: Settings = serde_json::from_str("{}").unwrap();
        assert!(fresh.immersive_cover);
        assert_eq!(fresh.big_look, "cover");
        let (vinyl, _) = sleeve_defaults(None, None, None, fresh.immersive_cover);
        assert_eq!(selected_look("cover", vinyl, false), "cover");
        let saved: Settings =
            serde_json::from_value(serde_json::json!({"immersive_cover":false})).unwrap();
        assert!(!saved.immersive_cover);
    }

    #[test]
    fn vinyl_requires_a_choice_and_leaves_library_art_alone() {
        assert_eq!(sleeve_defaults(None, None, None, false), (false, true));
        assert_eq!(
            sleeve_defaults(Some(true), Some(false), None, false),
            (true, false)
        );
        assert_eq!(
            sleeve_defaults(Some(false), Some(true), Some(true), false),
            (false, true)
        );
    }

    #[test]
    fn previously_saved_sleeve_and_immersive_choices_are_preserved() {
        assert_eq!(
            sleeve_defaults(None, None, Some(false), false),
            (false, false)
        );
        assert_eq!(sleeve_defaults(None, None, Some(true), false), (true, true));
        assert_eq!(sleeve_defaults(None, None, Some(true), true), (false, true));
        assert_eq!(sleeve_defaults(Some(true), None, None, true), (true, true));
    }

    #[test]
    fn vinyl_is_separate_from_the_turntable_and_video() {
        assert_eq!(selected_look("cover", false, false), "cover");
        assert_eq!(selected_look("cover", true, false), "vinyl");
        for name in ["record", "lyrics", "visualizer"] {
            assert_eq!(selected_look(name, true, false), name);
        }
        assert_eq!(selected_look("cover", true, true), "video");
    }
}
