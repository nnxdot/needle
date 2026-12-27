use super::{
    AppView, Event, album_page,
    library::human_duration,
    pal,
    widgets::{count, faint, glyph, meta, page_title, strong},
};
use gpui::{prelude::*, *};
use gpui_component::button::ButtonVariants;
use needle_core::{
    history::{HistoryStats, HistoryTop},
    model::format_duration,
};

const RANGES: [(&str, Option<i64>); 4] = [
    ("7 days", Some(7)),
    ("30 days", Some(30)),
    ("12 months", Some(365)),
    ("All time", None),
];
const HISTORY_PAGE: usize = 500;
/// The page's width from which the header is one row (the title, the three links and the
/// range capsule), and from which the title and the links share a row.
const HEADER_ONE_ROW: f32 = 1140.;
const HEADER_TWO_ROWS: f32 = 630.;

/// The period just before a range, for the change shown on the number tiles.
#[derive(Clone, Copy, Default)]
pub(super) struct Before {
    pub listens: usize,
    pub plays: usize,
    pub seconds: f64,
}

/// One row of the listening history: a day's heading, or a run of plays (its index in
/// `history_runs`).
#[derive(Clone)]
pub(super) enum HistoryRow {
    Day {
        date: Option<chrono::NaiveDate>,
        label: String,
        plays: usize,
        seconds: f64,
    },
    Run(usize),
}

/// The start of the day `days - 1` days before today, as a timestamp.
fn days_back(days: i64) -> i64 {
    let start = chrono::Local::now().date_naive() - chrono::Duration::days(days - 1);
    start
        .and_hms_opt(0, 0, 0)
        .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
        .map(|t| t.timestamp())
        .unwrap_or_default()
}

/// The numbers of the `days` before the range of `days` that ends today: the twice as long
/// range less this one.
fn period_before(
    library: &needle_core::database::Library,
    days: i64,
    now: &HistoryStats,
) -> Option<Before> {
    let both = library.history_stats(Some(days_back(days * 2))).ok()?;
    Some(Before {
        listens: both.listens.saturating_sub(now.listens),
        plays: both.plays.saturating_sub(now.plays),
        seconds: (both.seconds - now.seconds).max(0.),
    })
}

impl AppView {
    /// Reload statistics for the chosen range and the newest page of listens.
    pub(super) fn load_history(&mut self) {
        self.history_day = None;
        let library = self.library.clone();
        let sender = self.sender.clone();
        let range = self.history_range;
        let days = RANGES[range].1;
        self.history_loading = true;
        std::thread::spawn(move || {
            let since = days.map(|d| {
                let start = chrono::Local::now().date_naive() - chrono::Duration::days(d - 1);
                start
                    .and_hms_opt(0, 0, 0)
                    .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
                    .map(|t| t.timestamp())
                    .unwrap_or_default()
            });
            let result = (|| -> anyhow::Result<_> {
                Ok((
                    library.history_stats(since)?,
                    library.history_page(0, HISTORY_PAGE)?,
                    library.history_count()?,
                ))
            })();
            let before = match (&result, days) {
                (Ok((stats, _, _)), Some(d)) => period_before(&library, d, stats),
                _ => None,
            };
            let _ = sender.send(match result {
                Ok((stats, listens, total)) => Event::History(Box::new(stats), listens, total),
                Err(e) => Event::Error(format!("{e:#}")),
            });
            if let Some(before) = before {
                let _ = sender.send(Event::HistoryBefore(range, before));
            }
        });
    }

