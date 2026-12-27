use super::{
    AppView, Page, Sort, motion, pal,
    widgets::{SidewaysOnly as _, count as thousands, cover, faint, glyph, icon, meta},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
};
use needle_core::browse::{AlbumSummary, ArtistSummary};

/// The room a shelf under a short list needs (its name, a row of tiles and their names).
const LIST_SHELF: f32 = 290.;
/// How far a list scrolls for the header above it to fold all the way.
const FOLD_SCROLL: f32 = 200.;
/// The most height the header gives up when it folds (the cover, and the room around it).
const FOLD_HEIGHT: f32 = 160.;

/// A way out of an empty page.
#[derive(Clone, Copy)]
pub enum Step {
    ClearSearch,
    Folders,
    Sources,
    Palette,
    Songs,
    Albums,
    AddFolder,
    Import,
}
impl Step {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::ClearSearch => ("Clear search", "close"),
            Self::Palette => ("Search everything", "command"),
            Self::Folders => ("Music folders", "folder"),
            Self::Sources => ("Manage sources", "server"),
            Self::Songs => ("Browse songs", "songs"),
            Self::Albums => ("Browse albums", "albums"),
            Self::AddFolder => ("Add music folder", "folder"),
            Self::Import => ("Import a library", "import"),
        }
    }
    fn run(self, this: &mut AppView, window: &mut Window, cx: &mut Context<AppView>) {
        match self {
            Self::ClearSearch => {
                this.search.update(cx, |s, cx| s.set_value("", window, cx));
                window.focus(&this.focus);
                this.refresh(cx);
            }
            Self::Folders => this.navigate(Page::Folders, window, cx),
            Self::Sources => this.navigate(Page::Sources, window, cx),
            Self::Palette => {
                let text = this.search_text(cx);
                this.open_palette(window, cx);
                this.palette
                    .input
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                this.palette.active = 0;
                this.palette_search(cx);
            }
            Self::Songs => this.navigate(Page::Songs, window, cx),
            Self::Albums => this.navigate(Page::Albums, window, cx),
            Self::AddFolder => this.import_folder(window, cx),
            Self::Import => this.navigate(Page::Import, window, cx),
        }
    }
}

/// One album or artist tile.
#[derive(Clone)]
pub struct Group {
    pub title: String,
    pub subtitle: String,
    pub artwork: Option<String>,
    pub seed: String,
    pub tracks: usize,
    /// An album's year (0 when unknown, and for artists).
    pub year: i64,
    pub page: Page,
    /// The letter an artist is filed under, for the A–Z bar ("" for albums).
    pub letter: String,
}

pub fn album_groups(albums: Vec<AlbumSummary>) -> Vec<Group> {
    albums
        .into_iter()
        .map(|album| Group {
            title: if album.album.is_empty() {
                "Unknown album".into()
            } else {
                album.album.clone()
            },
            subtitle: if album.year > 0 {
                format!("{} · {}", album.artist, album.year)
            } else {
                album.artist.clone()
            },
            artwork: album.artwork,
            seed: format!("{}{}", album.album, album.artist),
            tracks: album.tracks,
            year: album.year,
            letter: String::new(),
            page: Page::Album {
                album: album.album,
                artist: album.artist,
                query: album.query,
            },
        })
        .collect()
}

pub fn artist_groups(artists: Vec<ArtistSummary>) -> Vec<Group> {
    artists
        .into_iter()
        .map(|artist| Group {
            title: if artist.name.is_empty() {
                "Unknown artist".into()
            } else {
                artist.name.clone()
            },
            subtitle: match (artist.albums, artist.tracks) {
                (1, 1) => "1 track".into(),
                (1, t) => format!("{t} tracks"),
                (a, t) => format!("{a} albums · {t} tracks"),
            },
            artwork: artist.artwork,
            seed: artist.name.clone(),
            tracks: artist.tracks,
            year: 0,
            letter: artist.letter,
            page: Page::Artist(artist.name),
        })
        .collect()
}

const SONG_FILTERS: [&str; 4] = ["most-played", "recently-played", "never-played", "rated"];

