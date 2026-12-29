//! Library-wide album, artist, genre, and field-value summaries, aggregated in SQLite.
use crate::{database::Library, model::Track, query};
use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params, types::Value};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AlbumSummary {
    /// Opaque, stable identity for [`Library::album_tracks`].
    pub key: String,
    /// An equivalent rule expression, usable in search or a smart playlist.
    pub query: String,
    pub album: String,
    /// Album artist; otherwise the track artist, or "Various artists" when they differ.
    pub artist: String,
    pub year: i64,
    pub tracks: usize,
    pub duration: f64,
    /// Artwork of the first of the album's first 20 tracks (disc/track order) that has any.
    pub artwork: Option<String>,
    /// Distinct formats, sorted and comma-separated, e.g. "FLAC, MP3".
    pub formats: String,
    pub added_at: i64,
    pub play_count: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ArtistSummary {
    pub name: String,
    pub albums: usize,
    pub tracks: usize,
    pub duration: f64,
    pub artwork: Option<String>,
    pub play_count: i64,
    /// The letter the artist is filed under in an A–Z bar ("A"–"Z", "#", or another script's).
    pub letter: String,
}

/// What the Home page shows.
#[derive(Clone, Debug, Default)]
pub struct Home {
    /// Albums played most recently, newest first.
    pub recent: Vec<AlbumSummary>,
    /// Albums most recently added to the library.
    pub added: Vec<AlbumSummary>,
    /// Albums with the most favorite songs.
    pub favorites: Vec<AlbumSummary>,
    /// Albums with the most plays.
    pub most_played: Vec<AlbumSummary>,
    /// Artists with the most plays.
    pub artists: Vec<ArtistSummary>,
}

/// The folder part of a track path ("C:\\Music\\Album\\01.flac" → "C:\\Music\\Album"); a CUE
/// track's "sheet.cue#3" counts as the sheet.
pub fn folder_of(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or("", |i| &path[..i])
}

/// A folder inside another, and what it holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subfolder {
    pub path: String,
    pub name: String,
    /// Songs in it and in its own subfolders.
    pub tracks: usize,
    pub artwork: Option<String>,
}

