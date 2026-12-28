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
}
