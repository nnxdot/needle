//! The mark of where a song, album or playlist is from (DESIGN part 7): drawn where the server
//! mark was, at the same size, in the theme's quiet ink. Files on this computer have none.
//!
//! - A music server: the server mark.
//! - Apple Music: [`APPLE_MUSIC_MARK`], a plain placeholder until Apple's own mark is cleared.
//! - A plugin: the SVG path it brings, drawn in the theme's ink; with none, the plugin mark.
use super::{pal, widgets::glyph};
use gpui::{prelude::*, *};
use needle_core::{
    catalogue::{self, ItemSource, SourceKind},
    model::Track,
};
use std::{collections::HashMap, sync::Mutex};

/// Where each album and artist of the library is from, when all its songs come from one source
/// (worked out in the app from the library's streamed songs; the core's summaries do not say).
#[derive(Default)]
pub struct SourceIndex {
    /// (album, its artist as the album list names it) in lower case: the source (none when its
    /// songs come from more than one), and how many of its songs are streamed.
    albums: HashMap<(String, String), (Option<ItemSource>, usize)>,
    artists: HashMap<String, (Option<ItemSource>, usize)>,
}

impl SourceIndex {
    /// Read the library's streamed songs (on another thread).
    pub fn read(library: &needle_core::database::Library) -> Option<Self> {
        let mut index = Self::default();
        let rows = library.source_rows().ok()?;
        let add = |slot: &mut (Option<ItemSource>, usize), source: &Option<ItemSource>| {
            if slot.1 == 0 {
                slot.0 = source.clone();
            } else if slot.0.as_ref().map(|s| &s.id) != source.as_ref().map(|s| &s.id) {
                slot.0 = None;
            }
            slot.1 += 1;
        };
        for track in rows {
            let source = Some(track.source);
            let by = if track.album_artist.is_empty() {
                &track.artist
            } else {
                &track.album_artist
            };
            let album = (track.album.to_lowercase(), by.to_lowercase());
            add(index.albums.entry(album).or_insert((None, 0)), &source);
            add(
                index
                    .artists
                    .entry(track.artist.to_lowercase())
                    .or_insert((None, 0)),
                &source,
            );
        }
        Some(index)
    }

    /// The source of a library album or artist tile, when every one of its songs is from it.
    pub fn of(&self, page: &super::Page, tracks: usize) -> Option<&ItemSource> {
        let (source, count) = match page {
            super::Page::Album { album, artist, .. } => self
                .albums
                .get(&(album.to_lowercase(), artist.to_lowercase()))?,
            super::Page::Artist(name) => self.artists.get(&name.to_lowercase())?,
            _ => return None,
        };
        source.as_ref().filter(|_| tracks == 0 || *count >= tracks)
    }
}

/// The one name of Apple Music's mark in the app's icon set (`assets.rs`). The coordinator swaps
/// it for Apple's own mark once Apple's identity rules are checked.
pub const APPLE_MUSIC_MARK: &str = "music-note";

/// Plugin marks (SVG path data, checked by the core), by the name the asset loader serves them
/// under.
static PLUGIN_MARKS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// A plugin mark's path data for the asset loader (`needle/mark/<key>.svg`).
pub fn plugin_mark(key: &str) -> Option<String> {
    PLUGIN_MARKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(key)
        .cloned()
}

fn plugin_mark_key(path: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    let key = format!("{:016x}", h.finish());
    PLUGIN_MARKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(key.clone())
        .or_insert_with(|| path.to_string());
    key
}

/// The icon to draw for a source: an asset path.
fn mark_asset(source: &ItemSource) -> String {
    match source.kind {
        SourceKind::BuiltIn if source.id == needle_core::apple_music::source::ID => {
            format!("needle/{APPLE_MUSIC_MARK}.svg")
        }
        SourceKind::BuiltIn | SourceKind::Catalogue => match source
            .mark
            .as_deref()
            .filter(|m| catalogue::valid_mark(m).is_ok())
        {
            Some(path) => format!("needle/mark/{}.svg", plugin_mark_key(path)),
            None => "needle/plugin.svg".into(),
        },
        SourceKind::Server | SourceKind::Other => "needle/server.svg".into(),
    }
}