pub(crate) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS source_changes (singleton INTEGER PRIMARY KEY, revision INTEGER NOT NULL);
        INSERT OR IGNORE INTO source_changes VALUES(1,random() >> 1);
        CREATE TRIGGER IF NOT EXISTS source_added AFTER INSERT ON tracks
        WHEN new.path GLOB 'source://*' BEGIN UPDATE source_changes SET revision=revision+1; END;
        CREATE TRIGGER IF NOT EXISTS source_removed AFTER DELETE ON tracks
        WHEN old.path GLOB 'source://*' BEGIN UPDATE source_changes SET revision=revision+1; END;
        CREATE TRIGGER IF NOT EXISTS source_changed AFTER UPDATE OF id,path,artist,album_artist,album,missing ON tracks
        WHEN (old.path GLOB 'source://*' OR new.path GLOB 'source://*')
          AND (old.id,old.path,old.artist,old.album_artist,old.album,old.missing)
           <> (new.id,new.path,new.artist,new.album_artist,new.album,new.missing)
        BEGIN UPDATE source_changes SET revision=revision+1; END;
        CREATE INDEX IF NOT EXISTS tracks_genre ON tracks(genre COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS tracks_album_title ON tracks(album COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS tracks_format ON tracks(format COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS tracks_plays ON tracks(play_count);
        CREATE INDEX IF NOT EXISTS tracks_album_summary ON tracks(album_artist COLLATE NOCASE,album COLLATE NOCASE,artist,year,duration,format,added_at,play_count);
        CREATE INDEX IF NOT EXISTS tracks_artist_summary ON tracks(artist COLLATE NOCASE,album,duration,play_count);
        CREATE INDEX IF NOT EXISTS tracks_album_art ON tracks(album_artist COLLATE NOCASE,album COLLATE NOCASE,disc,track_number,json_extract(data,'$.artwork'));
        CREATE INDEX IF NOT EXISTS tracks_artist_art ON tracks(artist COLLATE NOCASE,json_extract(data,'$.artwork'));
        CREATE INDEX IF NOT EXISTS tracks_path_art ON tracks(path,missing,json_extract(data,'$.artwork'));
        CREATE INDEX IF NOT EXISTS tracks_genre_plays_art ON tracks(genre COLLATE NOCASE,play_count DESC,id,json_extract(data,'$.artwork'));
        CREATE INDEX IF NOT EXISTS tracks_year_plays_art ON tracks(year,play_count DESC,id,missing,json_extract(data,'$.artwork'));
        CREATE INDEX IF NOT EXISTS tracks_has_artists ON tracks(id) WHERE json_extract(data,'$.artists') IS NOT NULL;",
    )?;
    Ok(())
}

/// The library identity, service identity and grouping keys needed by source badges.
pub struct SourceRow {
    pub id: String,
    pub item_id: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub source: crate::catalogue::ItemSource,
}

impl Library {
    /// Opaque freshness token. A new library starts with its own random revision.
    pub fn source_revision(&self) -> Result<u64> {
        let revision: i64 = self
            .connection()?
            .prepare_cached("SELECT revision FROM source_changes WHERE singleton=1")?
            .query_row([], |r| r.get(0))?;
        Ok(revision as u64 ^ crate::catalogue::source_generation().rotate_left(32))
    }

    /// One indexed scan, without loading the complete track documents.
    pub fn source_rows(&self) -> Result<Vec<SourceRow>> {
        let db = self.connection()?;
        let mut stmt = db.prepare_cached(
            "SELECT id,path,artist,album_artist,album FROM tracks WHERE path GLOB 'source://*' AND missing=0"
        )?;
        let mut rows = stmt.query([])?;
        let mut sources = std::collections::HashMap::<String, crate::catalogue::ItemSource>::new();
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            let path: String = row.get(1)?;
            let Some((plugin, item_id)) = crate::sources::parse_path(&path) else {
                continue;
            };
            let source = match sources.get(plugin) {
                Some(source) => source.clone(),
                None => {
                    let source = crate::catalogue::known_source(plugin)
                        .unwrap_or_else(|| crate::catalogue::ItemSource::plain(plugin));
                    sources.insert(plugin.to_owned(), source.clone());
                    source
                }
            };
            result.push(SourceRow {
                id: row.get(0)?,
                item_id,
                artist: row.get(2)?,
                album_artist: row.get(3)?,
                album: row.get(4)?,
                source,
            });
        }
        Ok(result)
    }

    /// Continue the indexed order after the independently loaded first page. Return
    /// false if its boundary moved. The callback must enqueue each block without waiting
    /// for the UI, so the read transaction lasts only as long as decoding the rows.
    pub fn stream_default_after(
        &self,
        first_ids: &[String],
        block: usize,
        wanted: impl Fn() -> bool,
        mut consume: impl FnMut(Vec<Track>) -> bool,
    ) -> Result<bool> {
        if !wanted() {
            return Ok(true);
        }
        let order = query::compile("", 0)?;
        let mut db = self.connection()?;
        let snapshot = db.transaction()?;
        let prefix: Vec<String> = snapshot
            .prepare_cached(&format!(
                "SELECT t.id FROM tracks t ORDER BY {} LIMIT ?",
                order.order
            ))?
            .query_map([first_ids.len() as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if prefix != first_ids {
            return Ok(false);
        }
        let mut stmt = snapshot.prepare_cached(&format!(
            "SELECT t.data,t.rating,t.play_count,t.last_played,t.missing FROM tracks t ORDER BY {} LIMIT ? OFFSET ?", order.order
        ))?;
        let mut rows = stmt.query_map(
            [
                order.limit.saturating_sub(first_ids.len()) as i64,
                first_ids.len() as i64,
            ],
            Self::row_track,
        )?;
        while wanted() {
            let batch = rows
                .by_ref()
                .take(block.max(1))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if batch.is_empty() || !wanted() || !consume(batch) {
                break;
            }
        }
        Ok(true)
    }
}

/// Fields whose distinct values can be listed by [`Library::field_values`].
pub const VALUE_FIELDS: &[&str] = &["artist", "album", "album_artist", "genre", "format"];

pub(crate) fn filtered_source(expression: &str) -> Result<(String, Vec<Value>)> {
    filtered(expression)
}

fn filtered(expression: &str) -> Result<(String, Vec<Value>)> {
    let q = query::compile(expression, chrono::Utc::now().timestamp())?;
    let source = if q.limit < 500_000 {
        format!(
            "(SELECT t.* FROM {} WHERE ({}) ORDER BY {} LIMIT {}) t",
            q.from(),
            q.filter(),
            q.order,
            q.limit
        )
    } else {
        format!("{} WHERE ({})", q.from(), q.filter())
    };
    Ok((source, q.parameters))
}

pub(crate) fn sort_name(name: &str) -> String {
    let lower = name.to_lowercase();
    lower
        .strip_prefix("the ")
        .map(str::to_string)
        .unwrap_or(lower)
}

impl Library {
    /// Distinct non-empty values of a text field that start with `prefix` (case-insensitive),
    /// most common first. Supported fields: [`VALUE_FIELDS`].
    pub fn field_values(
        &self,
        field: &str,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<(String, usize)>> {
        let field = field.to_lowercase();
        if !VALUE_FIELDS.contains(&field.as_str()) {
            bail!("Values are not listed for {field}")
        }
        let pattern = format!(
            "{}%",
            prefix
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        let db = self.connection()?;
        let mut stmt = db.prepare(&format!(
            "SELECT min({field}), count(*) c FROM tracks WHERE {field} != '' AND {field} LIKE ? ESCAPE '\\' GROUP BY {field} COLLATE NOCASE ORDER BY c DESC, {field} COLLATE NOCASE LIMIT ?"
        ))?;
        let rows = stmt.query_map(params![pattern, limit.min(10_000) as i64], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)? as usize))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Summaries of the albums with these (album artist, album) keys, in this order.
    pub(crate) fn albums_for_keys(&self, keys: &[(String, String)]) -> Result<Vec<AlbumSummary>> {
        let db = self.connection()?;
        let mut out = vec![];
        for (album_artist, album) in keys {
            out.extend(self.album_rows(
                &db,
                "tracks t WHERE t.album_artist=? COLLATE NOCASE AND t.album=? COLLATE NOCASE",
                &[
                    Value::Text(album_artist.clone()),
                    Value::Text(album.clone()),
                ],
            )?);
        }
        Ok(out)
    }
    fn album_rows(
        &self,
        db: &Connection,
        source: &str,
        parameters: &[Value],
    ) -> Result<Vec<AlbumSummary>> {
        self.album_rows_bounded(db, source, parameters, "")
    }
    fn album_rows_bounded(
        &self,
        db: &Connection,
        source: &str,
        parameters: &[Value],
        tail: &str,
    ) -> Result<Vec<AlbumSummary>> {
        let mut stmt = db.prepare_cached(&format!(
            "SELECT min(t.album_artist), min(t.album), max(t.year), count(*), sum(t.duration), group_concat(DISTINCT t.format),
                max(t.added_at), sum(t.play_count), count(DISTINCT t.artist COLLATE NOCASE), max(t.artist),
                (SELECT a FROM (SELECT json_extract(x.data,'$.artwork') a FROM tracks x WHERE x.album_artist=t.album_artist COLLATE NOCASE
                    AND x.album=t.album COLLATE NOCASE ORDER BY x.disc, x.track_number LIMIT 20) WHERE a IS NOT NULL LIMIT 1)
             FROM {source} GROUP BY t.album_artist COLLATE NOCASE, t.album COLLATE NOCASE {tail}"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(parameters), |r| {
            let album_artist: String = r.get(0)?;
            let album: String = r.get(1)?;
            let formats: Option<String> = r.get(5)?;
            let mut formats: Vec<&str> = formats
                .as_deref()
                .unwrap_or("")
                .split(',')
                .filter(|f| !f.is_empty())
                .collect();
            formats.sort_unstable();
            formats.dedup();
            let artist = if !album_artist.is_empty() {
                album_artist.clone()
            } else if r.get::<_, i64>(8)? > 1 {
                "Various artists".into()
            } else {
                r.get(9)?
            };
            Ok(AlbumSummary {
                key: serde_json::to_string(&[&album_artist, &album]).unwrap_or_default(),
                query: format!(
                    "album_artist = {} and album = {}",
                    query::quote(&album_artist),
                    query::quote(&album)
                ),
                album,
                artist,
                year: r.get(2)?,
                tracks: r.get::<_, i64>(3)? as usize,
                duration: r.get(4)?,
                artwork: r.get(10)?,
                formats: formats.join(", "),
                added_at: r.get(6)?,
                play_count: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    fn sort_albums(albums: &mut [AlbumSummary]) {
        albums.sort_by_cached_key(|a| {
            (
                sort_name(&a.artist),
                a.year,
                a.album.to_lowercase(),
                a.key.clone(),
            )
        });
    }
    /// One row per (album artist, album) over the whole library, optionally filtered by a
    /// rule or search expression ("" for all). Sorted by artist, year, then album.
    pub fn albums(&self, expression: &str) -> Result<Vec<AlbumSummary>> {
        let (source, parameters) = filtered(expression)?;
        let db = self.connection()?;
        let mut albums = self.album_rows(&db, &source, &parameters)?;
        Self::sort_albums(&mut albums);
        Ok(albums)
    }
    /// Aggregate and sort in SQLite, returning only the requested album summaries.
    pub fn albums_page(&self, offset: usize, size: usize) -> Result<Vec<AlbumSummary>> {
        let db = self.connection()?;
        self.album_rows_bounded(&db, "tracks t", &[], &format!(
            "ORDER BY needle_sort_name(CASE WHEN min(t.album_artist) <> '' THEN min(t.album_artist) WHEN count(DISTINCT t.artist COLLATE NOCASE)>1 THEN 'Various artists' ELSE max(t.artist) END), max(t.year), needle_lower(min(t.album)), needle_album_key(min(t.album_artist),min(t.album)) LIMIT {} OFFSET {}",
            size.min(500_000), offset.min(i64::MAX as usize),
        ))
    }
    /// Tracks of an album identified by [`AlbumSummary::key`], in disc and track order.
    pub fn album_tracks(&self, key: &str) -> Result<Vec<Track>> {
        let [album_artist, album]: [String; 2] =
            serde_json::from_str(key).context("Invalid album key")?;
        let db = self.connection()?;
        let mut stmt = db.prepare("SELECT data,rating,play_count,last_played,missing FROM tracks WHERE album_artist=? COLLATE NOCASE AND album=? COLLATE NOCASE ORDER BY disc, track_number, title COLLATE NOCASE, id")?;
        let rows = stmt.query_map(params![album_artist, album], Self::row_track)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// The album identified by [`AlbumSummary::key`], when the library still holds it.
    pub fn album_by_key(&self, key: &str) -> Result<Option<AlbumSummary>> {
        let [album_artist, album]: [String; 2] =
            serde_json::from_str(key).context("Invalid album key")?;
        let db = self.connection()?;
        let albums = self.album_rows(
            &db,
            "tracks t WHERE t.album_artist=? COLLATE NOCASE AND t.album=? COLLATE NOCASE",
            &[Value::Text(album_artist), Value::Text(album)],
        )?;
        Ok(albums.into_iter().next())
    }
    /// Albums containing a track by `name` (as the artist, a guest, one half of "A & B", or the
    /// album artist), with whole-album totals.
    pub fn artist_albums(&self, name: &str) -> Result<Vec<AlbumSummary>> {
        let keys: Vec<(String, String)> = self
            .credited(name)?
            .into_iter()
            .map(|c| (c.album_artist, c.album))
            .collect();
        let db = self.connection()?;
        let mut seen = HashSet::new();
        let mut albums = vec![];
        for (album_artist, album) in keys {
            if seen.insert((album_artist.to_lowercase(), album.to_lowercase())) {
                albums.extend(self.album_rows(
                    &db,
                    "tracks t WHERE t.album_artist=? COLLATE NOCASE AND t.album=? COLLATE NOCASE",
                    &[Value::Text(album_artist), Value::Text(album)],
                )?);
            }
        }
        Self::sort_albums(&mut albums);
        Ok(albums)
    }
    /// One row per artist a song credits (see [`Library::artists_by`]), optionally filtered by
    /// an expression, A to Z by sort name.
    pub fn artists(&self, expression: &str) -> Result<Vec<ArtistSummary>> {
        self.artists_by(expression, crate::artists::ArtistChoice::default())
    }
    /// Shelves for the Home page, `limit` items each. Empty shelves are left empty.
    ///
    /// Each shelf reads only the newest, best-rated, or most-played rows through an index and
    /// groups them here, so Home stays quick on very large libraries.
    pub fn home(&self, limit: usize) -> Result<Home> {
        if limit == 0 {
            return Ok(Home::default());
        }
        const SCAN: i64 = 20_000;
        let db = self.connection()?;
        let limit = limit.min(SCAN as usize);
        let limit_i64 = limit as i64;

        // First-seen distinct albums, stopping as soon as `limit` distinct albums are collected.
        let pick_first = |sql: &str| -> Result<Vec<(String, String)>> {
            let mut stmt = db.prepare_cached(sql)?;
            let mut rows = stmt.query([SCAN])?;
            let mut order: Vec<(String, String)> = Vec::with_capacity(limit);
            let mut seen: HashSet<(String, String)> = HashSet::with_capacity(limit * 2);
            while let Some(r) = rows.next()? {
                let artist: String = r.get(0)?;
                let album: String = r.get(1)?;
                if seen.insert((artist.to_lowercase(), album.to_lowercase())) {
                    order.push((artist, album));
                    if order.len() >= limit {
                        break;
                    }
                }
            }
            Ok(order)
        };

        let pick_ranked = |sql: &str| -> Result<Vec<(String, String)>> {
            let mut stmt = db.prepare_cached(sql)?;
            let rows = stmt.query_map(params![SCAN, limit_i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<std::result::Result<_, _>>()?)
        };

        let recent = pick_first(
            "SELECT t.album_artist, t.album FROM listens l JOIN tracks t ON t.id=l.track_id ORDER BY l.started_at DESC LIMIT ?",
        )?;
        let added = pick_first(
            "SELECT album_artist, album FROM tracks ORDER BY added_at DESC, id LIMIT ?",
        )?;
        let favorites = pick_ranked(
            "SELECT album_artist, album FROM (
                SELECT album_artist, album, row_number() OVER () AS rn
                FROM (SELECT album_artist, album FROM tracks WHERE rating >= 4 ORDER BY rating DESC, id LIMIT ?1)
             ) GROUP BY needle_lower(album_artist), needle_lower(album)
             ORDER BY count(*) DESC, min(rn) ASC LIMIT ?2",
        )?;
        // Both shelves rank the same bounded prefix. Number it before grouping so
        // equal totals keep their old tie breaks, including at the scan boundary.
        let mut most_played = Vec::new();
        let mut top_artists = Vec::new();
        {
            let mut stmt = db.prepare_cached(
                "WITH played AS MATERIALIZED (
                    SELECT *, row_number() OVER () AS rn FROM (
                        SELECT album_artist,album,artist,play_count FROM tracks
                        WHERE play_count > 0 ORDER BY play_count DESC LIMIT ?1
                    )
                )
                SELECT album_artist,album FROM (
                    SELECT album_artist,album FROM played GROUP BY needle_lower(album_artist),needle_lower(album)
                    ORDER BY sum(play_count) DESC,min(rn) ASC LIMIT ?2
                ) UNION ALL SELECT artist,NULL FROM (
                    SELECT artist FROM played GROUP BY needle_lower(artist)
                    ORDER BY sum(play_count) DESC,artist ASC,min(rn) LIMIT ?2
                )",
            )?;
            let mut rows = stmt.query(params![SCAN, limit_i64])?;
            while let Some(row) = rows.next()? {
                if let Some(album) = row.get::<_, Option<String>>(1)? {
                    most_played.push((row.get(0)?, album));
                } else {
                    top_artists.push(row.get::<_, String>(0)?);
                }
            }
        }

        // Deduplicate album summary lookups across the four shelves.
        let mut album_cache: std::collections::HashMap<(String, String), Option<AlbumSummary>> =
            std::collections::HashMap::with_capacity(limit * 3);
        let mut resolve_albums = |keys: Vec<(String, String)>| -> Result<Vec<AlbumSummary>> {
            let mut out = Vec::with_capacity(keys.len());
            for (album_artist, album) in keys {
                let cache_key = (
                    album_artist.to_ascii_lowercase(),
                    album.to_ascii_lowercase(),
                );
                if let Some(cached) = album_cache.get(&cache_key) {
                    if let Some(summary) = cached {
                        out.push(summary.clone());
                    }
                    continue;
                }
                let found = self
                    .album_rows(
                        &db,
                        "tracks t WHERE t.album_artist=? COLLATE NOCASE AND t.album=? COLLATE NOCASE",
                        &[Value::Text(album_artist), Value::Text(album)],
                    )?
                    .into_iter()
                    .next();
                if let Some(summary) = &found {
                    out.push(summary.clone());
                }
                album_cache.insert(cache_key, found);
            }
            Ok(out)
        };

        // Most played artists, aggregated in SQLite, then one summary row each.
        let mut artists = Vec::with_capacity(top_artists.len());
        let mut stmt = db.prepare_cached(
            "SELECT min(t.artist), count(DISTINCT t.album COLLATE NOCASE), count(*), sum(t.duration), sum(t.play_count),
                (SELECT a FROM (SELECT json_extract(x.data,'$.artwork') a FROM tracks x WHERE x.artist=t.artist COLLATE NOCASE LIMIT 20) WHERE a IS NOT NULL LIMIT 1)
             FROM tracks t WHERE t.artist=? COLLATE NOCASE",
        )?;
        for name in top_artists {
            artists.push(stmt.query_row([name], |r| {
                Ok(ArtistSummary {
                    name: r.get(0)?,
                    albums: r.get::<_, i64>(1)? as usize,
                    tracks: r.get::<_, i64>(2)? as usize,
                    duration: r.get(3)?,
                    play_count: r.get(4)?,
                    artwork: r.get(5)?,
                    letter: String::new(),
                })
            })?);
        }
        Ok(Home {
            recent: resolve_albums(recent)?,
            added: resolve_albums(added)?,
            favorites: resolve_albums(favorites)?,
            most_played: resolve_albums(most_played)?,
            artists,
        })
    }
    /// The folders directly inside `parent` that hold music, with how many songs each holds.
    /// Reads only the paths under `parent`, through the path index.
    pub fn subfolders(&self, parent: &str) -> Result<Vec<Subfolder>> {
        let separator = if parent.contains('/') && !parent.contains('\\') {
            '/'
        } else {
            '\\'
        };
        let prefix = format!("{}{separator}", parent.trim_end_matches(['\\', '/']));
        // Everything that starts with the prefix sorts between it and the prefix with its last
        // character raised by one.
        let mut upper = prefix.clone();
        let last = upper.pop().unwrap_or(separator);
        upper.push(char::from_u32(last as u32 + 1).unwrap_or(last));
        let db = self.connection()?;
        let mut stmt = db.prepare_cached(
            "SELECT path, json_extract(data,'$.artwork') FROM tracks WHERE path >= ?1 AND path < ?2 AND missing = 0",
        )?;
        let mut folders: Vec<Subfolder> = vec![];
        let mut index: std::collections::HashMap<String, usize> = Default::default();
        let mut previous: Option<usize> = None;
        let mut rows = stmt.query([&prefix, &upper])?;
        while let Some(row) = rows.next()? {
            let path = row.get_ref(0)?.as_str()?;
            let rest = &path[prefix.len()..];
            let Some(cut) = rest.find(['\\', '/']) else {
                continue;
            };
            let name = &rest[..cut];
            // The path index normally gives us a whole folder at a time. Preserve
            // case-insensitive grouping even if its spellings are interleaved.
            let at = if let Some(at) = previous
                && folders[at].name == name
            {
                at
            } else {
                *index.entry(name.to_lowercase()).or_insert_with(|| {
                    folders.push(Subfolder {
                        path: format!("{prefix}{name}"),
                        name: name.to_string(),
                        ..Default::default()
                    });
                    folders.len() - 1
                })
            };
            previous = Some(at);
            let folder = &mut folders[at];
            folder.tracks += 1;
            if folder.artwork.is_none() {
                folder.artwork = row.get(1)?;
            }
        }
        folders.sort_by_cached_key(|f| f.name.to_lowercase());
        Ok(folders)
    }
    /// An artist's most played tracks (theirs, and those they are a guest on), then highest
    /// rated.
    pub fn top_tracks(&self, artist: &str, limit: usize) -> Result<Vec<Track>> {
        let ids: Vec<String> = self.credited(artist)?.into_iter().map(|c| c.id).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let db = self.connection()?;
        let mut stmt = db.prepare_cached("SELECT data,rating,play_count,last_played,missing FROM tracks WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY play_count DESC, rating DESC, title COLLATE NOCASE, id LIMIT ?2")?;
        let rows = stmt.query_map(
            params![serde_json::to_string(&ids)?, limit.min(500_000) as i64],
            Self::row_track,
        )?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// Non-empty genres with track counts, sorted by name.
    pub fn genres(&self) -> Result<Vec<(String, usize)>> {
        let db = self.connection()?;
        let mut stmt = db.prepare_cached("SELECT min(genre), count(*) FROM tracks WHERE genre != '' GROUP BY genre COLLATE NOCASE ORDER BY genre COLLATE NOCASE")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// Non-empty genres with track counts and one cover from their most played tracks.
    pub fn genres_with_artwork(&self) -> Result<Vec<(String, usize, Option<String>)>> {
        let db = self.connection()?;
        let mut stmt = db.prepare_cached(
            "SELECT min(t.genre), count(*),
                (SELECT a FROM (
                    SELECT json_extract(x.data,'$.artwork') a FROM tracks x
                    WHERE x.genre = t.genre COLLATE NOCASE
                    ORDER BY x.play_count DESC, x.id
                    LIMIT 30
                ) WHERE a IS NOT NULL LIMIT 1)
             FROM tracks t WHERE t.genre != ''
             GROUP BY t.genre COLLATE NOCASE
             ORDER BY t.genre COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// Decades that have songs, the newest first: each decade's first year (2020 for the
    /// 2020s) and how many songs it has. Songs with no year, and missing songs, are left out.
    /// For Search's Browse, where tags for the genre are often poor and the year is not.
    pub fn decades(&self) -> Result<Vec<(i64, usize)>> {
        let db = self.connection()?;
        let mut stmt = db.prepare_cached("SELECT (year / 10) * 10 AS decade, count(*) FROM tracks WHERE year > 0 AND missing = 0 GROUP BY decade ORDER BY decade DESC")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    /// Decades with track counts and one cover from their most played tracks.
    pub fn decades_with_artwork(&self) -> Result<Vec<(i64, usize, Option<String>)>> {
        let db = self.connection()?;
        // The badge counts available songs. Keep the same first cover from the top
        // 30 as the original decade rule, including its tie-break by song ID.
        let mut stmt = db.prepare_cached(
            "WITH decades AS (
                SELECT (year / 10) * 10 AS start, count(*) AS songs
                FROM tracks WHERE missing = 0 AND year > 0 GROUP BY start
             )
             SELECT start, songs, (
                 SELECT art FROM (
                     SELECT json_extract(data,'$.artwork') AS art FROM tracks
                     WHERE year >= start AND year < start + 10
                     ORDER BY play_count DESC, id LIMIT 30
                 ) WHERE art IS NOT NULL LIMIT 1
             ) FROM decades ORDER BY start DESC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?, r.get(2)?)))?;
        rows.map(|row| {
            let (decade, count, art) = row?;
            Ok((decade, usize::try_from(count)?, art))
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn track(
        id: &str,
        artist: &str,
        album_artist: &str,
        album: &str,
        disc: i64,
        number: i64,
        year: i64,
        format: &str,
    ) -> Track {
        Track {
            id: id.into(),
            path: format!("/music/{id}.{}", format.to_lowercase()),
            title: format!("Song {id}"),
            artist: artist.into(),
            album_artist: album_artist.into(),
            album: album.into(),
            genre: if artist == "Bob" {
                "Jazz".into()
            } else {
                "Rock".into()
            },
            disc,
            track_number: number,
            year,
            format: format.into(),
            duration: 100.0,
            added_at: number,
            ..Default::default()
        }
    }

    #[test]
    fn source_rows_follow_metadata_membership_and_missing_changes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let token = || {
            db.connection()
                .unwrap()
                .query_row("SELECT revision FROM source_changes", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap()
        };
        let before = token();
        let mut t = track("local", "A", "", "Record", 1, 1, 2000, "flac");
        db.upsert(&t).unwrap();
        assert_eq!(token(), before);
        for id in ["one", "two"] {
            t.id = format!("library-{id}");
            t.path = crate::sources::path_for(id, "with / slash");
            db.upsert(&t).unwrap();
        }
        let inserted = token();
        db.upsert(&t).unwrap();
        db.rate_many(std::slice::from_ref(&t.id), 5).unwrap();
        assert_eq!(inserted, token());
        assert_ne!(before, inserted);
        crate::catalogue::describe_sources([crate::catalogue::ItemSource {
            name: "One service".into(),
            ..crate::catalogue::ItemSource::plain("one")
        }]);
        let mut rows = db.source_rows().unwrap();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "library-one");
        assert_eq!(rows[0].source.name, "One service");
        assert_eq!(rows[0].item_id, "with / slash");
        assert_eq!(rows[1].album, rows[0].album);
        assert_ne!(rows[1].source.id, rows[0].source.id);
        t.album_artist = "Different".into();
        db.upsert(&t).unwrap();
        assert_ne!(token(), inserted);
        t.missing = true;
        db.upsert(&t).unwrap();
        assert_eq!(db.source_rows().unwrap().len(), 1);
    }

    #[test]
    fn continuation_handles_ties_new_rows_and_canceled_consumers() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let insert = |id| {
            let mut t = track(id, "A", "", "Record", 1, 1, 2000, "flac");
            t.title = "Same".into();
            db.upsert(&t).unwrap();
        };
        for id in ["b", "e", "c", "d"] {
            insert(id);
        }
        let first = vec!["b".to_string(), "c".to_string()];
        let mut rest = Vec::new();
        assert!(
            db.stream_default_after(
                &first,
                1,
                || true,
                |block| {
                    rest.extend(block.into_iter().map(|t| t.id));
                    true
                }
            )
            .unwrap()
        );
        assert_eq!(rest, ["d", "e"]);
        let mut blocks = 0;
        db.stream_default_after(
            &first,
            1,
            || true,
            |_| {
                blocks += 1;
                false
            },
        )
        .unwrap();
        assert_eq!(blocks, 1);
        db.stream_default_after(&first, 1, || false, |_| panic!())
            .unwrap();
        insert("a");
        assert!(
            !db.stream_default_after(&first, 1, || true, |_| panic!())
                .unwrap()
        );
    }

    #[test]
    fn home_rankings_share_the_same_bounded_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let mut t = track("0", "Åsa", "Åsa", "Álbum", 1, 1, 2000, "flac");
        lib.upsert(&t).unwrap();
        let empty = lib.home(5).unwrap();
        assert!(empty.most_played.is_empty() && empty.artists.is_empty());
        // Equal play counts are read by descending rowid, so the first played row is excluded.
        let mut db = lib.connection().unwrap();
        let tx = db.transaction().unwrap();
        t.play_count = 1;
        for i in 1..=20001 {
            let name = match i {
                1 => "Excluded",
                2..=10001 => "Åsa",
                _ => "Éva",
            };
            t.artist = name.into();
            t.album_artist = name.into();
            t.album = name.into();
            t.id = i.to_string();
            t.path = format!("/{i}");
            Library::upsert_on(&tx, &t).unwrap();
        }
        tx.commit().unwrap();
        let home = lib.home(5).unwrap();
        assert_eq!(
            home.most_played
                .iter()
                .map(|a| a.album.as_str())
                .collect::<Vec<_>>(),
            ["Éva", "Åsa"]
        );
        assert_eq!(
            home.artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            ["Åsa", "Éva"]
        );
    }

    #[test]
    fn decade_covers_match_the_top_thirty_rule() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        for i in 0..32 {
            let mut song = track(&format!("t{i:02}"), "A", "A", "B", 1, i, 2012, "MP3");
            if i >= 30 {
                song.artwork = Some("late".into());
            }
            lib.upsert(&song).unwrap();
        }
        assert_eq!(lib.decades_with_artwork().unwrap(), [(2010, 32, None)]);
        for (id, art) in [("t00", "a"), ("t01", "z")] {
            let mut song = lib.track(id).unwrap().unwrap();
            song.artwork = Some(art.into());
            lib.upsert(&song).unwrap();
        }
        assert_eq!(
            lib.decades_with_artwork().unwrap(),
            [(2010, 32, Some("a".into()))]
        );
    }

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for mut t in [
            track("a1", "Alice", "Alice", "First", 1, 2, 2001, "FLAC"),
            track("a2", "Alice", "alice", "first", 1, 1, 2001, "MP3"),
            track("a3", "Alice", "Alice", "Second", 1, 1, 1999, "FLAC"),
            track("b1", "Bob", "Bob", "Blue", 2, 1, 2010, "FLAC"),
            track("b2", "Bob", "Bob", "Blue", 1, 5, 2010, "FLAC"),
            track("v1", "Carol", "", "Mix", 1, 1, 2020, "MP3"),
            track("v2", "Dave", "", "Mix", 1, 2, 2020, "MP3"),
            track(
                "t1",
                "The Zebras",
                "The Zebras",
                "Stripes",
                1,
                1,
                2000,
                "WAV",
            ),
            track("c1", "Carol", "Compilers", "Hits", 1, 1, 2005, "FLAC"),
        ] {
            if t.id == "a1" {
                t.artwork = Some("first.jpg".into());
            }
            if t.id == "b2" {
                t.play_count = 7;
            }
            library.upsert(&t).unwrap();
        }
        library.rate("b1", 5).unwrap();
        (dir, library)
    }

    #[test]
    fn albums_group_sort_and_round_trip_keys() {
        let (_dir, library) = library();
        let albums = library.albums("").unwrap();
        let names: Vec<_> = albums
            .iter()
            .map(|a| (a.artist.as_str(), a.album.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Alice", "Second"),
                ("Alice", "First"),
                ("Bob", "Blue"),
                ("Compilers", "Hits"),
                ("Various artists", "Mix"),
                ("The Zebras", "Stripes"),
            ]
        );
        let first = &albums[1];
        assert_eq!(first.tracks, 2);
        assert_eq!(first.formats, "FLAC, MP3");
        assert_eq!(first.duration, 200.0);
        assert_eq!(first.artwork.as_deref(), Some("first.jpg"));
        assert_eq!(first.added_at, 2);
        let tracks = library.album_tracks(&first.key).unwrap();
        assert_eq!(
            tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["a2", "a1"]
        );
        assert_eq!(library.search(&first.query).unwrap().len(), 2);
        let blue = library.album_tracks(&albums[2].key).unwrap();
        assert_eq!(
            blue.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["b2", "b1"]
        );
        assert_eq!(albums[2].play_count, 7);
        assert_eq!(library.search(&albums[4].query).unwrap().len(), 2);
        assert!(library.album_tracks("not json").is_err());

        let rock = library.albums("genre = Rock and year >= 2001").unwrap();
        assert_eq!(
            rock.iter().map(|a| a.album.as_str()).collect::<Vec<_>>(),
            ["First", "Hits", "Mix"]
        );
        let limited = library
            .albums("format = FLAC order by year limit 1")
            .unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].album, "Second");
        assert!(library.albums("year >").is_err());
    }

    #[test]
    fn subfolder_runs_keep_later_art_and_case_variants() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        for (i, name) in ["Alpha", "Alpha", "Beta", "alpha"].into_iter().enumerate() {
            db.upsert(&Track {
                id: i.to_string(),
                path: format!("/music/{name}/{i}.flac"),
                artwork: (i == 1).then(|| "cover.jpg".into()),
                ..Default::default()
            })
            .unwrap();
        }
        let folders = db.subfolders("/music").unwrap();
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].tracks, 3);
        assert_eq!(folders[0].artwork.as_deref(), Some("cover.jpg"));
        assert_eq!(folders[1].tracks, 1);
    }

    #[test]
    fn folders_list_their_subfolders_and_filter_by_folder() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        for (id, path) in [
            ("a", r"C:\Music\Alpha\Disc 1\01.flac"),
            ("b", r"C:\Music\Alpha\Disc 2\01.flac"),
            ("c", r"C:\Music\Beta\01.flac"),
            ("d", r"C:\Music\loose.mp3"),
            ("e", r"C:\Musical\other.mp3"),
            ("f", r"C:\Music\Gamma\album.cue#2"),
        ] {
            library
                .upsert(&Track {
                    id: id.into(),
                    path: path.into(),
                    title: id.into(),
                    ..Default::default()
                })
                .unwrap();
        }
        let names = |parent: &str| {
            library
                .subfolders(parent)
                .unwrap()
                .iter()
                .map(|f| (f.name.clone(), f.tracks))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(r"C:\Music"),
            [
                ("Alpha".to_string(), 2),
                ("Beta".to_string(), 1),
                ("Gamma".to_string(), 1)
            ]
        );
        assert_eq!(
            names(r"C:\Music\Alpha"),
            [("Disc 1".to_string(), 1), ("Disc 2".to_string(), 1)]
        );
        let here = library.search(r#"folder = "C:\\Music""#).unwrap();
        assert_eq!(
            here.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["d"]
        );
        let cue = library.search(r#"folder = "C:\\Music\\Gamma""#).unwrap();
        assert_eq!(cue.len(), 1);
    }

    #[test]
    fn home_shelves() {
        let (_dir, library) = library();
        let names =
            |albums: &[AlbumSummary]| albums.iter().map(|a| a.album.clone()).collect::<Vec<_>>();
        let home = library.home(3).unwrap();
        assert!(home.recent.is_empty());
        assert_eq!(names(&home.added), ["Blue", "First", "Mix"]);
        assert_eq!(names(&home.favorites), ["Blue"]);
        assert_eq!(names(&home.most_played), ["Blue"]);
        assert_eq!(
            home.artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>(),
            ["Bob"]
        );
        for (id, at) in [("a3", 10), ("b1", 20), ("a1", 30)] {
            library
                .record_listen(&crate::model::Listen {
                    id: format!("l{id}"),
                    track_id: id.into(),
                    started_at: at,
                    ..Default::default()
                })
                .unwrap();
        }
        let home = library.home(5).unwrap();
        assert_eq!(names(&home.recent), ["First", "Blue", "Second"]);
    }

    #[test]
    fn artists_top_tracks_genres_and_values() {
        let (_dir, library) = library();
        let artists = library.artists("").unwrap();
        assert_eq!(
            artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            ["Alice", "Bob", "Carol", "Dave", "The Zebras"]
        );
        assert_eq!(artists[0].albums, 2);
        assert_eq!(artists[0].tracks, 3);
        assert_eq!(artists[0].artwork.as_deref(), Some("first.jpg"));
        assert_eq!(artists[1].play_count, 7);
        assert_eq!(library.artists("genre = Jazz").unwrap().len(), 1);

        let carol = library.artist_albums("carol").unwrap();
        assert_eq!(
            carol.iter().map(|a| a.album.as_str()).collect::<Vec<_>>(),
            ["Hits", "Mix"]
        );
        assert_eq!(carol[1].tracks, 2);
        assert_eq!(library.artist_albums("Alice").unwrap().len(), 2);
        assert!(library.artist_albums("Nobody").unwrap().is_empty());

        let top = library.top_tracks("bob", 10).unwrap();
        assert_eq!(
            top.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["b2", "b1"]
        );
        assert_eq!(library.top_tracks("Bob", 1).unwrap().len(), 1);

        assert_eq!(
            library.genres().unwrap(),
            [("Jazz".to_string(), 2), ("Rock".to_string(), 7)]
        );

        let values = library.field_values("artist", "", 10).unwrap();
        assert_eq!(values[0], ("Alice".into(), 3));
        assert_eq!(
            library.field_values("ARTIST", "ca", 10).unwrap(),
            [("Carol".to_string(), 2)]
        );
        assert_eq!(
            library.field_values("format", "", 1).unwrap(),
            [("FLAC".to_string(), 5)]
        );
        assert!(
            library
                .field_values("album_artist", "%", 10)
                .unwrap()
                .is_empty()
        );
        assert!(library.field_values("title", "", 10).is_err());
        assert!(
            library
                .field_values("genre; DROP TABLE tracks", "", 10)
                .is_err()
        );
    }
}
