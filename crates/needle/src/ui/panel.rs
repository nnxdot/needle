use super::{
    AppView, Event, Panel, motion, pal,
    widgets::{artwork, faint, glyph, icon, icon_button, meta, quality, segmented, strong},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
};
use needle_core::{audio::Command, integrations, model::format_duration};
use std::path::PathBuf;

fn when(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%-d %b %Y")
                .to_string()
        })
        .unwrap_or_default()
}

/// The height of a row in the queue.
const QUEUE_ROW: f32 = 55.;

/// A song in Up next being dragged to a new place: the row as it was picked up.
#[derive(Clone)]
pub struct DraggedQueueRow {
    from: usize,
    track: needle_core::model::Track,
    width: f32,
    /// Its source mark shows (Settings › Appearance › Mark where songs are from).
    mark: bool,
}

/// The row lifted under the pointer while it is dragged.
pub struct QueueRowLift {
    track: needle_core::model::Track,
    width: f32,
    mark: bool,
}
impl Render for QueueRowLift {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        div()
            .w(px(self.width))
            .h(px(QUEUE_ROW))
            .px_2()
            .rounded(px(super::glass::SMALL))
            .bg(p.raised)
            .border_1()
            .border_color(p.accent.opacity(0.5))
            .shadow_lg()
            // Its own view: the page's ink is not inherited, so it is set here.
            .text_color(p.ink)
            .flex()
            .items_center()
            .gap_3()
            .child(artwork(Some(&self.track), 38., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(13.))
                            .truncate()
                            .child(self.track.title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .children(
                                self.mark
                                    .then(|| super::marks::track_mark(&self.track, 11., cx))
                                    .flatten(),
                            )
                            .child(
                                meta(self.track.display_artist().to_string(), cx)
                                    .min_w_0()
                                    .truncate(),
                            ),
                    ),
            )
    }
}

/// The drag in Up next, while it goes on (see queue_drag.rs).
pub struct QueueDrag {
    from: usize,
    id: String,
    /// The place it would take now.
    over: usize,
    /// The pointer, points from the list's top, and the list's height.
    pointer: f32,
    height: f32,
    /// The list scrolls by itself (the pointer is near an edge).
    scrolling: bool,
    /// Rows that have made room once, and slide back when they no longer need to.
    touched: std::collections::HashSet<usize>,
    serial: u64,
}

/// A drop the player has not answered yet: Up next shows the song in its new place meanwhile.
pub struct QueueDrop {
    from: usize,
    to: usize,
    id: String,
    at: std::time::Instant,
}

/// A song moved up in the queue: its rows slide into place once the player has moved it.
pub struct QueueMove {
    serial: u64,
    /// Where it went.
    to: usize,
    /// The song moved.
    id: String,
    at: std::time::Instant,
}

impl AppView {
    /// The side panel as a pane that moves: just opened, it slides in from the right and
    /// fades in; closing (`shown` false), it slides out and fades. Still otherwise.
    pub(super) fn panel_pane(
        &self,
        width: f32,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pane = div()
            .h_full()
            .flex_shrink_0()
            .flex()
            .child(self.panel(width, window, cx));
        let (opened, since) = self.panel_opened;
        match self.panel_closing {
            Some(closing) if !shown => motion::fade(
                pane.occlude(),
                ("panel-out", closing),
                super::PANEL_OUT_MS,
                cx,
                |el, f, m| el.opacity(1. - f).relative().left(px(20. * m)),
            ),
            // Only just after it opened: a panel drawn again later (after the big player)
            // does not slide in again.
            _ if opened > 0 && since.elapsed() < std::time::Duration::from_millis(400) => {
                motion::fade(pane, ("panel-open", opened), 200, cx, |el, f, m| {
                    el.opacity(f).relative().left(px(20. * (1. - m)))
                })
            }
            _ => pane.into_any_element(),
        }
    }