pub(super) fn cover_grid(width: f32, density: usize) -> (usize, f32, f32) {
    let inner = (width - 48.).max(200.);
    let (edge, gap) = match density {
        0 => (122., 16.),
        2 => (236., 26.),
        _ => (172., 22.),
    };
    let columns = ((inner + gap) / (edge + gap)).floor().max(1.) as usize;
    let tile = (inner - gap * (columns as f32 - 1.)) / columns as f32;
    (columns, tile, gap)
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter(|w| !w.eq_ignore_ascii_case("the"))
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

impl AppView {
    pub(super) fn main(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let body = match self.page {
            Page::Settings => self.settings_view(width, cx).into_any_element(),
            Page::Sound => self.sound_view(width, cx).into_any_element(),
            Page::Import => self.import_view(width, cx).into_any_element(),
            Page::Folders => self.folders_view(cx).into_any_element(),
            Page::Sources => self.sources_view(width, cx),
            Page::History => self.history_view(width, window, cx).into_any_element(),
            Page::Timing => self.timing_view(cx),
            Page::Doctor => self.doctor_view(width, cx),
            Page::Numbers => self.numbers_view(width, cx),
            Page::MoodMap => self.mood_view(width, cx),
            Page::Radio => self.radio_view(width, cx),
            Page::Search => self.search_view(width, cx),
            // A source's pages show also with no music of one's own.
            // A source's artist: Needle's own artist page, filled from the source.
            Page::Catalogue {
                kind: super::catalogue_ui::CatKind::Artist,
                ..
            } => match self.artist_page_source() {
                Some(_) => {
                    let name = self.artist_view.name.clone();
                    self.artist_page(&name, width, window, cx)
                }
                None => self.catalogue_artist_page(width, cx),
            },
            Page::Catalogue { .. } => self.collection(width, window, cx).into_any_element(),
            // Home stays Home while a catalogue source is on (its shelves, its lines), even
            // with no songs of one's own.
            _ if self.total == 0
                && self.scan.is_none()
                && !self.loading
                && !(self.page == Page::Home && self.web_sign_ins.catalogue_on) =>
            {
                self.onboarding(cx).into_any_element()
            }
            Page::Home => self.home_view(width, window, cx).into_any_element(),
            Page::Folder(_) if width >= 920. => div()
                .flex()
                .size_full()
                .child(
                    div()
                        .w(px(226.))
                        .h_full()
                        .flex_shrink_0()
                        .border_r_1()
                        .border_color(pal(cx).line_soft)
                        .child(self.folders_view(cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(self.collection(width - 226., window, cx)),
                )
                .into_any_element(),
            Page::Artist(ref name) => self.artist_page(name, width, window, cx),
            _ => self.collection(width, window, cx).into_any_element(),
        };
        // Content is visible and interactive on the first frame. Move the sheet's
        // contents only on navigation, never on a search edit, scroll or refresh.
        let arrival = self
            .page_arrival
            .filter(|_| motion::enabled(cx))
            .map_or(1., |at| (at.elapsed().as_secs_f32() / 0.18).min(1.));
        let page = div()
            .when(arrival < 1., |el| {
                window.request_animation_frame();
                let remaining = 1. - motion::ease_out(arrival);
                el.relative()
                    .top(px(5. * remaining))
                    .opacity(1. - 0.16 * remaining)
            })
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(body);
        div().flex_1().min_w_0().h_full().flex().child(page)
    }

    fn onboarding(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .px_10()
            .pb_10()
            .child(glyph("logo").size(px(56.)).text_color(p.accent))
            .child(div().mt_2().text_size(px(26.)).font_weight(FontWeight::SEMIBOLD).child("Bring your music home."))
            .child(
                div()
                    .max_w(px(440.))
                    .text_center()
                    .text_size(px(14.))
                    .line_height(relative(1.6))
                    .text_color(p.ink_2)
                    .child("Point Needle at the folders where your music lives. It reads your files in place, keeps its own index, and never uploads anything."),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("empty-add")
                            .primary()
                            .icon(icon("folder"))
                            .label("Add a music folder")
                            .on_click(cx.listener(|this, _, window, cx| this.import_folder(window, cx))),
                    )
                    .child(
                        Button::new("empty-demo")
                            .ghost()
                            .label("Try three demo recordings")
                            .on_click(cx.listener(|this, _, _, cx| this.demo(cx))),
                    ),
            )
            .child(faint(super::widgets::keys("Ctrl+O adds a folder at any time. No account needed."), cx))
            .child(
                Button::new("empty-import")
                    .ghost()
                    .small()
                    .icon(icon("import"))
                    .label("Coming from iTunes, Spotify, or Last.fm? Bring your history")
                    .on_click(cx.listener(|this, _, window, cx| this.navigate(Page::Import, window, cx))),
            )
    }

    /// A playing row can be under the floating bar even if the scroller considers it visible.
    /// Resolve it once per list revision or playback change, not on every frame.
    fn playing_row(&self) -> Option<usize> {
        let id = &self.playback.current.as_ref()?.track.id;
        let mut summary = self.current_summary();
        if let Some((key, row)) = &summary.playing_row
            && key == id
        {
            return *row;
        }
        let row = self.tracks.iter().position(|t| &t.id == id);
        summary.playing_row = Some((id.clone(), row));
        row
    }

    fn reveal_playing(&self) {
        if let Some(index) = self.playing_row() {
            self.list_scroll
                .scroll_to_item_strict(index, ScrollStrategy::Center);
        }
    }

    fn return_to_song(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let index = self.playing_row()?;
        let track = self.tracks.get(index)?;
        let list = self.list_scroll.0.borrow();
        let viewport = &list.base_handle;
        let height = f32::from(viewport.bounds().size.height);
        if height <= 0. || viewport.max_offset().height <= px(0.) {
            return None;
        }
        let row_h = self.list_row_height();
        let top = f32::from(viewport.offset().y) + index as f32 * row_h;
        let visible = (height - f32::from(self.foot_room())).max(row_h);
        if top >= -1. && top + row_h <= visible + 1. {
            return None;
        }
        let p = pal(cx);
        let name = format!("Show in this list · {}", track.title);
        Some(
            div()
                .id("return-to-song")
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .h(px(34.))
                .pl_1()
                .pr_2()
                .rounded_full()
                .border_1()
                .border_color(p.accent.opacity(0.24))
                .bg(p.accent.opacity(0.09))
                .cursor_pointer()
                .hover(|s| s.bg(p.accent.opacity(0.18)))
                .child(super::widgets::artwork_rounded(Some(track), 24., 12., cx))
                .child(
                    div()
                        .max_w(px(104.))
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .child(track.title.clone()),
                )
                .child(
                    glyph(if top < 0. { "arrow-up" } else { "arrow-down" })
                        .size(px(14.))
                        .text_color(p.accent),
                )
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(name.clone()).build(w, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.reveal_playing();
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn header(&self, width: f32, height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let count = self.matched_total;
        let duration = self.tracks_duration();
        let search = self.search_text(cx);
        // A source's album or playlist: its own cover, artist (or owner), year, and source.
        let source_page = self.catalogue_header();
        // A source's playlist shows as the library's playlists do: its cover, the "Playlist"
        // crumb, its songs' count, and its owner in the place of a description.
        let source_list =
            source_page
                .as_ref()
                .filter(|s| s.playlist)
                .map(|s| needle_core::model::Playlist {
                    name: s.cover.album.clone(),
                    cover: s.cover.artwork.clone(),
                    description: if s.cover.artist.is_empty() {
                        String::new()
                    } else {
                        format!("By {}", s.cover.artist)
                    },
                    ..Default::default()
                });
        let from_source = source_page.is_some();
        let playlist = if let Page::Playlist(id) = &self.page {
            self.playlists.iter().find(|p| &p.id == id).cloned()
        } else {
            source_list
        };
        let title = match (&self.page, &playlist) {
            (_, Some(list)) => list.name.clone(),
            (Page::Songs, _) if !search.is_empty() => "Results".into(),
            (page, _) => page.title(),
        };
        // Library pages count songs, while playlists and albums count tracks.
        let library_list = matches!(self.page, Page::Songs | Page::Favorites | Page::Recent);
        let noun = match self.page {
            Page::Albums | Page::Artist(_) => "albums",
            Page::Artists => "artists",
            _ if library_list => "songs",
            _ => "tracks",
        };
        let shown = if self.page.is_grid() {
            self.groups.len()
        } else {
            count
        };
        // A source page whose source gave no songs (or failed): no "0 tracks".
        let source_empty = self.source_page_state().is_some();
        let mut summary = if self.loading && self.tracks.is_empty() {
            "Loading…".to_string()
        } else if source_empty {
            String::new()
        } else if shown == 1 {
            format!("1 {}", noun.trim_end_matches('s'))
        } else {
            format!("{} {noun}", thousands(shown))
        };
        // An account playlist whose songs wait: their count (greyed) and "Loading songs…".
        if let Some(line) = playlist
            .as_ref()
            .and_then(|l| self.waiting_playlist_line(l))
        {
            summary = line;
        }
        // A source playlist with music videos: both counted ("3 songs · 9 videos"), and what
        // the service says cannot play here.
        if source_page.as_ref().is_some_and(|s| s.playlist) && !source_empty && !self.loading {
            let videos = self
                .tracks
                .iter()
                .filter(|t| needle_core::video::is_video(t))
                .count();
            let songs = self.tracks.len() - videos;
            let plural = |n: usize, one: &str, many: &str| {
                format!("{} {}", thousands(n), if n == 1 { one } else { many })
            };
            if videos > 0 {
                summary = if songs > 0 {
                    format!(
                        "{} · {}",
                        plural(songs, "song", "songs"),
                        plural(videos, "video", "videos")
                    )
                } else {
                    plural(videos, "video", "videos")
                };
            }
            let unavailable = self.open_playlist_unavailable();
            if unavailable > 0 {
                summary.push_str(&format!(
                    " · {} not available",
                    plural(unavailable as usize, "item is", "items are")
                ));
            }
        }
        // No "0 min" when the source gave no lengths.
        if matches!(noun, "tracks" | "songs")
            && count > 0
            && count <= self.tracks.len()
            && duration >= 0.5
        {
            summary.push_str(&format!(" · {}", long_duration(duration)));
        }
        if matches!(self.page, Page::Artist(_)) {
            let tracks: usize = self.groups.iter().map(|g| g.tracks).sum();
            summary.push_str(&format!(" · {} tracks", thousands(tracks)));
        }
        // The number of artists on the count line (cached per track list revision).
        if (library_list || matches!(self.page, Page::Playlist(_)))
            && count > 0
            && count <= self.tracks.len()
        {
            summary.push_str(&match self.tracks_artist_count() {
                1 => " · 1 artist".to_string(),
                n => format!(" · {} artists", thousands(n)),
            });
        }
        let rule = playlist
            .as_ref()
            .and_then(|p| p.query.clone())
            .map(|rule| format!("Smart playlist · {rule}"))
            .or_else(|| {
                self.explanation
                    .clone()
                    .filter(|e| e.starts_with("Matches rule") && !search.is_empty())
                    .map(|e| e.replacen("Matches rule: ", "Rule · ", 1))
            });
        let can_play = (!self.tracks.is_empty()
            || matches!(self.page, Page::Artist(_)) && !self.groups.is_empty())
            && self.query_error.is_none();
        let album_art = if let Page::Album { .. } = &self.page {
            self.tracks.first().cloned()
        } else {
            source_page
                .as_ref()
                .filter(|s| !s.playlist)
                .map(|s| s.cover.clone())
        };
        let artist = if let Page::Artist(name) = &self.page {
            Some(name.clone())
        } else {
            None
        };
        // Pages with a cover (album, artist, playlist); smaller covers and icon-only buttons
        // when the page is narrow.
        let favorite_art = self.page == Page::Favorites && width >= 520. && !self.tracks.is_empty();
        let big = album_art.is_some() || artist.is_some() || playlist.is_some() || favorite_art;
        let narrow = width < 760.;
        let lens = match &self.page {
            Page::Songs => Some(0),
            Page::Collection(id) => SONG_FILTERS
                .iter()
                .position(|key| *key == id)
                .map(|n| n + 1),
            _ => None,
        };
        let compact_filters =
            lens.is_some() && search.is_empty() && (650.0..810.0).contains(&width);
        let tight = width < 620. || compact_filters;
        // Scrolled down, the header folds: the cover and the title shrink, so more of the list
        // shows. Folding makes the list taller, so its end comes nearer: only a list that still
        // scrolls the whole way with the header folded may fold. A shorter one would run out of
        // scroll on the way, unfold, get room to scroll again, and fold, over and over.
        let fold = if big && !self.page.is_grid() {
            let scroll = self.list_scroll.0.borrow();
            let list = &scroll.base_handle;
            let unfolded = FOLD_HEIGHT * (1. - self.header_fold.get());
            if f32::from(list.max_offset().height) - unfolded >= FOLD_SCROLL {
                (-f32::from(list.offset().y) / FOLD_SCROLL).clamp(0., 1.)
            } else {
                0.
            }
        } else {
            0.
        };
        self.header_fold.set(fold);
        let full = if width < 470. {
            78.
        } else if narrow || height < 690. {
            124.
        } else if favorite_art {
            152.
        } else {
            196.
        };
        let cover_size = full + (72. - full) * fold;
        let sleeve = album_art.is_some()
            && self.library_sleeves
            && width >= 810.
            && album_sleeve_fits(width, &title, full);
        let deck = playlist.is_some() && width >= 680.;
        // Play and the rest, as Needle's pills: Play in the accent, the rest glass; under
        // the title beside a cover, else under the title and its count.
        let mut acts: Vec<AnyElement> = vec![];
        if !matches!(self.page, Page::Albums | Page::Artists) {
            // A source page whose source gave no songs: no Play or Shuffle (greyed only
            // while it loads).
            if !source_empty {
                acts.push(
                    self.pill("play-view", "play", "Play", true, can_play, cx)
                        .when(can_play, |el| {
                            el.on_click(cx.listener(|this, _, _, cx| this.play_view(0, false, cx)))
                        })
                        .into_any_element(),
                );
                let shuffle = if tight {
                    self.round_pill("shuffle-view", "shuffle", "Shuffle", false, cx)
                        .when(!can_play, |el| el.opacity(0.45))
                } else {
                    self.pill("shuffle-view", "shuffle", "Shuffle", false, can_play, cx)
                };
                acts.push(
                    shuffle
                        .when(can_play, |el| {
                            el.on_click(cx.listener(|this, _, _, cx| this.play_view(0, true, cx)))
                        })
                        .into_any_element(),
                );
            }
            if matches!(self.page, Page::Album { .. })
                && !self.tracks.is_empty()
                && self
                    .tracks
                    .iter()
                    .all(|t| t.is_streamed() && !needle_core::sources::is_stream_only(t))
            {
                let kept = self.tracks.iter().all(needle_core::sources::is_kept);
                let ids: Vec<String> = self.tracks.iter().map(|t| t.id.clone()).collect();
                acts.push(
                    self.round_pill(
                        "album-keep",
                        if kept { "pin-fill" } else { "pin" },
                        if kept {
                            "Stop keeping this album on this computer"
                        } else {
                            "Keep this album on this computer, to play without the network"
                        },
                        kept,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.keep_streamed(&ids, !kept);
                        cx.notify();
                    }))
                    .into_any_element(),
                );
            }
            // A folder: its menu (into a playlist, a new playlist from it), and its small sign
            // while it goes into one.
            if let Page::Folder(path) = &self.page {
                let page = self.page.clone();
                acts.extend(self.folder_busy_sign(path, cx));
                acts.push(
                    self.round_pill("folder-more", "more", "More", false, cx)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let position = window.mouse_position() + point(px(0.), px(22.));
                            this.open_group_menu(page.clone(), position, cx)
                        }))
                        .into_any_element(),
                );
            }
            if let Page::Artist(name) = &self.page {
                let (artist, blend) = (name.clone(), name.clone());
                acts.push(
                    self.round_pill("artist-radio", "radio", "Radio", false, cx)
                        .on_click(
                            cx.listener(move |this, _, _, _| {
                                this.start_artist_radio(artist.clone())
                            }),
                        )
                        .into_any_element(),
                );
                acts.push(
                    self.round_pill(
                        "artist-blend",
                        "blend",
                        "Blend with another artist",
                        false,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // Below the button, clear of its tooltip.
                        let position = window.mouse_position() + point(px(0.), px(22.));
                        this.open_blend_menu(blend.clone(), position, cx)
                    }))
                    .into_any_element(),
                );
            }
            if let Some(list) = playlist
                .clone()
                .filter(|l| !from_source && super::playlist_saves::takes_songs(l))
            {
                acts.push(
                    self.round_pill("add-songs", "plus", "Add songs", false, cx)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_add_songs(&list, window, cx)
                        }))
                        .into_any_element(),
                );
            }
            // Read-only on its server: no Edit (its name and songs are the server's).
            if let Some(list) = playlist.clone().filter(|l| {
                !from_source
                    && !super::playlist_saves::read_only(l)
                    && !super::playlist_saves::locked(l)
            }) {
                acts.push(
                    self.round_pill("edit-playlist", "edit", "Edit", false, cx)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_playlist_editor(Some(list.clone()), vec![], None, window, cx)
                        }))
                        .into_any_element(),
                );
            }
            if let Some(rest) = Some(self.album_rest()).filter(|r| !r.is_empty()) {
                let tip = "Add the songs of this album that are not in your library yet";
                let button = if tight {
                    self.round_pill("album-rest", "plus", tip, false, cx)
                } else {
                    self.pill(
                        "album-rest",
                        "plus",
                        "Add the rest to library",
                        false,
                        true,
                        cx,
                    )
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tip).build(window, cx)
                    })
                };
                acts.push(
                    button
                        .on_click(
                            cx.listener(move |this, _, _, _| this.add_catalogue(rest.clone())),
                        )
                        .into_any_element(),
                );
            }
            // "Open in <source>": the album or playlist on its service's own page.
            if let Some((label, url)) = source_page.as_ref().and_then(|s| s.page.clone()) {
                let button = if tight {
                    self.round_pill("source-open", "external", label, false, cx)
                } else {
                    self.pill("source-open", "external", label, false, true, cx)
                };
                acts.push(
                    button
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .into_any_element(),
                );
            }
            if let Some(songs) = source_page
                .as_ref()
                .filter(|s| s.loading || !s.songs.is_empty())
                .map(|s| s.songs.clone())
            {
                let ready = !songs.is_empty();
                let tip = "Add these songs to your library. They still play from where they are.";
                let button = if tight {
                    self.round_pill("source-add", "plus", tip, false, cx)
                        .when(!ready, |el| el.opacity(0.45))
                } else {
                    self.pill("source-add", "plus", "Add to library", false, ready, cx)
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(tip).build(window, cx)
                        })
                };
                acts.push(
                    button
                        .when(ready, |el| {
                            el.on_click(
                                cx.listener(move |this, _, _, _| this.add_catalogue(songs.clone())),
                            )
                        })
                        .into_any_element(),
                );
            }
            if playlist.is_none() && source_page.is_none() {
                acts.push(
                    self.round_pill("save-view", "plus", "Save as a playlist", false, cx)
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.save_view_as_playlist(window, cx)
                            }),
                        )
                        .into_any_element(),
                );
            }
        }
        if let Page::Playlist(id) = &self.page {
            let pinned = self.home_pins.contains(id);
            let id = id.to_owned();
            acts.push(
                self.round_pill(
                    "playlist-home-pin",
                    if pinned { "pin-fill" } else { "pin" },
                    if pinned {
                        "Unpin from Home"
                    } else {
                        "Pin to Home"
                    },
                    pinned,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_home_pin(&id, cx)))
                .into_any_element(),
            );
        }
        // The grids' own choices.
        let controls = if let Some(selected) = lens.filter(|_| search.is_empty() && width >= 650.) {
            let weak = cx.weak_entity();
            Some(
                self.choice_capsule(
                    "library-lens",
                    if compact_filters {
                        &["All", "Most played", "Recent", "Unplayed", "Rated"]
                    } else {
                        &[
                            "All songs",
                            "Most played",
                            "Recent plays",
                            "Unplayed",
                            "Rated",
                        ]
                    },
                    selected,
                    cx,
                    move |i, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            let page = i
                                .checked_sub(1)
                                .and_then(|n| SONG_FILTERS.get(n))
                                .map_or(Page::Songs, |key| Page::Collection((*key).into()));
                            this.navigate(page, window, cx);
                        });
                    },
                )
                .into_any_element(),
            )
        } else if self.page == Page::Artists {
            Some(
                self.artist_sort_controls(width < 930., cx)
                    .into_any_element(),
            )
        } else if self.page == Page::Albums {
            // Albums: a grid, or a record crate to flip through.
            let weak = cx.entity().downgrade();
            Some(
                self.choice_capsule(
                    "albums-view",
                    &["Grid", "Crate"],
                    self.albums_crate as usize,
                    cx,
                    move |index, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.albums_crate = index == 1;
                            cx.notify();
                        });
                    },
                )
                .into_any_element(),
            )
        } else {
            None
        };
        // One row that never cuts: when the page is too narrow for it, it scrolls sideways
        // (with room around it, so the glass's soft shadows are not cut).
        let columns = !self.page.is_grid();
        let actions = (!acts.is_empty() || controls.is_some()).then(|| {
            div()
                .id("page-actions")
                .flex()
                .overflow_x_scroll()
                .sideways_only()
                .mx(px(-24.))
                .my(px(-10.))
                .child(
                    div()
                        .flex_none()
                        .min_w_full()
                        .px(px(24.))
                        .py(px(10.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(acts)
                        .children(controls)
                        .when(self.page != Page::Artists || width >= 930., |el| {
                            el.child(div().flex_1().min_w(px(8.)))
                        })
                        .when(
                            matches!(self.page, Page::Artists)
                                || self.page == Page::Albums && !self.albums_crate,
                            |el| {
                                let weak = cx.weak_entity();
                                let compact = self.page == Page::Artists && width < 930.;
                                let sizes = self.choice_capsule(
                                    "artwork-scale",
                                    if compact {
                                        &["S", "M", "L"]
                                    } else {
                                        &["Small", "Medium", "Large"]
                                    },
                                    self.grid_density,
                                    cx,
                                    move |index, _, cx| {
                                        let _ = weak.update(cx, |this, cx| {
                                            this.grid_density = index;
                                            this.grid_scroll
                                                .0
                                                .borrow()
                                                .base_handle
                                                .set_offset(point(px(0.), px(0.)));
                                            if this
                                                .library
                                                .set_json("desktop.grid_density", &index)
                                                .is_err()
                                            {
                                                this.notify("Couldn’t save cover size.");
                                            }
                                            cx.notify();
                                        });
                                    },
                                );
                                el.child(div().id("cover-size").flex_none().child(sizes).tooltip(
                                    |w, cx| {
                                        gpui_component::tooltip::Tooltip::new("Cover size")
                                            .build(w, cx)
                                    },
                                ))
                            },
                        )
                        .when(
                            columns && width >= if lens.is_some() { 1050. } else { 930. },
                            |el| el.children(self.return_to_song(cx)),
                        )
                        .when(columns, |el| el.child(self.columns_button(cx))),
                )
        });
        let (beside_cover, under_title) = if big {
            (actions, None)
        } else {
            (None, actions)
        };
        // A soft wash of the cover's own colour behind an album's, a playlist's or an
        // artist's header (the cover's colour once Needle knows it; none before).
        let wash_art = album_art
            .as_ref()
            .and_then(|t| t.artwork.clone())
            .or_else(|| playlist.as_ref().and_then(|l| l.cover.clone()))
            .or_else(|| {
                playlist
                    .as_ref()
                    .and_then(|_| self.tracks.iter().find_map(|t| t.artwork.clone()))
            })
            .or_else(|| {
                (artist.is_some() || favorite_art || self.page == Page::Recent)
                    .then(|| self.page_art())
                    .flatten()
            });
        let backdrop = wash_art
            .as_deref()
            .filter(|_| self.settings.music_colors && self.glass_look() && fold < 1.)
            .and_then(|path| self.cached_look(path))
            .and_then(|look| look.blur);
        let wash = wash_art
            .filter(|_| self.settings.music_colors)
            .and_then(|path| self.cached_look(&path))
            .map(|look| look.vivid.opacity(if p.dark { 0.36 } else { 0.25 }));
        let shadow = vec![BoxShadow {
            color: gpui::black().opacity(if p.dark { 0.45 } else { 0.22 }),
            offset: point(px(0.), px(12.)),
            blur_radius: px(28.),
            spread_radius: px(-8.),
        }];
        let radius = (cover_size * 0.068).clamp(10., 18.);
        let badge = album_art
            .as_ref()
            .and_then(|t| super::lists::quality_badge("page-badge", t, false, cx));
        div()
            .flex_shrink_0()
            .px_6()
            .pt_6()
            .pb_4()
            .flex()
            .flex_col()
            .when(big, |el| {
                el.pt(px(30. - 18. * fold)).pb(px(22. - 10. * fold))
            })
            .when(height < 700., |el| el.pt_4().pb_3())
            .relative()
            .when_some(backdrop, |el, file| {
                el.child(
                    div().absolute().inset_0().overflow_hidden().child(
                        img(file)
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .opacity((1. - fold) * if p.dark { 0.23 } else { 0.16 }),
                    ),
                )
                .child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(p.canvas.opacity(0.), 0.25),
                    linear_color_stop(p.canvas.opacity(0.35), 1.),
                )))
            })
            .when_some(wash, |el, color| {
                el.bg(linear_gradient(
                    180.,
                    linear_color_stop(color, 0.),
                    linear_color_stop(color.opacity(0.), 1.),
                ))
            })
            .child(
                div()
                    .flex()
                    .when(library_list, |el| el.items_center().gap_4())
                    .when(favorite_art, |el| {
                        el.gap_6().child(self.favorite_stack(cover_size, width, cx))
                    })
                    .when(!library_list, |el| {
                        el.items_end()
                            .gap(px(if width < 470. { 12. } else { 24. }))
                            .when(width < 470., |el| el.items_center())
                    })
                    .children(match self.page {
                        Page::Favorites if !favorite_art => {
                            Some(page_badge("heart-fill", p.accent, p.accent_ink))
                        }
                        Page::Recent => Some(page_badge("recent", p.accent, p.accent_ink)),
                        _ => None,
                    })
                    .when_some(playlist.as_ref(), |el, list| {
                        let cover = div()
                            .relative()
                            .flex_shrink_0()
                            .rounded(px(radius))
                            .shadow(shadow.clone())
                            .child(self.playlist_cover_rounded(
                                list.cover.as_deref(),
                                &self.tracks,
                                cover_size,
                                radius,
                                cx,
                            ));
                        if !deck {
                            return el.child(cover);
                        }
                        let step = cover_size * 0.08;
                        el.child(
                            div()
                                .relative()
                                .flex_shrink_0()
                                .w(px(cover_size + 2. * step))
                                .h(px(cover_size))
                                .children([2., 1.].map(|n| {
                                    div()
                                        .absolute()
                                        .top(px(n * step * 0.61))
                                        .left(px(n * step * 2.22))
                                        .size(px(cover_size - n * step * 1.22))
                                        .rounded(px(radius))
                                        .bg(p.ink.opacity(0.12))
                                        .border_1()
                                        .border_color(p.ink.opacity(0.14))
                                        .shadow_md()
                                }))
                                .child(cover),
                        )
                    })
                    .when_some(album_art.clone(), |el, track| {
                        // The album's moving cover when it has one (Settings › Appearance ›
                        // Moving covers), else its still one.
                        let moving = self
                            .album_moving
                            .as_ref()
                            .filter(|(id, _)| *id == track.id)
                            .and_then(|(_, path)| path.as_deref())
                            .and_then(|path| {
                                super::widgets::moving_cover("album-cover", path, cover_size)
                            });
                        let cover = div()
                            .flex_shrink_0()
                            .rounded(px(if moving.is_some() { 8. } else { radius }))
                            .shadow(shadow.clone())
                            .child(moving.unwrap_or_else(|| {
                                super::widgets::artwork_rounded(
                                    Some(&track),
                                    cover_size,
                                    radius,
                                    cx,
                                )
                            }))
                            .into_any_element();
                        el.child(if sleeve {
                            super::studio::vinyl_sleeve(cover, cover_size, 0., cx)
                        } else {
                            cover
                        })
                    })
                    .when_some(artist.clone(), |el, name| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .rounded_full()
                                .shadow(shadow.clone())
                                .child(self.artist_photo(&name, cover_size * 0.9, cx)),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(favorite_art && fold < 0.5, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .gap_2()
                                        .items_center()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.accent)
                                        .child(
                                            glyph("heart-fill").size(px(15.)).text_color(p.accent),
                                        )
                                        .child("Your library"),
                                )
                            })
                            // Folded, only the name, its artist, and the buttons stay.
                            .when(fold < 0.5 && width >= 470., |el| {
                                el.children(self.breadcrumbs(cx))
                            })
                            // A long name ends in "…": the pointer on it then shows it whole.
                            .child({
                                let size = if big {
                                    let full = if width < 470. {
                                        25.
                                    } else if narrow || height < 690. {
                                        34.
                                    } else if width >= 920. {
                                        54.
                                    } else {
                                        44.
                                    };
                                    let room = width
                                        - if sleeve {
                                            1.64 * cover_size
                                        } else if deck {
                                            1.15 * cover_size
                                        } else {
                                            cover_size
                                        }
                                        - 76.;
                                    let full = title_size(&title, full, room);
                                    full + (26. - full) * fold
                                } else if narrow {
                                    28.
                                } else {
                                    32.
                                };
                                let text = SharedString::from(title);
                                super::widgets::whole_on_hover(
                                    "page-title",
                                    super::widgets::display(text.clone(), size)
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .truncate(),
                                    text,
                                    size,
                                    1,
                                    self.title_cut.clone(),
                                )
                            })
                            .when_some(album_art.clone(), |el, track| {
                                let artist_name = if track.album_artist.is_empty() {
                                    track.artist.clone()
                                } else {
                                    track.album_artist.clone()
                                };
                                let page = source_page
                                    .as_ref()
                                    .map(|s| s.artist_page.clone())
                                    .unwrap_or_else(|| Some(Page::Artist(artist_name.clone())));
                                // A credit of several artists: each name its own link.
                                let mut credit = track.clone();
                                if !track.album_artist.is_empty() {
                                    credit.artist = track.album_artist.clone();
                                    credit.artists.clear();
                                }
                                if needle_core::artists::names_of(&credit).len() > 1 {
                                    return el.child(
                                        self.artist_links(
                                            "album-artist-names",
                                            &credit,
                                            artist_name,
                                            p.accent,
                                            cx,
                                        )
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD),
                                    );
                                }
                                el.child(
                                    div()
                                        .id("album-artist")
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if page.is_some() { p.accent } else { p.ink })
                                        .when(page.is_some(), |el| {
                                            el.cursor_pointer().hover(|s| s.underline())
                                        })
                                        .child(if artist_name.is_empty() {
                                            "Unknown artist".into()
                                        } else {
                                            artist_name
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if let Some(page) = &page {
                                                this.navigate(page.clone(), window, cx)
                                            }
                                        })),
                                )
                            })
                            .when_some(
                                source_page.as_ref().map(|s| s.source.clone()),
                                |el, source| el.child(self.source_line(&source, cx).mt_1()),
                            )
                            // The count (on one line, cut short before it ever wraps) and,
                            // for an album, its quality badge.
                            .when(fold < 0.5, |el| {
                                let line = match &album_art {
                                    Some(track) => [
                                        (track.year > 0).then(|| track.year.to_string()),
                                        Some(summary.clone()).filter(|s| !s.is_empty()),
                                    ]
                                    .into_iter()
                                    .flatten()
                                    .collect::<Vec<_>>()
                                    .join(" · "),
                                    None => summary,
                                };
                                el.child(
                                    div()
                                        .mt_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            meta(line, cx).text_size(px(12.5)).min_w_0().truncate(),
                                        )
                                        .children(badge),
                                )
                            })
                            .when_some(
                                playlist
                                    .as_ref()
                                    .map(|l| l.description.clone())
                                    .filter(|d| !d.is_empty()),
                                |el, description| {
                                    el.child(meta(description, cx).text_color(p.ink_2).truncate())
                                },
                            )
                            .when_some(rule, |el, rule| {
                                el.child(meta(rule, cx).text_color(p.accent).truncate())
                            })
                            .when_some(beside_cover, |el, actions| {
                                el.child(actions.mt(px(if height < 700. || width < 470. {
                                    6.
                                } else {
                                    16.
                                })))
                            }),
                    ),
            )
            .when_some(under_title, |el, actions| el.child(actions.mt_4()))
            // Recently added: the new albums first, newest at the left, each with the day it came.
            .when(self.page == Page::Recent, |el| {
                el.children(self.new_albums_shelf(height, cx))
            })
    }

    /// Recently added: the albums of the newest songs, in the order they came, as a shelf of
    /// covers with the day on each.
    /// The artwork selection is shared by the header and the page's glass tint.
    /// Only rebuild it when a library operation changes the underlying rows.
    pub(super) fn collection_art(&self, newest: bool) -> Vec<&needle_core::model::Track> {
        let mut summary = self.current_summary();
        if summary
            .artwork_rows
            .as_ref()
            .is_none_or(|(mode, _)| *mode != newest)
        {
            summary.artwork_rows = Some((newest, album_rows(&self.tracks, newest)));
        }
        summary
            .artwork_rows
            .iter()
            .flat_map(|(_, rows)| rows)
            .filter_map(|&row| self.tracks.get(row))
            .collect()
    }

    fn favorite_stack(&self, side: f32, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let covers = self.collection_art(false);
        if covers.is_empty() {
            return div()
                .size(px(side))
                .rounded(px(18.))
                .bg(p.accent)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    glyph("heart-fill")
                        .size(px(side * 0.43))
                        .text_color(p.accent_ink),
                )
                .into_any_element();
        }
        let step = if width >= 760. { 0.49 } else { 0.27 };
        let extent = side * (1. + step * (covers.len() - 1) as f32);
        div()
            .relative()
            .w(px(extent))
            .h(px(side))
            .flex_shrink_0()
            .children(covers.into_iter().enumerate().rev().map(|(i, track)| {
                let size = side * (1. - i as f32 * 0.086);
                let radius = size * 0.088;
                let page = self.album_target(track);
                let name = format!("Open {} · {}", track.album, track.display_artist());
                div()
                    .absolute()
                    .id(("favorite-album", i))
                    .top(px((side - size) / 2.))
                    .left(px(side - size + step * side * i as f32))
                    .size(px(size))
                    .rounded(px(radius))
                    .cursor_pointer()
                    .shadow(vec![BoxShadow {
                        color: gpui::black().opacity(0.40),
                        offset: point(px(4.), px(7.)),
                        blur_radius: px(18.),
                        spread_radius: px(-3.),
                    }])
                    .hover(|s| s.opacity(0.87))
                    .child(super::widgets::artwork_rounded(
                        Some(track),
                        size,
                        radius,
                        cx,
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(radius))
                            .border_1()
                            .border_color(gpui::white().opacity(0.21)),
                    )
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(name.clone()).build(w, cx)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(page.clone(), window, cx)
                    }))
            }))
            .into_any_element()
    }

    fn new_albums_shelf(&self, height: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal(cx);
        let albums = self.collection_art(true);
        if albums.len() < 2 || height < 550. {
            return None;
        }
        let side = ((height - 580.) * 0.48).clamp(86., 154.);
        let compact = height < 760.;
        let tiles: Vec<AnyElement> = albums
            .into_iter()
            .enumerate()
            .map(|(i, track)| {
                let page = self.album_target(track);
                if compact {
                    return div()
                        .id(("new-album-small", i))
                        .rounded(px(11.))
                        .flex_none()
                        .flex()
                        .gap_3()
                        .items_center()
                        .p_2()
                        .w(px(228.))
                        .cursor_pointer()
                        .bg(p.ink.opacity(0.046))
                        .border_1()
                        .border_color(p.line_soft)
                        .hover(|s| s.bg(p.ink.opacity(0.09)))
                        .child(super::widgets::artwork_rounded(Some(track), 54., 7., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(faint(added_day(track.added_at), cx).text_color(p.accent))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(track.album.clone()),
                                )
                                .child(meta(track.display_artist().to_string(), cx).truncate()),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(page.clone(), window, cx)
                        }))
                        .into_any_element();
                }
                div()
                    .id(("new-album", i))
                    .w(px(side))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .cursor_pointer()
                    .child(
                        div()
                            .relative()
                            .mb(px(6.))
                            .rounded(px(10.))
                            .overflow_hidden()
                            .hover(|s| s.opacity(0.92))
                            .child(super::widgets::artwork_rounded(Some(track), side, 10., cx))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(8.))
                                    .top(px(8.))
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(6.))
                                    .bg(gpui::black().opacity(0.74))
                                    .text_color(gpui::white())
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .child(added_day(track.added_at)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(track.album.clone()),
                    )
                    .child(meta(track.display_artist().to_string(), cx).truncate())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(page.clone(), window, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .id("new-albums")
                .mt(px(18.))
                .mx(px(-24.))
                .flex()
                .overflow_x_scroll()
                .sideways_only()
                .child(
                    div()
                        .flex_none()
                        .px(px(24.))
                        .flex()
                        .gap(px(14.))
                        .children(tiles),
                )
                .into_any_element(),
        )
    }

    fn playlist_tools(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let Page::Playlist(id) = &self.page else {
            return None;
        };
        let playlist = self.playlists.iter().find(|p| &p.id == id)?.clone();
        let (export, delete) = (playlist.clone(), playlist.clone());
        // A playlist from a music server: changes made here go to the server too, unless the
        // server lets this person only read it (then it cannot be deleted either).
        let on_server = playlist.server.is_some();
        let read_only = super::playlist_saves::read_only(&playlist);
        // On a service that lets only songs be added (Apple Music): no Delete, and its line.
        let locked = super::playlist_saves::locked(&playlist);
        let source = super::marks::playlist_source(&playlist);
        let source_name = source.as_ref().map(|s| s.name.clone()).unwrap_or_default();
        let mark = source
            .as_ref()
            .and_then(|s| super::marks::mark(Some(s), 12., cx));
        Some(
            div()
                .px_6()
                .pb_3()
                .flex()
                .gap_2()
                .items_center()
                .when(on_server, |el| {
                    let p = pal(cx);
                    // The note gives way to the buttons: it shortens, they never move off.
                    el.child(
                        div()
                            .flex_shrink()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(12.))
                            .text_color(p.ink_2)
                            .children(mark)
                            .child(div().min_w_0().truncate().child(if locked {
                                format!("On {source_name}: songs you add go there too. Change the rest in {source_name}.")
                            } else if read_only {
                                "Read-only on the server".to_string()
                            } else {
                                "On your music server: changes here are saved there too".to_string()
                            })),
                    )
                })
                .child(
                    Button::new("export-playlist")
                        .flex_shrink_0()
                        .small()
                        .ghost()
                        .label("Export M3U8")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.can_pick(cx) {
                                return;
                            }
                            let library = this.library.clone();
                            let playlist = export.clone();
                            this.background(move || {
                                let Some(path) = rfd::FileDialog::new()
                                    .set_file_name(format!("{}.m3u8", playlist.name))
                                    .save_file()
                                else {
                                    return Ok(String::new());
                                };
                                library.export_playlist(&playlist, &path)?;
                                Ok("Playlist exported.".into())
                            });
                        })),
                )
                .child(div().flex_1())
                .when(!read_only && !locked, |el| {
                    el.child(
                        Button::new("delete-playlist")
                            .flex_shrink_0()
                            .small()
                            .ghost()
                            .when(self.confirm_delete, |b| b.danger())
                            .label(if self.confirm_delete && on_server {
                                "Delete here and on the server"
                            } else if self.confirm_delete {
                                "Click again to delete"
                            } else {
                                "Delete playlist"
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.confirm_delete {
                                    this.delete_playlist_later(
                                        delete.id.clone(),
                                        on_server,
                                        Page::Songs,
                                        window,
                                        cx,
                                    );
                                } else {
                                    this.confirm_delete = true;
                                }
                                cx.notify();
                            })),
                    )
                }),
        )
    }

    /// Save what the page shows: a smart playlist of its rule, or the songs shown (or
    /// selected).
    fn save_view_as_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rule = self.expression(cx);
        let name = self.search_text(cx);
        let rule = (!rule.trim().is_empty()).then_some(rule);
        // The songs shown (or selected) too, for when it is made a playlist of picked songs.
        let ids = {
            let selected = self.selected_tracks();
            if selected.len() > 1 {
                selected
            } else {
                self.tracks.clone()
            }
            .into_iter()
            .map(|t| t.id)
            .collect()
        };
        self.open_playlist_editor(None, ids, rule, window, cx);
        if let Some(editor) = &self.editor
            && !name.is_empty()
        {
            editor.set_name(name, window, cx);
        }
    }

    fn collection(
        &self,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let body = if let Some(error) = self
            .query_error
            .as_ref()
            .filter(|_| self.tracks.is_empty() && self.groups.is_empty())
        {
            self.problem(
                "That rule needs a fix",
                error.clone(),
                &[Step::ClearSearch],
                cx,
            )
            .into_any_element()
        } else if self.loading
            && if self.page.is_grid() {
                self.groups.is_empty()
            } else {
                self.tracks.is_empty()
            }
        {
            // Grey rows only for a load that has already taken 300 ms; before that, nothing.
            if self.loading_since.elapsed() >= super::SKELETON_AFTER {
                self.skeleton(cx).into_any_element()
            } else {
                div().into_any_element()
            }
        } else if self.page.is_grid() && !self.groups.is_empty() {
            self.grid(width, cx).into_any_element()
        } else if matches!(&self.page, Page::Playlist(id) if !self.playlists.iter().any(|p| &p.id == id))
        {
            // The playlist left the library: the page is about to go (`leave_gone_playlist`).
            // It is not empty, so it does not say so.
            div().into_any_element()
        } else if let Some(state) = self.source_page_state() {
            self.source_page_line(state, cx)
        } else if self.album_held() {
            // A library album waiting for its other songs: drawn once, whole.
            if self.loading_since_hold() >= super::SKELETON_AFTER {
                self.skeleton(cx).into_any_element()
            } else {
                div().into_any_element()
            }
        } else if self.tracks.is_empty() {
            let search = self.search_text(cx);
            let (title, detail, steps): (String, String, &[Step]) = match &self.page {
                _ if !search.is_empty() => (
                    format!("Nothing matches “{search}”"),
                    "Try a shorter song title or an artist’s name.".into(),
                    &[Step::ClearSearch, Step::Palette],
                ),
                Page::Favorites => (
                    "No favorites yet".to_string(),
                    "Press the heart on any track, or drag songs onto Favorites.".to_string(),
                    &[Step::Albums,Step::Songs],
                ),
                Page::Folder(_) => (
                    "No songs in this folder".into(),
                    "Choose Check for changes in Folders to scan for new music.".into(),
                    &[Step::Folders,Step::Songs],
                ),
                Page::Recent => (
                    "Nothing added in the last 30 days".into(),
                    "New files in your music folders appear here automatically.".into(),
                    &[Step::AddFolder],
                ),
                Page::Source { name, .. } => (
                    format!("No songs from {name} yet"),
                    "Check whether this source is signed in and has finished syncing.".into(),
                    &[Step::Sources,Step::Songs],
                ),
                Page::Playlist(_) => (
                    "This playlist is empty".into(),
                    "Drag songs onto the playlist in the sidebar, or right-click them and choose Add to playlist.".into(),
                    &[Step::Songs],
                ),
                Page::Songs | Page::Albums | Page::Artists => (
                    "Your library is empty".into(),
                    "Add a folder with music, or bring your library over from iTunes, Spotify, or Last.fm.".into(),
                    &[Step::AddFolder, Step::Import],
                ),
                Page::Collection(key) if key=="rated" => ("No ratings yet".into(), "Give a song a star rating or mark it as a favorite to see it here.".into(), &[Step::Songs]),
                Page::Collection(key) if key=="never-played" => ("No unplayed songs".into(), "You’ve played everything in this collection.".into(), &[Step::Albums, Step::AddFolder]),
                Page::Collection(key) if key=="recently-played" => ("No recent plays".into(), "Songs you’ve played in the last 30 days will appear here.".into(), &[Step::Albums,Step::Songs]),
                Page::Collection(key) if key=="most-played" => ("No plays yet".into(), "Play a song to start building your most played list.".into(), &[Step::Albums, Step::Songs]),
                _ => ("Nothing to show yet".into(), "Browse the songs in your library.".into(), &[Step::Songs]),
            };
            self.problem(title, detail, steps, cx).into_any_element()
        } else {
            let table = self.table(width, window, cx).into_any_element();
            // A source's answer (or an album's other songs) just came: the rows fade in once,
            // together (a plain short fade with Reduce motion).
            match self.cat.arrived.as_ref().filter(|(p, at)| {
                *p == self.page && at.elapsed() < std::time::Duration::from_millis(600)
            }) {
                Some(_) => motion::fade(
                    div().flex_1().min_h_0().flex().flex_col().child(table),
                    ("rows-arrive", self.generation as usize),
                    180,
                    cx,
                    |el, t, _| el.opacity(t),
                ),
                None => table,
            }
        };
        // A library album that still waits for its other songs after 1.5 s: its rows show, with
        // a quiet line until the rest comes (or does not).
        let body = if self.album_waiting_line() {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px_6()
                        .pb_2()
                        .child(super::widgets::faint("Getting the rest of this album…", cx)),
                )
                .child(body)
                .into_any_element()
        } else {
            body
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.header(width, f32::from(window.viewport_size().height), cx))
            .children(self.folder_strip(cx))
            .children(self.playlist_tools(cx))
            .when_some(
                self.query_error
                    .clone()
                    .filter(|_| !self.tracks.is_empty() || !self.groups.is_empty()),
                |el, error| {
                    el.child(
                        div()
                            .mx_6()
                            .mb_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(glyph("alert").size(px(14.)).text_color(p.danger))
                            .child(
                                meta(format!("{error} · showing the last results"), cx)
                                    .text_color(p.danger),
                            ),
                    )
                },
            )
            .child(body)
            // Below a playlist's songs: drop here to move songs to the end.
            .when(
                self.arrangeable_playlist(cx).is_some() && !self.tracks.is_empty(),
                |el| {
                    let (line, end) = (p.accent, self.tracks.len());
                    el.child(
                        div()
                            .id("playlist-end")
                            .flex_shrink_0()
                            .h(px(32.))
                            .mx_6()
                            .border_t_2()
                            .border_color(gpui::transparent_black())
                            .drag_over::<super::flow::DraggedTracks>(move |s, _, _, _| {
                                s.border_color(line)
                            })
                            .on_drop(cx.listener(
                                move |this, dragged: &super::flow::DraggedTracks, _, cx| {
                                    this.move_in_playlist(&dragged.ids, end, cx)
                                },
                            )),
                    )
                },
            )
    }

    fn problem(
        &self,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        steps: &[Step],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .pb_20()
            .px_10()
            .child(
                div()
                    .flex_none()
                    .mb_2()
                    .size(px(52.))
                    .rounded(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(p.accent_soft)
                    .child(
                        glyph(if !self.search_text(cx).is_empty() {
                            "search"
                        } else {
                            match &self.page {
                                Page::Favorites => "heart",
                                Page::Folder(_) => "folder",
                                Page::Playlist(_) => "playlist",
                                Page::Recent => "recent",
                                Page::Source { .. } => "server",
                                Page::Collection(key) => {
                                    super::more_collection(key).map_or("songs", |c| c.2)
                                }
                                _ => "songs",
                            }
                        })
                        .size(px(24.))
                        .text_color(p.accent),
                    ),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_center()
                    .child(title.into()),
            )
            .child(
                meta(detail, cx)
                    .max_w(px(460.))
                    .text_center()
                    .line_height(relative(1.5)),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .gap_2()
                    .children(steps.iter().enumerate().map(|(i, step)| {
                        let step = *step;
                        let (label, name) = step.label();
                        let button = Button::new(("next-step", i)).icon(icon(name)).label(label);
                        if i == 0 {
                            button.primary()
                        } else {
                            button.ghost()
                        }
                        .on_click(
                            cx.listener(move |this, _, window, cx| step.run(this, window, cx)),
                        )
                    })),
            )
    }

    pub(super) fn skeleton(&self, cx: &App) -> AnyElement {
        let p = pal(cx);
        let rows = div()
            .flex_1()
            .px_6()
            .pt_2()
            .flex()
            .flex_col()
            .children((0..9).map(|i| {
                div()
                    .h(px(52.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().size(px(36.)).rounded(px(4.)).bg(p.raised))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .h(px(10.))
                                    .w(relative(0.25 + (i % 3) as f32 * 0.08))
                                    .rounded(px(3.))
                                    .bg(p.raised),
                            )
                            .child(
                                div()
                                    .h(px(8.))
                                    .w(relative(0.16 + (i % 4) as f32 * 0.05))
                                    .rounded(px(3.))
                                    .bg(p.raised.opacity(0.7)),
                            ),
                    )
            }));
        // A slow breathing shimmer so a long load reads as "working", not "stuck".
        motion::repeat(rows, "skeleton", 1400, 1., cx, |el, t| {
            el.opacity(0.45 + 0.55 * t)
        })
    }

    fn sort_label(
        &self,
        id: &'static str,
        label: &'static str,
        field: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let state = match self.sort {
            Sort::Asc(f) if f == field => Some("arrow-up"),
            Sort::Desc(f) if f == field => Some("arrow-down"),
            _ => None,
        };
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_color(if state.is_some() { p.accent } else { p.ink_3 })
            .hover(|s| s.text_color(if state.is_some() { p.accent } else { p.ink }))
            .child(label)
            .when_some(state, |el, g| {
                el.child(glyph(g).size(px(12.)).text_color(p.accent))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sort = match this.sort {
                    Sort::Asc(f) if f == field => Sort::Desc(field),
                    Sort::Desc(f) if f == field => Sort::Default,
                    _ => Sort::Asc(field),
                };
                this.refresh(cx);
            }))
    }

    fn table(&self, width: f32, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use super::lists::{CARD_PAD, ROW_COVER, ROW_PAD, list_card};
        let p = pal(cx);
        // A source's album shows as Needle's own album page does.
        let album_view = matches!(
            self.page,
            Page::Album { .. }
                | Page::Catalogue {
                    kind: super::catalogue_ui::CatKind::Album,
                    ..
                }
        );
        // The page's width from the list as last drawn (the card's inner width plus its
        // padding, outline and insets), so the columns fit what is really there.
        let m = &self.list_measure;
        let (drawn_w, drawn_h) = m.list.get();
        let width = if drawn_w > 0. {
            drawn_w + CARD_PAD * 2. + 2. + super::lists::CARD_INSET * 2.
        } else {
            width
        };
        let columns = self.visible_columns(width, album_view);
        let spare = super::columns::spare(width, &columns);
        let fits =
            super::columns::table_fits(width, &columns, album_view, self.list_row_height() < 50.);
        // Only unbounded lists should measure at the longest unbroken filename.
        // Columns that do not fit: the rows keep the width they need (the title at its
        // least) and scroll sideways in the card, the header with them. The list measures
        // that width itself (its rows' least width), so nothing is cut at the card's edge.
        let (scroll_x, laid) = {
            let state = self.list_scroll.0.borrow();
            (
                f32::from(state.base_handle.offset().x),
                state
                    .last_item_size
                    .map_or(0., |s| f32::from(s.contents.width)),
            )
        };
        // Truly wider than the card (not a pixel of rounding): only then the bar.
        let wide = (!fits && drawn_w > 0. && laid > drawn_w + 2.).then_some(laid);
        if m.wide.get() != wide {
            m.wide.set(wide);
            _window.request_animation_frame();
        }
        // The favorite heart sits just before Time.
        let (time, before_heart): (Vec<_>, Vec<_>) =
            columns.iter().cloned().partition(|c| c.key == "time");
        let show_album = columns.iter().any(|c| c.key == "album");
        let row_columns = (before_heart.clone(), time.clone());
        // Every row of the list, also those still coming in.
        let rows = if self.matched_total == usize::MAX {
            self.tracks.len()
        } else {
            self.matched_total.max(self.tracks.len())
        };
        // The room under the last row, so it can rise just above the floating player: how
        // far the player reaches over the list's lower part (the card ends 12 px above the
        // page's foot, inside its padding and outline), and a small gap. Only when the rows
        // do not all fit above the player: a list that fits does not scroll.
        let foot = f32::from(self.foot_room());
        // The card ends after its last row: its height, and where its foot lies above the
        // area's (the floating player lies over the area's lower `foot`).
        let area = m.area.get();
        let card_full = rows as f32 * self.list_row_height()
            + 32.
            + CARD_PAD * 2.
            + 2.
            + if wide.is_some() { 10. } else { 0. };
        let card_high = if area > 0. {
            card_full.min(area - 12.)
        } else {
            card_full
        };
        let over = if foot > 0. && area > 0. {
            (foot + 6. - (area - card_high)).max(0.)
        } else {
            0.
        };
        // A short list: a shelf in the room under it, when a whole one fits above the player.
        let shelf = (area > 0. && area - card_full - 12. - foot >= LIST_SHELF)
            .then(|| self.list_shelf(album_view, cx))
            .flatten();
        let rows_high = rows as f32 * self.list_row_height();
        // GPUI's list takes its bottom padding off what it shows AND adds it to what it
        // holds, so it counts twice: half of the room goes in.
        let room_under = if drawn_h > 0. && rows_high > drawn_h - over {
            over / 2.
        } else {
            0.
        };
        // The quiet header row inside the card: no lines; a column's grip shows while the
        // pointer is on the header (to resize it; its name drags it to a new place).
        let head = div()
            .id("list-head")
            .group("list-head")
            .h(px(32.))
            .px(px(ROW_PAD))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_3()
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.ink_3)
            .when_some(wide, |el, w| el.w(px(w)).ml(px(scroll_x)))
            .child(
                div().w(px(28.)).flex_shrink_0().flex().justify_end().child(
                    div()
                        .id("sort-reset")
                        .cursor_pointer()
                        .hover(|s| s.text_color(p.ink))
                        .child("#")
                        .tooltip(|window, cx| {
                            gpui_component::tooltip::Tooltip::new("The list's own order")
                                .build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sort = Sort::Default;
                            this.refresh(cx);
                        })),
                ),
            )
            .when(!album_view, |el| {
                el.child(
                    div()
                        .w(px(if self.list_row_height() < 50. {
                            26.
                        } else {
                            ROW_COVER
                        }))
                        .flex_shrink_0(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(self
                        .list_measure
                        .title_min
                        .get()
                        .max(super::columns::TITLE_LEAST)))
                    .flex()
                    .gap_1()
                    .child(self.sort_label("sort-title", "Title", "title", cx))
                    .when(!album_view, |el| {
                        el.child("·")
                            .child(self.sort_label("sort-artist", "Artist", "artist", cx))
                    }),
            )
            .children(
                before_heart
                    .iter()
                    .map(|c| self.column_header(c, spare, cx))
                    .collect::<Vec<_>>(),
            )
            .child(div().w(px(28.)).flex_shrink_0())
            .children(
                time.iter()
                    .map(|c| self.column_header(c, spare, cx))
                    .collect::<Vec<_>>(),
            )
            .child(div().w(px(28.)).flex_shrink_0())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_header_menu(event.position, cx)
                }),
            )
            .on_drag_move(cx.listener(
                |this, event: &DragMoveEvent<super::columns::ResizingColumn>, _, cx| {
                    let drag = event.drag(cx).clone();
                    this.resize_column(&drag, f32::from(event.event.position.x));
                    cx.notify();
                },
            ))
            .on_drop(
                cx.listener(|this, _: &super::columns::ResizingColumn, _, cx| {
                    this.finish_column_resize();
                    cx.notify();
                }),
            );
        let list = with_scrollbar(
            uniform_list(
                "track-list",
                rows,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|index| {
                            if index < this.tracks.len() {
                                this.track_row(index, album_view, show_album, &row_columns, cx)
                            } else {
                                this.coming_row(cx)
                            }
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.list_scroll.clone())
            .with_horizontal_sizing_behavior(if fits {
                ListHorizontalSizingBehavior::FitList
            } else {
                ListHorizontalSizingBehavior::Unconstrained
            })
            .flex_1()
            .pb(px(room_under)),
            &self.list_scroll,
        );
        // Draw again once the list's size on screen is known or changed.
        let list_size = self.list_measure_probe();
        div()
            .on_drop(
                cx.listener(|this, _: &super::columns::ResizingColumn, _, cx| {
                    this.finish_column_resize();
                    cx.notify();
                }),
            )
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(self.server_songs_block(cx))
            // The card is the page's surface: from under the header to the foot of the
            // page's area, whatever the number of rows (the floating player lies over its
            // lower edge, as over the page).
            .child(
                list_card(cx)
                    .flex_1()
                    .min_h_0()
                    .max_h(px(card_full))
                    .min_w_0()
                    .overflow_hidden()
                    .mx(px(super::lists::CARD_INSET))
                    .mb(px(12.))
                    .flex()
                    .flex_col()
                    .child(div().w_full().flex_shrink_0().overflow_hidden().child(head))
                    // Sideways: a bar under the header shows there is more and drags it
                    // (the card's foot lies under the floating player).
                    .when(wide.is_some(), |el| {
                        el.child(
                            div().relative().h(px(10.)).flex_shrink_0().child(
                                gpui_component::scroll::Scrollbar::horizontal(&self.list_scroll)
                                    .scrollbar_show(gpui_component::scroll::ScrollbarShow::Always),
                            ),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(list)
                            .child(list_size),
                    ),
            )
            .children(shelf)
            // The area's height (card and shelf), drawn again when it changed.
            .relative()
            .child({
                let cell = self.list_measure.area.clone();
                canvas(
                    move |bounds, window, _| {
                        let high = f32::from(bounds.size.height);
                        if (cell.get() - high).abs() > 0.5 {
                            cell.set(high);
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            })
    }

    /// The shelf under a short list: Recently played on Songs, Favorites and Recently added;
    /// "More by <artist>" (their other albums in the library) on an album page; none
    /// elsewhere, or when there is nothing to show.
    fn list_shelf(&self, album_view: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (title, groups) = match &self.page {
            Page::Songs | Page::Favorites | Page::Recent => (
                "Recently played".to_string(),
                album_groups(self.home.as_ref()?.recent.clone()),
            ),
            Page::Album { album, .. } if album_view => {
                let track = self.tracks.first()?;
                let artist = if track.album_artist.is_empty() {
                    track.artist.clone()
                } else {
                    track.album_artist.clone()
                };
                let known = self
                    .list_measure
                    .more_by
                    .borrow()
                    .as_ref()
                    .filter(|(a, _)| *a == artist)
                    .map(|(_, albums)| albums.clone());
                let albums = match known {
                    Some(albums) => albums,
                    None => {
                        let albums = self.library.artist_albums(&artist).unwrap_or_default();
                        *self.list_measure.more_by.borrow_mut() =
                            Some((artist.clone(), albums.clone()));
                        albums
                    }
                };
                let others: Vec<_> = albums.into_iter().filter(|a| a.album != *album).collect();
                (format!("More by {artist}"), album_groups(others))
            }
            _ => return None,
        };
        if groups.is_empty() {
            return None;
        }
        let tiles: Vec<AnyElement> = groups
            .iter()
            .enumerate()
            .map(|(i, group)| {
                self.shelf_tile(70_000 + i, group, false, cx)
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .flex_shrink_0()
                .pt_2()
                .child(
                    div()
                        .px(px(super::lists::CARD_INSET + 8.))
                        .pb_3()
                        .child(super::widgets::display(title, 20.)),
                )
                .child(self.shelf("list-shelf", super::home::TILE, tiles, cx))
                .into_any_element(),
        )
    }

    /// Records the track list's size on screen, and asks for a new frame when it changed.
    fn list_measure_probe(&self) -> impl IntoElement {
        let cell = self.list_measure.list.clone();
        canvas(
            move |bounds, window, _| {
                let now = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let was = cell.get();
                if (now.0 - was.0).abs() > 0.5 || (now.1 - was.1).abs() > 0.5 {
                    cell.set(now);
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The room under the grid's last row for the floating player, only when the rows do not
    /// all fit above it (the grid's height as last drawn, its rows' height as last measured).
    fn grid_room_under(&self, rows: usize) -> f32 {
        let foot = f32::from(self.foot_room());
        let shown = self.letter_room.get();
        let row = self
            .grid_scroll
            .0
            .borrow()
            .last_item_size
            .map_or(0., |s| f32::from(s.item.height));
        // Half: GPUI's list counts its bottom padding twice (see the track list).
        if shown > 0. && row > 0. && rows as f32 * row > shown - foot {
            foot / 2.
        } else {
            0.
        }
    }

    /// A row's height in the list: the listener's row height.
    pub(super) fn list_row_height(&self) -> f32 {
        self.settings.layout.row_height.clamp(32., 76.)
    }

    /// A row of the list whose song is still coming in: a plain bar where its title goes.
    fn coming_row(&self, cx: &App) -> Div {
        let p = pal(cx);
        let height = self.list_row_height();
        div()
            .h(px(height))
            .w_full()
            .px(px(super::lists::ROW_PAD))
            .flex()
            .items_center()
            .child(
                div()
                    .ml(px(40. + super::lists::ROW_COVER))
                    .w(px(180.))
                    .h(px(10.))
                    .rounded(px(5.))
                    .bg(p.raised),
            )
    }

    fn track_row(
        &self,
        index: usize,
        album_view: bool,
        show_album: bool,
        columns: &(
            Vec<needle_core::model::ColumnSetting>,
            Vec<needle_core::model::ColumnSetting>,
        ),
        cx: &mut Context<Self>,
    ) -> Div {
        // Songs of a playlist of picked songs can be dragged into another order.
        let arrange = self.arrangeable_playlist(cx).is_some();
        let p = pal(cx);
        let track = &self.tracks[index];
        let selected = self.selection.ids.contains(&track.id);
        let cursor = self.selection.cursor == Some(index);
        let playing = self
            .playback
            .current
            .as_ref()
            .is_some_and(|i| i.track.id == track.id);
        let favorite = self.hearted(track, track.rating);
        let id = track.id.clone();
        let hearted_track = track.clone();
        // A song from a music server, marked with a small server icon (Settings › Appearance).
        let streamed = track.is_streamed() && self.settings.server_mark;
        // The artist line, where a server song's icon goes; an album's own songs may not have it.
        let artist_line =
            !album_view || track.artist != track.album_artist && !track.album_artist.is_empty();
        let height = self.list_row_height();
        // Compact rows hold one line: a small cover, then the title and artist side by side.
        let compact = height < 50.;
        // An album in its own order shows track numbers; sorted by anything else, the numbers
        // would jump about, so rows are counted instead.
        let number = if album_view && self.sort == Sort::Default && track.track_number > 0 {
            track.track_number.to_string()
        } else {
            thousands(index + 1)
        };
        // The row's own fill: selected (a clear accent tint), playing (a faint one); under the
        // pointer a soft rounded highlight fades in (Needle's hover capsule).
        let fill = super::lists::row_fill(&p, selected, playing);
        let row = div()
            .id(("row", index))
            .group("row")
            .h(px(height))
            .w_full()
            .px(px(super::lists::ROW_PAD))
            .rounded(px(super::lists::ROW_RADIUS))
            .flex()
            .items_center()
            .gap_3()
            .cursor_default()
            // A source's song not out yet: greyed (a press does not start it).
            .when(super::catalogue_ui::not_out(&track.id), |el| {
                el.opacity(0.45)
            })
            .when_some(fill, |el, fill| el.bg(fill))
            .map(|el| super::glass::hover_row(el, super::lists::ROW_RADIUS, cx))
            .when(cursor && selected, |el| {
                el.border_1().border_color(p.accent.opacity(0.45))
            })
            .child(
                div()
                    .w(px(28.))
                    .flex_shrink_0()
                    .relative()
                    .flex()
                    .justify_end()
                    .text_size(px(12.5))
                    .text_color(p.ink_3)
                    .map(super::lists::even_digits)
                    .child(if playing {
                        motion::equalizer(p.accent, self.playback.playing, cx).into_any_element()
                    } else {
                        div()
                            .group_hover("row", |s| s.opacity(0.))
                            .child(number)
                            .into_any_element()
                    })
                    .when(!playing, |el| {
                        el.child(
                            div()
                                .id(("row-play", index))
                                .absolute()
                                .right_0()
                                .top(px(-1.))
                                .opacity(0.)
                                .group_hover("row", |s| s.opacity(1.))
                                .cursor_pointer()
                                .text_color(p.ink)
                                .child(glyph("play").size(px(15.)).text_color(p.ink))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.select_single(index, cx);
                                    this.play_view(index, false, cx);
                                })),
                        )
                    }),
            )
            .when(!album_view, |el| {
                el.child(if needle_core::video::is_video(track) {
                    // A music video in a playlist: its wide picture.
                    super::catalogue_ui::video_row_cover(
                        track,
                        if compact {
                            26.
                        } else {
                            super::lists::ROW_COVER
                        },
                        cx,
                    )
                } else if compact {
                    super::widgets::artwork_rounded(Some(track), 26., 6., cx)
                } else {
                    super::widgets::artwork_rounded(Some(track), super::lists::ROW_COVER, 8., cx)
                })
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(self
                        .list_measure
                        .title_min
                        .get()
                        .max(super::columns::TITLE_LEAST)))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(compact, |el| el.flex_row().items_center().gap_2())
                    .child(
                        div()
                            .min_w_0()
                            .flex_shrink()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if playing {
                                        p.accent
                                    } else if track.missing {
                                        p.ink_3
                                    } else {
                                        p.ink
                                    })
                                    .child(track.title.clone()),
                            )
                            .when(streamed && !artist_line, |el| {
                                el.children(super::marks::track_mark(track, 11., cx))
                            })
                            .when(track.missing, |el| {
                                el.child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(5.))
                                        .rounded(px(3.))
                                        .bg(p.danger.opacity(0.14))
                                        .text_color(p.danger)
                                        .text_size(px(11.))
                                        .child("Missing file"),
                                )
                            }),
                    )
                    .when(artist_line, |el| {
                        el.child(
                            div()
                                .min_w_0()
                                .flex_shrink()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_size(px(12.))
                                .text_color(p.ink_2)
                                .when(streamed, |el| {
                                    el.children(super::marks::track_mark(track, 11., cx))
                                })
                                .child(div().min_w_0().truncate().child(
                                    if show_album || album_view {
                                        track.display_artist().to_string()
                                    } else {
                                        format!(
                                            "{} · {}",
                                            track.display_artist(),
                                            track.display_album()
                                        )
                                    },
                                )),
                        )
                    }),
            )
            .children(
                columns
                    .0
                    .iter()
                    .map(|c| self.column_cell(c, track, cx))
                    .collect::<Vec<_>>(),
            )
            .child(
                div()
                    .id(("row-fav", index))
                    .w(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .when(!favorite, |el| {
                        el.opacity(0.).group_hover("row", |s| s.opacity(1.))
                    })
                    .text_color(if favorite { p.accent } else { p.ink_3 })
                    .hover(|s| s.text_color(p.accent))
                    .child(self.heart(
                        &id,
                        favorite,
                        16.,
                        if favorite { p.accent } else { p.ink_2 },
                        cx,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.press_heart(&hearted_track, hearted_track.rating);
                        cx.notify();
                    })),
            )
            .children(
                columns
                    .1
                    .iter()
                    .map(|c| self.column_cell(c, track, cx))
                    .collect::<Vec<_>>(),
            )
            .child(
                div()
                    .id(("row-more", index))
                    .w(px(28.))
                    .h(px(28.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .opacity(0.)
                    .group_hover("row", |s| s.opacity(1.))
                    .text_color(p.ink_2)
                    .hover(|s| s.bg(super::glass::hover_fill(&p)).text_color(p.ink))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new("More").build(window, cx)
                    })
                    .child(glyph("more").size(px(16.)).text_color(p.ink_2))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_menu(index, event.position(), cx);
                    })),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.click_track(index, event, window, cx)
            }))
            .when(arrange, |el| {
                let line = p.accent;
                el.drag_over::<super::flow::DraggedTracks>(move |s, _, _, _| {
                    s.border_t_2().border_color(line)
                })
                .on_drop(cx.listener(
                    move |this, dragged: &super::flow::DraggedTracks, _, cx| {
                        this.move_in_playlist(&dragged.ids, index, cx)
                    },
                ))
            })
            .on_drag(
                {
                    let ids: Vec<String> = if selected {
                        self.selection.ids.iter().cloned().collect()
                    } else {
                        vec![track.id.clone()]
                    };
                    super::flow::DraggedTracks {
                        label: if ids.len() > 1 {
                            format!("{} songs", ids.len()).into()
                        } else {
                            track.title.clone().into()
                        },
                        ids,
                    }
                },
                |value, _, _, cx| super::flow::drag_preview(value, cx),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_menu(index, event.position, cx)
                }),
            );
        div().w_full().child(row)
    }

    fn grid(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        if self.page == Page::Albums && self.albums_crate {
            return self.crate_view(width, cx);
        }
        let artists = self.page == Page::Artists;
        let (columns, tile, gap) = cover_grid(width, self.grid_density);
        let rows = self.groups.len().div_ceil(columns);
        let list = uniform_list(
            "group-grid",
            rows,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                if artists {
                    // The photos of the rows drawn (those on screen) first.
                    let names: Vec<String> = (range.start * columns
                        ..(range.end * columns).min(this.groups.len()))
                        .map(|i| this.groups[i].title.clone())
                        .collect();
                    this.photos_now(names);
                    // An artist with no photo shows a soft blur of one of their covers: measure
                    // the covers of those drawn.
                    let covers: Vec<String> = (range.start * columns
                        ..(range.end * columns).min(this.groups.len()))
                        .filter(|&i| {
                            !matches!(this.artist_images.get(&this.groups[i].title), Some(Some(_)))
                        })
                        .filter_map(|i| this.groups[i].artwork.clone())
                        .collect();
                    for cover in covers {
                        this.look(&cover);
                    }
                }
                range
                    .map(|row| {
                        div().px_6().pb(px(26.)).flex().gap(px(gap)).children(
                            (row * columns..((row + 1) * columns).min(this.groups.len()))
                                .map(|i| this.tile(i, tile, artists, cx)),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(self.grid_scroll.clone())
        .flex_1()
        .pb(px(self.grid_room_under(rows)));
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .flex()
            .flex_col()
            .child(with_scrollbar(list, &self.grid_scroll))
            .children(self.grid_top_fade(cx))
            .children(self.letter_bar(columns, cx))
            // Measure the grid on the sheet, so the A–Z bar's letters fit what is really
            // there; draw again when it changed.
            .child({
                let room = self.letter_room.clone();
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let height = f32::from(bounds.size.height);
                        if (room.get() - height).abs() > 0.5 {
                            room.set(height);
                            window.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .size_full()
            })
            .into_any_element()
    }

    pub(super) fn tile(
        &self,
        index: usize,
        size: f32,
        round: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.tile_of(&self.groups[index], index, size, round, cx)
    }

    /// The library's tile for `group` (also a source's album, as "More from" shows them).
    pub(super) fn tile_of(
        &self,
        group: &Group,
        index: usize,
        size: f32,
        round: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let page = group.page.clone();
        div()
            .id(("tile", index))
            .group("tile")
            .w(px(size))
            .flex()
            .flex_col()
            .gap_1()
            .cursor_pointer()
            .child(
                div()
                    .id(("tile-cover", index))
                    .relative()
                    .mb_2()
                    .rounded(if round { px(size) } else { px(8.) })
                    .shadow_md()
                    // Pressed, the cover dims a little at once.
                    .group_active("tile", |s| s.opacity(0.85))
                    .when(super::motion::enabled(cx), |el| {
                        let glow = self.cover_glow(group.artwork.as_deref(), cx);
                        el.group_hover("tile", move |s| s.top(px(-3.)).shadow(glow.clone()))
                    })
                    .child(if round {
                        self.artist_photo_or(&group.title, group.artwork.as_deref(), size, cx)
                    } else {
                        div()
                            .rounded(px(8.))
                            .group_hover("tile", |s| s.opacity(0.94))
                            .child(cover(group.artwork.as_deref(), &group.seed, size, cx))
                            .into_any_element()
                    })
                    .child(self.cover_play_at(
                        index,
                        page.clone(),
                        size,
                        if round { size * 0.1 } else { 10. },
                        cx,
                    )),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .when(round, |el| el.text_center())
                    .child(group.title.clone()),
            )
            .child(self.group_line(group, round, cx))
            .on_mouse_down(MouseButton::Right, {
                let page = page.clone();
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_group_menu(page.clone(), event.position, cx)
                })
            })
            .on_click(
                cx.listener(move |this, _, window, cx| this.navigate(page.clone(), window, cx)),
            )
    }
}

impl AppView {
    /// A round artist photo; with none, a soft blur of one of their covers (`cover`) under
    /// their initials, once Needle has blurred it; else the made-up circle.
    pub(super) fn artist_photo_or(
        &self,
        name: &str,
        cover: Option<&str>,
        size: f32,
        cx: &App,
    ) -> AnyElement {
        let blur = (!matches!(self.artist_images.get(name), Some(Some(_))))
            .then(|| cover.and_then(|c| self.cached_look(c)).and_then(|l| l.blur))
            .flatten();
        let Some(blur) = blur else {
            return self.artist_photo(name, size, cx);
        };
        let p = pal(cx);
        div()
            .size(px(size))
            .flex_shrink_0()
            .rounded_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(blur)
                    .absolute()
                    .size_full()
                    .rounded_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .rounded_full()
                    .bg(gpui::black().opacity(if p.dark { 0.3 } else { 0.22 })),
            )
            .when(size >= 28., |el| {
                el.child(
                    div()
                        .relative()
                        .font_family(super::theme::display_font())
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(size * 0.24))
                        .text_color(gpui::white().opacity(0.92))
                        .child(initials(name)),
                )
            })
            .into_any_element()
    }

    /// A round artist photo, or the artist's initials when no photo is known.
    pub(super) fn artist_photo(&self, name: &str, size: f32, cx: &App) -> AnyElement {
        let p = pal(cx);
        if let Some(Some(path)) = self.artist_images.get(name) {
            // The picture is cut to its circle, whatever its shape: a square copy of its middle
            // at the circle's real pixel size (a copy fitted by its long side left a wide
            // photo too short for the circle, then scaled up: soft), and a plain circle for
            // the moment it is being made.
            let Some(file) = super::thumbs::for_square(path, size) else {
                return div()
                    .size(px(size))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(p.raised)
                    .into_any_element();
            };
            return div()
                .size(px(size))
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden()
                .child(
                    img(file)
                        .size_full()
                        .rounded_full()
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element();
        }
        super::widgets::generated_cover(&initials(name), size, true, &p).into_any_element()
    }
}

/// A long time in words, with days once it passes a day: "3 days 4 h", "5 h 41 min".
fn long_duration(seconds: f64) -> String {
    let hours = (seconds / 3600.).floor() as u64;
    match hours / 24 {
        0 => human_duration(seconds),
        1 => format!("1 day {} h", hours % 24),
        days => format!("{days} days {} h", hours % 24),
    }
}

/// Estimate title width before clipping. Keep the title on one line as the header folds.
fn title_size(title: &str, full: f32, room: f32) -> f32 {
    let em = title
        .chars()
        .map(|c| {
            if c.is_whitespace() {
                0.32
            } else if c.is_ascii_lowercase() {
                0.55
            } else if c.is_ascii() {
                0.72
            } else {
                1.0
            }
        })
        .sum::<f32>();
    (room / em.max(1.)).clamp(25., full)
}

fn album_sleeve_fits(width: f32, title: &str, side: f32) -> bool {
    let space = width - 76. - side * 1.64;
    space >= 320. && title_size(title, 44., space) >= 32.
}

fn album_rows(tracks: &[needle_core::model::Track], newest: bool) -> Vec<usize> {
    let mut rows: Vec<_> = if newest {
        (0..tracks.len()).collect()
    } else {
        Vec::new()
    };
    rows.sort_by_key(|&i| std::cmp::Reverse(tracks[i].added_at));
    let remaining = if newest { 0 } else { tracks.len() };
    let mut seen = std::collections::HashSet::new();
    rows.into_iter()
        .chain(0..remaining)
        .filter(|&i| {
            let t = &tracks[i];
            if t.album.trim().is_empty()
                || (!newest && t.artwork.as_deref().is_none_or(str::is_empty))
            {
                return false;
            }
            let artist = if t.album_artist.is_empty() {
                &t.artist
            } else {
                &t.album_artist
            };
            seen.insert((t.album.to_lowercase(), artist.to_lowercase()))
        })
        .take(if newest { 12 } else { 3 })
        .collect()
}

/// The day a song came: "Today", "Yesterday", a weekday this week, else "2 Dec".
fn added_day(timestamp: i64) -> String {
    use chrono::{Datelike, Local};
    let Some(at) = chrono::DateTime::from_timestamp(timestamp, 0) else {
        return String::new();
    };
    let at = at.with_timezone(&Local).date_naive();
    let today = Local::now().date_naive();
    match (today - at).num_days() {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => at.weekday().to_string(),
        _ if at.year() == today.year() => at.format("%-d %b").to_string(),
        _ => at.format("%-d %b %Y").to_string(),
    }
}

/// The small square badge at the left of Favorites' and Recently added's title.
fn page_badge(name: &'static str, fill: Hsla, ink: Hsla) -> Div {
    div()
        .size(px(52.))
        .flex_shrink_0()
        .rounded(px(14.))
        .bg(fill)
        .flex()
        .items_center()
        .justify_center()
        .child(super::widgets::glyph(name).size(px(24.)).text_color(ink))
}

pub fn human_duration(seconds: f64) -> String {
    let minutes = (seconds / 60.).round() as u64;
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// A long list with a scrollbar on its right that can be dragged (the wheel still works).
fn with_scrollbar(list: impl IntoElement, handle: &UniformListScrollHandle) -> Div {
    use gpui_component::scroll::{Scrollbar, ScrollbarShow};
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(list)
        .child(Scrollbar::vertical(handle).scrollbar_show(ScrollbarShow::Always))
}

impl AppView {
    /// Under the pointer, a cover lifts a little with a soft shadow under it: no coloured
    /// glow (a row or a shelf cut it, point 12), only a shadow that stays inside the room a
    /// tile has around it. Still with Reduce motion.
    pub(super) fn cover_glow(&self, _artwork: Option<&str>, cx: &App) -> Vec<BoxShadow> {
        let p = pal(cx);
        vec![BoxShadow {
            color: gpui::black().opacity(if p.dark { 0.42 } else { 0.2 }),
            offset: point(px(0.), px(8.)),
            blur_radius: px(16.),
            spread_radius: px(-6.),
        }]
    }
}

#[cfg(test)]
mod cover_grid_tests {
    use super::{SONG_FILTERS, cover_grid};

    #[test]
    fn covers_group_by_album_artist_and_follow_the_active_shelf() {
        let track = |album: &str, artist: &str, added_at: i64| needle_core::model::Track {
            album: album.into(),
            album_artist: "Various".into(),
            artist: artist.into(),
            added_at,
            artwork: Some(format!("{artist}.jpg")),
            ..Default::default()
        };
        let mut rows = vec![
            track("One", "A", 1),
            track("Two", "B", 4),
            track("ONE", "C", 5),
            track("Three", "D", 2),
            track("Four", "B", 3),
            track("", "A", 8),
        ];
        rows[3].artwork = None;
        assert_eq!(super::album_rows(&rows, false), vec![0, 1, 4]);
        assert_eq!(super::album_rows(&rows, true), vec![2, 1, 4, 3]);
        assert!(super::album_rows(&[], false).is_empty());
    }

    #[test]
    fn sleeve_leaves_space_for_long_album_titles() {
        assert!(super::album_sleeve_fits(900., "Daybreak", 196.));
        assert!(!super::album_sleeve_fits(
            840.,
            "The longest title in the whole wide world",
            196.
        ));
        assert_eq!(super::title_size("冬の夜のピアノ", 44., 100.), 25.);
        assert_eq!(super::title_size("", 44., 420.), 44.);
    }

    #[test]
    fn cover_choices_use_all_available_space_at_each_width() {
        for width in [248., 425., 630., 845., 1080., 1392., 2760.] {
            let mut prior = usize::MAX;
            for density in 0..3 {
                let (n, tile, gap) = cover_grid(width, density);
                assert!(n >= 1 && n <= prior && tile > 0.);
                assert!((tile * n as f32 + gap * (n - 1) as f32 - (width - 48.)).abs() < 0.01);
                prior = n;
            }
        }
        assert_eq!(cover_grid(930., 99), cover_grid(930., 1));
        assert_eq!(cover_grid(0., 2).0, 1);
    }

    #[test]
    fn all_song_filters_have_distinct_library_rules() {
        let keys: std::collections::HashSet<_> = SONG_FILTERS.into_iter().collect();
        assert_eq!(keys.len(), SONG_FILTERS.len());
        for key in keys {
            assert!(super::super::more_collection(key).is_some());
        }
    }
}