    /// The numbers of the chosen range only: the old ones stay until these come, and the
    /// listens (the same for every range) and their scroll stay as they are.
    fn load_history_stats(&mut self) {
        let library = self.library.clone();
        let sender = self.sender.clone();
        let range = self.history_range;
        let days = RANGES[range].1;
        std::thread::spawn(move || {
            let since = days.map(|d| {
                let start = chrono::Local::now().date_naive() - chrono::Duration::days(d - 1);
                start
                    .and_hms_opt(0, 0, 0)
                    .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
                    .map(|t| t.timestamp())
                    .unwrap_or_default()
            });
            let stats = library.history_stats(since);
            let before = match (&stats, days) {
                (Ok(stats), Some(d)) => period_before(&library, d, stats),
                _ => None,
            };
            let _ = sender.send(match stats {
                Ok(stats) => Event::HistoryStats(Box::new(stats), range),
                Err(e) => Event::Error(format!("{e:#}")),
            });
            if let Some(before) = before {
                let _ = sender.send(Event::HistoryBefore(range, before));
            }
        });
    }

    fn load_more_history(&mut self) {
        if self.history_loading || self.history.len() >= self.history_total {
            return;
        }
        self.history_loading = true;
        let library = self.library.clone();
        let sender = self.sender.clone();
        let offset = self.history.len();
        std::thread::spawn(move || {
            let _ = sender.send(match library.history_page(offset, HISTORY_PAGE) {
                Ok(listens) => Event::MoreHistory(offset, listens),
                Err(e) => Event::Error(format!("{e:#}")),
            });
        });
    }

    fn day_tracks(&self) -> impl Iterator<Item = &needle_core::model::Track> {
        replay_tracks(&self.history, &self.history_tracks)
    }

