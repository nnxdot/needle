//! Small projections for library-wide indexes and bounded reads for visible rows.
use crate::{Needle, Result, catalogue::SongSource};

#[derive(uniffi::Record)]
pub struct SourceSongRow {
    pub id: String,
    pub source_item_id: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub source: SongSource,
}

fn display_artist(artist: String) -> String {
    if artist.is_empty() {
        "Unknown artist".into()
    } else {
        artist
    }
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
}
