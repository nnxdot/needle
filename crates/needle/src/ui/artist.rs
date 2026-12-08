//! An artist's page: their picture wide across the top, fading into the page; their logo (or
//! name) near its foot over Shuffle, a large Play, Radio, and Blend; then their newest album
//! beside their top songs, and their albums.
use super::widgets::SidewaysOnly as _;
use super::{
    AppView, Event, pal,
    widgets::{cover, display, glyph, heading, meta},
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
    /// How much of them the library has, counted when the page opens.
    pub facts: Option<ArtistFacts>,
    /// The artists whose songs sound nearest to theirs.
    pub similar: Vec<String>,
    /// Top songs: all ten, not five.
    pub top_all: bool,
    /// The kind of releases the shelf shows.
    pub shelf: Shelf,
}

/// What the page counts of an artist: every song of theirs in the library.
#[derive(Clone, Default)]
pub(super) struct ArtistFacts {
    pub songs: usize,
    pub seconds: f64,
    pub plays: i64,
}

/// The kinds of releases on the artist page's shelf.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Shelf {
    #[default]
    Albums,
    Singles,
    AppearsOn,
}

/// A pill on the artist's photo, `primary` in the accent colour, else white glass.
fn hero_pill(
    id: &'static str,
    icon_name: &'static str,
    label: &'static str,
    primary: bool,
    p: &super::theme::Palette,
) -> Stateful<Div> {
    let white = gpui::white();
    div()
        .id(id)
        .h(px(38.))
        .px(px(18.))
        .rounded_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .map(|el| {
            if primary {
                el.bg(p.accent).text_color(p.accent_ink)
            } else {
                el.bg(white.opacity(0.16))
                    .border_1()
                    .border_color(white.opacity(0.22))
                    .text_color(white)
            }
        })
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.78))
        .child(glyph(icon_name).size(px(15.)).text_color(if primary {
            p.accent_ink
        } else {
            white
        }))
        .child(label)
}

