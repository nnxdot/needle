//! An artist's page: their picture wide across the top, fading into the page; their logo (or
//! name) near its foot over Shuffle, a large Play, Radio, and Blend; then their newest album
//! beside their top songs, and their albums.
use super::widgets::SidewaysOnly as _;
use super::{
    AppView, Event, pal,
    widgets::{cover, display, heading, icon, meta},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Sizable,
    button::{Button, ButtonVariants},
};
use needle_core::media::pictures::{self, ArtistPicture};
use needle_core::{media, model::Track};
use std::path::{Path, PathBuf};

/// What the artist page shows besides their albums, looked up when it opens.
#[derive(Default)]
pub(super) struct ArtistView {
    pub name: String,
    pub top: Vec<Track>,
    /// A wide picture of them from fanart.tv.
    pub banner: Option<String>,
    pub logo: Option<Logo>,
    /// The pictures editor is open (the pencil on the banner).
    pub editing: bool,
    /// fanart.tv's pictures of one kind, to choose from: (picture, small copy).
    pub choices: Option<(ArtistPicture, Vec<(String, String)>)>,
    /// A source's artist: the albums of others they appear on.
    pub appears_on: Vec<super::library::Group>,
}

/// An artist's logo from fanart.tv, its clear edges cut off: as it comes (mostly white), and in
/// dark ink for light themes; with its size, so the page draws it whole in the room it has.
#[derive(Clone)]
pub(super) struct Logo {
    pub white: String,
    pub ink: String,
    pub size: (u32, u32),
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        super::widgets::count(n),
        if n == 1 { one } else { many }
    )
}

/// A missing tag can be blank or the display label supplied by a media library.
pub(super) fn placeholder(name: &str) -> bool {
    let name = name.trim();
    name.is_empty()
        || name.eq_ignore_ascii_case("Unknown artist")
        || name.eq_ignore_ascii_case("<unknown>")
}

/// Forget the pictures GPUI keeps for these files, so a new picture saved at the same path
/// is read again.
pub(super) fn forget_pictures(paths: Vec<String>, cx: &mut App) {
    for path in paths {
        super::thumbs::forget_found(&path);
        cx.remove_asset::<gpui::ImgResourceLoader>(&gpui::Resource::Path(Path::new(&path).into()));
    }
}

/// The logo with its clear edges cut off, for a dark page (`<logo>.white.png`: as it comes, or
/// in white when it is a dark logo, which would not show), and the same in dark ink for a light
/// page (`<logo>.ink.png`). A logo the listener chose (`….own`) shows as it is on both
/// (`<logo>.shown.png`): their choice of a white or a black one is kept. Made again when the
/// logo is newer.
fn prepare_logo(logo: &Path) -> Option<Logo> {
    let chosen = logo.extension().is_some_and(|e| e == "own");
    let (white, ink) = if chosen {
        let shown = PathBuf::from(format!("{}.shown.png", logo.display()));
        (shown.clone(), shown)
    } else {
        (
            PathBuf::from(format!("{}.white.png", logo.display())),
            PathBuf::from(format!("{}.ink.png", logo.display())),
        )
    };
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let fresh = |p: &Path| modified(p).is_some() && modified(p) >= modified(logo);
    let done = |size| Logo {
        white: white.to_string_lossy().into(),
        ink: ink.to_string_lossy().into(),
        size,
    };
    if fresh(&white) && fresh(&ink) {
        return image::image_dimensions(&white).ok().map(done);
    }
    let bytes = std::fs::read(logo).ok()?;
    let picture = image::load_from_memory(&bytes).ok()?.to_rgba8();
    // The smallest box around what can be seen.
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in picture.enumerate_pixels() {
        if pixel.0[3] > 8 {
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x), bottom.max(y));
        }
    }
    if left > right {
        return None;
    }
    let mut trimmed =
        image::imageops::crop_imm(&picture, left, top, right - left + 1, bottom - top + 1)
            .to_image();
    if chosen {
        trimmed
            .save_with_format(&white, image::ImageFormat::Png)
            .ok()?;
        return Some(done(trimmed.dimensions()));
    }
    // A dark logo (fanart.tv has black ones beside the white) is written in white on a dark
    // page.
    let (mut light, mut weight) = (0f32, 0f32);
    for pixel in trimmed.pixels() {
        let [r, g, b, a] = pixel.0;
        let a = a as f32 / 255.;
        light += a * (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.;
        weight += a;
    }
    let mut for_dark = trimmed.clone();
    if weight > 0. && light / weight < 0.4 {
        for pixel in for_dark.pixels_mut() {
            pixel.0[..3].copy_from_slice(&[245, 245, 245]);
        }
    }
    for_dark
        .save_with_format(&white, image::ImageFormat::Png)
        .ok()?;
    for pixel in trimmed.pixels_mut() {
        pixel.0[..3].copy_from_slice(&[28, 28, 30]);
    }
    trimmed
        .save_with_format(&ink, image::ImageFormat::Png)
        .ok()?;
    Some(done(trimmed.dimensions()))
}

