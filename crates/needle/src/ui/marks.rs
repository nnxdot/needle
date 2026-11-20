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
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .children(mark)
            .child(line.min_w_0().truncate())
    }
}

/// Where a song is from, in words ("Apple Music", a plugin's name, a server's name).
pub fn track_source_name(track: &Track) -> Option<String> {
    catalogue::source_of(track).map(|s| s.name)
}