    fn show_history_day(&mut self, day: chrono::NaiveDate) {
        if self.history_day == Some(day) {
            self.load_history();
            return;
        }
        let midnight = |d: chrono::NaiveDate| {
            d.and_hms_opt(0, 0, 0)?
                .and_local_timezone(chrono::Local)
                .earliest()
                .map(|d| d.timestamp())
        };
        let (Some(start), Some(end)) = (midnight(day), day.succ_opt().and_then(midnight)) else {
            return;
        };
        self.history_day = Some(day);
        self.history_loading = true;
        self.history.clear();
        self.history_changed();
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = library
                .history_between(start, end)
                .map_err(|e| e.to_string());
            let _ = sender.send(Event::DayListens(day, result));
        });
    }

    fn bars(
        &self,
        id: &'static str,
        values: Vec<(String, f64)>,
        height: f32,
        dates: &[needle_core::history::DayStat],
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let peak = values.iter().map(|v| v.1).fold(0., f64::max).max(1.);
        div().h(px(height)).flex().items_end().gap(px(2.)).children(
            values.into_iter().enumerate().map(|(i, (label, value))| {
                let h = if value > 0. {
                    (value / peak * height as f64).max(3.)
                } else {
                    1.
                };
                let day = dates
                    .get(i)
                    .filter(|_| value > 0.)
                    .and_then(|d| chrono::NaiveDate::parse_from_str(&d.date, "%Y-%m-%d").ok());
                let dim = day.is_some() && self.history_day.is_some() && day != self.history_day;
                div()
                    .id((id, i))
                    .flex_1()
                    .h(px(h as f32))
                    .rounded_t(px(4.))
                    .bg(if dim {
                        p.accent.opacity(0.33)
                    } else if value > 0. {
                        p.accent
                    } else {
                        p.line
                    })
                    .when_some(day, |el, date| {
                        el.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_history_day(date);
                                cx.notify();
                            }))
                    })
                    .hover(|s| s.opacity(0.7))
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(format!(
                            "{label} · {}",
                            human_duration(value)
                        ))
                        .build(window, cx)
                    })
            }),
        )
    }

    fn top_list(
        &self,
        title: &'static str,
        rows: &[HistoryTop],
        kind: u8,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let rows: Vec<_> = rows
            .iter()
            .filter(|row| kind != 0 || !super::artist::placeholder(&row.artist))
            .take(5)
            .collect();
        let peak = rows.first().map(|r| r.seconds).unwrap_or(1.).max(1.);
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(rows.is_empty(), |el| el.child(meta("Nothing yet.", cx)))
            .children(rows.into_iter().enumerate().map(|(i, row)| {
                let (name, sub) = match kind {
                    0 => (row.artist.clone(), String::new()),
                    1 => (row.album.clone(), row.artist.clone()),
                    _ => (row.title.clone(), row.artist.clone()),
                };
                let target = match kind {
                    0 => Some(super::Page::Artist(row.artist.clone())),
                    1 => Some(album_page(&needle_core::model::Track {
                        album: row.album.clone(),
                        album_artist: row.artist.clone(),
                        ..Default::default()
                    })),
                    _ => None,
                };
                let track_id = row.track_id.clone();
                let photo = (kind == 0).then(|| {
                    div()
                        .size(px(30.))
                        .flex_shrink_0()
                        .rounded_full()
                        .overflow_hidden()
                        .child(self.artist_photo(&row.artist, 30., cx))
                });
                div()
                    .id((title, i))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .children(photo)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .gap_1()
                                            .child(div().text_size(px(12.5)).truncate().child(
                                                if name.is_empty() {
                                                    "Unknown".into()
                                                } else {
                                                    name
                                                },
                                            ))
                                            .when(!sub.is_empty(), |el| {
                                                el.child(faint(format!("· {sub}"), cx).truncate())
                                            }),
                                    )
                                    .child(
                                        faint(
                                            if row.plays == 1 {
                                                "1 play".into()
                                            } else {
                                                format!("{} plays", row.plays)
                                            },
                                            cx,
                                        )
                                        .flex_shrink_0(),
                                    ),
                            )
                            .child(
                                div().h(px(4.)).rounded_full().bg(p.line).child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(p.accent)
                                        .w(relative((row.seconds / peak) as f32)),
                                ),
                            ),
                    )
                    .hover(|s| s.opacity(0.8))
                    .on_mouse_down(MouseButton::Right, {
                        let target = target.clone();
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            if let Some(page) = target.clone() {
                                this.open_group_menu(page, event.position, cx);
                            }
                        })
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(page) = target.clone() {
                            this.navigate(page, window, cx);
                        } else if let Some(id) = &track_id
                            && let Ok(Some(track)) = this.library.track(id)
                        {
                            this.play_tracks(vec![track], "One of your most played");
                        }
                    }))
            }))
    }

    fn insights(&self, stats: &HistoryStats, cx: &mut Context<Self>) -> Div {
        // At most ~60 bars: longer ranges are grouped into weeks or months of days.
        let per = stats.days.len().div_ceil(60).max(1);
        let days: Vec<(String, f64)> = stats
            .days
            .chunks(per)
            .map(|chunk| {
                let date = chrono::NaiveDate::parse_from_str(&chunk[0].date, "%Y-%m-%d")
                    .map(|d| {
                        d.format(if per == 1 {
                            "%a %-d %b"
                        } else {
                            "from %-d %b %Y"
                        })
                        .to_string()
                    })
                    .unwrap_or_default();
                (date, chunk.iter().map(|d| d.seconds).sum())
            })
            .collect();
        let first = stats
            .days
            .first()
            .map(|d| d.date.clone())
            .unwrap_or_default();
        let first = chrono::NaiveDate::parse_from_str(&first, "%Y-%m-%d")
            .map(|d| d.format("%-d %b %Y").to_string())
            .unwrap_or_default();
        let hours: Vec<(String, f64)> = stats
            .hours
            .iter()
            .map(|h| (format!("{:02}:00", h.hour), h.seconds))
            .collect();
        let p = pal(cx);
        let busiest = stats
            .hours
            .iter()
            .filter(|h| h.seconds > 0.)
            .max_by(|a, b| a.seconds.total_cmp(&b.seconds))
            .map(|h| format!("most at {:02}:00", h.hour))
            .unwrap_or_default();
        // A card of the side column: a title with a short note at its right, then the content.
        let card = |title: String, note: String, cx: &mut Context<Self>| {
            div()
                .px(px(16.))
                .py(px(14.))
                .rounded(px(14.))
                .bg(p.raised)
                .border_1()
                .border_color(p.line_soft)
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(meta(note, cx).text_size(px(12.)).truncate()),
                )
        };
        let axis = |labels: Vec<String>, cx: &mut Context<Self>| {
            div()
                .flex()
                .justify_between()
                .children(labels.into_iter().map(|l| faint(l, cx).text_size(px(11.))))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                card(
                    if per == 1 {
                        "Listening per day".to_string()
                    } else {
                        format!("Listening per {per} days")
                    },
                    if first.is_empty() {
                        String::new()
                    } else {
                        format!("{first} – today")
                    },
                    cx,
                )
                .child(self.bars(
                    "day",
                    days,
                    80.,
                    if per == 1 { &stats.days } else { &[] },
                    cx,
                ))
                .child(axis(vec![first.clone(), "Today".into()], cx)),
            )
            .child(
                card("Time of day".into(), busiest, cx)
                    .child(self.bars("hour", hours, 56., &[], cx))
                    .child(axis(
                        ["00", "06", "12", "18", "23"].map(String::from).to_vec(),
                        cx,
                    )),
            )
            .child(
                card("Top artists".into(), "plays".into(), cx).child(self.top_list(
                    "Top artists",
                    &stats.top_artists,
                    0,
                    cx,
                )),
            )
            .child(
                card("Top albums".into(), "plays".into(), cx).child(self.top_list(
                    "Top albums",
                    &stats.top_albums,
                    1,
                    cx,
                )),
            )
            .child(
                card("Top songs".into(), "plays".into(), cx).child(self.top_list(
                    "Top tracks",
                    &stats.top_tracks,
                    2,
                    cx,
                )),
            )
    }

    pub(super) fn history_view(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let weak = cx.entity().downgrade();
        let stats = self.history_stats.clone();
        let wide = width > 900.;
        let compact = width < 750. || f32::from(window.viewport_size().height) < 740.;
        // Before the numbers come, or with none in the range: one line under the title.
        let summary = match &stats {
            None => Some("Loading…".to_string()),
            Some(s) if s.listens == 0 => Some("No listening in this period.".into()),
            Some(_) => None,
        };
        let list = uniform_list(
            "history-list",
            self.history_rows.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                if range.end + 100 > this.history_rows.len() {
                    this.load_more_history();
                }
                let p = pal(cx);
                range
                    .map(|index| {
                        let run = match &this.history_rows[index] {
                            HistoryRow::Day {
                                date,
                                label,
                                plays,
                                seconds,
                            } => {
                                let line = [
                                    Some(plural(*plays, "play")),
                                    (*seconds >= 60.).then(|| human_duration(*seconds)),
                                ]
                                .into_iter()
                                .flatten()
                                .collect::<Vec<_>>()
                                .join(" · ");
                                return div()
                                    .id(("listen", index))
                                    .h(px(54.))
                                    .w_full()
                                    .px_6()
                                    .pb(px(6.))
                                    .flex()
                                    .items_end()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink_2)
                                            .child(label.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(meta(line, cx))
                                            .when_some(
                                                date.filter(|_| this.history_day.is_none()),
                                                |el, day| {
                                                    el.child(
                                                        super::widgets::small_button(
                                                            ("history-date", index),
                                                            "View day",
                                                        )
                                                        .ghost()
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.show_history_day(day);
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                },
                                            ),
                                    );
                            }
                            HistoryRow::Run(run) => *run,
                        };
                        let (first, times) = this.history_runs[run];
                        let listen = &this.history[first];
                        let track_id = listen.track_id.clone();
                        let track = this.history_tracks.get(&listen.track_id);
                        let seed = track
                            .map(super::widgets::track_seed)
                            .unwrap_or_else(|| listen.album.clone());
                        let byline = [listen.artist.as_str(), listen.album.as_str()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        let tag = |text: String, lit: bool| {
                            div()
                                .flex_shrink_0()
                                .px(px(8.))
                                .py(px(1.))
                                .rounded_full()
                                .text_size(px(11.))
                                .bg(if lit { p.accent_soft } else { p.raised })
                                .text_color(if lit { p.accent } else { p.ink_2 })
                                .child(text)
                        };
                        let row = div()
                            .id(("listen-row", index))
                            .group("listen")
                            .h(px(54.))
                            .w_full()
                            .px(px(10.))
                            .rounded(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .hover(|s| s.bg(p.raised_hover))
                            .child(
                                meta(clock_of(listen.started_at), cx)
                                    .w(px(40.))
                                    .flex_shrink_0()
                                    .text_size(px(12.5)),
                            )
                            .child(super::widgets::cover(
                                track.and_then(|t| t.artwork.as_deref()),
                                &seed,
                                40.,
                                cx,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(listen.title.clone()),
                                    )
                                    .child(meta(byline, cx).truncate()),
                            )
                            .when(!listen.qualified, |el| {
                                el.child(
                                    tag(
                                        if times > 1 {
                                            format!("Skipped {times}×")
                                        } else {
                                            "Skipped".into()
                                        },
                                        false,
                                    )
                                    .id(("history-skip", index))
                                    .tooltip({
                                        let at = format_duration(listen.listened_seconds);
                                        move |window, cx| {
                                            gpui_component::tooltip::Tooltip::new(format!(
                                                "Skipped at {at}"
                                            ))
                                            .build(window, cx)
                                        }
                                    }),
                                )
                            })
                            .when(times > 1 && listen.qualified, |el| {
                                el.child(tag(format!("Played {times}×"), true))
                            })
                            .child(
                                div()
                                    .id(("history-play", index))
                                    .w(px(24.))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_end()
                                    .opacity(0.)
                                    .group_hover("listen", |s| s.opacity(1.))
                                    .cursor_pointer()
                                    .child(glyph("play").size(px(15.)).text_color(p.ink))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        if let Ok(Some(track)) = this.library.track(&track_id) {
                                            this.play_tracks(
                                                vec![track],
                                                "Played again from your history",
                                            );
                                        }
                                    })),
                            );
                        div().id(("listen", index)).w_full().px_4().child(row)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .pb(px(16.) + self.foot_room());
        // The header never runs past the page's edge (the owner: "cut off in an awkward
        // spot"): one row where it fits; else the range on its own row under the title and the
        // links; narrower still, the links on theirs too.
        let title = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(page_title("Listening history"))
            .children(summary.map(|s| meta(s, cx)));
        let links = div()
            .flex()
            .items_center()
            .gap_4()
            .child(
                super::widgets::small_button("open-numbers", "Your library")
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(super::Page::Numbers, window, cx)
                    })),
            )
            .child(
                super::widgets::small_button("open-mood-map", "Genre map")
                    .ghost()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate(super::Page::MoodMap, window, cx)
                    })),
            );
        // The app's capsule: the pill slides to the chosen range; the numbers change under
        // it, the rest of the page stays as it is.
        let range = self.choice_capsule(
            "history-range",
            &RANGES.map(|r| r.0),
            self.history_range,
            cx,
            move |index, _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.history_range != index {
                        this.history_range = index;
                        if this.history_day.is_some() {
                            this.load_history();
                        } else {
                            this.load_history_stats();
                        }
                    }
                    cx.notify();
                });
            },
        );
        let header = div()
            .px_6()
            .pt_6()
            .pb_4()
            .flex()
            .gap_4()
            .when(compact, |el| el.pt_4().pb_2().gap_2());
        let header = if width >= HEADER_ONE_ROW {
            header
                .items_end()
                .child(title)
                .child(div().flex_1())
                .child(links)
                .child(range)
        } else if width >= HEADER_TWO_ROWS {
            header
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap_4()
                        .child(title)
                        .child(div().flex_1())
                        .child(links),
                )
                .child(div().flex().child(range))
        } else {
            header
                .flex_col()
                .gap_3()
                .child(title)
                .child(links)
                .child(div().flex().child(range))
        };
        let tiles = stats
            .as_ref()
            .filter(|s| s.listens > 0)
            .map(|s| self.history_tiles(s, width - 48., compact, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(tiles.map(|t| div().px_6().pb(px(14.)).flex_none().child(t)))
            // Your year in music: a slim banner that opens the year story.
            .children(
                self.year_card_small("history-year", width - 48., cx)
                    .map(|card| div().px_6().pb_2().flex_none().child(card)),
            )
            .when_some(self.history_day, |el, date| {
                el.child(
                    div()
                        .px_6()
                        .pb_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            strong(
                                date.format(if width < 580. {
                                    "%e %b"
                                } else {
                                    "%A, %e %B %Y"
                                })
                                .to_string(),
                            )
                            .text_color(p.accent),
                        )
                        .when(self.day_tracks().next().is_some(), |el| {
                            el.child(
                                super::widgets::small_button("replay-day", "Replay day").on_click(
                                    cx.listener(move |this, _, _, _| {
                                        let tracks: Vec<_> = this.day_tracks().cloned().collect();
                                        if !tracks.is_empty() && this.history_day == Some(date) {
                                            this.play_tracks(
                                                tracks,
                                                &date.format("%e %B %Y").to_string(),
                                            );
                                        }
                                    }),
                                ),
                            )
                        })
                        .child(
                            super::widgets::small_button("all-history", "Show all plays")
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.load_history();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                if self.history.is_empty() && !self.history_loading && self.history_day.is_none() {
                    div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .pb_20()
                    .child(glyph("history").size(px(28.)).text_color(p.ink_3).mb_2())
                    .child(strong("Your listening story starts here"))
                    .child(meta(
                        "Play something. Every listen is recorded on this device, even offline.",
                        cx,
                    ))
                    .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .when(!wide, |el| el.flex_col())
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(list),
                        )
                        .when_some(stats.filter(|_| wide), |el, stats| {
                            el.child(
                                div()
                                    .id("insights")
                                    .w(px(340.))
                                    .flex_shrink_0()
                                    .h_full()
                                    .overflow_y_scroll()
                                    .pt(px(14.))
                                    .pl_2()
                                    .pr_6()
                                    .pb(px(24.) + self.foot_room())
                                    .child(self.insights(&stats, cx)),
                            )
                        })
                        .into_any_element()
                },
            )
    }

    /// Four numbers of the chosen range: plays, time, artists, and how much was skipped, each
    /// with its change on the period before (not for All time).
    fn history_tiles(
        &self,
        stats: &HistoryStats,
        width: f32,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let before = self
            .history_before
            .filter(|(range, _)| *range == self.history_range)
            .map(|(_, b)| b)
            .filter(|_| RANGES[self.history_range].1.is_some());
        let span = RANGES[self.history_range].0;
        let up = |more: bool| if more { "▲" } else { "▼" };
        let plays_change = before.filter(|b| b.plays > 0).map(|b| {
            let change = (stats.plays as f64 - b.plays as f64) / b.plays as f64 * 100.;
            (
                if compact {
                    format!("{} {:.0}% vs prior", up(change >= 0.), change.abs())
                } else {
                    format!("{} {:.0}% vs prior {span}", up(change >= 0.), change.abs())
                },
                change >= 0.,
            )
        });
        let time_change = before.filter(|b| b.seconds > 0.).map(|b| {
            let change = stats.seconds - b.seconds;
            (
                format!("{} {}", up(change >= 0.), human_duration(change.abs())),
                change >= 0.,
            )
        });
        let skip_rate = |listens: usize, plays: usize| {
            (listens > 0).then(|| (listens.saturating_sub(plays)) as f64 / listens as f64 * 100.)
        };
        let skipped = skip_rate(stats.listens, stats.plays).unwrap_or(0.);
        let skip_change = before
            .and_then(|b| skip_rate(b.listens, b.plays))
            .map(|was| {
                let change = skipped - was;
                let points = if change.abs().round() == 1. {
                    "point"
                } else {
                    "points"
                };
                // More skips is the bad way.
                (
                    format!("{} {:.0} {points}", up(change >= 0.), change.abs()),
                    change < 0.,
                )
            });
        let tile = |label: &'static str,
                    value: String,
                    note: Option<(String, bool)>,
                    plain: Option<String>| {
            div()
                .flex_1()
                .min_w_0()
                .px(px(if compact { 10. } else { 16. }))
                .py(px(if compact { 8. } else { 14. }))
                .rounded(px(14.))
                .bg(p.raised)
                .border_1()
                .border_color(p.line_soft)
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(12.)).text_color(p.ink_2).child(label))
                .child(
                    div()
                        .text_size(px(if compact { 19. } else { 26. }))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(value),
                )
                .child(div().h(px(16.)).text_size(px(12.)).truncate().map(|el| {
                    match (note, plain) {
                        (Some((text, good)), _) => el
                            .text_color(if good { p.success } else { p.danger })
                            .child(text),
                        (None, Some(text)) => el.text_color(p.ink_2).child(text),
                        (None, None) => el,
                    }
                }))
        };
        div()
            .flex()
            .gap(px(if compact { 8. } else { 12. }))
            .w(px(width))
            .child(tile("Plays", count(stats.plays), plays_change, None))
            .child(tile(
                "Time",
                human_duration(stats.seconds),
                time_change,
                None,
            ))
            .child(tile(
                "Artists",
                count(stats.distinct_artists),
                None,
                Some(plural(stats.distinct_tracks, "different song")),
            ))
            .child(tile(
                "Skipped",
                format!("{skipped:.0} %"),
                skip_change,
                None,
            ))
    }
}