impl AppView {
    /// Look up what the artist page shows: their top songs at once, their picture and logo
    /// from fanart.tv (when online lookups are on) as they come.
    pub(super) fn load_artist_view(&mut self, name: &str) {
        self.artist_view = ArtistView {
            name: name.to_string(),
            ..Default::default()
        };
        self.artist_scroll.set_offset(point(px(0.), px(0.)));
        let library = self.library.clone();
        let sender = self.sender.clone();
        let who = name.to_string();
        std::thread::spawn(move || {
            let top = library
                .top_tracks(&who, 12)
                .unwrap_or_default()
                .into_iter()
                .filter(|t| !t.missing)
                .take(8)
                .collect();
            let _ = sender.send(Event::ArtistTop(who, top));
        });
        if placeholder(name) {
            return;
        }
        self.load_more_from_sources(name);
        let online = self.settings.online_media;
        let (library, sender, who) = (self.library.clone(), self.sender.clone(), name.to_string());
        std::thread::spawn(move || {
            let banner = media::artist_banner(&library, &who, online)
                .inspect_err(|e| {
                    needle_core::logfile::warn(format!("Artist picture for {who}: {e:#}"))
                })
                .ok()
                .flatten();
            let _ = sender.send(Event::ArtistBanner(
                who,
                banner.map(|p| p.to_string_lossy().into()),
            ));
        });
        let (library, sender, who) = (self.library.clone(), self.sender.clone(), name.to_string());
        std::thread::spawn(move || {
            let logo = media::artist_logo(&library, &who, online)
                .inspect_err(|e| {
                    needle_core::logfile::warn(format!("Artist logo for {who}: {e:#}"))
                })
                .ok()
                .flatten()
                .and_then(|path| prepare_logo(&path));
            let _ = sender.send(Event::ArtistLogo(who, logo));
        });
    }

