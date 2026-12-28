//! Catalogue sources and plugins from a link for the Mac app, as JSON of the core's own types
//! (as `mac.rs` gives rich data to Swift). The phones' records (`catalogue.rs`) work on the
//! Mac too; these are the same calls in the Mac's way.
use crate::{Needle, NeedleError, Result};
use needle_core::{
    audio::{Command, QueueItem},
    catalogue::{self as core, Kind, Seed},
    plugin_link,
    plugins::PluginEvent,
};

fn failed(error: impl std::fmt::Display) -> NeedleError {
    NeedleError::Failed(error.to_string())
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(failed)
}

#[uniffi::export]
impl Needle {
    /// The catalogue sources that are on, as JSON (`[CatalogueInfo]`).
    pub fn catalogue_sources_json(&self) -> Result<String> {
        let infos: Vec<core::CatalogueInfo> =
            core::all(&self.plugins).iter().map(|s| s.info()).collect();
        to_json(&infos)
    }

    /// Search every catalogue source: `[{ source: CatalogueInfo, results: { Ok:
    /// SearchResults } | { Err: "…" } }]`. Call off the main thread.
    pub fn catalogue_search_json(&self, query: String, page: u32) -> Result<String> {
        to_json(&core::search_all(&self.plugins, &query, &Kind::ALL, page))
    }

    /// One page of a source: `what` is "album", "artist", "playlist", "home", "library",
    /// "song", or "radio-song" / "radio-artist" / "radio-album" (`id` is the seed). The JSON
    /// is the core's `AlbumPage`, `ArtistPage`, `PlaylistPage`, `HomePage`, `LibraryPage`,
    /// `CatalogueSong`, or a list of songs.
    pub fn catalogue_page_json(
        &self,
        source: String,
        what: String,
        id: String,
        page: u32,
    ) -> Result<String> {
        let catalogue = core::source(&self.plugins, &source).ok_or_else(|| {
            failed("That music source is not on. Turn it on in Settings › Plugins.")
        })?;
        match what.as_str() {
            "album" => to_json(&catalogue.album(&id)?),
            "artist" => to_json(&catalogue.artist(&id)?),
            // All of an artist's songs (Play, Shuffle, "All songs"; at most 1,000).
            "artist-songs" => to_json(&catalogue.artist_songs(&id)?),
            "playlist" => to_json(&catalogue.playlist(&id, page)?),
            "home" => to_json(&catalogue.home()?),
            "library" => to_json(&catalogue.library(page)?),
            "song" => to_json(&catalogue.song(&id)?),
            "radio-song" => to_json(&catalogue.radio(&Seed::Song(id))?),
            "radio-artist" => to_json(&catalogue.radio(&Seed::Artist(id))?),
            "radio-album" => to_json(&catalogue.radio(&Seed::Album(id))?),
            other => Err(failed(format!("A music source has no {other} page"))),
        }
    }

    /// Search ONE source, as JSON: `{ source: CatalogueInfo, results: { Ok: SearchResults } |
    /// { Err: "…" } }` (one element of `catalogue_search_json`). Ask each source from its own
    /// thread, at once, and show each when it comes. Fails only when the source is not on or
    /// cannot search.
    pub fn catalogue_search_source_json(
        &self,
        source: String,
        query: String,
        page: u32,
    ) -> Result<String> {
        let group = crate::catalogue::search_one(&self.plugins, &source, &query, page)
            .ok_or_else(|| failed(crate::catalogue::NOT_ON))?;
        to_json(&group)
    }

    /// "Play next" (`next` true) or "Add to queue" for catalogue songs given as JSON
    /// (`[CatalogueSong]`). Returns how many were queued.
    pub fn queue_catalogue_json(&self, songs: String, next: bool) -> Result<u32> {
        let songs: Vec<core::CatalogueSong> = serde_json::from_str(&songs).map_err(failed)?;
        if let Some(command) = crate::catalogue::queue_command(&songs, next) {
            self.player.send(command);
        }
        Ok(songs.len() as u32)
    }

