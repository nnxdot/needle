//! "Fix my library": duplicates, missing covers, album tags from MusicBrainz, and tidy files.
use super::widgets::SidewaysOnly as _;
use super::{
    AppView, Event, pal,
    widgets::{cover, display, faint, glyph, meta, quality, segmented, small_button, track_seed},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable,
    button::ButtonVariants,
    checkbox::Checkbox,
    input::{Input, InputState},
};
use needle_core::{
    doctor::{self, AlbumIssue, DuplicateGroup, Plan, Release},
    media,
    model::Track,
    scan::{self, TagEdit},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const TABS: [&str; 4] = ["Duplicates", "Covers", "Tags", "Organize"];

/// Results coming back from the background.
pub enum Msg {
    /// The overview's counts (the cards over the tools).
    Health(Box<doctor::Health>),
    /// Forget songs that are gone: how many.
    Forgot(usize),
    Duplicates(Vec<DuplicateGroup>),
    Merged(usize, Vec<String>),
    Covers(Vec<Track>),
    CoverProgress {
        done: usize,
        total: usize,
        found: usize,
    },
    Issues(Vec<AlbumIssue>),
    Releases(String, Result<Vec<Release>, String>),
    Tagged(String, usize, Vec<String>),
    /// One more album looked up by Look up all (`bulk` names the run): a sure match or none,
    /// or the lookup failed. `finished` comes last, alone.
    BulkProgress {
        bulk: usize,
        done: usize,
        found: Option<Box<BulkMatch>>,
        failed: bool,
        finished: bool,
    },
    /// Look up all wrote its matches: albums, songs, and what failed.
    BulkTagged(usize, usize, Vec<String>),
    Plan(Plan),
    Organized(usize, Vec<(String, String)>),
    Undone(usize),
}

/// An album being matched on MusicBrainz.
pub struct Lookup {
    pub issue: AlbumIssue,
    pub tracks: Vec<Track>,
    pub releases: Option<Result<Vec<Release>, String>>,
    pub chosen: usize,
}

/// An album Look up all matched for sure, waiting to be written.
pub struct BulkMatch {
    pub issue: AlbumIssue,
    pub release: Release,
    pub edits: Vec<(String, TagEdit)>,
    /// Ticked to be written.
    pub chosen: bool,
}

/// Every album with gaps, looked up on MusicBrainz one after another. Only sure matches are
/// kept (the album's own title, every song on the release), and nothing is written until
/// they are checked.
pub struct Bulk {
    pub done: usize,
    pub total: usize,
    pub failed: usize,
    pub finished: bool,
    pub found: Vec<BulkMatch>,
    pub stop: Arc<AtomicBool>,
}

impl Bulk {
    /// Which run a message belongs to.
    fn id(&self) -> usize {
        Arc::as_ptr(&self.stop) as usize
    }
}

pub struct Doctor {
    pub tab: usize,
    pub health: Option<doctor::Health>,
    /// Forget songs that are gone: waiting for a second click.
    pub confirm_forget: bool,
    pub duplicates: Option<Vec<DuplicateGroup>>,
    /// Waiting for a second click: a group, or `usize::MAX` for all.
    pub confirm_merge: Option<usize>,
    pub covers: Option<Vec<Track>>,
    pub cover_progress: Option<(usize, usize, usize)>,
    pub issues: Option<Vec<AlbumIssue>>,
    pub lookup: Option<Lookup>,
    pub bulk: Option<Bulk>,
    pub pattern: Entity<InputState>,
    pub plan: Option<Plan>,
    pub confirm_organize: bool,
    pub busy: bool,
}

impl Doctor {
    pub fn new(window: &mut Window, cx: &mut Context<AppView>) -> Self {
        let pattern = cx.new(|cx| InputState::new(window, cx).default_value(doctor::PATTERNS[0]));
        Self {
            tab: 0,
            health: None,
            confirm_forget: false,
            duplicates: None,
            confirm_merge: None,
            covers: None,
            cover_progress: None,
            issues: None,
            lookup: None,
            bulk: None,
            pattern,
            plan: None,
            confirm_organize: false,
            busy: false,
        }
    }
}

/// A path shown from its music folder down.
fn below_root<'a>(path: &'a str, roots: &[String]) -> &'a str {
    let lower = path.to_lowercase();
    roots
        .iter()
        .map(|r| r.trim_end_matches(['\\', '/']))
        .filter(|r| lower.starts_with(&r.to_lowercase()))
        .max_by_key(|r| r.len())
        .and_then(|r| path.get(r.len()..))
        .map(|rest| rest.trim_start_matches(['\\', '/']))
        .unwrap_or(super::folders::shown(path))
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl AppView {
    fn doctor_send(
        &self,
        work: impl FnOnce(&needle_core::database::Library) -> Msg + Send + 'static,
    ) {
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(Event::Doctor(work(&library)));
        });
    }

    /// Start the checks of the open tab.
    pub(super) fn doctor_load(&mut self) {
        // The overview, quick: one pass over the library.
        self.doctor_send(|library| Msg::Health(Box::new(library.health().unwrap_or_default())));
        let tab = self.doctor.tab;
        match tab {
            0 => {
                self.doctor.duplicates = None;
                self.doctor_send(|library| {
                    Msg::Duplicates(doctor::find_duplicates(
                        &library.search("").unwrap_or_default(),
                    ))
                });
            }
            1 => {
                self.doctor.covers = None;
                self.doctor_send(|library| {
                    Msg::Covers(library.albums_without_covers().unwrap_or_default())
                });
            }
            2 => {
                self.doctor.issues = None;
                self.doctor_send(|library| {
                    Msg::Issues(doctor::album_issues(
                        &library.search("").unwrap_or_default(),
                    ))
                });
            }
            _ => self.doctor_plan_organize(None),
        }
    }

    fn doctor_plan_organize(&mut self, pattern: Option<String>) {
        let pattern = pattern.unwrap_or_else(|| doctor::PATTERNS[0].to_string());
        self.doctor.plan = None;
        self.doctor.confirm_organize = false;
        self.doctor_send(move |library| {
            let roots = library.roots().unwrap_or_default();
            Msg::Plan(doctor::plan_organize(
                &library.search("").unwrap_or_default(),
                &roots,
                &pattern,
            ))
        });
    }

    pub(super) fn doctor_message(&mut self, msg: Msg) {
        let d = &mut self.doctor;
        match msg {
            Msg::Duplicates(groups) => d.duplicates = Some(groups),
            Msg::Merged(count, failed) => {
                d.busy = false;
                d.confirm_merge = None;
                if failed.is_empty() {
                    self.notify(format!(
                        "Merged {}. The extra copies are in the Recycle Bin.",
                        plural(count, "song", "songs")
                    ));
                } else {
                    self.fail(format!(
                        "Merged {count}; {} could not be merged: {}",
                        failed.len(),
                        failed.join("; ")
                    ));
                }
                self.doctor_load();
                self.playlists = self.library.playlists().unwrap_or_default();
            }
            Msg::Covers(list) => d.covers = Some(list),
            Msg::CoverProgress { done, total, found } => {
                d.cover_progress = (done < total).then_some((done, total, found));
                if done >= total {
                    d.busy = false;
                    self.notify(format!(
                        "Found {} of {}.",
                        plural(found, "cover", "covers"),
                        total
                    ));
                    self.doctor_load();
                }
            }
            Msg::Issues(list) => d.issues = Some(list),
            Msg::Health(health) => d.health = Some(*health),
            Msg::Forgot(n) => {
                self.notify(format!("Forgot {}.", plural(n, "song", "songs")));
                self.doctor_load();
            }
            Msg::Releases(album, result) => {
                if let Some(lookup) = &mut d.lookup
                    && lookup.issue.album == album
                {
                    lookup.releases = Some(result);
                    lookup.chosen = 0;
                }
            }
            Msg::Tagged(album, saved, failed) => {
                d.busy = false;
                d.lookup = None;
                if failed.is_empty() {
                    self.notify(format!(
                        "Updated {} of “{album}”.",
                        plural(saved, "song", "songs")
                    ));
                } else {
                    self.fail(format!(
                        "Updated {saved}; {} failed: {}",
                        failed.len(),
                        failed.join("; ")
                    ));
                }
                self.doctor_load();
            }
            Msg::BulkProgress {
                bulk,
                done,
                found,
                failed,
                finished,
            } => {
                if let Some(run) = d.bulk.as_mut().filter(|b| b.id() == bulk) {
                    if finished {
                        run.finished = true;
                    } else {
                        run.done = done;
                    }
                    run.failed += usize::from(failed);
                    run.found.extend(found.map(|m| *m));
                }
            }
            Msg::BulkTagged(albums, songs, failed) => {
                d.busy = false;
                d.bulk = None;
                if failed.is_empty() {
                    self.notify(format!(
                        "Updated {} in {}. Needle kept a backup of each file.",
                        plural(songs, "song", "songs"),
                        plural(albums, "album", "albums")
                    ));
                } else {
                    self.fail(format!(
                        "Updated {songs}; {} failed: {}",
                        failed.len(),
                        failed.join("; ")
                    ));
                }
                self.doctor_load();
            }
            Msg::Plan(plan) => d.plan = Some(plan),
            Msg::Organized(done, failed) => {
                d.busy = false;
                if failed.is_empty() {
                    self.notify(format!(
                        "Moved {}. You can undo this.",
                        plural(done, "file", "files")
                    ));
                } else {
                    let first = failed
                        .first()
                        .map(|f| format!("{}: {}", f.0, f.1))
                        .unwrap_or_default();
                    self.fail(format!(
                        "Moved {done}; {} could not move. {first}",
                        failed.len()
                    ));
                }
                let pattern = None;
                self.doctor_plan_organize(pattern);
            }
            Msg::Undone(count) => {
                self.doctor.busy = false;
                self.notify(format!("Moved {} back.", plural(count, "file", "files")));
                self.doctor_plan_organize(None);
            }
        }
    }

    fn merge_groups(&mut self, groups: Vec<DuplicateGroup>, cx: &mut Context<Self>) {
        self.doctor.busy = true;
        self.doctor_send(move |library| {
            let mut merged = 0;
            let mut failed = vec![];
            for group in groups {
                let keep = group.tracks[group.keep].clone();
                match library.merge_duplicates(&keep, &group.tracks, true) {
                    Ok(()) => merged += group.tracks.len() - 1,
                    Err(e) => failed.push(format!("{}: {e:#}", keep.title)),
                }
            }
            Msg::Merged(merged, failed)
        });
        cx.notify();
    }

    fn find_covers(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.doctor.covers.clone() else {
            return;
        };
        if list.is_empty() {
            return;
        }
        self.doctor.busy = true;
        self.doctor.cover_progress = Some((0, list.len(), 0));
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let total = list.len();
            let mut found = 0;
            for (i, track) in list.iter().enumerate() {
                if media::fetch_album_art(&library, track).unwrap_or(0) > 0 {
                    found += 1;
                }
                let _ = sender.send(Event::Doctor(Msg::CoverProgress {
                    done: i + 1,
                    total,
                    found,
                }));
            }
        });
        cx.notify();
    }

    fn look_up_album(&mut self, issue: AlbumIssue, cx: &mut Context<Self>) {
        let tracks = self
            .library
            .tracks_by_ids(&issue.track_ids)
            .unwrap_or_default();
        let (album, artist, count) = (issue.album.clone(), issue.artist.clone(), tracks.len());
        self.doctor.lookup = Some(Lookup {
            issue,
            tracks,
            releases: None,
            chosen: 0,
        });
        self.doctor_send(move |_| {
            let artist = if artist == "Various artists" {
                String::new()
            } else {
                artist
            };
            Msg::Releases(
                album.clone(),
                doctor::find_releases(&album, &artist, count).map_err(|e| format!("{e:#}")),
            )
        });
        cx.notify();
    }

    /// Look up every album with gaps, one after another (MusicBrainz takes one request a
    /// second), keeping only sure matches to check before anything is written.
    fn look_up_all(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.doctor.issues.clone().filter(|l| !l.is_empty()) else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let run = Bulk {
            done: 0,
            total: list.len(),
            failed: 0,
            finished: false,
            found: vec![],
            stop: stop.clone(),
        };
        let bulk = run.id();
        self.doctor.bulk = Some(run);
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            for (i, issue) in list.into_iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                // The matching is the core's, shared with the other apps.
                let sure =
                    doctor::look_up_sure(&library, &issue.album, &issue.artist, &issue.track_ids);
                let (found, failed) = match sure {
                    Ok(sure) => (
                        sure.map(|sure| {
                            Box::new(BulkMatch {
                                issue,
                                release: sure.release,
                                edits: sure.edits,
                                chosen: true,
                            })
                        }),
                        false,
                    ),
                    Err(_) => (None, true),
                };
                let _ = sender.send(Event::Doctor(Msg::BulkProgress {
                    bulk,
                    done: i + 1,
                    found,
                    failed,
                    finished: false,
                }));
            }
            let _ = sender.send(Event::Doctor(Msg::BulkProgress {
                bulk,
                done: 0,
                found: None,
                failed: false,
                finished: true,
            }));
        });
        cx.notify();
    }

    /// Write the ticked matches of Look up all.
    fn write_bulk(&mut self, cx: &mut Context<Self>) {
        let Some(bulk) = &self.doctor.bulk else {
            return;
        };
        bulk.stop.store(true, Ordering::Relaxed);
        let chosen: Vec<(String, Vec<(String, TagEdit)>)> = bulk
            .found
            .iter()
            .filter(|m| m.chosen)
            .map(|m| (m.release.title.clone(), m.edits.clone()))
            .collect();
        if chosen.is_empty() {
            return;
        }
        self.doctor.busy = true;
        self.doctor_send(move |library| {
            let (mut albums, mut songs, mut failed) = (0, 0, vec![]);
            for (title, edits) in &chosen {
                let mut any = false;
                for (id, edit) in edits {
                    match scan::write_tags(library, id, edit) {
                        Ok(()) => {
                            songs += 1;
                            any = true;
                        }
                        Err(e) => failed.push(format!("{title}: {e:#}")),
                    }
                }
                albums += usize::from(any);
            }
            Msg::BulkTagged(albums, songs, failed)
        });
        cx.notify();
    }

    fn apply_release(&mut self, cx: &mut Context<Self>) {
        let Some(lookup) = &self.doctor.lookup else {
            return;
        };
        let Some(Ok(releases)) = &lookup.releases else {
            return;
        };
        let Some(release) = releases.get(lookup.chosen) else {
            return;
        };
        let edits = doctor::release_edits(&lookup.tracks, release);
        let album = release.title.clone();
        self.doctor.busy = true;
        self.doctor_send(move |library| {
            let mut saved = 0;
            let mut failed = vec![];
            for (id, edit) in &edits {
                match scan::write_tags(library, id, edit) {
                    Ok(()) => saved += 1,
                    Err(e) => failed.push(format!("{e:#}")),
                }
            }
            Msg::Tagged(album, saved, failed)
        });
        cx.notify();
    }

    fn organize(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = &self.doctor.plan else {
            return;
        };
        let moves = plan.moves.clone();
        self.doctor.busy = true;
        self.doctor.confirm_organize = false;
        self.doctor_send(move |library| {
            let roots = library.roots().unwrap_or_default();
            match library.organize(&moves, &roots) {
                Ok((done, failed)) => Msg::Organized(done.len(), failed),
                Err(e) => Msg::Organized(0, vec![(String::new(), format!("{e:#}"))]),
            }
        });
        cx.notify();
    }

    // ------------------------------------------------------------ views

    pub(super) fn doctor_view(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let d = &self.doctor;
        let body = match d.tab {
            0 => self.duplicates_tab(cx),
            1 => self.covers_tab(cx),
            2 => self.tags_tab(width, cx),
            _ => self.organize_tab(cx),
        };
        div()
            .id("doctor")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .pb(self.foot_room())
            .child(
                div()
                    .px_6()
                    .pt_6()
                    .pb(px(64.))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_end()
                            .gap_4()
                            .child(
                                div()
                                    .flex_grow()
                                    .flex_basis(px(390.))
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(display("Fix my library", 34.))
                                    .child(meta(health_summary(d.health.as_ref()), cx)),
                            )
                            .child(segmented("doctor-tab", &TABS, d.tab, cx, {
                                let view = cx.entity().downgrade();
                                move |i, _, cx| {
                                    view.update(cx, |this, cx| {
                                        this.doctor.tab = i;
                                        this.doctor_load();
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            })),
                    )
                    .children(self.health_cards(width, cx))
                    .child(body),
            )
            .into_any_element()
    }

    /// The overview's cards: what is wrong, how much, and what a click does (opens its tool,
    /// shows the songs, or fixes them).
    fn health_cards(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let inner = (width - 48.).max(200.);
        let cols = if inner >= 840. {
            4.
        } else if inner >= 384. {
            2.
        } else {
            1.
        };
        let card_width = ((inner - 12. * (cols - 1.)) / cols).floor();
        let h = self.doctor.health.clone()?;
        if h.songs == 0 {
            return None;
        }
        let p = pal(cx);
        let share = h.fine as f32 / h.songs.max(1) as f32;
        let mut cards: Vec<AnyElement> = vec![];
        let mut card = |id: &'static str,
                        icon: &'static str,
                        number: usize,
                        label: &str,
                        action: &'static str,
                        on: CardAction| {
            cards.push(
                div()
                    .id(id)
                    .w(px(card_width))
                    .p_3()
                    .rounded(px(super::glass::MEDIUM))
                    .bg(p.raised)
                    .cursor_pointer()
                    .hover(|s| s.bg(p.raised_hover))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(glyph(icon).size(px(16.)).text_color(p.accent))
                            .child(div().text_size(px(12.)).text_color(p.accent).child(action)),
                    )
                    .child(display(super::widgets::count(number), 24.))
                    .child(meta(label.to_string(), cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        on(this, window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        };
        let tab = |i: usize| -> CardAction {
            Box::new(move |this, _, _| {
                this.doctor.tab = i;
                this.doctor_load();
            })
        };
        let show = |rule: &'static str| -> CardAction {
            // As Back expects (navigate), on the All tab (not Lyrics or another left from an
            // earlier search), with the rule typed in.
            Box::new(move |this, window, cx| {
                this.navigate(super::Page::Search, window, cx);
                this.search_tab = Default::default();
                this.search
                    .update(cx, |s, cx| s.set_value(rule.to_string(), window, cx));
                this.run_find(cx);
            })
        };
        if h.duplicate_copies > 0 {
            card(
                "health-dupes",
                "copy",
                h.duplicate_copies,
                "extra copies of songs",
                "Show",
                tab(0),
            );
        }
        if h.albums_without_cover > 0 {
            card(
                "health-covers",
                "albums",
                h.albums_without_cover,
                "albums without a cover",
                "Find covers",
                tab(1),
            );
        }
        if h.album_issues > 0 {
            card(
                "health-tags",
                "tag",
                h.album_issues,
                "albums missing a year, track numbers, or album artist",
                "Fix tags",
                tab(2),
            );
        }
        if h.no_genre > 0 {
            card(
                "health-genre",
                "genres",
                h.no_genre,
                "songs with no genre",
                "Show them",
                show("not exists(genre)"),
            );
        }
        if h.no_artist > 0 {
            card(
                "health-artist",
                "artists",
                h.no_artist,
                "songs with no artist",
                "Show them",
                show("not exists(artist)"),
            );
        }
        if h.no_album > 0 {
            card(
                "health-album",
                "songs",
                h.no_album,
                "songs with no album",
                "Show them",
                show("not exists(album)"),
            );
        }
        if h.gone > 0 {
            let confirming = self.doctor.confirm_forget;
            card(
                "health-gone",
                "trash",
                h.gone,
                "songs whose file is gone",
                if confirming {
                    "Click again to forget"
                } else {
                    "Forget them"
                },
                Box::new(move |this, _, _| {
                    if this.doctor.confirm_forget {
                        this.doctor.confirm_forget = false;
                        this.doctor_send(|library| {
                            Msg::Forgot(library.forget_missing(&[]).unwrap_or(0))
                        });
                    } else {
                        this.doctor.confirm_forget = true;
                    }
                }),
            );
        }
        if h.low_quality_albums > 0 {
            card(
                "health-low",
                "alert",
                h.low_quality_albums,
                "albums in low quality",
                "Show",
                Box::new(|this, window, cx| this.navigate(super::Page::Numbers, window, cx)),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .w_full()
                        .h(px(5.))
                        .rounded_full()
                        .bg(p.line_soft)
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(p.accent)
                                .w(relative(share)),
                        ),
                )
                .child(div().flex().flex_wrap().gap_3().children(cards)),
        )
    }

    fn loading(&self, text: &str, cx: &App) -> AnyElement {
        div()
            .py_8()
            .child(meta(text.to_string(), cx))
            .into_any_element()
    }

    fn all_clear(&self, title: &str, detail: &str, cx: &App) -> AnyElement {
        let p = pal(cx);
        div()
            .py_10()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(glyph("check").size(px(26.)).text_color(p.success))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.to_string()),
            )
            .child(meta(detail.to_string(), cx))
            .into_any_element()
    }

    fn duplicates_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let d = &self.doctor;
        let Some(groups) = &d.duplicates else {
            return self.loading("Looking for songs you have more than once…", cx);
        };
        if groups.is_empty() {
            return self.all_clear("No duplicates", "Every song is in your library once.", cx);
        }
        let extra: usize = groups.iter().map(|g| g.tracks.len() - 1).sum();
        let all = d.confirm_merge == Some(usize::MAX);
        let mut list = div().flex().flex_col().gap_3().child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    meta(
                        format!(
                            "{} with extra copies. Merging keeps the best-sounding copy (marked), moves plays, ratings, history, and playlists to it, and puts the other files in the Recycle Bin.",
                            plural(groups.len(), "song", "songs")
                        ),
                        cx,
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .child(
                    small_button("merge-all", if all { format!("Click again to merge {extra}") } else { format!("Merge all ({extra})") })
                        .when(all, |b| b.danger())
                        .when(!all, |b| b.primary())
                        .disabled(d.busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.doctor.confirm_merge == Some(usize::MAX) {
                                let groups = this.doctor.duplicates.clone().unwrap_or_default();
                                this.merge_groups(groups, cx);
                            } else {
                                this.doctor.confirm_merge = Some(usize::MAX);
                            }
                            cx.notify();
                        })),
                ),
        );
        for (g, group) in groups.iter().enumerate().take(200) {
            let confirm = d.confirm_merge == Some(g);
            let rows: Vec<AnyElement> = group
                .tracks
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let kept = i == group.keep;
                    div()
                        .id(("dup-row", g * 1000 + i))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py_1()
                        .rounded(px(super::glass::SMALL))
                        .cursor_pointer()
                        .when(kept, |el| el.bg(p.accent_soft))
                        .hover(|s| s.bg(p.raised))
                        .child(
                            div()
                                .size(px(16.))
                                .rounded_full()
                                .border_1()
                                .border_color(if kept { p.accent } else { p.line })
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(kept, |el| {
                                    el.child(div().size(px(8.)).rounded_full().bg(p.accent))
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_size(px(13.)).truncate().child(format!(
                                    "{} · {}",
                                    t.album,
                                    quality(t)
                                )))
                                .child(
                                    faint(super::folders::shown(&t.path).to_string(), cx)
                                        .truncate(),
                                ),
                        )
                        .child(faint(
                            if t.play_count == 1 {
                                "1 play".into()
                            } else {
                                format!("{} plays", t.play_count)
                            },
                            cx,
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(groups) = &mut this.doctor.duplicates
                                && let Some(group) = groups.get_mut(g)
                            {
                                group.keep = i;
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect();
            let first = &group.tracks[group.keep];
            list = list.child(
                div()
                    .p_3()
                    .rounded(px(super::glass::MEDIUM))
                    .border_1()
                    .border_color(p.line_soft)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(cover(first.artwork.as_deref(), &track_seed(first), 36., cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(first.title.clone()),
                                    )
                                    .child(meta(first.display_artist().to_string(), cx).truncate()),
                            )
                            .child(
                                small_button(
                                    ("merge", g),
                                    if confirm {
                                        "Click again to merge"
                                    } else {
                                        "Merge"
                                    },
                                )
                                .ghost()
                                .when(confirm, |b| b.danger())
                                .disabled(d.busy)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if this.doctor.confirm_merge == Some(g) {
                                            if let Some(group) = this
                                                .doctor
                                                .duplicates
                                                .as_ref()
                                                .and_then(|l| l.get(g))
                                                .cloned()
                                            {
                                                this.merge_groups(vec![group], cx);
                                            }
                                        } else {
                                            this.doctor.confirm_merge = Some(g);
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .children(rows),
            );
        }
        list.into_any_element()
    }

    fn covers_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let d = &self.doctor;
        let Some(list) = &d.covers else {
            return self.loading("Looking for albums without covers…", cx);
        };
        if list.is_empty() {
            return self.all_clear("Every album has a cover", "Nothing to fill in.", cx);
        }
        let online = self.settings.online_media;
        let action: AnyElement = match d.cover_progress {
            Some((done, total, found)) => {
                meta(format!("Looking… {done} of {total}, {found} found"), cx).into_any_element()
            }
            None if !online => small_button("covers-online", "Turn on online lookups")
                .ghost()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.settings.online_media = true;
                    this.persist_settings();
                    cx.notify();
                }))
                .into_any_element(),
            None => small_button(
                "covers-find",
                format!("Find {} online", plural(list.len(), "cover", "covers")),
            )
            .primary()
            .disabled(d.busy)
            .on_click(cx.listener(|this, _, _, cx| this.find_covers(cx)))
            .into_any_element(),
        };
        let tiles: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .take(300)
            .map(|(i, t)| {
                div()
                    .id(("nocover", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_1()
                    .child(cover(None, &track_seed(t), 40., cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(13.5)).truncate().child(t.album.clone()))
                            .child(faint(t.display_album_artist().to_string(), cx).truncate()),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        meta(
                            if online {
                                format!(
                                    "{} with no cover. Needle can look for them on MusicBrainz and the Cover Art Archive, sending only the album and artist names.",
                                    plural(list.len(), "album", "albums")
                                )
                            } else {
                                format!(
                                    "{} with no cover. Online lookups are off; turn them on to search the Cover Art Archive.",
                                    plural(list.len(), "album", "albums")
                                )
                            },
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(action),
            )
            .child(div().pt_2().border_t_1().border_color(p.line_soft).flex().flex_col().children(tiles))
            .into_any_element()
    }

    fn tags_tab(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let d = &self.doctor;
        if let Some(lookup) = &d.lookup {
            return self.lookup_view(lookup, width, cx);
        }
        if let Some(bulk) = &d.bulk {
            return self.bulk_view(bulk, cx);
        }
        let Some(list) = &d.issues else {
            return self.loading("Checking album tags…", cx);
        };
        if list.is_empty() {
            return self.all_clear(
                "Album tags look complete",
                "Every album has a year, track numbers, and an album artist where needed.",
                cx,
            );
        }
        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .take(300)
            .map(|(i, issue)| {
                let clicked = issue.clone();
                div()
                    .id(("issue", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py(px(6.))
                    .rounded(px(super::glass::SMALL))
                    .hover(|s| s.bg(p.raised.opacity(0.6)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(issue.album.clone()),
                            )
                            .child(
                                faint(
                                    format!(
                                        "{} · {} · {}",
                                        issue.artist,
                                        plural(issue.track_ids.len(), "song", "songs"),
                                        issue.problems.join(", ")
                                    ),
                                    cx,
                                )
                                .truncate(),
                            ),
                    )
                    .child(
                        small_button(("lookup", i), "Look up")
                            .ghost()
                            .disabled(!self.settings.online_media)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.look_up_album(clicked.clone(), cx)
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(self.settings.online_media && list.len() > 1, |el| {
                el.child(
                    div().flex().child(
                        small_button("lookup-all", "Look up all")
                            .on_click(cx.listener(|this, _, _, cx| this.look_up_all(cx))),
                    ),
                )
            })
            .child(meta(
                if self.settings.online_media {
                    format!(
                        "{} with gaps in their tags. Look one up to match it with a release on MusicBrainz, or look them all up: Look up all keeps only sure matches for you to check. You see every change before anything is written, and Needle keeps a backup of each file.",
                        plural(list.len(), "album", "albums")
                    )
                } else {
                    format!(
                        "{} with gaps in their tags. Turn on online lookups in Settings to match them on MusicBrainz.",
                        plural(list.len(), "album", "albums")
                    )
                },
                cx,
            ))
            .child(div().flex().flex_col().children(rows))
            .into_any_element()
    }

    /// Look up all: its progress, then the sure matches to tick and write.
    fn bulk_view(&self, bulk: &Bulk, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let chosen = bulk.found.iter().filter(|m| m.chosen).count();
        let found = plural(bulk.found.len(), "sure match", "sure matches");
        let status = if bulk.finished {
            format!(
                "Looked up {} of {}: {found}. Untick any you do not want, then write them; Needle keeps a backup of each file.",
                bulk.done, bulk.total
            )
        } else {
            format!(
                "Looking up {} of {} on MusicBrainz (about a second or two each): {found} so far. You can write them once it ends, or stop it.",
                bulk.done, bulk.total
            )
        };
        let failed = (bulk.failed > 0).then(|| {
            faint(
                format!(
                    "{} could not be looked up (no connection, or MusicBrainz was busy).",
                    plural(bulk.failed, "album", "albums")
                ),
                cx,
            )
        });
        let buttons = div()
            .flex()
            .gap_2()
            .child(
                small_button("bulk-back", "Back to the list")
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(bulk) = this.doctor.bulk.take() {
                            bulk.stop.store(true, Ordering::Relaxed);
                        }
                        cx.notify();
                    })),
            )
            .when(!bulk.finished, |el| {
                el.child(small_button("bulk-stop", "Stop").on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(bulk) = &this.doctor.bulk {
                            bulk.stop.store(true, Ordering::Relaxed);
                        }
                        cx.notify();
                    },
                )))
            })
            .when(bulk.finished, |el| {
                el.child(
                    small_button(
                        "bulk-write",
                        format!("Write {}", plural(chosen, "album", "albums")),
                    )
                    .primary()
                    .disabled(chosen == 0 || self.doctor.busy)
                    .on_click(cx.listener(|this, _, _, cx| this.write_bulk(cx))),
                )
            });
        let rows: Vec<AnyElement> =
            bulk.found
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let release = &m.release;
                    let mut about = vec![release.title.clone()];
                    if !release.artist.is_empty() {
                        about.push(release.artist.clone());
                    }
                    if let Some(year) = release.year {
                        about.push(year.to_string());
                    }
                    if !release.country.is_empty() {
                        about.push(release.country.clone());
                    }
                    div()
                        .id(("bulk", i))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py(px(6.))
                        .rounded(px(super::glass::SMALL))
                        .hover(|s| s.bg(p.raised.opacity(0.6)))
                        .child(Checkbox::new(("bulk-pick", i)).checked(m.chosen).on_click(
                            cx.listener(move |this, checked: &bool, _, cx| {
                                if let Some(m) =
                                    this.doctor.bulk.as_mut().and_then(|b| b.found.get_mut(i))
                                {
                                    m.chosen = *checked;
                                }
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .child(m.issue.album.clone()),
                                )
                                .child(
                                    faint(
                                        format!(
                                            "{} · {} · {}",
                                            m.issue.artist,
                                            about.join(" · "),
                                            plural(m.edits.len(), "song changes", "songs change")
                                        ),
                                        cx,
                                    )
                                    .truncate(),
                                ),
                        )
                        .into_any_element()
                })
                .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(buttons)
            .child(meta(status, cx))
            .children(failed)
            .child(div().flex().flex_col().children(rows))
            .into_any_element()
    }

    fn lookup_view(&self, lookup: &Lookup, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let back = small_button("lookup-back", "Back to the list")
            .ghost()
            .on_click(cx.listener(|this, _, _, cx| {
                this.doctor.lookup = None;
                cx.notify();
            }));
        let head = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(lookup.issue.album.clone()),
                    )
                    .child(meta(
                        format!(
                            "{} · {}",
                            lookup.issue.artist,
                            plural(lookup.tracks.len(), "song", "songs")
                        ),
                        cx,
                    )),
            )
            .child(back);
        let releases = match &lookup.releases {
            None => {
                return div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(head)
                    .child(self.loading("Searching MusicBrainz…", cx))
                    .into_any_element();
            }
            Some(Err(e)) => {
                return div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(head)
                    .child(meta(format!("The search failed: {e}"), cx))
                    .into_any_element();
            }
            Some(Ok(r)) if r.is_empty() => {
                return div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(head)
                    .child(meta("MusicBrainz has no release that matches.", cx))
                    .into_any_element();
            }
            Some(Ok(r)) => r,
        };
        let choices: Vec<AnyElement> = releases
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let active = i == lookup.chosen;
                let detail = [
                    r.year.map(|y| y.to_string()).unwrap_or_default(),
                    r.country.clone(),
                    r.format.clone(),
                    plural(r.tracks.len(), "track", "tracks"),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                div()
                    .id(("release", i))
                    .w(px(((width - 80.) / 2.).clamp(220., 320.)))
                    .flex_shrink_0()
                    .p_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if active { p.accent } else { p.line_soft })
                    .when(active, |el| el.bg(p.accent_soft))
                    .cursor_pointer()
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(r.title.clone()),
                    )
                    .child(faint(r.artist.clone(), cx).truncate())
                    .child(faint(detail, cx).truncate())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(l) = &mut this.doctor.lookup {
                            l.chosen = i;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let release = &releases[lookup.chosen.min(releases.len() - 1)];
        let matches = doctor::match_tracks(&lookup.tracks, release);
        let edits = doctor::release_edits(&lookup.tracks, release);
        let rows: Vec<AnyElement> = lookup
            .tracks
            .iter()
            .zip(&matches)
            .enumerate()
            .map(|(i, (t, m))| {
                let new = match m {
                    Some(r) => format!("{:02}  {}", r.number, r.title),
                    None => "No match; left as it is".into(),
                };
                let changes = edits.iter().any(|e| e.0 == t.id);
                div()
                    .id(("match", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .py(px(5.))
                    .border_b_1()
                    .border_color(p.line_soft)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .text_color(p.ink_2)
                            .truncate()
                            .child(format!("{:02}  {}", t.track_number.max(0), t.title)),
                    )
                    .child(glyph("chevron-right").size(px(14.)).text_color(p.ink_3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .truncate()
                            .text_color(if m.is_none() {
                                p.ink_3
                            } else if changes {
                                p.ink
                            } else {
                                p.ink_2
                            })
                            .when(changes, |el| el.font_weight(FontWeight::MEDIUM))
                            .child(new),
                    )
                    .into_any_element()
            })
            .collect();
        let count = edits.len();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(head)
            .child(faint("Pick the release that is your copy", cx))
            // As wide as its choices, so it can scroll.
            .child(div().id("releases").flex().overflow_x_scroll().sideways_only().child(div().flex_none().flex().gap_3().children(choices)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        meta(
                            if count == 0 {
                                "These songs already match this release.".to_string()
                            } else {
                                format!(
                                    "{} will change: title, track number, year, album, and artists where they differ. Changed songs are in bold.",
                                    plural(count, "song", "songs")
                                )
                            },
                            cx,
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        small_button("apply-release", "Write tags")
                            .primary()
                            .disabled(count == 0 || self.doctor.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.apply_release(cx))),
                    ),
            )
            .child(div().flex().flex_col().children(rows))
            .into_any_element()
    }

    fn organize_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let d = &self.doctor;
        let presets: Vec<AnyElement> = doctor::PATTERNS
            .iter()
            .enumerate()
            .map(|(i, pattern)| {
                small_button(("preset", i), *pattern)
                    .ghost()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let pattern = doctor::PATTERNS[i].to_string();
                        this.doctor
                            .pattern
                            .update(cx, |s, cx| s.set_value(pattern.clone(), window, cx));
                        this.doctor_plan_organize(Some(pattern));
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let pattern_row = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(Input::new(&d.pattern)))
            .child(
                small_button("preview", "Preview")
                    .ghost()
                    .on_click(cx.listener(|this, _, _, cx| {
                        let pattern = this.doctor.pattern.read(cx).value().to_string();
                        this.doctor_plan_organize(Some(pattern));
                        cx.notify();
                    })),
            );
        let can_undo = self.library.can_undo_organize();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(meta(
                "Rename and move song files inside your music folders by a pattern. Words in braces are filled in from each song's tags: {album_artist} {artist} {album} {title} {year} {track} {disc} {disc-}. Lyrics files move with their songs, and emptied folders are removed.",
                cx,
            ))
            .child(pattern_row)
            .child(div().flex().gap_1().children(presets));
        let Some(plan) = &d.plan else {
            return body
                .child(self.loading("Working out where each file goes…", cx))
                .into_any_element();
        };
        let confirm = d.confirm_organize;
        body = body.child(
            div()
                .mt_2()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    meta(
                        format!(
                            "{} to move · {} already in place · {} left alone",
                            plural(plan.moves.len(), "file", "files"),
                            plan.in_place,
                            plan.skipped.len()
                        ),
                        cx,
                    )
                    .flex_1()
                    .min_w_0(),
                )
                .when(can_undo, |el| {
                    el.child(
                        small_button("undo-organize", "Undo last move")
                            .ghost()
                            .disabled(d.busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.doctor.busy = true;
                                this.doctor_send(|library| {
                                    Msg::Undone(library.undo_organize().unwrap_or(0))
                                });
                                cx.notify();
                            })),
                    )
                })
                .child(
                    small_button(
                        "organize",
                        if confirm {
                            format!("Click again to move {}", plan.moves.len())
                        } else {
                            "Move files".into()
                        },
                    )
                    .when(confirm, |b| b.danger())
                    .when(!confirm, |b| b.primary())
                    .disabled(plan.moves.is_empty() || d.busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.doctor.confirm_organize {
                            this.organize(cx);
                        } else {
                            this.doctor.confirm_organize = true;
                        }
                        cx.notify();
                    })),
                ),
        );
        let roots = self.library.roots().unwrap_or_default();
        let rows: Vec<AnyElement> = plan
            .moves
            .iter()
            .take(200)
            .enumerate()
            .map(|(i, m)| {
                div()
                    .id(("move", i))
                    .py(px(5.))
                    .border_b_1()
                    .border_color(p.line_soft)
                    .child(faint(below_root(&m.from, &roots).to_string(), cx).truncate())
                    .child(
                        div()
                            .text_size(px(13.))
                            .truncate()
                            .child(format!("→ {}", below_root(&m.to, &roots))),
                    )
                    .into_any_element()
            })
            .collect();
        body = body.child(div().flex().flex_col().children(rows));
        if plan.moves.len() > 200 {
            body = body.child(faint(format!("and {} more", plan.moves.len() - 200), cx));
        }
        if !plan.skipped.is_empty() {
            body = body.child(faint("Left alone", cx).mt_4()).children(
                plan.skipped.iter().take(50).map(|(path, why)| {
                    faint(format!("{} · {why}", below_root(path, &roots)), cx).truncate()
                }),
            );
        }
        body.into_any_element()
    }
}

/// What a card of the overview does when clicked.
type CardAction = Box<dyn Fn(&mut AppView, &mut Window, &mut Context<AppView>)>;

/// The line under the title: how much of the library is in good shape.
fn health_summary(health: Option<&doctor::Health>) -> String {
    match health {
        None => "Checking your library…".into(),
        Some(h) if h.songs == 0 => "Your library is empty.".into(),
        Some(h) if h.fine == h.songs => format!("All {} songs are in good shape.", h.songs),
        Some(h) => format!(
            "{:.0}% of songs passed every check. Choose a category to review the rest.",
            h.fine as f32 / h.songs as f32 * 100.
        ),
    }
}