    pub(super) fn artist_page(
        &self,
        name: &str,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height = f32::from(window.viewport_size().height);
        let view = Some(&self.artist_view).filter(|v| v.name == name);
        let narrow = width < 780.;
        div()
            .id(SharedString::from(format!("artist-page-{name}")))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.artist_scroll)
            .pb(px(40.) + self.foot_room())
            .child(self.artist_banner(name, view, width, height, cx))
            .when(view.is_some_and(|v| v.editing), |el| {
                el.child(self.pictures_editor(name, cx))
            })
            .child(
                div()
                    .px_6()
                    .pt_6()
                    .flex()
                    .flex_col()
                    .gap(px(32.))
                    .child(
                        div()
                            .flex()
                            .when(narrow, |el| el.flex_col().gap(px(28.)))
                            .when(!narrow, |el| el.items_start().gap(px(40.)))
                            .children(self.latest_release(cx))
                            .children(
                                view.and_then(|v| self.top_songs(name, &v.top, width, narrow, cx)),
                            ),
                    )
                    .when(!self.groups.is_empty(), |el| {
                        el.child(heading("Albums"))
                            .child(self.artist_albums(width, cx))
                    })
                    // A source's artist: the albums of others they are on, as a shelf.
                    .children(view.filter(|v| !v.appears_on.is_empty()).map(|v| {
                        let tiles = v
                            .appears_on
                            .iter()
                            .enumerate()
                            .map(|(i, g)| {
                                self.tile_of(g, 30_000 + i, 172., false, cx)
                                    .into_any_element()
                            })
                            .collect();
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(heading("Appears on"))
                            .child(div().mx(px(-24.)).child(self.shelf(
                                "artist-appears-on",
                                172.,
                                tiles,
                                cx,
                            )))
                    }))
                    // Their music videos, from the sources.
                    .children(self.artist_videos(name, cx))
                    // Part 10: the rest of this artist from each source, not in the library.
                    .children(self.more_from_sources(name, width, cx)),
            )
            .into_any_element()
    }

    /// Their picture across the top, fading into the page, with their logo or name and the
    /// buttons at its foot.
    fn artist_banner(
        &self,
        name: &str,
        view: Option<&ArtistView>,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);

        // A wide picture of them, or their photo.
        let picture = view
            .and_then(|v| v.banner.clone())
            .or_else(|| self.artist_images.get(name).cloned().flatten());
        // A missing banner is common for local artists. Use their own releases as
        // a strip above the name, with a shorter header when no artwork is available.
        let mut art = Vec::new();
        if picture.is_none() {
            for path in self.groups.iter().filter_map(|g| g.artwork.as_deref()) {
                if !art.contains(&path) {
                    art.push(path);
                }
                if art.len() == 7 {
                    break;
                }
            }
        }
        let logo = view.and_then(|v| v.logo.clone());
        let tall = if picture.is_some() {
            (height * 0.48).clamp(306., 540.)
        } else if !art.is_empty() {
            (height * 0.41).clamp(292., 420.)
        } else if logo.is_some() || name.chars().count() > 16 {
            284.
        } else {
            208.
        };
        let albums = self.groups.len();
        let tracks: usize = self.groups.iter().map(|g| g.tracks).sum();
        // A source's artist: what its source gave (its albums, its singles and EPs); Play and
        // Shuffle play its top songs (the songs the page has; a library artist's play all of
        // theirs).
        let given = match &self.cat.opened {
            Some((page, super::catalogue_ui::Opened::Artist(a))) if *page == self.page => {
                Some((a.albums.len(), a.singles.len()))
            }
            _ => None,
        };
        let can_play = !self.groups.is_empty() || (given.is_some() && !self.tracks.is_empty());
        let summary = match given {
            Some((albums, singles)) => [
                (albums > 0).then(|| plural(albums, "album", "albums")),
                (singles > 0).then(|| plural(singles, "single", "singles")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
            None => [
                (albums > 0).then(|| plural(albums, "album", "albums")),
                (tracks > 0).then(|| plural(tracks, "track", "tracks")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        };
        let radio = name.to_string();
        let page = self.page.clone();
        let editing = view.is_some_and(|v| v.editing);
        // A source's artist (Apple Music, a plugin): its source under the name; Radio only
        // where the source has one; no Blend and no Pictures (both are the library's).
        let source = self.artist_page_source();
        let source_radio = source
            .as_ref()
            .is_some_and(|s| self.source_has_radio(&s.id));
        let top_songs: Vec<needle_core::catalogue::CatalogueSong> = match &self.cat.opened {
            Some((_, super::catalogue_ui::Opened::Artist(a))) if source.is_some() => {
                a.songs.clone()
            }
            _ => vec![],
        };
        div()
            .relative()
            .w_full()
            .h(px(tall))
            .overflow_hidden()
            .when(!art.is_empty(), |el| {
                let n = ((width / 162.).round() as usize).clamp(1, art.len());
                let edge = (width / n as f32).ceil();
                let h = tall - 62.;
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .overflow_hidden()
                        .h(px(h))
                        .children(art.into_iter().take(n).map(|path| {
                            div().flex_none().h_full().w(px(edge)).when_some(
                                super::thumbs::for_size(path, 380.),
                                |el, file| {
                                    el.child(img(file).size_full().object_fit(ObjectFit::Cover))
                                },
                            )
                        })),
                )
                .child(div().absolute().inset_0().h(px(h)).bg(linear_gradient(
                    180.,
                    linear_color_stop(p.canvas.opacity(0.08), 0.),
                    linear_color_stop(p.canvas, 0.95),
                )))
            })
            .when_some(picture, |el, path| {
                el.child(
                    img(PathBuf::from(path))
                        .absolute()
                        .left_0()
                        .top_0()
                        .w_full()
                        // Favor the upper part of the picture when a wide viewport crops it.
                        .h(px((width * 0.56).clamp(tall, tall * 1.4)))
                        .object_fit(ObjectFit::Cover),
                )
            })
            // Into the page, so the name and buttons sit on its own colour.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(relative(0.78))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(p.canvas.opacity(0.), 0.),
                        linear_color_stop(p.canvas, 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .px_6()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .child(match logo {
                        // Drawn at its own shape, as large as fits: wide logos to the width,
                        // tall ones to the height.
                        Some(logo) => {
                            let (w, h) = (logo.size.0.max(1) as f32, logo.size.1.max(1) as f32);
                            let scale = ((width - 64.).clamp(200., 440.) / w).min(130. / h);
                            img(PathBuf::from(if p.dark { logo.white } else { logo.ink }))
                                .w(px(w * scale))
                                .h(px(h * scale))
                                .flex_shrink_0()
                                .into_any_element()
                        }
                        // Two lines at most; cut, the pointer on it shows it whole.
                        None => {
                            let text = SharedString::from(if name.is_empty() {
                                "Unknown artist".to_string()
                            } else {
                                name.to_string()
                            });
                            let size = if width < 760. { 44. } else { 60. };
                            super::widgets::whole_on_hover(
                                "artist-title",
                                display(text.clone(), size).text_center().line_clamp(2),
                                text,
                                size,
                                2,
                                self.title_cut.clone(),
                            )
                            .into_any_element()
                        }
                    })
                    .when_some(source.clone(), |el, source| {
                        el.child(self.source_line(&source, cx))
                    })
                    .when(!summary.is_empty(), |el| el.child(meta(summary, cx)))
                    // Needle's pills, as on albums and playlists: Play in the accent, the rest
                    // glass; "…" holds the rest (Play next, playlists, Blend, Pictures).
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_center()
                            .items_center()
                            .gap_2()
                            .child(
                                self.pill("artist-play", "play", "Play", true, can_play, cx)
                                    .when(can_play, |el| {
                                        el.on_click(cx.listener(|this, _, _, cx| {
                                            if this.artist_page_source().is_some() {
                                                this.play_source_artist(false)
                                            } else {
                                                this.play_view(0, false, cx)
                                            }
                                        }))
                                    }),
                            )
                            .child(
                                self.pill(
                                    "artist-shuffle",
                                    "shuffle",
                                    "Shuffle",
                                    false,
                                    can_play,
                                    cx,
                                )
                                .when(can_play, |el| {
                                    el.on_click(cx.listener(|this, _, _, cx| {
                                        if this.artist_page_source().is_some() {
                                            this.play_source_artist(true)
                                        } else {
                                            this.play_view(0, true, cx)
                                        }
                                    }))
                                }),
                            )
                            .when(source.is_none() || source_radio, |el| {
                                el.child(
                                    self.pill("artist-radio", "radio", "Radio", false, true, cx)
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            if this.artist_page_source().is_some() {
                                                this.source_artist_radio()
                                            } else {
                                                this.start_artist_radio(radio.clone())
                                            }
                                        })),
                                )
                            })
                            // "Open in <source>": a source's artist on its service's own page.
                            .when_some(self.artist_web_page(), |el, (label, url)| {
                                el.child(
                                    self.round_pill("artist-open", "external", label, false, cx)
                                        .on_click(move |_, _, cx| cx.open_url(&url)),
                                )
                            })
                            .when(!top_songs.is_empty(), |el| {
                                el.child(
                                    self.round_pill(
                                        "artist-add",
                                        "plus",
                                        "Add their top songs to your library",
                                        false,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _, _| {
                                            this.add_catalogue(top_songs.clone())
                                        },
                                    )),
                                )
                            })
                            // A library artist: the rest in one menu.
                            .when(source.is_none() && !placeholder(name), |el| {
                                el.child(
                                    self.round_pill("artist-more", "more", "More", editing, cx)
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, window, cx| {
                                                let position = window.mouse_position()
                                                    + point(px(0.), px(22.));
                                                this.open_artist_more(page.clone(), position, cx)
                                            },
                                        )),
                                )
                            }),
                    ),
            )
    }

    /// The "…" on an artist's header: their music's menu, with Blend and Pictures.
    fn open_artist_more(
        &mut self,
        page: super::Page,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.open_group_menu(page, position, cx);
        if let Some(menu) = self.group_menu.as_mut() {
            menu.from_artist_page = true;
        }
    }

    /// Their newest album (of those with a year): its cover, then when, what, and how many songs.
    fn latest_release(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let p = pal(cx);
        let album = self
            .groups
            .iter()
            .filter(|g| g.year > 0)
            .max_by(|a, b| (a.year, &a.title).cmp(&(b.year, &b.title)))?;
        let (open, play) = (album.page.clone(), album.page.clone());
        let title = album.title.clone();
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_3()
                .child(heading("Latest release"))
                .child(
                    div()
                        .id("latest-release")
                        .group("latest")
                        .flex()
                        .items_center()
                        .gap_4()
                        .cursor_pointer()
                        .child(
                            div()
                                .rounded(px(8.))
                                .shadow_lg()
                                .group_hover("latest", |s| s.opacity(0.9))
                                .child(cover(album.artwork.as_deref(), &album.seed, 168., cx)),
                        )
                        .child(
                            div()
                                .w(px(210.))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    meta(album.year.to_string(), cx)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.ink_2),
                                )
                                .child(display(album.title.clone(), 20.).line_clamp(3))
                                // A source may not say how many songs an album has.
                                .when(album.tracks > 0, |el| {
                                    el.child(meta(plural(album.tracks, "song", "songs"), cx))
                                })
                                .child(
                                    div().pt_2().flex().child(
                                        Button::new("latest-play")
                                            .small()
                                            .primary()
                                            .icon(icon("play"))
                                            .label("Play")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if matches!(play, super::Page::Catalogue { .. }) {
                                                    this.play_source_page(play.clone());
                                                } else {
                                                    this.play_rule(
                                                        play.base(),
                                                        format!("From the album {title}"),
                                                    );
                                                }
                                            })),
                                    ),
                                ),
                        )
                        .on_mouse_down(MouseButton::Right, {
                            let page = open.clone();
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                this.open_group_menu(page.clone(), event.position, cx)
                            })
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate(open.clone(), window, cx)
                        })),
                ),
        )
    }

    /// Their most played songs, in one or two columns; a double click plays from there.
    fn top_songs(
        &self,
        name: &str,
        top: &[Track],
        width: f32,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        if top.is_empty() {
            return None;
        }
        let p = pal(cx);
        // Beside the newest album, the room left of the page's width.
        let room = if narrow {
            width - 48.
        } else {
            width - 48. - 440.
        };
        let columns = if room >= 600. { 2 } else { 1 };
        let per_column = top.len().div_ceil(columns);
        let reason = format!("From {name}");
        let row = |index: usize, track: &Track, cx: &mut Context<Self>| {
            let (all, reason, menu) = (top.to_vec(), reason.clone(), track.clone());
            let out = !super::catalogue_ui::not_out(&track.id);
            div()
                .id(("top-song", index))
                // Not out yet: greyed, and a press does not start it.
                .when(!out, |el| el.opacity(0.45))
                .flex()
                .items_center()
                .gap_3()
                .px_2()
                .py(px(5.))
                .rounded(px(6.))
                .hover(|s| s.bg(p.raised_hover))
                .child(cover(
                    track.artwork.as_deref(),
                    &super::widgets::track_seed(track),
                    40.,
                    cx,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(track.title.clone()),
                        )
                        .child(meta(track.album.clone(), cx).truncate()),
                )
                .child(
                    meta(super::widgets::length(track.duration), cx)
                        .text_color(p.ink_3)
                        .flex_shrink_0(),
                )
                .when(
                    !menu.is_streamed() || self.artist_page_source().is_none(),
                    |el| {
                        el.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                this.open_playing_menu(menu.clone(), event.position, cx)
                            }),
                        )
                    },
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, _, _| {
                    if event.click_count() == 2 && out {
                        let playing = &all[index];
                        let all: Vec<Track> = all
                            .iter()
                            .filter(|t| !super::catalogue_ui::not_out(&t.id))
                            .cloned()
                            .collect();
                        let index = all.iter().position(|t| t.id == playing.id).unwrap_or(0);
                        let items = all
                            .iter()
                            .cloned()
                            .map(|track| super::QueueItem {
                                track: track.into(),
                                reason: reason.clone(),
                            })
                            .collect();
                        let _ = this.sender.send(Event::PlayAt(items, index, None));
                    }
                }))
        };
        let mut list = div().flex().gap_5();
        for column in top.chunks(per_column).enumerate() {
            let (c, tracks) = column;
            let mut rows = div().flex_1().min_w_0().flex().flex_col();
            for (i, track) in tracks.iter().enumerate() {
                rows = rows.child(row(c * per_column + i, track, cx));
            }
            list = list.child(rows);
        }
        Some(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .child(heading("Top songs"))
                .child(list),
        )
    }

    /// Their albums as tiles, in rows that fill the page's width.
    fn artist_albums(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        self.albums_grid(&self.groups, 0, width, cx)
    }

    /// The artist page's albums as tiles, in rows that fill the page's width: its own, and
    /// those of "More from <source>". `base` keeps the tiles' ids apart.
    pub(super) fn albums_grid(
        &self,
        groups: &[super::library::Group],
        base: usize,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let (columns, tile, gap) = super::library::cover_grid(width, self.grid_density);
        let mut grid = div().flex().flex_col().gap(px(26.));
        for start in (0..groups.len()).step_by(columns) {
            let end = (start + columns).min(groups.len());
            grid = grid.child(div().flex().gap(px(gap)).children(
                (start..end).map(|i| self.tile_of(&groups[i], base + i, tile, false, cx)),
            ));
        }
        grid
    }
}