    /// "Add to library" for catalogue songs given as JSON (`[CatalogueSong]`, as the pages
    /// gave them). Returns their library ids.
    pub fn catalogue_add_json(&self, songs: String) -> Result<Vec<String>> {
        let songs: Vec<core::CatalogueSong> = serde_json::from_str(&songs).map_err(failed)?;
        Ok(core::add_to_library(&self.library, &songs)?)
    }

    /// Play a source playlist's rows given as JSON (`[PlaylistRow]`: the page's `rows`, each
    /// `{"kind": "song" | "video", ...}`) in their order, from the row at `start`.
    pub fn play_catalogue_rows_json(&self, rows: String, start: u32) -> Result<()> {
        let rows: Vec<core::PlaylistRow> = serde_json::from_str(&rows).map_err(failed)?;
        let items = core::row_items(&rows, "From a music source");
        if !items.is_empty() {
            let start = (start as usize).min(items.len() - 1);
            self.player.send(Command::PlayAt(items, start));
        }
        Ok(())
    }

    /// "Play next" (`next` true) or "Add to queue" for rows given as JSON (as
    /// `play_catalogue_rows_json`). Returns how many were queued.
    pub fn queue_catalogue_rows_json(&self, rows: String, next: bool) -> Result<u32> {
        let rows: Vec<core::PlaylistRow> = serde_json::from_str(&rows).map_err(failed)?;
        let reason = if next {
            "Chosen to play next by you"
        } else {
            "Added to the queue by you"
        };
        let items = core::row_items(&rows, reason);
        let count = items.len() as u32;
        if count > 0 {
            self.player.send(if next {
                Command::PlayNext(items)
            } else {
                Command::Enqueue(items)
            });
        }
        Ok(count)
    }

    /// Play catalogue songs given as JSON (`[CatalogueSong]`) from `start`.
    pub fn play_catalogue_json(&self, songs: String, start: u32) -> Result<()> {
        let songs: Vec<core::CatalogueSong> = serde_json::from_str(&songs).map_err(failed)?;
        let items: Vec<QueueItem> = songs
            .iter()
            .map(|song| QueueItem {
                track: core::song_track(song).into(),
                reason: "From a music source".into(),
            })
            .collect();
        if !items.is_empty() {
            let start = (start as usize).min(items.len() - 1);
            self.player.send(Command::PlayAt(items, start));
        }
        Ok(())
    }

    /// Where songs are from, by library id, as JSON: `[ItemSource | null]` in the order of
    /// `ids` (null for a file on the device). For the queue and the playing song too.
    pub fn song_sources_json(&self, ids: Vec<String>) -> Result<String> {
        let tracks = self.library.tracks_by_ids(&ids)?;
        let sources: Vec<Option<core::ItemSource>> = ids
            .iter()
            .map(|id| {
                tracks
                    .iter()
                    .find(|t| t.id == *id)
                    .and_then(core::source_of)
            })
            .collect();
        to_json(&sources)
    }

    /// A plugin from a link, as JSON (`plugin_link::Offer`). Nothing is installed yet.
    pub fn look_at_plugin_link_json(&self, link: String) -> Result<String> {
        let folder = self.library.directory.join("plugins");
        std::fs::create_dir_all(&folder).map_err(failed)?;
        to_json(&plugin_link::look(&folder, &link)?)
    }

    /// "Update now", as JSON (`plugin_link::Updates`).
    pub fn update_linked_plugins_json(&self) -> Result<String> {
        let updates = plugin_link::check_updates(
            &self.library.directory.join("plugins"),
            true,
            chrono::Utc::now().timestamp(),
        );
        if !updates.applied.is_empty() {
            self.plugins.send(PluginEvent::Reload);
        }
        to_json(&updates)
    }
}