fn plural(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{} {noun}s", count(n))
    }
}

impl AppView {
    /// Regroup the history into runs of back-to-back plays and look up covers for new songs.
    pub(super) fn history_changed(&mut self) {
        self.history_runs.clear();
        let mut totals: std::collections::HashMap<Option<chrono::NaiveDate>, (usize, f64)> =
            Default::default();
        let mut previous_day = None;
        for (i, listen) in self.history.iter().enumerate() {
            let day = listen_date(listen.started_at);
            match self.history_runs.last_mut() {
                Some((first, n))
                    if previous_day == day
                        && self.history[*first].qualified == listen.qualified
                        && self.history[*first].track_id == listen.track_id =>
                {
                    *n += 1
                }
                _ => self.history_runs.push((i, 1)),
            }
            previous_day = day;
            let t = totals.entry(day).or_default();
            t.0 += usize::from(listen.qualified);
            t.1 += listen.listened_seconds;
        }
        self.history_rows.clear();
        let mut last = None;
        for (run, (first, _)) in self.history_runs.iter().enumerate() {
            let day = listen_date(self.history[*first].started_at);
            if last != Some(day) {
                last = Some(day);
                let (plays, seconds) = totals.get(&day).copied().unwrap_or_default();
                self.history_rows.push(HistoryRow::Day {
                    date: day,
                    label: day.map(day_label).unwrap_or_default(),
                    plays,
                    seconds,
                });
            }
            self.history_rows.push(HistoryRow::Run(run));
        }
        let missing: Vec<String> = self
            .history
            .iter()
            .map(|l| l.track_id.clone())
            .filter(|id| !self.history_tracks.contains_key(id))
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        if !missing.is_empty() {
            for track in self.library.tracks_by_ids(&missing).unwrap_or_default() {
                self.history_tracks.insert(track.id.clone(), track);
            }
        }
    }