/// The mark for a source at `size` px (11 in rows, 12 in headers), or none for a file.
pub fn mark(source: Option<&ItemSource>, size: f32, cx: &App) -> Option<AnyElement> {
    let source = source?;
    let p = pal(cx);
    Some(
        svg()
            .path(SharedString::from(mark_asset(source)))
            .flex_shrink_0()
            .size(px(size))
            .text_color(p.ink_3)
            .into_any_element(),
    )
}

/// The mark for a song (library row, queue item, the playing song), or none for a file.
pub fn track_mark(track: &Track, size: f32, cx: &App) -> Option<AnyElement> {
    if !track.is_streamed() {
        return None;
    }
    let source = catalogue::source_of(track);
    match source {
        Some(source) => mark(Some(&source), size, cx),
        None => Some(
            glyph("server")
                .size(px(size))
                .text_color(pal(cx).ink_3)
                .into_any_element(),
        ),
    }
}

impl super::AppView {
    /// An album or artist tile's second line, with the mark of where it is from before it.
    pub(super) fn group_line(&self, group: &super::library::Group, round: bool, cx: &App) -> Div {
        let mark = self
            .settings
            .server_mark
            .then(|| self.cat.sources.of(&group.page, group.tracks))
            .flatten()
            .and_then(|source| mark(Some(source), 11., cx));
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .when(round, |el| el.justify_center())
            .children(mark)
            .child(
                super::widgets::meta(group.subtitle.clone(), cx)
                    .min_w_0()
                    .truncate(),
            )
    }

    /// Read the source index again (at most every 3 s), for the tiles' marks.
    pub(super) fn refresh_source_index(&mut self) {
        if self
            .cat
            .sources_read
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(3))
        {
            return;
        }
        self.cat.sources_read = Some(std::time::Instant::now());
        let (library, sender) = (self.library.clone(), self.sender.clone());
        let previous = self.cat.sources_revision;
        std::thread::spawn(move || {
            let Ok(revision) = library.source_revision() else {
                return;
            };
            if Some(revision) == previous {
                return;
            }
            let Some(index) = SourceIndex::read(&library) else {
                return;
            };
            let _ = sender.send(super::Event::Catalogue(super::catalogue_ui::Msg::Sources(
                Box::new(index),
                revision,
            )));
        });
    }

    /// The playing song's mark (beside the format chip), with its source's name as a tooltip.
    pub(super) fn playing_mark(&self, cx: &App) -> Option<AnyElement> {
        if !self.settings.server_mark {
            return None;
        }
        let track = &self.playback.current.as_ref()?.track;
        let mark = track_mark(track, 12., cx)?;
        let name = track_source_name(track).unwrap_or_else(|| "a music server".into());
        Some(
            div()
                .id("playing-source")
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(mark)
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(format!("From {name}")).build(window, cx)
                })
                .into_any_element(),
        )
    }

    /// A song's second line (the artist) with its mark before it, as rows show it.
    pub(super) fn marked(&self, track: &Track, line: Div, cx: &App) -> Div {
        let mark = self
            .settings
            .server_mark
            .then(|| track_mark(track, 11., cx))
            .flatten();
        // A music video says so (the queue, Search).
        let video = (super::video_ui::offered() && needle_core::video::is_video(track))
            .then(|| super::video_ui::video_sign(cx));
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .children(mark)
            .children(video)
            .child(line.min_w_0().truncate())
    }
}

/// Where a playlist lives, when it is on a server or a service (`server.plugin`).
pub fn playlist_source(playlist: &needle_core::model::Playlist) -> Option<ItemSource> {
    let plugin = &playlist.server.as_ref()?.plugin;
    let track = Track {
        path: format!("{}{plugin}/playlist", needle_core::sources::SCHEME),
        ..Default::default()
    };
    catalogue::source_of(&track)
}

/// A source's mark as a menu icon name (the icon set's name for it).
pub fn mark_icon(source: &ItemSource) -> &'static str {
    static NAMES: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
    let asset = mark_asset(source);
    let name = asset
        .trim_start_matches("needle/")
        .trim_end_matches(".svg")
        .to_string();
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let names = names.get_or_insert_with(HashMap::new);
    if let Some(known) = names.get(&name) {
        return known;
    }
    let leaked: &'static str = Box::leak(name.clone().into_boxed_str());
    names.insert(name, leaked);
    leaked
}

/// Where a song is from, in words ("Apple Music", a plugin's name, a server's name).
pub fn track_source_name(track: &Track) -> Option<String> {
    catalogue::source_of(track).map(|s| s.name)
}