    pub(super) fn panel(
        &self,
        width: f32,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab = match self.panel {
            Panel::Details => 0,
            Panel::Queue => 1,
            Panel::Lyrics => 2,
        };
        let weak = cx.entity().downgrade();
        let floating = self.on_glass();
        // Windows and Linux: a frosted pane floating over the page's right side, as on the Mac.
        let frosted = self.floating() && !floating;
        // The width inside the pane: the frosted pane is 18 px narrower than its column and
        // has a 1 px edge on each side; the Mac's glass pane is padded 14 px.
        let inner = if frosted {
            width - 18. - 2.
        } else if floating {
            width - 28.
        } else {
            width
        };
        div()
            .w(px(if frosted { width - 18. } else { width }))
            .flex_shrink_0()
            .h_full()
            .relative()
            .flex()
            .flex_col()
            // macOS: a pane of glass beside the page, like macOS's inspectors.
            .when(floating, |el| {
                el.p(px(14.)).child(super::glass::probe(
                    "panel",
                    (8., 8., 10., 8.),
                    false,
                    20.,
                    true,
                ))
            })
            .when(frosted, |el| {
                let radius = if cfg!(target_os = "macos") {
                    22.
                } else {
                    super::glass::LARGE
                };
                super::player2::frosted(el, radius, cx)
                    .overflow_hidden()
                    .py(px(6.))
            })
            .when(!floating && !frosted, |el| {
                el.border_l_1().border_color(pal(cx).line_soft)
            })
            .child(
                div()
                    .h(px(52.))
                    .px_4()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(segmented(
                        "panel-tab",
                        &["Details", "Queue", "Lyrics"],
                        tab,
                        cx,
                        move |index, _, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.panel = match index {
                                    0 => Panel::Details,
                                    1 => Panel::Queue,
                                    _ => Panel::Lyrics,
                                };
                                this.details_here = index == 0;
                                this.lyric_glide =
                                    this.panel == Panel::Lyrics && this.lyric_line.is_some();
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        icon_button("close-panel", "panel", "Hide panel")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.show_inspector = false;
                                this.persist_settings();
                                cx.notify();
                            })),
                    ),
            )
            .child({
                // The pane moves as it opens; its content does not move again. A new tab fades
                // in (not from a key).
                let body = div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(match self.panel {
                        Panel::Details => self.details(inner, cx).into_any_element(),
                        Panel::Queue => self.queue(cx).into_any_element(),
                        Panel::Lyrics => div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .pl_5()
                            .pr_2()
                            .pb_3()
                            .child(self.lyrics_view(super::lyrics::LyricsKind::Side, cx))
                            .into_any_element(),
                    });
                let (tab, since) = self.panel_tab;
                if tab == 0 || since.elapsed() > std::time::Duration::from_millis(300) {
                    body.into_any_element()
                } else {
                    motion::fade(body, ("panel-tab", tab), 120, cx, |el, f, _| el.opacity(f))
                }
            })
    }

    fn fact(&self, key: &str, value: impl Into<SharedString>, cx: &App) -> Div {
        div()
            .flex()
            .gap_3()
            .py(px(5.))
            .child(meta(key.to_string(), cx).w(px(92.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.5))
                    .truncate()
                    .child(value.into()),
            )
    }

    /// A fact with a source's mark before its value.
    fn fact_marked(
        &self,
        key: &str,
        value: impl Into<SharedString>,
        mark: Option<AnyElement>,
        cx: &App,
    ) -> Div {
        div()
            .flex()
            .gap_3()
            .py(px(5.))
            .child(meta(key.to_string(), cx).w(px(92.)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(mark)
                    .child({
                        let value: SharedString = value.into();
                        super::chrome::full_text(
                            div()
                                .id(SharedString::from(format!("fact-{key}")))
                                .min_w_0()
                                .text_size(px(12.5))
                                .truncate()
                                .child(value.clone()),
                            value,
                        )
                    }),
            )
    }

    /// The Details tab, `width` the width inside the pane.
    fn details(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let selected: Vec<_> = self.selected_rows().collect();
        if selected.len() > 1 {
            let duration: f64 = selected.iter().map(|t| t.duration).sum();
            let count = selected.len();
            return div()
                .id("multi-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().flex_shrink_0().p_3().rounded(px(16.)).border_1().border_color(p.line_soft)
                    .flex().flex_col().gap_1().bg(linear_gradient(120.,
                        linear_color_stop(p.accent.opacity(0.16),0.),linear_color_stop(p.ink.opacity(0.03),1.)))
                    .child(div().mb_2().h(px(73.)).relative()
                        .children(selected.iter().take(5).enumerate().rev().map(|(i,t)|
                            div().absolute().left(px(i as f32*34.)).rounded(px(9.)).shadow_md()
                                .child(super::widgets::artwork_rounded(Some(t),72.,9.,cx)))))
                    .child(super::widgets::display(format!("{} tracks selected",super::widgets::count(count)),20.))
                    .when(duration>=0.5,|el|el.child(meta(format_duration(duration),cx))))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            Button::new("multi-play")
                                .primary()
                                .small()
                                .icon(icon("play"))
                                .label("Play")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let selected = this.selected_shared();
                                    let reason = this.reason(cx);
                                    this.play_tracks(selected, &reason);
                                })),
                        )
                        .child(
                            Button::new("multi-queue")
                                .small()
                                .icon(icon("queue"))
                                .label("Add to queue")
                                .on_click(cx.listener(|this, _, _, _| {
                                    let selected = this.selected_shared();
                                    this.enqueue(selected);
                                })),
                        ),
                )
                .child(
                    Button::new("multi-edit")
                        .small()
                        .icon(icon("edit"))
                        .label(format!("Edit tags on {count} tracks"))
                        .on_click(cx.listener(|this, _, window, cx| this.edit_tags(window, cx))),
                )
                .when(self.editing, |el| el.child(self.tag_editor(cx)))
                .child(faint(super::widgets::keys("Shift-click selects a range. Ctrl-click adds or removes one track. Right-click for more."), cx).line_height(relative(1.5)))
                .into_any_element();
        }
        let Some(track) = self.details_track() else {
            return div()
                .flex_1()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(strong("Nothing selected"))
                .child(
                    meta(
                        "Select a track to see its details, rate it, or fix its tags.",
                        cx,
                    )
                    .line_height(relative(1.5)),
                )
                .into_any_element();
        };
        let album_page = self.album_target(&track);
        let hearted = self.hearted(&track, track.rating);
        let heart_track = track.clone();
        let focus = self
            .playback
            .current
            .as_ref()
            .is_some_and(|i| i.track.id == track.id);
        let rating = track.rating;
        let id = track.id.clone();
        let (play, queue) = (track.clone(), track.clone());
        let path = track.file_path().trim_start_matches("\\\\?\\").to_string();
        let streamed_from = track.source().map(|(plugin, _)| {
            if let Some(source) = needle_core::catalogue::source_of(&track)
                .filter(|s| s.kind != needle_core::catalogue::SourceKind::Other)
            {
                return source.name;
            }
            self.plugins
                .plugins()
                .into_iter()
                .find(|p| p.manifest.id == plugin)
                .and_then(|p| p.source.map(|s| s.name))
                .unwrap_or_else(|| plugin.to_string())
        });
        let streamed = streamed_from.is_some();
        let outside = matches!(
            needle_core::outside::kind_of(&track),
            needle_core::outside::StreamKind::Outside(_)
        );
        div()
            .id("details-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .pb_6()
            .flex()
            .flex_col()
            .gap_4()
            .child({
                let side=if self.editing{96.}else{(width-34.).floor().max(96.)};
                let length=super::widgets::length(track.duration);
                div().relative().flex_shrink_0().size(px(side)).rounded(px(16.)).shadow_md()
                    .child(super::widgets::artwork_rounded(Some(&track),side,16.,cx))
                    .when(!self.editing && !length.is_empty(),|el|el.child(
                        super::lists::even_digits(div().absolute().bottom_2().right_2().rounded_full().px_2().py_1()
                            .bg(gpui::black().opacity(0.67)).text_color(gpui::white()).text_size(px(11.5)).child(length))))
            })
            .child(
                div().flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(focus,|el|el.child(div().flex().items_center().gap_2().mb_1()
                        .child(motion::equalizer(p.accent,self.playback.playing,cx))
                        .child(faint(if self.playback.playing{"Now playing"}else{"Paused"},cx).text_color(p.accent).font_weight(FontWeight::SEMIBOLD))))
                    .child(super::widgets::display(track.title.clone(),22.).line_height(px(26.)).font_weight(FontWeight::BOLD))
                    .when(super::video_ui::offered() && needle_core::video::is_video(&track), |el| {
                        el.child(div().flex().child(super::video_ui::video_sign(cx)))
                    })
                    .child(
                        self.artist_links("details-artist", &track, track.display_artist().to_string(), p.ink, cx)
                            .text_size(px(13.5)),
                    )
                    .when(!needle_core::video::is_video(&track), |el| el.child(
                        div()
                            .id("details-album")
                            .text_size(px(12.5))
                            .text_color(p.ink_2)
                            .cursor_pointer()
                            .hover(|s| s.underline().text_color(p.ink))
                            .child(track.display_album().to_string())
                            .on_click(cx.listener(move |this, _, window, cx| this.navigate(album_page.clone(), window, cx))),
                    )),
            )
            // Song | Video, for the item that plays.
            .when(
                self.playback.current.as_ref().is_some_and(|c| c.track.id == track.id),
                |el| el.children(self.version_switch("details-version", cx).map(|s| div().flex().mt(px(-10.)).child(s))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_col()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div().w_full().flex().items_center().justify_between()
                        .child(div().flex().children((1..=5).map(|star| {
                            let id = id.clone();
                            let lit = rating >= star;
                            div()
                                .id(("star", star as usize))
                                .p(px(3.))
                                .cursor_pointer()
                                .text_color(if lit { p.accent } else { p.ink_3 })
                                .hover(|s| s.text_color(p.accent))
                                .child(glyph(if lit { "star-fill" } else { "star" }).size(px(17.)).text_color(if lit { p.accent } else { p.ink_3 }))
                                .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(format!("Rate {star} of 5")).build(window, cx))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_rating(std::slice::from_ref(&id), if rating == star { 0 } else { star });
                                    cx.notify();
                                }))
                        })))
                        .child(div().flex().items_center().gap_2()
                            .children(super::lists::quality_badge("details-quality",&track,true,cx))
                            .child(icon_button("details-heart",if hearted{"heart-fill"}else{"heart"},
                                if hearted{"Remove from favorites"}else{"Add to favorites"}).small()
                                .text_color(if hearted{p.accent}else{p.ink_2})
                                .on_click(cx.listener(move|this,_,_,cx|{
                                    this.press_heart(&heart_track,heart_track.rating);
                                    cx.notify();
                                })))),
                    )
                    .child(
                        div().w_full().p_1().rounded(px(18.)).border_1().border_color(p.line_soft).bg(p.ink.opacity(0.04))
                            .flex()
                            .gap_1()
                            .items_center()
                            // "Open in <source>": the song or video on its service's own page.
                            .when_some(super::catalogue_ui::track_page(&track), |el, (label, url)| {
                                el.child(
                                    icon_button("details-open", "external", label)
                                        .small()
                                        .on_click(move |_, _, cx| cx.open_url(&url)),
                                )
                            })
                            .child(
                                icon_button("details-queue", "queue", "Add to queue")
                                    .small()
                                    .disabled(track.missing)
                                    .on_click(cx.listener(move |this, _, _, _| this.enqueue(vec![queue.clone()]))),
                            )
                            .when(!streamed, |el| {
                                el.child(
                                    icon_button("details-edit", "edit", "Edit tags · Ctrl+E")
                                        .small()
                                        .on_click(cx.listener(|this, _, window, cx| this.edit_tags(window, cx))),
                                )
                            })
                            .child(div().flex_1())
                            .child(self.pill("details-play","play","Play",true,!track.missing,cx)
                                .when(!track.missing,|el| el.on_click(cx.listener(move |this, _, _, _| this.play_tracks(vec![play.clone()], "Chosen from track details"))))),
                    ),
            )
            .when(self.editing, |el| el.child(self.tag_editor(cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_shrink_0().pt_2().border_t_1().border_color(p.line_soft)
                    .child(strong("Track information").mb_1())
                    // What is not known shows nothing (no dash, no zero): its row is left out.
                    .when_some(Some(quality(&track)).filter(|q| !q.trim().is_empty()), |el, q| el.child(self.fact("Quality", q, cx)))
                    // A song in an outside player (Apple Music): no sample rate to tell, and
                    // nothing Needle can measure.
                    .when_some(
                        Some(sample_rate_text(track.sample_rate, track.channels)).filter(|t| !outside && !t.is_empty()),
                        |el, text| el.child(self.fact("Sample rate", text, cx)),
                    )
                    .when_some(Some(super::widgets::length(track.duration)).filter(|l| !l.is_empty()), |el, l| el.child(self.fact("Length", l, cx)))
                    .when(track.year > 0, |el| el.child(self.fact("Year", track.year.to_string(), cx)))
                    .when(!track.genre.is_empty(), |el| el.child(self.fact("Genre", track.genre.clone(), cx)))
                    .child(self.fact(
                        "Sound",
                        match self.sound_of(&track.id) {
                            Some(sound) => sound.summary(),
                            None => track.bpm.map(|v| format!("{v:.0} BPM")).unwrap_or_else(|| "Not measured yet".into()),
                        },
                        cx,
                    ))
                    .child(self.fact(
                        "Plays",
                        match (track.play_count, track.last_played) {
                            (0, _) => "Never played".into(),
                            (n, Some(last)) if !when(last).is_empty() => format!("{n} · last {}", when(last)),
                            (n, Some(_)) => n.to_string(),
                            (n, None) => n.to_string(),
                        },
                        cx,
                    ))
                    .child(self.fact("Added", when(track.added_at), cx))
                    .when(!outside, |el| el.child(
                        self.fact("ReplayGain", track.replay_gain.map(|g| format!("{g:+.2} dB")).unwrap_or_else(|| "Not measured".into()), cx)
                            .items_center()
                            .child(
                                Button::new("measure-loudness")
                                    .ghost()
                                    .xsmall()
                                    .label(if track.replay_gain.is_some() { "Remeasure" } else { "Measure" })
                                    .on_click({
                                        let id = track.id.clone();
                                        cx.listener(move |this, _, _, cx| {
                                            this.measure_loudness(id.clone());
                                            cx.notify();
                                        })
                                    }),
                            ),
                    ))
                    .when(!outside, |el| el.child(
                        self.fact("Album gain", track.album_replay_gain.map(|g| format!("{g:+.2} dB")).unwrap_or_else(|| "Not measured".into()), cx)
                            .items_center()
                            .child(
                                Button::new("measure-album")
                                    .ghost()
                                    .xsmall()
                                    .label("Measure")
                                    .tooltip("Measure the whole album")
                                    .on_click({
                                        let id = track.id.clone();
                                        cx.listener(move |this, _, _, cx| {
                                            let library = this.library.clone();
                                            let id = id.clone();
                                            this.notify("Measuring the whole album in the background…");
                                            this.background(move || {
                                                let album = needle_core::analysis::scan_album_loudness(&library, &id)?;
                                                Ok(format!(
                                                    "Album measured: {:.1} LUFS · gain {:+.2} dB across {} tracks.",
                                                    album.integrated_lufs,
                                                    album.replay_gain_db,
                                                    album.tracks.len()
                                                ))
                                            });
                                            cx.notify();
                                        })
                                    }),
                            ),
                    ))
                    .map(|el| match streamed_from.clone() {
                        // A song on a music server: say where it comes from, not a made-up path.
                        Some(server) => el.child(self.fact_marked(
                            "From",
                            if needle_core::sources::is_kept(&track) {
                                format!("{server} · kept on this computer")
                            } else if needle_core::sources::is_cached(&track) {
                                format!("{server} · played lately, so it is on this computer")
                            } else {
                                server
                            },
                            super::marks::track_mark(&track, 12., cx),
                            cx,
                        )),
                        None => el.child(
                            self.fact("File", path.clone(), cx).child(
                                icon_button("copy-path", "copy", "Copy file path")
                                    .xsmall()
                                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(path.clone()))),
                            ),
                        ),
                    }),
            )
            // A song on a music server has no file here to split.
            .when(!streamed, |el| {
                el.child(
                    div()
                        .pt_3()
                        .border_t_1()
                        .border_color(p.line_soft)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(faint("Stems", cx))
                        .child(self.stems_view(Some(track.clone()), false, cx)),
                )
            })
            // A song from a stream-only source (Apple Music): its tags are the service's, not
            // Needle's to fix.
            .when(!needle_core::sources::is_stream_only(&track), |el| {
                el.child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(p.line_soft)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(faint("Fix metadata online", cx))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("lookup-metadata")
                                    .small()
                                    .icon(icon("globe"))
                                    .label(if self.lookup_busy { "Looking up…" } else { "MusicBrainz" })
                                    .disabled(self.lookup_busy)
                                    .tooltip("Search MusicBrainz by artist and title. Sends only that text.")
                                    .on_click(cx.listener(|this, _, _, cx| this.lookup(cx))),
                            )
                            .when(!streamed, |el| el.child(
                                Button::new("fingerprint-lookup")
                                    .small()
                                    .ghost()
                                    .label("Identify by sound")
                                    .disabled(self.lookup_busy)
                                    .tooltip("Send an audio fingerprint to AcoustID. Needs an AcoustID key.")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(track) = this.details_track() {
                                            let library = this.library.clone();
                                            let sender = this.sender.clone();
                                            this.lookup_busy = true;
                                            std::thread::spawn(move || {
                                                let key = integrations::acoustid_key().unwrap_or_default();
                                                // A CUE track is only part of its file, which would not match.
                                                let result = if track.cue.is_some() {
                                                    Err(anyhow::anyhow!("songs from a CUE sheet can't be identified by sound"))
                                                } else {
                                                    integrations::acoustid_lookup(&library, &PathBuf::from(&track.path), &key)
                                                };
                                                let _ = sender.send(match result {
                                                    Ok(matches) => Event::Matches(track.id, matches),
                                                    Err(error) => Event::Error(format!("AcoustID: {error:#}")),
                                                });
                                            });
                                            cx.notify();
                                        }
                                    })),
                            )),
                    )
                    .children(self.matches.iter().enumerate().map(|(index, recording)| {
                        let recording = recording.clone();
                        let track_id = track.id.clone();
                        let release = recording.release_id.clone();
                        div()
                            .p_3()
                            .rounded(px(8.))
                            .bg(p.raised)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(strong(recording.title.clone()))
                            .child(meta(format!("{} · {}", recording.artist, recording.album), cx))
                            .child(
                                div()
                                    .mt_1()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        Button::new(("review-match", index))
                                            .xsmall()
                                            .label("Use these tags")
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                // The tags of the one song shown, not of all
                                                // those selected.
                                                let shown = this.details_track();
                                                this.selection.ids =
                                                    shown.iter().map(|t| t.id.clone()).collect();
                                                this.focused = shown;
                                                this.edit_tags(window, cx);
                                                for (input, value) in [
                                                    (&this.tags.title, recording.title.clone()),
                                                    (&this.tags.artist, recording.artist.clone()),
                                                    (&this.tags.album, recording.album.clone()),
                                                ] {
                                                    input.update(cx, |s, cx| s.set_value(value, window, cx));
                                                }
                                                this.pending_mbid = Some(recording.id.clone());
                                                cx.notify();
                                            })),
                                    )
                                    .when_some(release, |el, release| {
                                        el.child(
                                            Button::new(("cover-match", index))
                                                .xsmall()
                                                .ghost()
                                                .label("Use its cover")
                                                .on_click(cx.listener(move |this, _, _, _| {
                                                    let library = this.library.clone();
                                                    let (id, release) = (track_id.clone(), release.clone());
                                                    this.background(move || {
                                                        integrations::cover_art(&library, &id, &release)?;
                                                        Ok("Cover art saved to the library cache.".into())
                                                    });
                                                })),
                                        )
                                    }),
                            )
                    })),
            )
            })
            .into_any_element()
    }

    /// The pointer moved with a row of Up next held.
    fn queue_drag_moved(&mut self, event: &DragMoveEvent<DraggedQueueRow>, cx: &mut Context<Self>) {
        let (from, id) = {
            let dragged = event.drag(cx);
            (dragged.from, dragged.track.id.clone())
        };
        let len = self.playback.queue.len();
        if self
            .playback
            .queue
            .get(from)
            .is_none_or(|i| i.track.id != id)
        {
            // The queue changed under the drag (the song playing ended, say): it is let go.
            self.queue_drag = None;
            return;
        }
        let y = f32::from(event.event.position.y - event.bounds.top());
        // Beside the list (on the way to a drop outside, which puts it back) it does not
        // scroll: no height, no edges.
        let x = event.event.position.x;
        let beside = x < event.bounds.left() || x > event.bounds.right();
        let height = if beside {
            0.
        } else {
            f32::from(event.bounds.size.height)
        };
        let scrolled = f32::from(self.queue_scroll.0.borrow().base_handle.offset().y);
        let over = super::queue_drag::target(y - scrolled, QUEUE_ROW, len);
        let serial = self.queue_drag.as_ref().map_or(0, |d| d.serial);
        let drag = match &mut self.queue_drag {
            Some(drag) if drag.from == from && drag.id == id => drag,
            slot => slot.insert(QueueDrag {
                from,
                id,
                over: from,
                pointer: y,
                height,
                scrolling: false,
                touched: Default::default(),
                serial: serial + 1,
            }),
        };
        drag.pointer = y;
        drag.height = height;
        if over != drag.over {
            drag.touched
                .extend(super::queue_drag::moved_rows(from, drag.over));
            drag.touched
                .extend(super::queue_drag::moved_rows(from, over));
            drag.over = over;
            cx.notify();
        }
        if super::queue_drag::edge_speed(y, height) != 0. && !drag.scrolling {
            drag.scrolling = true;
            // Near an edge the list scrolls on by itself, each frame, while the row is held
            // there.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(16))
                        .await;
                    let on = this
                        .update(cx, |this, cx| this.queue_edge_scroll(cx))
                        .unwrap_or(false);
                    if !on {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    /// One step of the scroll near an edge; false once it stops.
    fn queue_edge_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let len = self.playback.queue.len();
        let Some(drag) = self.queue_drag.as_mut().filter(|_| cx.has_active_drag()) else {
            return false;
        };
        let speed = super::queue_drag::edge_speed(drag.pointer, drag.height);
        let scroll = self.queue_scroll.0.borrow().base_handle.clone();
        let offset = scroll.offset();
        let lowest = -f32::from(scroll.max_offset().height);
        let y = (f32::from(offset.y) - speed).clamp(lowest.min(0.), 0.);
        if speed == 0. || y == f32::from(offset.y) {
            drag.scrolling = false;
            return false;
        }
        scroll.set_offset(point(offset.x, px(y)));
        let over = super::queue_drag::target(drag.pointer - y, QUEUE_ROW, len);
        if over != drag.over {
            let from = drag.from;
            drag.touched
                .extend(super::queue_drag::moved_rows(from, drag.over));
            drag.touched
                .extend(super::queue_drag::moved_rows(from, over));
            drag.over = over;
        }
        cx.notify();
        true
    }

    /// A row of Up next let go over the list: the song moves there, at once on screen.
    fn queue_dropped(&mut self, dragged: &DraggedQueueRow, cx: &mut Context<Self>) {
        let Some(drag) = self.queue_drag.take() else {
            return;
        };
        cx.notify();
        if drag.from != dragged.from
            || drag.over == drag.from
            || self
                .playback
                .queue
                .get(drag.from)
                .is_none_or(|i| i.track.id != drag.id)
        {
            return;
        }
        super::queue_drag::move_item(
            std::sync::Arc::make_mut(&mut self.playback.queue),
            drag.from,
            drag.over,
        );
        self.queue_drop = Some(QueueDrop {
            from: drag.from,
            to: drag.over,
            id: drag.id,
            at: std::time::Instant::now(),
        });
        self.player.send(Command::Move(drag.from, drag.over));
    }

    /// Escape while a row of Up next is held: it goes back to its place.
    pub(super) fn cancel_queue_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.queue_drag.take().is_none() {
            return false;
        }
        cx.stop_active_drag(window);
        cx.notify();
        true
    }

    /// Up next as the player gave it, with a drop it has not answered yet already in place; a
    /// drag that ended away from the list is forgotten.
    pub(super) fn settle_queue_drag(&mut self, cx: &mut Context<Self>) {
        if self.queue_drag.is_some() && !cx.has_active_drag() {
            self.queue_drag = None;
            cx.notify();
        }
        if let Some(drop) = &self.queue_drop {
            let landed = self
                .playback
                .queue
                .get(drop.to)
                .is_some_and(|i| i.track.id == drop.id);
            if landed || drop.at.elapsed() > std::time::Duration::from_millis(800) {
                self.queue_drop = None;
            } else if self
                .playback
                .queue
                .get(drop.from)
                .is_some_and(|i| i.track.id == drop.id)
            {
                super::queue_drag::move_item(
                    std::sync::Arc::make_mut(&mut self.playback.queue),
                    drop.from,
                    drop.to,
                );
            }
        }
    }

    pub(super) fn empty_queue(&self, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        div()
            .rounded(px(14.))
            .p_3()
            .flex()
            .gap_3()
            .items_center()
            .bg(p.ink.opacity(0.036))
            .border_1()
            .border_color(p.line_soft)
            .child(
                div()
                    .size(px(36.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.13))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph("queue").text_color(p.accent)),
            )
            .child(
                meta(
                    if self.settings.autoplay_query.trim().is_empty() {
                        "Right-click a song and choose Add to queue."
                    } else {
                        "Your autoplay rule picks what comes next."
                    },
                    cx,
                )
                .flex_1()
                .min_w_0()
                .line_height(relative(1.5)),
            )
    }

    /// The next song stays in reach while browsing a long queue in Now playing.
    pub(super) fn next_cover(&self, cx: &mut Context<Self>) -> Div {
        let Some(next) = self.playback.queue.first() else {
            return div();
        };
        let track = &next.track;
        let p = pal(cx);
        let id = track.id.clone();
        let jump = id.clone();
        let tone = track
            .artwork
            .as_deref()
            .filter(|_| self.settings.music_colors)
            .and_then(|path| self.cached_look(path))
            .map(|look| look.vivid)
            .unwrap_or(p.accent);
        let label = format!("{} · {}", track.title, track.display_artist());
        div()
            .flex_shrink_0()
            .rounded(px(17.))
            .border_1()
            .border_color(p.ink.opacity(0.08))
            .p_3()
            .flex()
            .items_center()
            .gap_3()
            .bg(linear_gradient(
                110.,
                linear_color_stop(tone.opacity(if p.dark { 0.25 } else { 0.15 }), 0.),
                linear_color_stop(p.ink.opacity(0.038), 1.),
            ))
            .child(
                div()
                    .id("next-cover-play")
                    .relative()
                    .group("next-play")
                    .rounded(px(10.))
                    .shadow_md()
                    .cursor_pointer()
                    .flex_shrink_0()
                    .child(super::widgets::artwork_rounded(Some(track), 70., 10., cx))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(10.))
                            .bg(gpui::black().opacity(0.45))
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.)
                            .group_hover("next-play", |s| s.opacity(1.))
                            .child(glyph("play").size(px(24.)).text_color(gpui::white())),
                    )
                    .tooltip(|w, cx| gpui_component::tooltip::Tooltip::new("Play now").build(w, cx))
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, _| {
                        if e.click_count() == 1 {
                            this.player.send(Command::JumpTo(id.clone(), 0));
                        }
                    })),
            )
            .child(
                div()
                    .id("next-track-text")
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, _| {
                        if event.click_count() == 2 {
                            this.player.send(Command::JumpTo(jump.clone(), 0));
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(glyph("next").size(px(12.)).text_color(p.accent))
                            .child(
                                faint("Playing next", cx)
                                    .text_color(p.accent)
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(super::chrome::full_text(
                        div()
                            .id("next-song")
                            .min_w_0()
                            .truncate()
                            .child(super::widgets::display(track.title.clone(), 18.).truncate()),
                        label,
                    ))
                    .child(meta(track.display_artist().to_string(), cx).truncate()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(super::lists::even_digits(meta(
                        super::widgets::length(track.duration),
                        cx,
                    )))
                    .child(
                        icon_button("next-dismiss", "close", "Remove from queue")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.player.send(Command::Remove(0));
                            })),
                    ),
            )
    }

    /// Keep the time visible at rest, and hold the same width while editing a row.
    pub(super) fn up_next_tools(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let duration = self.playback.queue[index].track.duration;
        div()
            .relative()
            .w(px(52.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .child(super::lists::even_digits(
                faint(super::widgets::length(duration), cx)
                    .absolute()
                    .right_0()
                    .group_hover("up-next", |s| s.opacity(0.)),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .opacity(0.)
                    .group_hover("up-next", |s| s.opacity(1.))
                    .when(index > 0, |el| {
                        el.child(
                            icon_button(("big-promote", index), "arrow-up", "Play next")
                                .xsmall()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.player.send(Command::Move(index, 0));
                                })),
                        )
                    })
                    .child(
                        icon_button(("big-remove", index), "close", "Remove from queue")
                            .xsmall()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.player.send(Command::Remove(index));
                            })),
                    ),
            )
    }

    pub(super) fn queue(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let count = self.playback.queue.len();

        let progress = self
            .playback
            .current
            .as_ref()
            .map(|item| item.track.duration)
            .filter(|d| *d > 0. && !self.length_unknown())
            .map(|d| (self.playback.position / d).clamp(0., 1.) as f32);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when_some(self.playback.current.as_ref(), |el, item| {
                el.child(
                    div()
                        .mx_4()
                        .mb_3()
                        .relative()
                        .p_3()
                        .rounded(px(15.))
                        .border_1()
                        .border_color(p.line_soft)
                        .bg(linear_gradient(110.,linear_color_stop(p.accent.opacity(if p.dark{0.16}else{0.10}),0.),linear_color_stop(p.raised.opacity(0.5),1.)))
                        .flex()
                        .gap_3()
                        .child(div().id("queue-expand-art").cursor_pointer().hover(|s|s.opacity(0.8))
                            .child(super::widgets::artwork_rounded(Some(&item.track), 62.,9.,cx))
                            .tooltip(|w,cx|gpui_component::tooltip::Tooltip::new("Open Now playing").build(w,cx))
                            .on_click(cx.listener(|this,_,_,cx|{this.big=true;this.big_side=super::now_playing::Side::Queue;cx.notify();})))
                        .when_some(progress,|el,t|el.child(div().absolute().left_3().right_3().bottom(px(6.)).h(px(2.))
                            .bg(p.ink.opacity(0.1)).rounded_full().child(div().w(relative(t)).h_full().rounded_full().bg(p.accent))))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().flex().justify_between().items_center().child(faint(if self.playback.playing {"Now playing"}else{"Paused"},cx))
                                    .when(progress.is_some(),|el|el.child(super::lists::even_digits(faint(format_duration(self.playback.position),cx)))))
                                .child(
                                    strong(item.track.title.clone())
                                        .truncate()
                                        .text_color(p.accent),
                                )
                                .child(self.marked(
                                    &item.track,
                                    meta(item.track.display_artist().to_string(), cx),
                                    cx,
                                ))
                                .when(!item.reason.is_empty(),|el|el.child(faint(item.reason.clone(), cx).truncate())),
                        ),
                )
            })
            .when(self.player.can_undo_queue(), |el| {
                el.child(
                    div()
                        .px_4()
                        .pb_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(faint("Queue replaced", cx))
                        .child(Button::new("undo-replace").small().label("Undo").on_click(
                            cx.listener(|this, _, _, cx| {
                                if !this.player.undo_queue() {
                                    this.notify("Undo expired.");
                                }
                                cx.notify();
                            }),
                        )),
                )
            })
            .child(
                div()
                    .px_4()
                    .pb_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2().min_w_0()
                            .child(strong("Up next").flex_shrink_0())
                            .when(count > 0, |el| {
                                el.child(faint(
                                    self.queue_caption(),
                                    cx,
                                ).min_w_0().truncate())
                            }),
                    )
                    .when(count > 0, |el| {
                        el.child(
                            Button::new("clear-queue")
                                .ghost()
                                .xsmall()
                                .label("Clear")
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.player.send(Command::ClearQueue)
                                })),
                        )
                    }),
            )
            .when(count == 0, |el| el.child(self.empty_queue(cx).mx_4()))
            .child({
                let width = self.queue_width.clone();
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .flex_col()
                    // A row held over the list: the place it would take, and its drop.
                    .on_drag_move(cx.listener(
                        |this, event: &DragMoveEvent<DraggedQueueRow>, _, cx| {
                            this.queue_drag_moved(event, cx)
                        },
                    ))
                    .on_drop(cx.listener(|this, dragged: &DraggedQueueRow, _, cx| {
                        this.queue_dropped(dragged, cx)
                    }))
                    .child(
                        uniform_list(
                            "queue-list",
                            count,
                            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                // The row held, while it is still the song it was.
                                let held = this.queue_drag.as_ref().filter(|d| {
                                    this.playback
                                        .queue
                                        .get(d.from)
                                        .is_some_and(|i| i.track.id == d.id)
                                });
                                range
                                    .map(|index| {
                                        let item = &this.playback.queue[index];
                                        let p = pal(cx);
                                        if let Some(drag) = held.filter(|d| d.from == index) {
                                            // Its place, empty, where it would land.
                                            let to =
                                                (drag.over as f32 - drag.from as f32) * QUEUE_ROW;
                                            return div()
                                                .w_full()
                                                .px_2()
                                                .relative()
                                                .top(px(to))
                                                .child(
                                                    div()
                                                        .h(px(QUEUE_ROW))
                                                        .w_full()
                                                        .rounded(px(super::glass::SMALL))
                                                        .bg(p.accent_soft),
                                                )
                                                .into_any_element();
                                        }
                                        let press = super::glass::press_fill(&p);
                                        let lifted = DraggedQueueRow {
                                            from: index,
                                            track: (*item.track).clone(),
                                            width: this.queue_width.get(),
                                            mark: this.settings.server_mark,
                                        };
                                        let jump=item.track.id.clone();
                                        let row = div()
                                            .id(("queue-row", index))
                                            .group("queue-row")
                                            .h(px(QUEUE_ROW))
                                            .when(index==0,|el|el.bg(p.accent.opacity(0.088)))
                                            .w_full()
                                            .px_2()
                                            .rounded(px(super::glass::SMALL))
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .cursor_pointer()
                                            .active(move |s| s.bg(press))
                                            .map(|el| {
                                                super::glass::hover_row(el, super::glass::SMALL, cx)
                                            })
                                            .on_click(cx.listener(
                                                move |this, event: &ClickEvent, _, _| {
                                                    if event.click_count() == 2 {
                                                        this.player.send(Command::JumpTo(jump.clone(),index));
                                                    }
                                                },
                                            ))
                                            // Held and moved, the row lifts and follows the pointer.
                                            .on_drag(lifted, |row, _, _, cx| {
                                                let (track, width, mark) =
                                                    (row.track.clone(), row.width, row.mark);
                                                cx.new(|_| QueueRowLift { track, width, mark })
                                            })
                                            .child(artwork(Some(&item.track), 38., cx))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_size(px(13.))
                                                            .truncate()
                                                            .child(item.track.title.clone()),
                                                    )
                                                    .child(this.marked(
                                                        &item.track,
                                                        meta(
                                                            item.track.display_artist().to_string(),
                                                            cx,
                                                        ),
                                                        cx,
                                                    )),
                                            )
                                            // Move up and Remove: Tab reaches them, so the keyboard
                                            // moves songs too. Hidden while a row is held.
                                            .when(held.is_none(), |el| {
                                                el.child(
                                        div().relative().flex().items_center().justify_end()
                                            .child(super::lists::even_digits(faint(super::widgets::length(item.track.duration),cx)
                                                .absolute().right_0().group_hover("queue-row",|s|s.opacity(0.))))
                                            .child(div()
                                            .flex()
                                            .opacity(0.)
                                            .group_hover("queue-row", |s| s.opacity(1.))
                                            .child(
                                                icon_button(
                                                    ("queue-up", index),
                                                    "arrow-up",
                                                    "Move up",
                                                )
                                                .xsmall()
                                                .disabled(index == 0)
                                                // Its own click only: quick presses must not
                                                // count as a double click on the row (which plays).
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    let to = index.saturating_sub(1);
                                                    // The two rows slide past each other once
                                                    // the player has moved them.
                                                    if let Some(moved) =
                                                        this.playback.queue.get(index)
                                                    {
                                                        this.queue_move = Some(QueueMove {
                                                            serial: this
                                                                .queue_move
                                                                .as_ref()
                                                                .map_or(0, |m| m.serial)
                                                                + 1,
                                                            to,
                                                            id: moved.track.id.clone(),
                                                            at: std::time::Instant::now(),
                                                        });
                                                    }
                                                    this.player.send(Command::Move(index, to))
                                                })),
                                            )
                                            .child(
                                                icon_button(
                                                    ("queue-remove", index),
                                                    "close",
                                                    "Remove",
                                                )
                                                .xsmall()
                                                // Its own click only: removing songs quickly
                                                // must not play the one that moves up under it.
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.player.send(Command::Remove(index))
                                                })),
                                            )),
                                    )
                                            });
                                        let row = div().w_full().px_2().child(row);
                                        // A row held elsewhere: the rows between make room, sliding
                                        // over 120 ms (and back, when the held row moves away).
                                        if let Some(drag) = held {
                                            let to = super::queue_drag::offset(
                                                index, drag.from, drag.over, QUEUE_ROW,
                                            );
                                            if !drag.touched.contains(&index) {
                                                return row
                                                    .relative()
                                                    .top(px(to))
                                                    .into_any_element();
                                            }
                                            let side = if index > drag.from {
                                                -QUEUE_ROW
                                            } else {
                                                QUEUE_ROW
                                            };
                                            let start = if to == 0. { side } else { 0. };
                                            let key = (drag.serial << 33)
                                                | ((index as u64) << 1)
                                                | u64::from(to != 0.);
                                            return motion::animate(
                                                row,
                                                ("queue-room", key),
                                                120,
                                                cx,
                                                move |el, t| {
                                                    el.relative().top(px(start + (to - start) * t))
                                                },
                                            );
                                        }
                                        // After Move up: the song moved comes up from one row lower,
                                        // and the one it passed goes down from one row higher.
                                        let shift = this.queue_move.as_ref().and_then(|m| {
                                            let landed = this
                                                .playback
                                                .queue
                                                .get(m.to)
                                                .is_some_and(|i| i.track.id == m.id);
                                            let fresh = m.at.elapsed()
                                                < std::time::Duration::from_millis(1500);
                                            match index {
                                                _ if !landed || !fresh => None,
                                                i if i == m.to => Some((m.serial, QUEUE_ROW)),
                                                i if i == m.to + 1 => Some((m.serial, -QUEUE_ROW)),
                                                _ => None,
                                            }
                                        });
                                        match shift {
                                            Some((serial, from)) => motion::animate(
                                                row,
                                                ("queue-move", serial * 2 + (from > 0.) as u64),
                                                200,
                                                cx,
                                                move |el, t| el.relative().top(px(from * (1. - t))),
                                            ),
                                            None => row.into_any_element(),
                                        }
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(self.queue_scroll.clone())
                        .flex_1(),
                    )
                    // The rows' width, for the lifted row.
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, _, _| {
                                width.set((f32::from(bounds.size.width) - 16.).max(120.))
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
            })
    }
}

/// Details' "Sample rate": the rate and the channels each when known; neither known, the dash
/// alone (a source's song before it plays: never "0.0 kHz"); nothing when neither is known.
fn sample_rate_text(rate: i64, channels: i64) -> String {
    let rate = (rate > 0).then(|| format!("{:.1} kHz", rate as f64 / 1000.));
    let channels = match channels {
        n if n <= 0 => None,
        1 => Some("mono".to_string()),
        2 => Some("stereo".to_string()),
        n => Some(format!("{n} channels")),
    };
    match (rate, channels) {
        (Some(r), Some(c)) => format!("{r} · {c}"),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod details_tests {
    use super::sample_rate_text;

    #[test]
    fn an_unknown_rate_is_nothing() {
        assert_eq!(sample_rate_text(0, 0), "");
        assert_eq!(sample_rate_text(0, 2), "stereo");
        assert_eq!(sample_rate_text(44_100, 0), "44.1 kHz");
        assert_eq!(sample_rate_text(48_000, 2), "48.0 kHz · stereo");
    }
}