/// A round button of the same white glass, with a tooltip.
fn hero_round(
    id: &'static str,
    icon_name: &'static str,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let white = gpui::white();
    let label: SharedString = label.into();
    div()
        .id(id)
        .size(px(38.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(white.opacity(0.16))
        .border_1()
        .border_color(white.opacity(0.22))
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.78))
        .child(glyph(icon_name).size(px(16.)).text_color(white))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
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

/// Songs without an artist: nothing is looked up for them.
fn placeholder(name: &str) -> bool {
    name.trim().is_empty() || name == "Unknown artist"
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
            // Every song of theirs, most played first: the counts, and the top ten.
            let all = library.top_tracks(&who, 100_000).unwrap_or_default();
            let facts = ArtistFacts {
                songs: all.len(),
                seconds: all.iter().map(|t| t.duration).sum(),
                plays: all.iter().map(|t| t.play_count).sum(),
            };
            let top = all.into_iter().filter(|t| !t.missing).take(10).collect();
            let _ = sender.send(Event::ArtistTop(who, top, facts));
        });
        if placeholder(name) {
            return;
        }
        let (library, sender, who) = (self.library.clone(), self.sender.clone(), name.to_string());
        std::thread::spawn(move || {
            let similar = library.similar_artists(&who, 6).unwrap_or_default();
            let _ = sender.send(Event::ArtistSimilar(who, similar));
        });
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
        // Wide: the music in one column, the facts in a column at the right.
        let wide = width >= 980.;
        let side_width = 320.;
        let main_width = if wide {
            width - 48. - side_width - 36.
        } else {
            width - 48.
        };
        let main = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(32.))
            .children(view.and_then(|v| self.top_songs(name, v, cx)))
            .children(self.artist_shelf(view, main_width, cx))
            // Their music videos, from the sources.
            .children(self.artist_videos(name, cx))
            // Part 10: the rest of this artist from each source, not in the library.
            .children(self.more_from_sources(name, main_width + 48., cx));
        let side = self.artist_side(name, view, cx);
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
                    .pt(px(26.))
                    .flex()
                    .when(wide, |el| el.items_start().gap(px(36.)))
                    .when(!wide, |el| el.flex_col().gap(px(32.)))
                    .child(main)
                    .children(
                        side.map(|side| side.when(wide, |el| el.w(px(side_width)).flex_shrink_0())),
                    ),
            )
            .into_any_element()
    }

    /// Their photo is the header: the name big at its lower left on a dark shade, how much of
    /// them there is under it, then Play, Shuffle, Radio and "…" (the rest).
    fn artist_banner(
        &self,
        name: &str,
        view: Option<&ArtistView>,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let tall = (height * 0.45).clamp(300., 420.);
        // A wide picture of them, or their photo.
        let picture = view
            .and_then(|v| v.banner.clone())
            .or_else(|| self.artist_images.get(name).cloned().flatten());
        let albums = self.groups.len();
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
        let facts = view.and_then(|v| v.facts.clone());
        let summary = match given {
            Some((albums, singles)) => [
                (albums > 0).then(|| plural(albums, "album", "albums")),
                (singles > 0).then(|| plural(singles, "single", "singles")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
            None => {
                let songs = facts
                    .as_ref()
                    .map_or_else(|| self.groups.iter().map(|g| g.tracks).sum(), |f| f.songs);
                [
                    (albums > 0).then(|| plural(albums, "album", "albums")),
                    (songs > 0).then(|| plural(songs, "song", "songs")),
                    facts
                        .as_ref()
                        .filter(|f| f.seconds >= 60.)
                        .map(|f| super::library::human_duration(f.seconds)),
                    facts
                        .as_ref()
                        .filter(|f| f.plays > 0)
                        .map(|f| match f.plays {
                            1 => "you played once".to_string(),
                            n => format!("you played {} times", super::widgets::count(n as usize)),
                        }),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
            }
        };
        let radio = name.to_string();
        // A source's artist (Apple Music, a plugin): its source in the small line over the
        // name; Radio only where the source has one; no Blend and no Pictures (both are the
        // library's).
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
        let white = gpui::white();
        // The words sit on a dark shade at the photo's foot, in white on every theme.
        let shade = hsla(220. / 360., 0.23, 0.05, 1.);
        let text = SharedString::from(if name.is_empty() {
            "Unknown artist".to_string()
        } else {
            name.to_string()
        });
        let size = if width < 760. { 44. } else { 64. };
        // Their logo (fanart.tv's, or their own choice) stands for the name, at its place.
        let title = match view.and_then(|v| v.logo.clone()) {
            Some(logo) => {
                let (w, h) = (logo.size.0.max(1) as f32, logo.size.1.max(1) as f32);
                let scale = ((width - 64.).clamp(200., 400.) / w).min(90. / h);
                img(PathBuf::from(logo.white))
                    .w(px(w * scale))
                    .h(px(h * scale))
                    .flex_shrink_0()
                    .into_any_element()
            }
            None => super::widgets::whole_on_hover(
                "artist-title",
                display(text.clone(), size)
                    .text_color(white)
                    .line_height(relative(1.05))
                    .line_clamp(2),
                text,
                size,
                2,
                self.title_cut.clone(),
            )
            .into_any_element(),
        };
        let kicker = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(white.opacity(0.8))
            .child("ARTIST")
            .when_some(source.clone(), |el, source| {
                el.child("·")
                    .children(super::marks::mark(Some(&source), 12., cx))
                    .child(source.name.clone())
            });
        let page = self.page.clone();
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(
                hero_pill("artist-play", "play", "Play", true, &p)
                    .when(!can_play, |el| el.opacity(0.5))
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
                hero_pill("artist-shuffle", "shuffle", "Shuffle", false, &p)
                    .when(!can_play, |el| el.opacity(0.5))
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
                    hero_pill("artist-radio", "radio", "Radio", false, &p).on_click(cx.listener(
                        move |this, _, _, _| {
                            if this.artist_page_source().is_some() {
                                this.source_artist_radio()
                            } else {
                                this.start_artist_radio(radio.clone())
                            }
                        },
                    )),
                )
            })
            // "Open in <source>": a source's artist on its service's own page.
            .when_some(self.artist_web_page(), |el, (label, url)| {
                el.child(
                    hero_round("artist-open", "external", label)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            .when(!top_songs.is_empty(), |el| {
                el.child(
                    hero_round("artist-add", "plus", "Add their top songs to your library")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                            this.add_catalogue(top_songs.clone())
                        })),
                )
            })
            // A library artist: the rest (Play next, playlists, Blend, Pictures) in one menu.
            .when(source.is_none() && !placeholder(name), |el| {
                el.child(
                    hero_round("artist-more", "more", "More").on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            let position = window.mouse_position() + point(px(0.), px(14.));
                            this.open_artist_more(page.clone(), position, cx)
                        },
                    )),
                )
            });
        div()
            .relative()
            .w_full()
            .h(px(tall))
            .overflow_hidden()
            // No picture: the music's colour, dark, so the white words read.
            .bg(hsla(p.glow.h, (p.glow.s * 0.6).min(0.4), 0.2, 1.))
            .when_some(picture, |el, path| {
                el.child(
                    img(PathBuf::from(path))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(relative(0.7))
                    .flex()
                    .flex_col()
                    .child(div().h(relative(0.6)).bg(linear_gradient(
                        180.,
                        linear_color_stop(shade.opacity(0.), 0.),
                        linear_color_stop(shade.opacity(0.55), 1.),
                    )))
                    .child(div().flex_1().bg(linear_gradient(
                        180.,
                        linear_color_stop(shade.opacity(0.55), 0.),
                        linear_color_stop(shade.opacity(0.84), 1.),
                    ))),
            )
            .child(
                div()
                    .absolute()
                    .left(px(32.))
                    .right(px(32.))
                    .bottom(px(26.))
                    .flex()
                    .flex_col()
                    .child(kicker)
                    .child(div().mt(px(6.)).child(title))
                    .when(!summary.is_empty(), |el| {
                        el.child(
                            div()
                                .mt(px(8.))
                                .text_size(px(14.))
                                .text_color(white.opacity(0.85))
                                .child(summary),
                        )
                    })
                    .child(div().mt(px(18.)).child(buttons)),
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

    /// Their most played songs: number, cover, name and album, plays, length, in fixed
    /// columns. Five, and the rest of the ten with "Show more". A double click plays from there.
    fn top_songs(
        &self,
        name: &str,
        view: &ArtistView,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let top = &view.top;
        if top.is_empty() {
            return None;
        }
        let p = pal(cx);
        let shown = if view.top_all {
            top.len()
        } else {
            top.len().min(5)
        };
        // Plays only where some are counted (a source's songs have none).
        let plays = top.iter().any(|t| t.play_count > 0);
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
                .gap(px(12.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(10.))
                .hover(|s| s.bg(p.raised_hover))
                .child(
                    meta((index + 1).to_string(), cx)
                        .w(px(22.))
                        .flex_shrink_0()
                        .text_right()
                        .text_color(p.ink_3),
                )
                .child(cover(
                    track.artwork.as_deref(),
                    &super::widgets::track_seed(track),
                    44.,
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
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(track.title.clone()),
                        )
                        .child(meta(track.album.clone(), cx).truncate()),
                )
                .when(plays, |el| {
                    el.child(
                        meta(
                            match track.play_count {
                                0 => String::new(),
                                1 => "1 play".into(),
                                n => format!("{} plays", super::widgets::count(n as usize)),
                            },
                            cx,
                        )
                        .w(px(90.))
                        .flex_shrink_0()
                        .text_right(),
                    )
                })
                .child(
                    meta(super::widgets::length(track.duration), cx)
                        .w(px(44.))
                        .flex_shrink_0()
                        .text_right(),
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
                                track,
                                reason: reason.clone(),
                            })
                            .collect();
                        let _ = this.sender.send(Event::PlayAt(items, index, None));
                    }
                }))
        };
        let mut rows = div().flex().flex_col();
        for (i, track) in top.iter().take(shown).enumerate() {
            rows = rows.child(row(i, track, cx));
        }
        let more = (top.len() > 5).then(|| {
            div()
                .id("artist-top-more")
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.ink_2)
                .cursor_pointer()
                .hover(|s| s.text_color(p.ink))
                .child(if view.top_all {
                    "Show fewer"
                } else {
                    "Show more"
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.artist_view.top_all = !this.artist_view.top_all;
                    cx.notify();
                }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .justify_between()
                        .child(heading("Top songs"))
                        .children(more),
                )
                .child(rows),
        )
    }

    /// Albums, Singles and EPs, and Appears on, as words over one set of tiles (newest first).
    /// Only the kinds the artist has; one kind shows its name as a plain heading.
    fn artist_shelf(
        &self,
        view: Option<&ArtistView>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let p = pal(cx);
        let mut groups = self.groups.clone();
        groups.sort_by(|a, b| b.year.cmp(&a.year).then_with(|| a.title.cmp(&b.title)));
        // A short release (six songs or fewer) is a single or an EP.
        let (singles, albums): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|g| g.tracks > 0 && g.tracks <= 6);
        let appears = view.map(|v| v.appears_on.clone()).unwrap_or_default();
        let kinds: Vec<(Shelf, &str, Vec<super::library::Group>)> = [
            (Shelf::Albums, "Albums", albums),
            (Shelf::Singles, "Singles and EPs", singles),
            (Shelf::AppearsOn, "Appears on", appears),
        ]
        .into_iter()
        .filter(|(_, _, g)| !g.is_empty())
        .collect();
        if kinds.is_empty() {
            return None;
        }
        let chosen = view.map_or(Shelf::Albums, |v| v.shelf);
        let open = kinds.iter().position(|(k, _, _)| *k == chosen).unwrap_or(0);
        let tabs = if kinds.len() == 1 {
            div().child(heading(kinds[0].1))
        } else {
            div()
                .flex()
                .gap(px(18.))
                .children(kinds.iter().enumerate().map(|(i, (kind, label, _))| {
                    let kind = *kind;
                    let on = i == open;
                    div()
                        .id(("artist-shelf", i))
                        .relative()
                        .pb(px(7.))
                        .text_size(px(14.))
                        .cursor_pointer()
                        .when(on, |el| {
                            el.text_color(p.ink)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .left(relative(0.5))
                                        .ml(px(-8.))
                                        .w(px(16.))
                                        .h(px(3.))
                                        .rounded(px(2.))
                                        .bg(p.accent),
                                )
                        })
                        .when(!on, |el| {
                            el.text_color(p.ink_2).hover(|s| s.text_color(p.ink))
                        })
                        .child(label.to_string())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.artist_view.shelf = kind;
                            cx.notify();
                        }))
                }))
        };
        let base = [0, 10_000, 30_000][kinds[open].0 as usize];
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(tabs)
                .child(self.albums_grid(&kinds[open].2, base, width + 48., cx)),
        )
    }

    /// The side column: what the library knows of them, and the artists that sound nearest.
    fn artist_side(
        &self,
        name: &str,
        view: Option<&ArtistView>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let p = pal(cx);
        let view = view?;
        let card = || {
            div()
                .p(px(16.))
                .rounded(px(14.))
                .bg(p.raised)
                .border_1()
                .border_color(p.line_soft)
                .flex()
                .flex_col()
                .gap(px(12.))
        };
        let fact = |value: String, label: &'static str, cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value),
                )
                .child(meta(label, cx))
        };
        let first = self
            .groups
            .iter()
            .filter(|g| g.year > 0)
            .map(|g| g.year)
            .min();
        let facts = view.facts.clone().filter(|f| f.songs > 0).map(|f| {
            let mut cells: Vec<AnyElement> = vec![
                fact(super::widgets::count(f.songs), "songs", cx).into_any_element(),
                fact(
                    super::library::human_duration(f.seconds),
                    "to listen to",
                    cx,
                )
                .into_any_element(),
            ];
            if f.plays > 0 {
                cells.push(
                    fact(super::widgets::count(f.plays as usize), "your plays", cx)
                        .into_any_element(),
                );
            }
            if let Some(year) = first {
                cells.push(fact(year.to_string(), "first album", cx).into_any_element());
            }
            let mut grid = div().flex().flex_col().gap(px(12.));
            let mut cells = cells.into_iter();
            while let Some(a) = cells.next() {
                grid = grid.child(
                    div()
                        .flex()
                        .child(div().flex_1().child(a))
                        .child(div().flex_1().children(cells.next())),
                );
            }
            card()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("In your library"),
                )
                .child(grid)
        });
        let similar = (!view.similar.is_empty()).then(|| {
            let people = view.similar.iter().take(6).enumerate().map(|(i, who)| {
                let page = super::Page::Artist(who.clone());
                div()
                    .id(("artist-similar", i))
                    .w(relative(1. / 3.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .child(
                        div()
                            .size(px(72.))
                            .rounded_full()
                            .overflow_hidden()
                            .child(self.artist_photo_or(who, None, 72., cx)),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .truncate()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(who.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(page.clone(), window, cx)
                    }))
            });
            card()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Similar artists"),
                )
                .child(div().flex().flex_wrap().gap_y(px(12.)).children(people))
        });
        if facts.is_none() && similar.is_none() || placeholder(name) {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .children(facts)
                .children(similar),
        )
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
        let gap = 22.;
        let inner = (width - 48.).max(200.);
        let columns = ((inner + gap) / (172. + gap)).floor().max(1.) as usize;
        let tile = (inner - gap * (columns as f32 - 1.)) / columns as f32;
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