    /// Reload the latest listens and the tracks behind them.
    pub(super) fn refresh_recent(&mut self) {
        self.recent = self.library.history(50).unwrap_or_default();
        let ids: Vec<String> = self.recent.iter().map(|l| l.track_id.clone()).collect();
        self.recent_tracks = self
            .library
            .tracks_by_ids(&ids)
            .unwrap_or_default()
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
    }

    /// The latest listens, newest first, for the mini player: one row per run of plays, with
    /// the cover, the artist, when it was, and how many times in a row.
    pub(super) fn recent_listens(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let now = chrono::Utc::now().timestamp();
        let mut runs: Vec<(&needle_core::model::Listen, usize)> = vec![];
        for listen in &self.recent {
            match runs.last_mut() {
                Some((last, n)) if last.track_id == listen.track_id => *n += 1,
                _ => runs.push((listen, 1)),
            }
        }
        div()
            .id("recent-listens")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pb(self.foot_room())
            .flex()
            .flex_col()
            .when(self.recent.is_empty(), |el| {
                el.child(meta("No listening history yet.", cx))
            })
            .children(runs.into_iter().enumerate().map(|(i, (listen, times))| {
                let id = listen.track_id.clone();
                let track = self.recent_tracks.get(&listen.track_id);
                let seed = track
                    .map(super::widgets::track_seed)
                    .unwrap_or_else(|| listen.album.clone());
                let art =
                    super::widgets::cover(track.and_then(|t| t.artwork.as_deref()), &seed, 36., cx);
                let when = ago(now - listen.started_at);
                let byline = if listen.artist.is_empty() {
                    when
                } else {
                    format!("{} · {when}", listen.artist)
                };
                div()
                    .id(("recent", i))
                    .h(px(50.))
                    .px_2()
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.ink.opacity(0.06)))
                    .child(art)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .truncate()
                                    .child(listen.title.clone()),
                            )
                            .child(meta(byline, cx).truncate()),
                    )
                    .when(times > 1, |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .px(px(6.))
                                .rounded_full()
                                .bg(p.raised)
                                .text_size(px(11.))
                                .text_color(p.ink_2)
                                .child(format!("×{times}")),
                        )
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, _| {
                        if event.click_count() == 2
                            && let Ok(Some(track)) = this.library.track(&id)
                        {
                            this.play_tracks(vec![track], "Played again from your history");
                        }
                    }))
            }))
    }
}