impl AppView {
    /// Under the banner while editing: the photo, the wide picture, and the logo, each with
    /// Choose a file…, From fanart.tv, and Reset; and fanart.tv's choices when asked.
    fn pictures_editor(&self, name: &str, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let kinds = [
            (ArtistPicture::Photo, "Photo"),
            (ArtistPicture::Banner, "Wide picture"),
            (ArtistPicture::Logo, "Logo"),
        ];
        let online =
            self.settings.online_media && needle_core::integrations::fanart_key().is_some();
        let choices = self.artist_view.choices.clone();
        div()
            .mx_6()
            .mt_4()
            .p_4()
            .rounded(px(14.))
            .bg(p.raised)
            .border_1()
            .border_color(p.line_soft)
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .gap_4()
                    .children(kinds.into_iter().map(|(kind, label)| {
                        let own = pictures::own_picture(&self.library, name, kind).is_some();
                        let id = |what: &str| SharedString::from(format!("{what}-{label}"));
                        let (pick, from, reset) =
                            (name.to_string(), name.to_string(), name.to_string());
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label)
                                    .when(own, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(p.ink_3)
                                                .child("Your choice"),
                                        )
                                    }),
                            )
                            .child(
                                Button::new(id("choose"))
                                    .small()
                                    .label("Choose a file…")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.choose_artist_picture(pick.clone(), kind, window, cx)
                                    })),
                            )
                            .when(online, |el| {
                                el.child(
                                    Button::new(id("fanart"))
                                        .small()
                                        .label("From fanart.tv")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.load_fanart_choices(from.clone(), kind);
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(own, |el| {
                                el.child(
                                    Button::new(id("reset"))
                                        .small()
                                        .ghost()
                                        .label("Reset")
                                        .on_click(cx.listener(move |this, _, _, _| {
                                            let _ = pictures::reset_picture(
                                                &this.library,
                                                &reset,
                                                kind,
                                            );
                                            let _ = this
                                                .sender
                                                .send(Event::ArtistPicturesChanged(reset.clone()));
                                        })),
                                )
                            })
                    })),
            )
            .when_some(choices, |el, (kind, choices)| {
                let who = name.to_string();
                let only_one = choices.len() == 1;
                el.child(if choices.is_empty() {
                    meta(
                        "fanart.tv has no pictures of this kind for this artist.",
                        cx,
                    )
                    .into_any_element()
                } else {
                    div()
                        .id("fanart-choices")
                        .overflow_x_scroll().sideways_only()
                        .flex()
                        .gap_3()
                        .children(choices.into_iter().enumerate().map(|(i, (url, preview))| {
                            let who = who.clone();
                            let wide = kind != ArtistPicture::Photo;
                            div()
                                .id(("fanart-choice", i))
                                .flex_shrink_0()
                                .w(px(if wide { 220. } else { 120. }))
                                .h(px(if wide { 124. } else { 120. }))
                                .rounded(px(8.))
                                .overflow_hidden()
                                // Grey behind logos: fanart.tv has white ones and black ones.
                                .bg(if kind == ArtistPicture::Logo {
                                    hsla(0., 0., 0.42, 1.)
                                } else {
                                    p.raised_hover
                                })
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.85))
                                .child(
                                    img(PathBuf::from(preview))
                                        .size_full()
                                        .rounded(px(8.))
                                        .object_fit(if kind == ArtistPicture::Logo {
                                            ObjectFit::Contain
                                        } else {
                                            ObjectFit::Cover
                                        }),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.notify("Using that picture…");
                                    let (library, sender, who, url) = (
                                        this.library.clone(),
                                        this.sender.clone(),
                                        who.clone(),
                                        url.clone(),
                                    );
                                    std::thread::spawn(move || {
                                        let _ = sender.send(
                                            match pictures::pick_fanart(&library, &who, kind, &url)
                                            {
                                                Ok(_) => Event::ArtistPicturesChanged(who),
                                                Err(e) => Event::Error(format!("fanart.tv: {e:#}")),
                                            },
                                        );
                                    });
                                    this.artist_view.choices = None;
                                    cx.notify();
                                }))
                        }))
                        .into_any_element()
                })
                .when(only_one, |el| {
                    el.child(meta(
                        "This is the only one fanart.tv has of this artist. Choose a file… to use another.",
                        cx,
                    ))
                })
            })
    }

    /// A picture file of the listener's own, as this artist's photo, wide picture, or logo.
    fn choose_artist_picture(
        &mut self,
        name: String,
        kind: ArtistPicture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use this picture".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, _| {
                if let Some(path) = paths.first() {
                    match pictures::set_own_picture(&this.library, &name, kind, path) {
                        Ok(_) => {
                            let _ = this.sender.send(Event::ArtistPicturesChanged(name.clone()));
                        }
                        Err(e) => this.fail(format!("{e:#}")),
                    }
                }
            });
        })
        .detach();
    }

    /// fanart.tv's pictures of one kind for the artist, with small copies to choose from.
    fn load_fanart_choices(&mut self, name: String, kind: ArtistPicture) {
        let (library, sender) = (self.library.clone(), self.sender.clone());
        let online = self.settings.online_media;
        self.notify("Asking fanart.tv…");
        std::thread::spawn(move || {
            let found = match pictures::fanart_choices(&library, &name, kind, online) {
                Ok(found) => found,
                Err(e) => {
                    let _ = sender.send(Event::Error(format!("fanart.tv: {e:#}")));
                    return;
                }
            };
            let choices = found
                .into_iter()
                .take(24)
                .filter_map(|c| {
                    let preview = pictures::fanart_preview(&library, &c.preview)
                        .or_else(|_| pictures::fanart_preview(&library, &c.url))
                        .ok()?;
                    Some((c.url, preview.to_string_lossy().to_string()))
                })
                .collect();
            let _ = sender.send(Event::ArtistChoices(name, kind, choices));
        });
    }
}

#[cfg(test)]
mod artist_navigation_tests {
    use super::super::{Page, library::artist_groups};
    use needle_core::browse::ArtistSummary;

    #[test]
    fn missing_credits_have_no_artist_destination() {
        for name in ["", "  ", "Unknown artist", " UNKNOWN Artist ", "<unknown>"] {
            assert!(Page::artist(name).is_none(), "{name:?}");
        }
    }

    #[test]
    fn artist_cards_keep_real_names_and_their_targets() {
        let artists = [
            "",
            "Unknown artist",
            "Unknown",
            "Unknown Artist Collective",
            "Niro",
        ]
        .into_iter()
        .map(|name| ArtistSummary {
            name: name.into(),
            ..Default::default()
        })
        .collect();
        let groups = artist_groups(artists);
        assert_eq!(groups.len(), 3);
        for (group, name) in groups
            .iter()
            .zip(["Unknown", "Unknown Artist Collective", "Niro"])
        {
            assert_eq!(group.title, name);
            assert!(Page::artist(name).as_ref() == Some(&group.page));
        }
    }
}
