use super::{
    AppView, Event, pal,
    widgets::{faint, glyph, heading, meta, page_title, small_button, strong},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Disableable, Sizable,
    button::ButtonVariants,
    input::{Input, InputState},
};
use needle_core::import::{self, Detected, ImportReport, SourceKind};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct ImportState {
    pub detected: Vec<Detected>,
    pub detecting: bool,
    pub busy: Option<String>,
    can_stop: bool,
    pub cancel: Arc<AtomicBool>,
    pub results: Vec<String>,
    pub lastfm_user: Entity<InputState>,
    pub listenbrainz_user: Entity<InputState>,
}

impl ImportState {
    pub fn new(window: &mut Window, cx: &mut Context<AppView>) -> Self {
        Self {
            detected: vec![],
            detecting: false,
            busy: None,
            can_stop: false,
            cancel: Arc::new(AtomicBool::new(false)),
            results: vec![],
            lastfm_user: cx.new(|cx| InputState::new(window, cx).placeholder("Last.fm user name")),
            listenbrainz_user: cx
                .new(|cx| InputState::new(window, cx).placeholder("ListenBrainz user name")),
        }
    }
}

#[derive(Clone, Copy)]
enum Picker {
    LibraryXml,
    SpotifyFile,
    SpotifyFolder,
    Playlists,
}

enum Job {
    Itunes(PathBuf),
    Spotify(PathBuf),
    Lastfm(String),
    ListenBrainz(String),
    Playlists(PathBuf),
}

