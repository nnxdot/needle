//! Small projections for library-wide indexes and bounded reads for visible rows.
use crate::{Needle, Result, catalogue::SongSource};
use needle_core::database::Library;

#[derive(uniffi::Record)]
pub struct SourceSongRow {
    pub id: String,
    pub source_item_id: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub source: SongSource,
}

#[derive(uniffi::Record)]
pub struct StationSeed {
    pub id: String,
    pub title: String,
}

fn display_artist(artist: String) -> String {
    if artist.is_empty() {
        "Unknown artist".into()
    } else {
        artist
    }
}

fn station_seeds(library: &Library) -> anyhow::Result<Vec<StationSeed>> {
    let ranked = library.top_history_tracks(chrono::Utc::now().timestamp() - 30 * 86_400)?;
    let db = library.connection()?;
    let mut present = db.prepare_cached("SELECT 1 FROM tracks WHERE id=? AND missing=0")?;
    let mut seeds = Vec::new();
    for row in ranked {
        if let Some(id) = row.track_id
            && present.exists([&id])?
        {
            seeds.push(StationSeed {
                id,
                title: row.title,
            });
        }
    }
    Ok(seeds)
}

fn album_ids(library: &Library, key: &str) -> anyhow::Result<Vec<String>> {
    let parts: [String; 2] = serde_json::from_str(key)?;
    let db = library.connection()?;
    let mut statement = db.prepare_cached(
        "SELECT id FROM tracks WHERE album_artist=? COLLATE NOCASE AND album=? COLLATE NOCASE
         AND missing=0 ORDER BY disc, track_number, title COLLATE NOCASE, id",
    )?;
    Ok(statement
        .query_map(parts, |row| row.get(0))?
        .collect::<std::result::Result<_, _>>()?)
}

fn playlist_ids(library: &Library, id: &str) -> anyhow::Result<Vec<String>> {
    let Some(playlist) = library.playlist_by_id(id)? else {
        return Ok(vec![]);
    };
    if let Some(rule) = playlist.query {
        return library.available_ids(&rule);
    }
    // Keep repeated occurrences, including playlist-only videos, in their saved order.
    let db = library.connection()?;
    let mut statement = db.prepare_cached(
        "SELECT j.value FROM json_each(?) j
         LEFT JOIN tracks t ON t.id=j.value
         LEFT JOIN playlist_videos v ON t.id IS NULL AND v.id=j.value
         WHERE t.missing=0 OR (v.id IS NOT NULL AND json_valid(v.data)
           AND coalesce(json_extract(v.data, '$.missing'),0)=0)
         ORDER BY j.key",
    )?;
    Ok(statement
        .query_map([serde_json::to_string(&playlist.track_ids)?], |row| {
            row.get(0)
        })?
        .collect::<std::result::Result<_, _>>()?)
}

#[uniffi::export]
impl Needle {
    pub fn source_revision(&self) -> Result<u64> {
        Ok(self.library.source_revision()?)
    }

    pub fn source_rows(&self) -> Result<Vec<SourceSongRow>> {
        Ok(self
            .library
            .source_rows()?
            .into_iter()
            .map(|row| SourceSongRow {
                id: row.id,
                source_item_id: row.item_id,
                artist: display_artist(row.artist),
                album: row.album,
                album_artist: row.album_artist,
                source: row.source.into(),
            })
            .collect())
    }

    pub fn station_seeds(&self) -> Result<Vec<StationSeed>> {
        Ok(station_seeds(&self.library)?)
    }

    pub fn album_song_ids(&self, key: String) -> Result<Vec<String>> {
        Ok(album_ids(&self.library, &key)?)
    }

    pub fn playlist_song_ids(&self, id: String) -> Result<Vec<String>> {
        Ok(playlist_ids(&self.library, &id)?)
    }

    pub fn playlist_songs_waiting(&self, id: String) -> Result<bool> {
        Ok(self
            .library
            .playlist_by_id(&id)?
            .and_then(|p| p.server)
            .is_some_and(|s| s.songs_waiting))
    }
}
