//! Small projections for library-wide indexes and bounded reads for visible rows.
use crate::{Needle, Result, Song, catalogue::SongSource, with_abilities};
use needle_core::{audio::PlaybackState, database::Library};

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

#[derive(uniffi::Record)]
pub struct QueueTotals {
    pub count: u32,
    pub videos: u32,
    pub seconds: f64,
}

#[derive(uniffi::Record)]
pub struct SongIndexEntry {
    pub id: String,
    /// The name for the quick-scroll bubble, in the chosen order.
    pub label: String,
}

fn display_artist(artist: String) -> String {
    if artist.is_empty() {
        "Unknown artist".into()
    } else {
        artist
    }
}

// Keep songs()'s selection and tie order, including its limit before hiding missing files.
// SQLite NOCASE alone cannot replace the Unicode sort.
fn song_index(library: &Library, by_artist: bool) -> anyhow::Result<Vec<SongIndexEntry>> {
    let rule = needle_core::query::compile("", 0)?;
    let db = library.connection()?;
    let mut statement = db.prepare(&format!(
        "SELECT t.id, t.title, t.artist, t.missing FROM tracks t ORDER BY {} LIMIT {}",
        rule.order, rule.limit
    ))?;
    let mut rows = statement.query([])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        if !row.get::<_, bool>(3)? {
            let title = row.get::<_, String>(1)?;
            let artist = if by_artist {
                display_artist(row.get(2)?)
            } else {
                String::new()
            };
            entries.push((row.get::<_, String>(0)?, title, artist));
        }
    }
    entries.sort_by_cached_key(|(_, title, artist)| (artist.to_lowercase(), title.to_lowercase()));
    Ok(entries
        .into_iter()
        .map(|(id, title, artist)| SongIndexEntry {
            id,
            label: if by_artist { artist } else { title },
        })
        .collect())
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

    pub fn song_index(&self, by_artist: bool) -> Result<Vec<SongIndexEntry>> {
        Ok(song_index(&self.library, by_artist)?)
    }

    pub fn songs_by_ids(&self, ids: Vec<String>) -> Result<Vec<Song>> {
        Ok(self
            .library
            .tracks_by_ids(&ids)?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect())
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

    /// Only requested while the queue is open, once per version.
    pub fn up_next_totals(&self, version: u64) -> Option<QueueTotals> {
        queue_totals(&self.player.state(), version)
    }

    /// Returning None means the requested offsets belong to an older queue.
    pub fn up_next_page(&self, version: u64, offset: u32, size: u32) -> Option<Vec<Song>> {
        queue_page(&self.player.state(), version, offset, size)
    }
}

fn queue_totals(state: &PlaybackState, version: u64) -> Option<QueueTotals> {
    if state.queue_version != version {
        return None;
    }
    let mut totals = QueueTotals {
        count: state.queue.len() as u32,
        videos: 0,
        seconds: 0.0,
    };
    for item in state.queue.iter() {
        totals.seconds += item.track.duration;
        totals.videos += u32::from(needle_core::video::is_video(&item.track));
    }
    Some(totals)
}

fn queue_page(state: &PlaybackState, version: u64, offset: u32, size: u32) -> Option<Vec<Song>> {
    (state.queue_version == version).then(|| {
        state
            .queue
            .iter()
            .skip(offset as usize)
            .take(size.min(1000) as usize)
            .map(|q| with_abilities(&q.track))
            .collect()
    })
}

#[test]
fn versioned_queue_rows_preserve_repeated_songs_and_reject_old_offsets() {
    use needle_core::{audio::QueueItem, model::Track};
    let song = |id: &str| QueueItem {
        track: Track {
            id: id.into(),
            duration: 100.,
            ..Default::default()
        }
        .into(),
        reason: String::new(),
    };
    let clip = needle_core::catalogue::video_track(&needle_core::catalogue::CatalogueVideo {
        source: needle_core::catalogue::ItemSource::plain("queue-snapshot"),
        id: "clip".into(),
        duration: 30.,
        ..Default::default()
    });
    let mut snapshot = PlaybackState {
        queue_version: 1,
        queue: std::sync::Arc::new(vec![
            song("a"),
            QueueItem {
                track: clip.into(),
                reason: String::new(),
            },
            song("a"),
        ]),
        ..Default::default()
    };
    let totals = queue_totals(&snapshot, 1).unwrap();
    assert_eq!((totals.count, totals.videos, totals.seconds), (3, 1, 230.));
    let second = queue_page(&snapshot, 1, 1, 100).unwrap();
    assert!(second[0].is_video);
    assert_eq!(second[1].id, "a");
    assert!(queue_page(&snapshot, 1, 3, 100).unwrap().is_empty());
    snapshot.queue_version += 1;
    std::sync::Arc::make_mut(&mut snapshot.queue).swap(0, 1);
    assert!(queue_page(&snapshot, 1, 0, 100).is_none());
    assert!(queue_totals(&snapshot, 1).is_none());
    let updated = queue_page(&snapshot, 2, 1, 2).unwrap();
    assert_eq!((updated[0].id.as_str(), updated[1].id.as_str()), ("a", "a"));
}