impl AppView {
    pub(super) fn refresh_import_sources(&mut self) {
        if self.import.detecting {
            return;
        }
        self.import.detecting = true;
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(Event::ImportSources(import::detect()));
        });
    }

    fn start_import(&mut self, job: Job, cx: &mut Context<Self>) {
        if self.import.busy.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.import.can_stop = matches!(job, Job::Lastfm(_) | Job::ListenBrainz(_));
        self.import.cancel = cancel.clone();
        self.import.busy = Some("Starting…".into());
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let progress_sender = sender.clone();
            let mut progress = move |message: &str| {
                let _ = progress_sender.send(Event::ImportProgress(message.to_string()));
            };
            let result: anyhow::Result<ImportReport> = match job {
                Job::Itunes(path) => import::import_itunes(&library, &path, &mut progress),
                Job::Spotify(path) => import::import_spotify(&library, &path, &mut progress),
                Job::Playlists(path) => {
                    import::import_playlist_folder(&library, &path, &mut progress)
                }
                Job::Lastfm(user) => {
                    let key = needle_core::integrations::Credentials::load().lastfm_api_key;
                    import::import_lastfm(&library, &user, &key, cancel, &mut progress)
                }
                Job::ListenBrainz(user) => {
                    import::import_listenbrainz(&library, &user, cancel, &mut progress)
                }
            };
            let _ = sender.send(Event::ImportDone(result.map_err(|e| format!("{e:#}"))));
        });
        cx.notify();
    }

    fn pick_and_import(&mut self, picker: Picker) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new();
            let (kind, path) = match picker {
                Picker::LibraryXml => (
                    SourceKind::Itunes,
                    dialog
                        .set_title("Choose an exported library")
                        .add_filter("Library XML", &["xml"])
                        .pick_file(),
                ),
                Picker::SpotifyFile => (
                    SourceKind::Spotify,
                    dialog
                        .set_title("Choose a Spotify export")
                        .add_filter("Spotify export", &["zip", "json"])
                        .pick_file(),
                ),
                Picker::SpotifyFolder => (
                    SourceKind::Spotify,
                    dialog
                        .set_title("Choose an extracted Spotify data folder")
                        .pick_folder(),
                ),
                Picker::Playlists => (
                    SourceKind::PlaylistFolder,
                    dialog
                        .set_title("Choose a folder of M3U playlists")
                        .pick_folder(),
                ),
            };
            if let Some(path) = path {
                let _ = sender.send(Event::ImportPicked(kind, path));
            }
        });
    }

    pub(super) fn import_picked(
        &mut self,
        kind: SourceKind,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let job = match kind {
            SourceKind::Itunes => Job::Itunes(path),
            SourceKind::Spotify => Job::Spotify(path),
            _ => Job::Playlists(path),
        };
        self.start_import(job, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn source_card(
        id: &'static str,
        glyph_name: &'static str,
        title: &str,
        body: &str,
        how: &str,
        action: impl IntoElement,
        width: f32,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        // A column at full card width: text below the header wraps at a known width, so the
        // card grows to fit it and the button never lands on the edge.
        div()
            .id(id)
            // A set width: percent widths do not resolve here, and wrapped text needs a
            // known width to be measured.
            .w(px(width))
            .p_4()
            .rounded(px(17.))
            .bg(p.raised.opacity(0.54))
            .border_1()
            .border_color(p.line_soft)
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(32.))
                            .rounded(px(8.))
                            .bg(p.accent_soft)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(glyph(glyph_name).size(px(17.)).text_color(p.accent)),
                    )
                    .child(strong(title.to_string())),
            )
            .child(
                meta(body.to_string(), cx)
                    .w(px(width - 34.))
                    .mt_1()
                    .line_height(px(18.)),
            )
            .when(!how.is_empty(), |el| {
                el.child(
                    faint(how.to_string(), cx)
                        .w(px(width - 34.))
                        .line_height(px(18.)),
                )
            })
            .child(div().flex_1())
            .child(div().mt_2().flex().child(action))
    }

    pub(super) fn import_view(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let outer = width.clamp(320., 1016.);
        let inset = if width < 680. { 20. } else { 32. };
        let inner = outer - 2. * inset;
        let card = if inner >= 744. {
            ((inner - 12.) / 2.).floor()
        } else {
            inner
        };
        let busy = self.import.busy.is_some();
        div()
            .id("import-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page_scroll)
            .pb(self.foot_room())
            .child(
                div()
                    // A width in pixels, so wrapped text is sized at it (see settings_view).
                    .w(px(outer))
                    .px(px(inset))
                    .pt_6()
                    .pb_16()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                         .child(page_title("Import music history"))
                         .child(small_button("find-imports","Check again").ghost().disabled(self.import.detecting || busy)
                            .on_click(cx.listener(|this,_,_,cx|{this.refresh_import_sources();cx.notify();}))))
                    .child(meta("Bring over your playlists, ratings and listening history. Needle leaves your audio files untouched.", cx).w_full())
                    .when_some(self.import.busy.clone(), |el, message| {
                        let cancel = self.import.cancel.clone();
                        el.child(
                            div()
                                .mt_2()
                                .p_3()
                                .rounded(px(8.))
                                .bg(p.accent_soft)
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(div().flex_1().text_size(px(13.)).child(message))
                                .when(self.import.can_stop,|el| {
                                    let stopping=cancel.load(Ordering::Relaxed);
                                    el.child(small_button("import-stop",if stopping{"Stopping…"}else{"Stop"}).ghost().disabled(stopping)
                                      .on_click(cx.listener(move|_,_,_,cx|{cancel.store(true,Ordering::Relaxed);cx.notify();})))
                                }),
                        )
                    })
                    .children(self.import.results.iter().rev().take(4).map(|r| meta(r.clone(), cx).px_1()))
                    .when(self.import.detecting && self.import.detected.is_empty(), |el| {
                        el.child(meta("Looking for library exports…", cx))
                    })
                    .when(!self.import.detected.is_empty(), |el| {
                        el.child(div().mt_4().child(heading("Found on this computer"))).children(self.import.detected.iter().enumerate().map(|(i, found)| {
                            let (kind, path) = (found.kind, found.path.clone());
                            div()
                                .id(("detected", i))
                                .p_3()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(p.accent.opacity(0.35))
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(glyph("import").size(px(18.)).text_color(p.accent))
                                .child(div().flex_1().min_w_0().child(strong(found.label.clone())).child(faint(found.detail.clone(), cx).truncate()))
                                .child(small_button(("detected-import", i), "Import").primary().disabled(busy).on_click(cx.listener(move |this, _, _, cx| this.import_picked(kind, path.clone(), cx))))
                        }))
                    })
                    .child(div().mt_3().child(heading("Choose a source")))
                    .child(div().w(px(inner)).flex().flex_wrap().gap(px(12.))
                    .child(Self::source_card(
                        "src-itunes",
                        "albums",
                        "iTunes, Apple Music, or MusicBee",
                        "Star ratings, play counts, last played and date added, and your playlists.",
                        "In iTunes or Apple Music, use File › Library › Export Library. In MusicBee, export iTunes XML under Preferences › Library.",
                        small_button("pick-itunes", "Choose library XML…").disabled(busy).on_click(cx.listener(|this, _, _, cx| if this.can_pick(cx) { this.pick_and_import(Picker::LibraryXml) })),
                        card,
                        cx,
                    ))
                    .child(Self::source_card(
                        "src-spotify",
                        "globe",
                        "Spotify",
                        "Match your streaming history and playlists to songs in your library.",
                        "Ask Spotify for your data at spotify.com/account/privacy. Choose \"Extended streaming history\" for everything since you joined. Then pick the ZIP or folder it sends.",
                        div().flex().flex_wrap().gap_2()
                          .child(small_button("pick-spotify","ZIP or JSON…").disabled(busy).on_click(cx.listener(|this,_,_,cx|if this.can_pick(cx){this.pick_and_import(Picker::SpotifyFile)})))
                          .child(small_button("pick-spotify-folder","Folder…").disabled(busy).on_click(cx.listener(|this,_,_,cx|if this.can_pick(cx){this.pick_and_import(Picker::SpotifyFolder)}))),
                        card,
                        cx,
                    ))
                    .child(Self::source_card(
                        "src-lastfm",
                        "history",
                        "Last.fm",
                        "Import your scrobbles. Repeat later to add new listens.",
                        "Requires an API key in Settings › Online services.",
                        div()
                            .flex()
                            .gap_2()
                            .child(Input::new(&self.import.lastfm_user).small().w(px((card-126.).clamp(124.,240.))))
                            .child(small_button("import-lastfm", "Import").disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                                let user = this.import.lastfm_user.read(cx).value().trim().to_string();
                                if user.is_empty() {
                                    return this.fail("Enter a Last.fm user name first.");
                                }
                                this.start_import(Job::Lastfm(user), cx);
                            }))),
                        card,
                        cx,
                    ))
                    .child(Self::source_card(
                        "src-listenbrainz",
                        "history",
                        "ListenBrainz",
                        "Import your public listens using just your username.",
                        "",
                        div()
                            .flex()
                            .gap_2()
                            .child(Input::new(&self.import.listenbrainz_user).small().w(px((card-126.).clamp(124.,240.))))
                            .child(small_button("import-listenbrainz", "Import").disabled(busy).on_click(cx.listener(|this, _, _, cx| {
                                let user = this.import.listenbrainz_user.read(cx).value().trim().to_string();
                                if user.is_empty() {
                                    return this.fail("Enter a ListenBrainz user name first.");
                                }
                                this.start_import(Job::ListenBrainz(user), cx);
                            }))),
                        card,
                        cx,
                    ))
                    .child(Self::source_card(
                        "src-playlists",
                        "playlist",
                        "Playlist folder",
                        "Import all M3U and M3U8 files in a folder.",
                        "",
                        small_button("pick-playlists", "Choose folder…").disabled(busy).on_click(cx.listener(|this, _, _, cx| if this.can_pick(cx) { this.pick_and_import(Picker::Playlists) })),
                        card,
                        cx,
                    ))
                    )
                    .child(faint("Listens for songs you don't have are kept in your history, so your statistics stay complete. Imported listens are never sent to Last.fm or ListenBrainz.", cx).mt_4()),
            )
    }
}