/// The time of day of `timestamp`: "19:42".
fn clock_of(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

// History arrives newest first. Keep repeats so a replay follows the original order.
fn replay_tracks<'a>(
    listens: &'a [needle_core::model::Listen],
    tracks: &'a std::collections::HashMap<String, needle_core::model::Track>,
) -> impl Iterator<Item = &'a needle_core::model::Track> {
    listens
        .iter()
        .rev()
        .filter(|listen| listen.qualified)
        .filter_map(|listen| tracks.get(&listen.track_id))
        .filter(|track| !track.missing)
}

fn listen_date(at: i64) -> Option<chrono::NaiveDate> {
    chrono::DateTime::from_timestamp(at, 0).map(|d| d.with_timezone(&chrono::Local).date_naive())
}

/// "Today", "Yesterday", "Tuesday 2 December", with the year when it is not this year.
fn day_label(day: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    if day == today {
        "Today".into()
    } else if Some(day) == today.pred_opt() {
        "Yesterday".into()
    } else if day.year() == today.year() {
        day.format("%A %-d %B").to_string()
    } else {
        day.format("%A %-d %B %Y").to_string()
    }
}

/// "just now", "5 min ago", "3 h ago", "yesterday", "4 days ago".
fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s if s < 172_800 => "yesterday".into(),
        s => format!("{} days ago", s / 86_400),
    }
}

#[cfg(test)]
mod history_replay_tests {
    use super::replay_tracks;

    #[test]
    fn replay_keeps_repeat_order_without_skips_or_missing_tracks() {
        use needle_core::model::{Listen, Track};
        let rows = [
            ("b", true),
            ("c", false),
            ("gone", true),
            ("unavailable", true),
            ("a", true),
            ("a", true),
        ]
        .map(|(id, qualified)| Listen {
            track_id: id.into(),
            qualified,
            ..Default::default()
        });
        let tracks = ["a", "b", "c", "gone"]
            .into_iter()
            .map(|id| {
                (
                    id.to_owned(),
                    Track {
                        id: id.into(),
                        missing: id == "gone",
                        ..Default::default()
                    },
                )
            })
            .collect();
        let order: Vec<_> = replay_tracks(&rows, &tracks)
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(order, ["a", "a", "b"]);
    }
}
