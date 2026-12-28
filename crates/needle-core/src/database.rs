use crate::{
    model::{Listen, Playlist, Settings, Track},
    query,
};
use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_POOLED_CONNECTIONS: usize = 4;

// Filtering missing tracks before LIMIT is equivalent only when every possible
// match fits in the rule. A library can grow beyond the default 500k limit.
fn fits_rule(db: &Connection, q: &query::Query) -> Result<bool> {
    Ok(q.per.is_none()
        && q.limit == 500_000
        && db
            .prepare_cached("SELECT count(*) FROM tracks")?
            .query_row([], |row| row.get::<_, i64>(0))?
            <= i64::try_from(q.limit)?)
}

// Shuffled IDs and artwork use the same compact grouping columns after the
// missing flag and payload. The shuffle includes missing rows even when the
// caller only wants playable results.
fn spread_columns(field: Option<&str>) -> &'static str {
    match field {
        Some("album") => ",t.album_artist,t.album",
        Some("genre") => ",t.genre",
        Some(_) => ",t.artist",
        None => "",
    }
}

fn spread_row_key(row: &rusqlite::Row<'_>, field: &str) -> Result<String> {
    let value = row.get_ref(2)?.as_str()?;
    let album = if field == "album" {
        row.get_ref(3)?.as_str()?
    } else {
        ""
    };
    Ok(query::spread_key(field, value, album))
}

/// The first path inside a folder, and the first after them all: a range for the path index.
pub(crate) fn paths_inside(folder: &str, separator: char) -> (String, String) {
    let base = folder.trim_end_matches(['/', '\\']);
    let after = char::from(separator as u8 + 1);
    (format!("{base}{separator}"), format!("{base}{after}"))
}

/// When a thread of this app last waited for another writer, in milliseconds since the first look.
static LAST_WAIT: AtomicU64 = AtomicU64::new(0);

fn milliseconds_now() -> u64 {
    static FIRST_LOOK: LazyLock<Instant> = LazyLock::new(Instant::now);
    // Never near 0, which stands for no wait so far.
    1000 + FIRST_LOOK.elapsed().as_millis() as u64
}

/// Waits for another writer in steps of 1 ms: SQLite's own grow to 100 ms and miss short gaps.
fn wait_for_writer(tries: i32) -> bool {
    thread_local!(static SINCE: Cell<Option<Instant>> = const { Cell::new(None) });
    if tries == 0 {
        SINCE.set(Some(Instant::now()));
    }
    LAST_WAIT.store(milliseconds_now(), Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(1));
    SINCE
        .get()
        .is_none_or(|since| since.elapsed() < Duration::from_secs(10))
}

/// For between two songs of a long job: lets in a writer that waits, and saves once a second.
pub(crate) fn let_others_write<'connection>(
    connection: &'connection Connection,
    transaction: Transaction<'connection>,
    since: &mut Instant,
) -> Result<Transaction<'connection>> {
    let last_wait = LAST_WAIT.load(Ordering::Relaxed);
    if milliseconds_now() - last_wait > 5 && since.elapsed() < Duration::from_secs(1) {
        return Ok(transaction);
    }
    transaction.commit()?;
    std::thread::sleep(Duration::from_millis(3));
    *since = Instant::now();
    Ok(Transaction::new_unchecked(
        connection,
        TransactionBehavior::Immediate,
    )?)
}

struct ConnectionPool {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
}

impl std::fmt::Debug for ConnectionPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionPool")
            .field("path", &self.path)
            .finish()
    }
}

/// A SQLite connection checked out from [`Library`]'s pool. Returns to the pool on drop (with
/// warm page cache, parsed schema, registered scalar functions, and cached prepared statements)
/// whenever it is not inside an open transaction.
pub struct PooledConnection {
    conn: Option<Connection>,
    cancellable: bool,
    pool: Arc<ConnectionPool>,
}

impl Deref for PooledConnection {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        self.conn.as_ref().expect("connection present")
    }
}

impl DerefMut for PooledConnection {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.conn.as_mut().expect("connection present")
    }
}

impl Drop for PooledConnection {
    fn drop(&mut self) {
        if let Some(mut conn) = self.conn.take()
            && conn.is_autocommit()
            && let Ok(mut idle) = self.pool.idle.lock()
            && idle.len() < MAX_POOLED_CONNECTIONS
        {
            if self.cancellable && conn.progress_handler(0, None::<fn() -> bool>).is_err() {
                // A connection still carrying the old request must never be reused.
                return;
            }
            idle.push(conn);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Library {
    pub directory: PathBuf,
    request: Option<(Arc<std::sync::atomic::AtomicU64>, u64)>,
    pool: Arc<ConnectionPool>,
}
/// Where a playlist save went: saved as asked, or (with `note`) somewhere else too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    /// The id the playlist is saved under: a new one when it had to become the person's own.
    pub id: String,
    /// The person's version, saved as a playlist of their own instead (its id and name): the
    /// server's playlist changed meanwhile, or the server lets them only read it.
    pub copy: Option<SavedCopy>,
    /// What to tell the person when the save did not go just as asked, in words.
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedCopy {
    pub id: String,
    pub name: String,
}

impl Saved {
    fn new(id: String, copy: Option<Playlist>, why: Option<String>) -> Self {
        let note = match (&copy, why) {
            (Some(copy), Some(why)) => {
                Some(format!("{why}; your version is kept as “{}”", copy.name))
            }
            (None, why) => why,
            (Some(copy), None) => Some(format!("Your version is kept as “{}”", copy.name)),
        };
        Self {
            id,
            copy: copy.map(|c| SavedCopy {
                id: c.id,
                name: c.name,
            }),
            note,
        }
    }
}

pub struct SearchPage {
    pub tracks: Vec<Track>,
    pub total: usize,
}

impl Library {
    pub fn default_directory() -> PathBuf {
        directories::ProjectDirs::from("studio", "nnx", "Needle")
            .map(|d| d.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".needle"))
    }
    pub fn open(directory: impl Into<PathBuf>) -> Result<Self> {
        let directory = directory.into();
        let pool = Arc::new(ConnectionPool {
            path: directory.join("library.db"),
            idle: Mutex::new(Vec::new()),
        });
        let library = Self {
            directory,
            pool,
            request: None,
        };
        std::fs::create_dir_all(library.directory.join("artwork"))?;
        std::fs::create_dir_all(library.directory.join("backups"))?;
        let db = library.connection()?;
        db.execute_batch("
            PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS tracks (
                id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
                artist TEXT NOT NULL, album TEXT NOT NULL, album_artist TEXT NOT NULL,
                genre TEXT NOT NULL, year INTEGER NOT NULL, track_number INTEGER NOT NULL,
                disc INTEGER NOT NULL, duration REAL NOT NULL, sample_rate INTEGER NOT NULL,
                bit_depth INTEGER NOT NULL, format TEXT NOT NULL, bpm REAL,
                rating INTEGER NOT NULL DEFAULT 0, added_at INTEGER NOT NULL,
                last_played INTEGER, play_count INTEGER NOT NULL DEFAULT 0,
                missing INTEGER NOT NULL DEFAULT 0, content_hash TEXT NOT NULL, data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS tracks_artist ON tracks(artist COLLATE NOCASE);
            CREATE INDEX IF NOT EXISTS tracks_album ON tracks(album_artist COLLATE NOCASE,album COLLATE NOCASE,disc,track_number);
            CREATE INDEX IF NOT EXISTS tracks_default_order ON tracks(album_artist COLLATE NOCASE,album COLLATE NOCASE,disc,track_number,title COLLATE NOCASE,id);
            CREATE INDEX IF NOT EXISTS tracks_rating ON tracks(rating);
            CREATE INDEX IF NOT EXISTS tracks_rating_order ON tracks(rating DESC,id);
            CREATE INDEX IF NOT EXISTS tracks_added ON tracks(added_at);
            CREATE INDEX IF NOT EXISTS tracks_hash ON tracks(content_hash);
            CREATE INDEX IF NOT EXISTS tracks_legacy_size ON tracks(json_extract(data,'$.file_size'))
                WHERE content_hash <> '' AND (content_hash < 'q1:' OR content_hash >= 'q1;')
                AND json_extract(data,'$.cue') IS NULL;
            CREATE INDEX IF NOT EXISTS tracks_year ON tracks(year);
            CREATE INDEX IF NOT EXISTS tracks_bpm ON tracks(bpm);
            CREATE INDEX IF NOT EXISTS tracks_search_order ON tracks(artist COLLATE NOCASE,album COLLATE NOCASE,disc,track_number,id);
            CREATE TABLE IF NOT EXISTS roots(path TEXT PRIMARY KEY, last_scan INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS playlists(id TEXT PRIMARY KEY, name TEXT NOT NULL, data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS playlist_videos(id TEXT PRIMARY KEY, path TEXT NOT NULL, data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS server_playlist_own(plugin TEXT NOT NULL, id TEXT NOT NULL, description TEXT NOT NULL, cover TEXT, PRIMARY KEY(plugin,id));
            CREATE TABLE IF NOT EXISTS listens(
                id TEXT PRIMARY KEY, track_id TEXT NOT NULL, started_at INTEGER NOT NULL,
                qualified INTEGER NOT NULL, data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS listens_track_time ON listens(track_id, started_at);
            CREATE INDEX IF NOT EXISTS listens_time ON listens(started_at);
            CREATE TABLE IF NOT EXISTS scrobbles(
                listen_id TEXT NOT NULL, service TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending',
                attempts INTEGER NOT NULL DEFAULT 0, next_attempt INTEGER NOT NULL DEFAULT 0,
                error TEXT NOT NULL DEFAULT '', PRIMARY KEY(listen_id,service)
            );
            CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS cache(key TEXT PRIMARY KEY, expires INTEGER NOT NULL, data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS features(track_id TEXT PRIMARY KEY, version INTEGER NOT NULL, data TEXT NOT NULL);
            PRAGMA user_version=1;
        ")?;
        let has_fts: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='tracks_fts')",
            [],
            |r| r.get(0),
        )?;
        if !has_fts {
            db.execute_batch("BEGIN;
            CREATE VIRTUAL TABLE tracks_fts USING fts5(search,tokenize='trigram');
            INSERT INTO tracks_fts(rowid,search) SELECT rowid,title || char(10) || artist || char(10) || album || char(10) || genre FROM tracks;
            CREATE TRIGGER tracks_fts_insert AFTER INSERT ON tracks BEGIN
                INSERT INTO tracks_fts(rowid,search) VALUES(new.rowid,new.title || char(10) || new.artist || char(10) || new.album || char(10) || new.genre); END;
            CREATE TRIGGER tracks_fts_delete AFTER DELETE ON tracks BEGIN DELETE FROM tracks_fts WHERE rowid=old.rowid; END;
            CREATE TRIGGER tracks_fts_update AFTER UPDATE OF title,artist,album,genre ON tracks BEGIN
                DELETE FROM tracks_fts WHERE rowid=old.rowid;
                INSERT INTO tracks_fts(rowid,search) VALUES(new.rowid,new.title || char(10) || new.artist || char(10) || new.album || char(10) || new.genre); END;
            COMMIT;")?;
        }
        crate::history::migrate(&db)?;
        crate::browse::migrate(&db)?;
        crate::find::migrate(&db)?;
        Ok(library)
    }
    /// Scope cancellation to this read request, including its parallel queries.
    /// Each SQLite hook is unregistered before its connection can be reused.
    pub fn with_cancel(
        &self,
        generation: Arc<std::sync::atomic::AtomicU64>,
        expected: u64,
    ) -> Self {
        Self {
            request: Some((generation, expected)),
            ..self.clone()
        }
    }

    pub(crate) fn canceled(&self) -> bool {
        self.request.as_ref().is_some_and(|(generation, expected)| {
            generation.load(std::sync::atomic::Ordering::Relaxed) != *expected
        })
    }

    fn checkout(&self, mut conn: Connection) -> Result<PooledConnection> {
        if let Some((generation, expected)) = self.request.clone() {
            conn.progress_handler(
                2000,
                Some(move || generation.load(std::sync::atomic::Ordering::Relaxed) != expected),
            )?;
        }
        Ok(PooledConnection {
            conn: Some(conn),
            cancellable: self.request.is_some(),
            pool: Arc::clone(&self.pool),
        })
    }

    pub fn connection(&self) -> Result<PooledConnection> {
        if let Ok(mut idle) = self.pool.idle.lock()
            && let Some(conn) = idle.pop()
        {
            return self.checkout(conn);
        }
        let mut db = Connection::open(&self.pool.path)?;
        db.busy_handler(Some(wait_for_writer))?;
        db.set_prepared_statement_cache_capacity(64);
        let flags = rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC;
        // `field matches "pattern"` in rules: case-insensitive regular expressions, compiled
        // once per statement.
        db.create_scalar_function("needle_regexp", 2, flags, |ctx| {
            let pattern: std::sync::Arc<regex::Regex> = ctx.get_or_create_aux(0, |value| {
                regex::RegexBuilder::new(value.as_str()?)
                    .case_insensitive(true)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
            })?;
            Ok(match ctx.get_raw(1) {
                rusqlite::types::ValueRef::Text(text) => {
                    pattern.is_match(&String::from_utf8_lossy(text))
                }
                rusqlite::types::ValueRef::Null => false,
                other => pattern.is_match(&format!("{other:?}")),
            })
        })?;
        // `folder = "…"` in rules: the folder a track's file (or CUE sheet) is in.
        db.create_scalar_function("needle_folder", 1, flags, |ctx| {
            Ok(crate::browse::folder_of(&ctx.get::<String>(0).unwrap_or_default()).to_string())
        })?;
        db.create_scalar_function("needle_sort_name", 1, flags, |c| {
            Ok(crate::browse::sort_name(&c.get::<String>(0)?))
        })?;
        db.create_scalar_function("needle_lower", 1, flags, |c| {
            Ok(c.get::<String>(0)?.to_lowercase())
        })?;
        db.create_scalar_function("needle_album_key", 2, flags, |c| {
            Ok(serde_json::to_string(&[c.get::<String>(0)?, c.get::<String>(1)?]).unwrap())
        })?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-4096;",
        )?;
        self.checkout(db)
    }
    /// Forgets the songs on this computer whose file is gone (marked missing) or is one of
    /// `broken` (files that can no longer be read). Songs from servers stay. Their playlists
    /// and listening history keep their places. Returns how many were forgotten.
    pub fn forget_missing(&self, broken: &[String]) -> Result<usize> {
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        let local = format!("{}%", crate::sources::SCHEME);
        let mut forgotten = 0;
        for path in broken {
            forgotten += tx.execute(
                "DELETE FROM tracks WHERE path=?1 AND path NOT LIKE ?2",
                rusqlite::params![path, local],
            )?;
        }
        forgotten += tx.execute(
            "DELETE FROM tracks WHERE missing=1 AND path NOT LIKE ?1",
            [&local],
        )?;
        tx.execute(
            "DELETE FROM features WHERE track_id NOT IN (SELECT id FROM tracks)",
            [],
        )?;
        tx.commit()?;
        if forgotten > 0 {
            crate::logfile::info(format!("Forgot {forgotten} songs whose file is gone"));
        }
        Ok(forgotten)
    }

    pub fn upsert_on(db: &Connection, track: &Track) -> Result<()> {
        let mut stmt = db.prepare_cached("INSERT INTO tracks(id,path,title,artist,album,album_artist,genre,year,track_number,disc,duration,sample_rate,bit_depth,format,bpm,rating,added_at,last_played,play_count,missing,content_hash,data)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)
            ON CONFLICT(id) DO UPDATE SET path=excluded.path,title=excluded.title,artist=excluded.artist,
            album=excluded.album,album_artist=excluded.album_artist,genre=excluded.genre,year=excluded.year,
            track_number=excluded.track_number,disc=excluded.disc,duration=excluded.duration,sample_rate=excluded.sample_rate,
            bit_depth=excluded.bit_depth,format=excluded.format,bpm=excluded.bpm,missing=excluded.missing,
            content_hash=excluded.content_hash,data=excluded.data")?;
        stmt.execute(params![
            track.id,
            track.path,
            track.title,
            track.artist,
            track.album,
            track.album_artist,
            track.genre,
            track.year,
            track.track_number,
            track.disc,
            track.duration,
            track.sample_rate,
            track.bit_depth,
            track.format,
            track.bpm,
            track.rating,
            track.added_at,
            track.last_played,
            track.play_count,
            track.missing,
            track.content_hash,
            serde_json::to_string(track)?
        ])?;
        Ok(())
    }
    pub fn upsert(&self, track: &Track) -> Result<()> {
        Self::upsert_on(&*self.connection()?, track)
    }
    pub(crate) fn row_track(row: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
        let data = row.get_ref(0)?.as_str()?;
        let mut track: Track = serde_json::from_str(data).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?;
        track.rating = row.get(1)?;
        track.play_count = row.get(2)?;
        track.last_played = row.get(3)?;
        track.missing = row.get(4)?;
        Ok(track)
    }
    pub fn search(&self, expression: &str) -> Result<Vec<Track>> {
        let query = query::compile(expression, chrono::Utc::now().timestamp())?;
        let db = self.connection()?;
        let sql = format!(
            "SELECT t.data,t.rating,t.play_count,t.last_played,t.missing FROM {} WHERE ({}) ORDER BY {} LIMIT {}",
            query.from(),
            query.filter(),
            query.order,
            query.limit
        );
        let mut statement = db.prepare_cached(&sql)?;
        let rows = statement.query_map(
            rusqlite::params_from_iter(query.parameters),
            Self::row_track,
        )?;
        let tracks: Vec<Track> = rows.collect::<std::result::Result<_, _>>()?;
        Ok(match query.spread {
            Some(field) => query::spread(tracks, field),
            None => tracks,
        })
    }
    /// IDs of tracks matching `expression` (without deserializing track JSON).
    pub fn search_ids(&self, expression: &str) -> Result<Vec<String>> {
        let query = query::compile(expression, chrono::Utc::now().timestamp())?;
        if let Some(field) = query.spread {
            return self.spread_ids(&query, field, false);
        }
        let db = self.connection()?;
        let sql = format!(
            "SELECT t.id FROM {} WHERE ({}) ORDER BY {} LIMIT {}",
            query.from(),
            query.filter(),
            query.order,
            query.limit
        );
        let mut statement = db.prepare_cached(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(query.parameters), |r| {
            r.get::<_, String>(0)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn search_page(
        &self,
        expression: &str,
        offset: usize,
        page_size: usize,
    ) -> Result<SearchPage> {
        let query = query::compile(expression, chrono::Utc::now().timestamp())?;
        let db = self.connection()?;
        let count: i64 = if query.per.is_none()
            && query.parameters.is_empty()
            && query.sql == "1"
            && query.limit >= 500_000
        {
            db.prepare_cached("SELECT count(*) FROM tracks")?
                .query_row([], |r| r.get(0))?
        } else {
            let count_sql = format!(
                "SELECT count(*) FROM (SELECT 1 FROM {} WHERE ({}) LIMIT {})",
                query.from(),
                query.filter(),
                query.limit
            );
            db.prepare_cached(&count_sql)?
                .query_row(rusqlite::params_from_iter(query.parameters.iter()), |r| {
                    r.get(0)
                })?
        };
        let total = (count as usize).min(query.limit);
        let size = page_size.min(total.saturating_sub(offset));
        if size == 0 {
            return Ok(SearchPage {
                tracks: Vec::new(),
                total,
            });
        }
        let ordered_index = if query.per.is_none()
            && total == query.limit
            && query.limit <= 1000
            && query.order
                == "t.artist COLLATE NOCASE, t.album COLLATE NOCASE, t.disc, t.track_number, t.id"
        {
            " INDEXED BY tracks_search_order"
        } else {
            ""
        };
        let sql = format!(
            "SELECT t.data,t.rating,t.play_count,t.last_played,t.missing FROM {}{ordered_index} WHERE ({}) ORDER BY {} LIMIT {} OFFSET {}",
            query.from(),
            query.filter(),
            query.order,
            size,
            offset
        );
        let mut stmt = db.prepare_cached(&sql)?;
        let tracks: Vec<Track> = stmt
            .query_map(
                rusqlite::params_from_iter(query.parameters.iter()),
                Self::row_track,
            )?
            .collect::<std::result::Result<_, _>>()?;
        let tracks = match query.spread {
            Some(field) => query::spread(tracks, field),
            None => tracks,
        };
        Ok(SearchPage { tracks, total })
    }
    /// Page playable results without hydrating the rest of the library. The rule's
    /// own global/per-group limits are applied before hiding missing entries.
    pub fn available_page(
        &self,
        expression: &str,
        offset: usize,
        size: usize,
    ) -> Result<Vec<Track>> {
        let q = query::compile(expression, chrono::Utc::now().timestamp())?;
        if q.spread.is_some() {
            // Global spreading depends on the whole selected set.
            return Ok(self
                .search(expression)?
                .into_iter()
                .filter(|t| !t.missing)
                .skip(offset)
                .take(size)
                .collect());
        }
        let db = self.connection()?;
        let limit = size.min(500_000);
        let offset = offset.min(i64::MAX as usize);
        let sql = if fits_rule(&db, &q)? {
            format!(
                "SELECT t.data,t.rating,t.play_count,t.last_played,t.missing FROM {} WHERE ({}) AND t.missing=0 ORDER BY {} LIMIT {} OFFSET {}",
                q.from(),
                q.filter(),
                q.order,
                limit,
                offset,
            )
        } else {
            format!(
                "SELECT data,rating,play_count,last_played,missing FROM (SELECT t.* FROM {} WHERE ({}) ORDER BY {} LIMIT {}) WHERE missing=0 LIMIT {} OFFSET {}",
                q.from(),
                q.filter(),
                q.order,
                q.limit,
                limit,
                offset,
            )
        };
        let mut statement = db.prepare_cached(&sql)?;
        Ok(statement
            .query_map(rusqlite::params_from_iter(q.parameters), Self::row_track)?
            .collect::<rusqlite::Result<_>>()?)
    }
    fn spread_ids(
        &self,
        q: &query::Query,
        field: &str,
        playable_only: bool,
    ) -> Result<Vec<String>> {
        let db = self.connection()?;
        let mut stmt = db.prepare_cached(&format!(
            "SELECT t.missing,t.id{} FROM {} WHERE ({}) ORDER BY {} LIMIT {}",
            spread_columns(Some(field)),
            q.from(),
            q.filter(),
            q.order,
            q.limit
        ))?;
        let mut rows = stmt.query(rusqlite::params_from_iter(&q.parameters))?;
        let mut grouped = Vec::new();
        while let Some(row) = rows.next()? {
            let id = if playable_only && row.get::<_, bool>(0)? {
                None
            } else {
                Some(row.get::<_, String>(1)?)
            };
            grouped.push((spread_row_key(row, field)?, id));
        }
        Ok(query::spread_by_key(grouped.into_iter())
            .flatten()
            .collect())
    }

    /// Playable track IDs matching `expression` in rule order, without hydrating full track JSON.
    pub fn available_ids(&self, expression: &str) -> Result<Vec<String>> {
        let q = query::compile(expression, chrono::Utc::now().timestamp())?;
        if let Some(field) = q.spread {
            return self.spread_ids(&q, field, true);
        }
        let db = self.connection()?;
        let sql = if fits_rule(&db, &q)? {
            format!(
                "SELECT t.id FROM {} WHERE ({}) AND t.missing=0 ORDER BY {} LIMIT {}",
                q.from(),
                q.filter(),
                q.order,
                q.limit,
            )
        } else {
            format!(
                "SELECT id FROM (SELECT t.id, t.missing FROM {} WHERE ({}) ORDER BY {} LIMIT {}) WHERE missing=0",
                q.from(),
                q.filter(),
                q.order,
                q.limit,
            )
        };
        let mut statement = db.prepare_cached(&sql)?;
        Ok(statement
            .query_map(rusqlite::params_from_iter(q.parameters), |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn available_count(&self, expression: &str) -> Result<usize> {
        let q = query::compile(expression, chrono::Utc::now().timestamp())?;
        let db = self.connection()?;
        Self::available_count_on(&db, &q, fits_rule(&db, &q)?)
    }

    fn available_count_on(db: &Connection, q: &query::Query, fits: bool) -> Result<usize> {
        let sql = if fits {
            format!(
                "SELECT count(*) FROM {} WHERE ({}) AND t.missing=0",
                q.from(),
                q.filter(),
            )
        } else {
            format!(
                "SELECT count(*) FROM (SELECT t.missing FROM {} WHERE ({}) ORDER BY {} LIMIT {}) WHERE missing=0",
                q.from(),
                q.filter(),
                q.order,
                q.limit,
            )
        };
        let count: i64 = db
            .prepare_cached(&sql)?
            .query_row(rusqlite::params_from_iter(&q.parameters), |r| r.get(0))?;
        Ok(count as usize)
    }

    /// Lightweight summary of a playlist for lists: `(playable_count, first_artwork, mosaic)`
    /// without deserializing full `Track` JSON records.
    pub fn playlist_summary(
        &self,
        playlist: &Playlist,
    ) -> Result<(usize, Option<String>, Vec<String>)> {
        let db = self.connection()?;
        Self::playlist_summary_on(&db, playlist)
    }

    pub(crate) fn playlist_summary_on(
        db: &Connection,
        playlist: &Playlist,
    ) -> Result<(usize, Option<String>, Vec<String>)> {
        let need_art = playlist.cover.is_none();
        if let Some(expr) = &playlist.query {
            let q = query::compile(expr, chrono::Utc::now().timestamp())?;
            if !need_art || (q.spread.is_none() && q.order != "random()") {
                let fits = fits_rule(db, &q)?;
                let count = Self::available_count_on(db, &q, fits)?;
                let mut mosaic = Vec::new();
                if need_art && count > 0 {
                    let art_sql = if fits {
                        format!(
                            "SELECT json_extract(t.data,'$.artwork') FROM {} WHERE ({}) AND t.missing=0 ORDER BY {} LIMIT {}",
                            q.from(),
                            q.filter(),
                            q.order,
                            q.limit
                        )
                    } else {
                        format!(
                            "SELECT json_extract(data,'$.artwork') FROM (SELECT t.data, t.missing FROM {} WHERE ({}) ORDER BY {} LIMIT {}) WHERE missing=0",
                            q.from(),
                            q.filter(),
                            q.order,
                            q.limit
                        )
                    };
                    let mut stmt = db.prepare_cached(&art_sql)?;
                    let mut rows = stmt.query(rusqlite::params_from_iter(q.parameters.iter()))?;
                    while let Some(row) = rows.next()? {
                        if let Some(art) = row.get::<_, Option<String>>(0)?
                            && !mosaic.contains(&art)
                        {
                            mosaic.push(art);
                            if mosaic.len() == 4 {
                                break;
                            }
                        }
                    }
                }
                let first = mosaic.first().cloned();
                return Ok((count, first, mosaic));
            }
            // Count and artwork must come from the same random draw. Missing songs take
            // their place in the spread just as they do before filtering a full playlist.
            let extra = spread_columns(q.spread);
            let sql = format!(
                "SELECT t.missing,json_extract(t.data,'$.artwork'){extra} FROM {} WHERE ({}) ORDER BY {} LIMIT {}",
                q.from(),
                q.filter(),
                q.order,
                q.limit
            );
            let mut stmt = db.prepare_cached(&sql)?;
            let mut rows = stmt.query(rusqlite::params_from_iter(&q.parameters))?;
            let mut count = 0;
            let mut mosaic = Vec::new();
            let mut grouped = Vec::new();
            while let Some(row) = rows.next()? {
                let missing: bool = row.get(0)?;
                count += usize::from(!missing);
                let art = if missing {
                    None
                } else {
                    row.get::<_, Option<String>>(1)?
                };
                if let Some(field) = q.spread {
                    grouped.push((spread_row_key(row, field)?, art));
                } else if mosaic.len() < 4
                    && let Some(art) = art
                    && !mosaic.contains(&art)
                {
                    mosaic.push(art);
                }
            }
            for art in query::spread_by_key(grouped.into_iter()).flatten() {
                if !mosaic.contains(&art) {
                    mosaic.push(art);
                    if mosaic.len() == 4 {
                        break;
                    }
                }
            }
            let first = mosaic.first().cloned();
            return Ok((count, first, mosaic));
        }

        if playlist.track_ids.is_empty() {
            return Ok((0, None, Vec::new()));
        }
        let ids_json = serde_json::to_string(&playlist.track_ids)?;
        let mut stmt = db.prepare_cached(
            "SELECT t.id, t.missing, json_extract(t.data,'$.artwork')
             FROM tracks t WHERE t.id IN (SELECT DISTINCT value FROM json_each(?1))",
        )?;
        let mut found: HashMap<String, (bool, Option<String>)> =
            HashMap::with_capacity(playlist.track_ids.len());
        let mut rows = stmt.query([&ids_json])?;
        while let Some(row) = rows.next()? {
            found.insert(row.get(0)?, (row.get(1)?, row.get(2)?));
        }
        let mut missing_ids: Vec<&str> = Vec::new();
        for id in &playlist.track_ids {
            if !found.contains_key(id) {
                missing_ids.push(id.as_str());
            }
        }
        let mut videos: HashMap<String, Option<String>> = HashMap::new();
        if !missing_ids.is_empty() {
            let vjson = serde_json::to_string(&missing_ids)?;
            let mut vstmt = db.prepare_cached(
                "SELECT id, json_extract(data,'$.artwork') FROM playlist_videos
                 WHERE id IN (SELECT DISTINCT value FROM json_each(?1))",
            )?;
            let mut vrows = vstmt.query([&vjson])?;
            while let Some(row) = vrows.next()? {
                videos.insert(row.get(0)?, row.get(1)?);
            }
        }
        let mut count = 0usize;
        let mut mosaic = Vec::new();
        for id in &playlist.track_ids {
            let art = if let Some((missing, art)) = found.get(id) {
                if *missing {
                    continue;
                }
                count += 1;
                art.as_ref()
            } else if let Some(art) = videos.get(id) {
                count += 1;
                art.as_ref()
            } else {
                continue;
            };
            if need_art
                && mosaic.len() < 4
                && let Some(art) = art
                && !mosaic.contains(art)
            {
                mosaic.push(art.clone());
            }
        }
        let first = mosaic.first().cloned();
        Ok((count, first, mosaic))
    }

    pub fn playlist_available_page(
        &self,
        playlist: &Playlist,
        offset: usize,
        size: usize,
    ) -> Result<Vec<Track>> {
        if let Some(q) = &playlist.query {
            return self.available_page(q, offset, size);
        }
        let db = self.connection()?;
        let mut statement = db.prepare("SELECT t.data,t.rating,t.play_count,t.last_played,t.missing FROM json_each(?1) e JOIN tracks t ON t.id=e.value WHERE t.missing=0 ORDER BY e.key LIMIT ?2 OFFSET ?3")?;
        Ok(statement
            .query_map(
                params![
                    serde_json::to_string(&playlist.track_ids)?,
                    size.min(500_000) as i64,
                    offset.min(i64::MAX as usize) as i64
                ],
                Self::row_track,
            )?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn playlists_page(&self, offset: usize, size: usize) -> Result<Vec<Playlist>> {
        let db = self.connection()?;
        let mut statement =
            db.prepare("SELECT data FROM playlists ORDER BY name COLLATE NOCASE LIMIT ? OFFSET ?")?;
        let json = statement
            .query_map(
                params![
                    size.min(500_000) as i64,
                    offset.min(i64::MAX as usize) as i64
                ],
                |r| r.get::<_, String>(0),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        json.into_iter()
            .map(|s| serde_json::from_str(&s).map_err(Into::into))
            .collect()
    }
    pub fn playlist_by_id(&self, id: &str) -> Result<Option<Playlist>> {
        Self::playlist_on(&*self.connection()?, id)
    }
    pub(crate) fn playlist_on(db: &Connection, id: &str) -> Result<Option<Playlist>> {
        let json: Option<String> = db
            .prepare_cached("SELECT data FROM playlists WHERE id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        Ok(json.map(|s| serde_json::from_str(&s)).transpose()?)
    }
    pub fn track(&self, id: &str) -> Result<Option<Track>> {
        Ok(self
            .connection()?
            .prepare_cached(
                "SELECT data,rating,play_count,last_played,missing FROM tracks WHERE id=?",
            )?
            .query_row([id], Self::row_track)
            .optional()?)
    }
    pub fn track_by_path(&self, path: &str) -> Result<Option<Track>> {
        Self::track_by_path_on(&*self.connection()?, path)
    }
    pub fn track_by_path_on(db: &Connection, path: &str) -> Result<Option<Track>> {
        Ok(db
            .prepare_cached(
                "SELECT data,rating,play_count,last_played,missing FROM tracks WHERE path=?",
            )?
            .query_row([path], Self::row_track)
            .optional()?)
    }
    pub fn moved_track(&self, hash: &str) -> Result<Option<Track>> {
        Self::moved_track_on(&*self.connection()?, hash)
    }
    pub fn moved_track_on(db: &Connection, hash: &str) -> Result<Option<Track>> {
        let mut stmt = db.prepare_cached(
            "SELECT data,rating,play_count,last_played,missing FROM tracks WHERE content_hash=?",
        )?;
        for track in stmt.query_map([hash], Self::row_track)? {
            let track = track?;
            if std::fs::metadata(track.file_path())
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                return Ok(Some(track));
            }
        }
        Ok(None)
    }
    pub fn count(&self) -> Result<usize> {
        Ok(self
            .connection()?
            .prepare_cached("SELECT count(*) FROM tracks")?
            .query_row([], |r| r.get::<_, i64>(0))? as usize)
    }
    pub fn rate(&self, id: &str, rating: i64) -> Result<()> {
        if !(0..=5).contains(&rating) {
            bail!("Rating must be between 0 and 5")
        }
        self.connection()?
            .execute("UPDATE tracks SET rating=? WHERE id=?", params![rating, id])?;
        Ok(())
    }
    /// Many songs in one save: a save of its own for each is what made a large selection slow.
    pub fn rate_many(&self, ids: &[String], rating: i64) -> Result<()> {
        if !(0..=5).contains(&rating) {
            bail!("Rating must be between 0 and 5")
        }
        let mut connection = self.connection()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        {
            let mut update = transaction
                .prepare_cached("UPDATE tracks SET rating=?1 WHERE id=?2 AND rating<>?1")?;
            for id in ids {
                update.execute(params![rating, id])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }
    /// One cover for the songs that share it, in one save that writes nothing else of them.
    pub(crate) fn set_artwork(&self, ids: &[&str], artwork: &str) -> Result<usize> {
        let mut connection = self.connection()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut changed = 0;
        for id in ids {
            changed += transaction
                .prepare_cached("UPDATE tracks SET data=json_set(data,'$.artwork',?1) WHERE id=?2")?
                .execute([artwork, id])?;
        }
        transaction.commit()?;
        Ok(changed)
    }
    /// Which of these ids are songs of the library.
    pub fn known_ids(&self, ids: &[String]) -> Result<HashSet<String>> {
        let connection = self.connection()?;
        let mut statement = connection.prepare_cached("SELECT 1 FROM tracks WHERE id=?")?;
        let mut known = HashSet::with_capacity(ids.len());
        for id in ids {
            if statement.exists([id])? {
                known.insert(id.clone());
            }
        }
        Ok(known)
    }
    pub fn roots(&self) -> Result<Vec<String>> {
        let db = self.connection()?;
        let mut statement = db.prepare("SELECT path FROM roots ORDER BY path")?;
        Ok(statement
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }
    /// Stop reading a music folder: it leaves the list of folders (however it was written
    /// there), and its songs leave the library, in one transaction. Their playlists keep their
    /// places, as for songs whose file is gone. Returns how many songs left. An app with a scan
    /// running keeps that scan from bringing them back itself.
    pub fn remove_root(&self, path: &str) -> Result<usize> {
        let real = canonical_root(path);
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let roots: Vec<String> = tx
            .prepare("SELECT path FROM roots")?
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let bare = |p: &str| p.trim_end_matches(['/', '\\']).to_string();
        let (typed, real_bare) = (bare(path), bare(&real));
        for root in roots {
            let this = bare(&root);
            if this == typed || this == real_bare || bare(&canonical_root(&root)) == real_bare {
                tx.execute("DELETE FROM roots WHERE path=?", [&root])?;
            }
        }
        // The songs are kept by the folder's real path; the folder as typed too, to be sure.
        // Either separator: Windows writes `\`.
        let mut removed = 0;
        let mut folders = vec![real.as_str(), path];
        folders.dedup();
        for folder in folders {
            for separator in ['/', '\\'] {
                let (first, after) = paths_inside(folder, separator);
                removed += tx.execute(
                    "DELETE FROM tracks WHERE path>=?1 AND path<?2",
                    [first, after],
                )?;
            }
        }
        tx.execute(
            "DELETE FROM features WHERE track_id NOT IN (SELECT id FROM tracks)",
            [],
        )?;
        tx.commit()?;
        Ok(removed)
    }
    pub fn add_root(&self, path: &str) -> Result<()> {
        // By its real path, as the scan stores its songs: else one folder could be two.
        let path = canonical_root(path);
        let db = self.connection()?;
        db.execute("INSERT INTO roots VALUES (?,?) ON CONFLICT(path) DO UPDATE SET last_scan=excluded.last_scan", params![path,chrono::Utc::now().timestamp()])?;
        // The same folder kept earlier under another name (an iPhone's /var for /private/var).
        let mut statement = db.prepare("SELECT path FROM roots WHERE path != ?")?;
        let others: Vec<String> = statement
            .query_map([&path], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for other in others {
            if canonical_root(&other) == path {
                db.execute("DELETE FROM roots WHERE path=?", [&other])?;
            }
        }
        Ok(())
    }
    pub fn settings(&self) -> Result<Settings> {
        Ok(self.get_json("settings")?.unwrap_or_default())
    }
    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        self.set_json("settings", settings)
    }
    /// Serialize field changes with other writers, preserving unrelated preferences.
    pub fn update_settings(&self, update: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let value: Option<String> = tx
            .query_row("SELECT value FROM settings WHERE key='settings'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let mut settings = value
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default();
        update(&mut settings);
        tx.execute(
            "INSERT INTO settings VALUES ('settings',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [serde_json::to_string(&settings)?],
        )?;
        tx.commit()?;
        Ok(settings)
    }
    pub fn get_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        Self::get_json_on(&*self.connection()?, key)
    }
    pub(crate) fn get_json_on<T: serde::de::DeserializeOwned>(
        db: &Connection,
        key: &str,
    ) -> Result<Option<T>> {
        let value: Option<String> = db
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .optional()?;
        value
            .map(|s| serde_json::from_str(&s).context("Invalid saved setting"))
            .transpose()
    }
    /// Forget what is kept under `key`.
    pub fn delete_json(&self, key: &str) -> Result<()> {
        self.connection()?
            .execute("DELETE FROM settings WHERE key=?", [key])?;
        Ok(())
    }
    pub fn set_json<T: serde::Serialize>(&self, key: &str, value: &T) -> Result<()> {
        Self::set_json_on(&*self.connection()?, key, value)
    }
    pub(crate) fn set_json_on<T: serde::Serialize>(
        db: &Connection,
        key: &str,
        value: &T,
    ) -> Result<()> {
        db.execute(
            "INSERT INTO settings VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        Self::playlists_on(&*self.connection()?)
    }
    pub(crate) fn playlists_on(db: &Connection) -> Result<Vec<Playlist>> {
        let mut stmt = db.prepare("SELECT data FROM playlists ORDER BY name COLLATE NOCASE")?;
        let json: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        json.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
    }
    pub fn save_playlist(&self, playlist: &Playlist) -> Result<()> {
        self.save_playlist_as(playlist).map(|_| ())
    }
    /// [`Self::save_playlist_saved`], giving only the id it was saved under.
    pub fn save_playlist_as(&self, playlist: &Playlist) -> Result<String> {
        self.save_playlist_saved(playlist).map(|saved| saved.id)
    }
    /// Save a playlist, and say where it went (see [`Saved`]). A server playlist's editor
    /// saving after the playlist left Needle (signed out, or deleted) saves it as the person's
    /// own, under an id of its own, so the server's copy coming back never writes over it.
    pub fn save_playlist_saved(&self, playlist: &Playlist) -> Result<Saved> {
        if playlist.name.trim().is_empty() {
            bail!("Give the playlist a name")
        }
        if let Some(q) = &playlist.query {
            query::compile(q, chrono::Utc::now().timestamp())?;
        }
        // The server part is the database's, never the app's: an app saves a playlist without
        // it, or with one read before a sync moved it on. A server playlist stays one, and
        // changes to it go to the server (see `server_playlists`).
        let write = crate::server_playlists::writing();
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let stored = Self::playlist_on(&tx, &playlist.id)?;
        let link = stored.as_ref().and_then(|p| p.server.clone());
        let mut playlist = std::borrow::Cow::Borrowed(playlist);
        let mut copy = None;
        let mut why = None;
        match (&playlist.server, &stored) {
            // Read before a sync moved it on: what the sync changed meanwhile is not undone.
            (Some(seen), Some(stored)) if link.as_ref().is_some_and(|l| !l.same_state(seen)) => {
                let (merged, clash) = crate::server_playlists::merge_save(&playlist, seen, stored);
                if clash.is_some() {
                    why = Some(format!("“{}” changed on the server meanwhile", stored.name));
                }
                *playlist.to_mut() = merged;
                copy = clash;
            }
            // Gone from Needle meanwhile: the person's own now, under a new id.
            (seen, None) if seen.is_some() || playlist.id.starts_with("srv-") => {
                let own = playlist.to_mut();
                own.id = uuid::Uuid::new_v4().to_string();
                own.server = None;
                why = Some(format!(
                    "“{}” is no longer on the server; it is saved as your own playlist",
                    own.name
                ));
            }
            _ => {
                if playlist.server != link {
                    playlist.to_mut().server = link;
                }
            }
        }
        // One whose server takes only new songs at its end refuses anything else, plainly.
        if let Some(stored) = &stored
            && let Some(line) = crate::server_playlists::refuse_append_only(
                &tx,
                stored,
                &playlist.name,
                &playlist.track_ids,
            )?
        {
            bail!(line)
        }
        // One the server lets this person only read keeps the server's name and songs; the
        // person's version is saved as their own.
        if let Some(stored) = &stored
            && let Some((mine, kept)) = crate::server_playlists::keep_read_only(stored, &playlist)
        {
            copy = copy.or(Some(mine));
            *playlist.to_mut() = kept;
            why = Some(format!("“{}” is read-only on the server", stored.name));
        }
        if playlist.server.is_some() && playlist.query.is_some() {
            bail!("A playlist on your music server holds songs you pick; it cannot follow rules")
        }
        if let Some(copy) = &copy {
            Self::store_playlist_on(&tx, copy)?;
        }
        Self::store_playlist_on(&tx, &playlist)?;
        tx.commit()?;
        drop(write);
        if playlist.edited_here()
            && let Some(plugin) = playlist.server_plugin()
        {
            crate::server_playlists::edited(plugin);
        }
        Ok(Saved::new(playlist.id.clone(), copy, why))
    }
    /// [`Self::save_playlist_changes_saved`], giving only the id it was saved under.
    pub fn save_playlist_changes(&self, before: &Playlist, after: &Playlist) -> Result<String> {
        self.save_playlist_changes_saved(before, after)
            .map(|saved| saved.id)
    }
    /// Save what an editor changed: `before` is the playlist as the editor opened it, `after`
    /// as it saves it. Only the fields that differ are taken onto the playlist as it is now,
    /// so what changed meanwhile (a sync brought songs, took out songs not on the server, or
    /// changed the words) is not undone. When the songs of a server playlist changed both in
    /// the editor and meanwhile, the stored songs stay and the editor's version is kept as a
    /// copy. Says where it went (see [`Self::save_playlist_saved`]).
    pub fn save_playlist_changes_saved(
        &self,
        before: &Playlist,
        after: &Playlist,
    ) -> Result<Saved> {
        let write = crate::server_playlists::writing();
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let Some(stored) = Self::playlist_on(&tx, &after.id)? else {
            drop(tx);
            drop(write);
            return self.save_playlist_saved(after);
        };
        let mut merged = stored.clone();
        if after.name != before.name {
            merged.name = after.name.clone();
        }
        if after.description != before.description {
            merged.description = after.description.clone();
        }
        if after.cover != before.cover {
            merged.cover = after.cover.clone();
        }
        if after.query != before.query || after.rules != before.rules {
            merged.query = after.query.clone();
            merged.rules = after.rules.clone();
        }
        let mut copy = None;
        let mut why = None;
        if after.track_ids != before.track_ids {
            if stored.server.is_some() && stored.track_ids != before.track_ids {
                copy = Some(crate::server_playlists::copy_of(after));
                why = Some(format!("“{}” changed on the server meanwhile", stored.name));
            } else {
                merged.track_ids = after.track_ids.clone();
            }
        }
        if merged.query.is_some() {
            merged.track_ids.clear();
        }
        merged.updated_at = after.updated_at;
        if let Some(q) = &merged.query {
            query::compile(q, chrono::Utc::now().timestamp())?;
        }
        if let Some(line) = crate::server_playlists::refuse_append_only(
            &tx,
            &stored,
            &merged.name,
            &merged.track_ids,
        )? {
            bail!(line)
        }
        if let Some((mine, kept)) = crate::server_playlists::keep_read_only(&stored, &merged) {
            copy = copy.or(Some(mine));
            merged = kept;
            why = Some(format!("“{}” is read-only on the server", stored.name));
        }
        if merged.server.is_some() && merged.query.is_some() {
            bail!("A playlist on your music server holds songs you pick; it cannot follow rules")
        }
        if let Some(copy) = &copy {
            Self::store_playlist_on(&tx, copy)?;
        }
        Self::store_playlist_on(&tx, &merged)?;
        tx.commit()?;
        drop(write);
        if merged.edited_here()
            && let Some(plugin) = merged.server_plugin()
        {
            crate::server_playlists::edited(plugin);
        }
        Ok(Saved::new(merged.id, copy, why))
    }
    #[cfg(test)]
    pub(crate) fn store_playlist(&self, playlist: &Playlist) -> Result<()> {
        Self::store_playlist_on(&*self.connection()?, playlist)
    }
    /// Save a playlist as it is (the server playlists' sync).
    pub(crate) fn store_playlist_on(db: &Connection, playlist: &Playlist) -> Result<()> {
        db.execute("INSERT INTO playlists VALUES (?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name,data=excluded.data", params![playlist.id,playlist.name,serde_json::to_string(playlist)?])?;
        Ok(())
    }
    /// Delete a playlist. A server playlist is deleted on the server too, at the next sync
    /// (see `server_playlists`); one the server lets this person only read cannot be deleted.
    pub fn delete_playlist(&self, id: &str) -> Result<()> {
        let write = crate::server_playlists::writing();
        let mut db = self.connection()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(playlist) = Self::playlist_on(&tx, id)?
            && let Some(link) = playlist.server
        {
            if link.read_only {
                bail!(
                    "“{}” is read-only on your music server, so it cannot be deleted",
                    playlist.name
                )
            }
            if link.songs_waiting {
                bail!(crate::server_playlists::still_loading(&playlist.name))
            }
            if link.rights.is_some_and(|r| !r.delete) {
                bail!(crate::server_playlists::rights_refusal(
                    &link.plugin,
                    &playlist.name,
                    crate::catalogue::Change::DeletePlaylist
                ))
            }
            if link.append_only && link.rights.is_none() {
                bail!(crate::server_playlists::refusal(
                    &link.plugin,
                    crate::catalogue::Change::DeletePlaylist
                ))
            }
            crate::server_playlists::remember_deleted(&tx, &link)?;
            Self::drop_playlist_on(&tx, id)?;
            tx.commit()?;
            drop(write);
            crate::server_playlists::edited(&link.plugin);
            return Ok(());
        }
        Self::drop_playlist_on(&tx, id)?;
        Ok(tx.commit()?)
    }
    /// Delete a playlist from Needle only.
    pub(crate) fn drop_playlist_on(db: &Connection, id: &str) -> Result<()> {
        db.execute("DELETE FROM playlists WHERE id=?", [id])?;
        Ok(())
    }
    pub fn playlist_tracks(&self, playlist: &Playlist) -> Result<Vec<Track>> {
        if let Some(q) = &playlist.query {
            self.search(q)
        } else {
            self.tracks_by_ids(&playlist.track_ids)
        }
    }
    /// The library rows with these ids, in order; a playlist's music video (see
    /// [`Library::keep_playlist_video`]) is there too. Ids of neither are left out.
    pub fn tracks_by_ids(&self, ids: &[String]) -> Result<Vec<Track>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let db = self.connection()?;
        if ids.len() <= 4 {
            let mut statement = db.prepare_cached(
                "SELECT data,rating,play_count,last_played,missing FROM tracks WHERE id=?",
            )?;
            let mut video = db.prepare_cached("SELECT data FROM playlist_videos WHERE id=?")?;
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                if let Some(track) = statement.query_row([id], Self::row_track).optional()? {
                    out.push(track);
                } else if let Some(data) = video
                    .query_row([id], |r| r.get::<_, String>(0))
                    .optional()?
                    && let Ok(track) = serde_json::from_str::<Track>(&data)
                {
                    out.push(track);
                }
            }
            return Ok(out);
        }
        let ids_json = serde_json::to_string(ids)?;
        let mut by_id: HashMap<String, Track> = HashMap::with_capacity(ids.len());
        {
            let mut stmt = db.prepare_cached(
                "SELECT data,rating,play_count,last_played,missing FROM tracks
                 WHERE id IN (SELECT DISTINCT value FROM json_each(?1))",
            )?;
            for row in stmt.query_map([&ids_json], Self::row_track)? {
                let track = row?;
                by_id.insert(track.id.clone(), track);
            }
        }
        let missing: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| !by_id.contains_key(*id))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if !missing.is_empty() {
            let vjson = serde_json::to_string(&missing)?;
            let mut vstmt = db.prepare_cached(
                "SELECT data FROM playlist_videos
                 WHERE id IN (SELECT DISTINCT value FROM json_each(?1))",
            )?;
            let mut rows = vstmt.query([&vjson])?;
            while let Some(row) = rows.next()? {
                if let Ok(track) = serde_json::from_str::<Track>(row.get_ref(0)?.as_str()?) {
                    by_id.insert(track.id.clone(), track);
                }
            }
        }
        let mut out = Vec::with_capacity(ids.len());
        // If each id appears once, move tracks out of the map without cloning.
        let unique_count = ids.iter().collect::<HashSet<_>>().len();
        if unique_count == ids.len() {
            for id in ids {
                if let Some(track) = by_id.remove(id) {
                    out.push(track);
                }
            }
        } else {
            for id in ids {
                if let Some(track) = by_id.get(id) {
                    out.push(track.clone());
                }
            }
        }
        Ok(out)
    }

    /// Keep a music video for playlists: a playlist can hold it (a service's playlist holds
    /// songs and videos), and it plays as a video item. Never a library row: Songs, Albums and
    /// Artists do not show it.
    pub fn keep_playlist_video(&self, track: &Track) -> Result<()> {
        Self::keep_playlist_video_on(&*self.connection()?, track)
    }
    pub(crate) fn keep_playlist_video_on(db: &Connection, track: &Track) -> Result<()> {
        if !crate::video::is_video(track) {
            bail!("Only a music video is kept for playlists");
        }
        let mut track = track.clone();
        track.rating = 0;
        track.play_count = 0;
        db.execute(
            "INSERT INTO playlist_videos VALUES (?,?,?) ON CONFLICT(id)
             DO UPDATE SET path=excluded.path, data=excluded.data",
            params![track.id, track.path, serde_json::to_string(&track)?],
        )?;
        Ok(())
    }

    /// The path of a library row or of a playlist's music video.
    pub(crate) fn path_on(db: &Connection, id: &str) -> Result<Option<String>> {
        let row: Option<String> = db
            .prepare_cached("SELECT path FROM tracks WHERE id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        if row.is_some() {
            return Ok(row);
        }
        Ok(db
            .prepare_cached("SELECT path FROM playlist_videos WHERE id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?)
    }
    pub fn record_listen(&self, listen: &Listen) -> Result<()> {
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        let changed = tx.execute(
            "INSERT OR IGNORE INTO listens VALUES (?,?,?,?,?)",
            params![
                listen.id,
                listen.track_id,
                listen.started_at,
                listen.qualified,
                serde_json::to_string(listen)?
            ],
        )?;
        if changed > 0 && listen.qualified {
            tx.execute("UPDATE tracks SET play_count=play_count+1,last_played=max(coalesce(last_played,0),?) WHERE id=?", params![listen.started_at,listen.track_id])?;
            let settings = self.settings()?;
            for (service, enabled) in [
                ("lastfm", settings.lastfm_enabled),
                ("listenbrainz", settings.listenbrainz_enabled),
            ] {
                if enabled && (service != "lastfm" || listen.duration > 30.0) {
                    tx.execute(
                        "INSERT OR IGNORE INTO scrobbles(listen_id,service) VALUES (?,?)",
                        params![listen.id, service],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn history(&self, limit: usize) -> Result<Vec<Listen>> {
        let db = self.connection()?;
        let mut stmt = db.prepare("SELECT data FROM listens ORDER BY started_at DESC LIMIT ?")?;
        let json: Vec<String> = stmt
            .query_map([limit as i64], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        json.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
    }
    pub fn export_playlist(&self, playlist: &Playlist, destination: &Path) -> Result<()> {
        let mut text = String::from("#EXTM3U\n");
        // Songs on a music server have no file for other players to open.
        for track in self
            .playlist_tracks(playlist)?
            .iter()
            .filter(|t| !t.is_streamed())
        {
            text.push_str(&format!(
                "#EXTINF:{},{} - {}\n{}\n",
                track.duration as i64,
                track.artist.replace(['\r', '\n'], " "),
                track.title.replace(['\r', '\n'], " "),
                track.path.replace(['\r', '\n'], "")
            ));
        }
        std::fs::write(destination, text)?;
        Ok(())
    }
    pub fn import_playlist(&self, source: &Path) -> Result<Playlist> {
        let text = std::fs::read_to_string(source)?;
        let mut ids = vec![];
        for line in text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let path = source.parent().unwrap_or(Path::new(".")).join(line);
            let path = match path.canonicalize() {
                Ok(path) => Some(path.to_string_lossy().into_owned()),
                Err(_) => match line.rsplit_once('#') {
                    Some((sheet, number))
                        if Path::new(sheet)
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("cue")) =>
                    {
                        let number: u32 = number
                            .parse()
                            .context("CUE playlist entries use sheet.cue#track-number")?;
                        let sheet = source
                            .parent()
                            .unwrap_or(Path::new("."))
                            .join(sheet)
                            .canonicalize()
                            .with_context(|| format!("CUE sheet is unavailable: {sheet}"))?;
                        let entry = format!("{}#{number}", sheet.to_string_lossy());
                        if self.track_by_path(&entry)?.is_none() {
                            bail!("Import this CUE sheet before its playlist: {entry}");
                        }
                        Some(entry)
                    }
                    _ => None,
                },
            };
            if let Some(path) = path
                && let Some(track) = self.track_by_path(&path)?
            {
                ids.push(track.id);
            }
        }
        if ids.is_empty() {
            bail!("No playlist entries match your imported library")
        }
        let playlist = Playlist {
            id: uuid::Uuid::new_v4().to_string(),
            name: source
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            query: None,
            track_ids: ids,
            updated_at: chrono::Utc::now().timestamp(),
            ..Default::default()
        };
        self.save_playlist(&playlist)?;
        Ok(playlist)
    }
    /// Deletes a playlist's own picture, when it is Needle's copy (not a file of the person's).
    pub fn forget_playlist_picture(&self, cover: &str) {
        let folder = self.directory.join("artwork");
        if Path::new(cover).parent() == Some(folder.as_path()) && cover.ends_with(".img") {
            let _ = std::fs::remove_file(cover);
        }
    }
    pub fn backup(&self, destination: &Path) -> Result<()> {
        self.connection()?
            .backup("main", destination, None::<fn(rusqlite::backup::Progress)>)?;
        // The link to Needle on the computer opens its remote: it stays on this device, not
        // in a file that may be shared.
        let copy = rusqlite::Connection::open(destination)?;
        copy.execute("DELETE FROM settings WHERE key='android.pc'", [])?;
        // Nor the key of this computer's own phone remote: the copy's remote is off.
        let saved: Option<String> = copy
            .query_row("SELECT value FROM settings WHERE key='settings'", [], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(mut settings) =
            saved.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        {
            if let Some(map) = settings.as_object_mut() {
                map.insert(
                    "remote_key".into(),
                    serde_json::Value::String(String::new()),
                );
                map.insert("remote".into(), serde_json::Value::Bool(false));
            }
            copy.execute(
                "UPDATE settings SET value=? WHERE key='settings'",
                [settings.to_string()],
            )?;
        }
        Ok(())
    }
}

/// A music folder's real path on Unix (links followed: an iPhone's /var is /private/var); as it
/// is elsewhere, and when it cannot be read.
pub fn canonical_root(path: &str) -> String {
    #[cfg(unix)]
    if let Ok(real) = std::fs::canonicalize(path) {
        return real.to_string_lossy().into_owned();
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_cover_is_all_that_changes() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path()).unwrap();
        for id in ["a", "b", "c"] {
            let track = Track {
                id: id.into(),
                path: format!("/{id}.flac"),
                title: format!("Song {id}"),
                rating: 3,
                ..Default::default()
            };
            library.upsert(&track).unwrap();
        }
        let before = library.track("a").unwrap().unwrap();
        let given = library.set_artwork(&["a", "c", "not here"], "/covers/it's.img");
        assert_eq!(given.unwrap(), 2);
        let expected = Track {
            artwork: Some("/covers/it's.img".into()),
            ..before
        };
        assert_eq!(library.track("a").unwrap().unwrap(), expected);
        assert_eq!(library.track("b").unwrap().unwrap().artwork, None);
        assert_eq!(
            library.track("c").unwrap().unwrap().artwork,
            expected.artwork
        );
    }

    #[test]
    fn a_long_job_lets_a_waiting_heart_in() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path()).unwrap();
        let track = Track {
            id: "t".into(),
            path: "/t.flac".into(),
            ..Default::default()
        };
        library.upsert(&track).unwrap();
        let connection = library.connection().unwrap();
        let mut transaction =
            Transaction::new_unchecked(&connection, TransactionBehavior::Immediate).unwrap();
        let other = library.clone();
        let heart = std::thread::spawn(move || other.rate("t", 4));
        let begun = Instant::now();
        while !heart.is_finished() {
            assert!(begun.elapsed() < Duration::from_secs(5), "it still waits");
            // As if just saved, so only the waiting heart is a reason to save again.
            let mut saved_at = Instant::now();
            transaction = let_others_write(&connection, transaction, &mut saved_at).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        heart.join().unwrap().unwrap();
        transaction.commit().unwrap();
        assert_eq!(library.track("t").unwrap().unwrap().rating, 4);
    }
    #[test]
    fn persistence_query_and_history_are_consistent() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let track = Track {
            id: "one".into(),
            path: "/one.flac".into(),
            title: "First".into(),
            artist: "Alice".into(),
            bpm: Some(125.0),
            duration: 100.0,
            ..Default::default()
        };
        db.upsert(&track).unwrap();
        db.rate("one", 5).unwrap();
        db.upsert(&track).unwrap();
        assert_eq!(db.search("rating = 5 and bpm > 120").unwrap().len(), 1);
        assert_eq!(db.search("Alice").unwrap().len(), 1);
        assert!(db.search("title = 'x\" OR 1=1 --'").unwrap().is_empty());
        let listen = Listen {
            album_artist: Default::default(),
            cover: Default::default(),
            id: "event".into(),
            track_id: "one".into(),
            title: "First".into(),
            artist: "Alice".into(),
            album: String::new(),
            started_at: chrono::Utc::now().timestamp(),
            listened_seconds: 70.0,
            duration: 100.0,
            qualified: true,
        };
        db.record_listen(&listen).unwrap();
        db.record_listen(&listen).unwrap();
        assert_eq!(db.track("one").unwrap().unwrap().play_count, 1);
        assert_eq!(db.search("played(7d)").unwrap().len(), 1);
        assert!(db.search("not played(7d)").unwrap().is_empty());
        drop(db);
        assert_eq!(Library::open(dir.path()).unwrap().count().unwrap(), 1);
    }
    fn wav(path: &Path, frames: usize) {
        let mut writer = hound::WavWriter::create(
            path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..frames {
            writer.write_sample((i % 100) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }
    fn playlist(id: &str, name: &str, query: Option<&str>, ids: &[&str]) -> Playlist {
        Playlist {
            id: id.into(),
            name: name.into(),
            query: query.map(String::from),
            track_ids: ids.iter().map(|s| s.to_string()).collect(),
            updated_at: 1,
            ..Default::default()
        }
    }

    #[test]
    fn playlists_save_rename_delete_and_resolve_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        for (id, rating) in [("a", 5), ("b", 2), ("c", 4)] {
            db.upsert(&Track {
                id: id.into(),
                path: format!("/{id}.flac"),
                title: id.into(),
                ..Default::default()
            })
            .unwrap();
            db.rate(id, rating).unwrap();
        }
        assert!(db.save_playlist(&playlist("x", "  ", None, &[])).is_err());
        assert!(
            db.save_playlist(&playlist("x", "Broken", Some("rating >"), &[]))
                .is_err()
        );
        assert!(db.playlists().unwrap().is_empty());
        db.save_playlist(&playlist("s", "zeta", None, &["c", "gone", "a"]))
            .unwrap();
        db.save_playlist(&playlist(
            "q",
            "Alpha",
            Some("rating >= 4 order by rating desc"),
            &[],
        ))
        .unwrap();
        let names: Vec<_> = db
            .playlists()
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Alpha", "zeta"]);
        let ids = |p: &Playlist| {
            db.playlist_tracks(p)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        let lists = db.playlists().unwrap();
        assert_eq!(ids(&lists[0]), ["a", "c"]);
        assert_eq!(ids(&lists[1]), ["c", "a"]);
        let mut renamed = lists[1].clone();
        renamed.name = "Beta".into();
        db.save_playlist(&renamed).unwrap();
        let lists = db.playlists().unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[1].name, "Beta");
        assert_eq!(lists[1].track_ids, ["c", "gone", "a"]);
        db.delete_playlist("q").unwrap();
        db.delete_playlist("unknown").unwrap();
        assert_eq!(db.playlists().unwrap().len(), 1);
        assert_eq!(db.count().unwrap(), 3);
    }

    #[test]
    fn shuffled_ids_use_only_grouping_columns_and_filter_after_the_draw() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let mut tracks = Vec::new();
        for (i, artist) in ["a", "A", "B", "B", "c", "c"].into_iter().enumerate() {
            let track = Track {
                id: i.to_string(),
                path: format!("/{i}.wav"),
                artist: artist.into(),
                album_artist: (i % 2).to_string(),
                album: (i / 3).to_string(),
                genre: (i % 3).to_string(),
                missing: i == 2,
                ..Default::default()
            };
            db.upsert(&track).unwrap();
            tracks.push(track);
        }
        // Make an unrelated field unreadable by the full Track decoder.
        db.connection()
            .unwrap()
            .execute(
                "UPDATE tracks SET data=json_set(data,'$.duration','invalid')",
                [],
            )
            .unwrap();
        for field in ["artist", "album", "genre"] {
            let rule = format!("shuffle by {field}");
            assert_eq!(db.search_ids(&rule).unwrap().len(), 6);
            assert_eq!(db.available_ids(&rule).unwrap().len(), 5);
            let mut draw = query::compile(&rule, 0).unwrap();
            draw.order = "t.id".into();
            draw.limit = 5;
            let expected: Vec<_> = query::spread(tracks[..5].to_vec(), field)
                .into_iter()
                .filter(|t| !t.missing)
                .map(|t| t.id)
                .collect();
            assert_eq!(db.spread_ids(&draw, field, true).unwrap(), expected);
        }
    }

    #[test]
    fn shuffled_summaries_share_the_draw_and_respect_artist_grouping() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        for (i, artist) in ["", "", "Unknown artist", "B", "b", "Gone"]
            .into_iter()
            .enumerate()
        {
            let id = i.to_string();
            db.upsert(&Track {
                id: id.clone(),
                path: format!("/{i}.wav"),
                artist: artist.into(),
                artwork: Some(id),
                missing: i == 5,
                ..Default::default()
            })
            .unwrap();
        }
        let mut list = Playlist {
            query: Some("shuffle by artist".into()),
            ..Default::default()
        };
        let (count, first, mosaic) = db.playlist_summary(&list).unwrap();
        assert_eq!(count, 5);
        assert!(matches!(first.as_deref(), Some("0" | "1" | "2")));
        assert_eq!(mosaic.first(), first.as_ref());
        assert_eq!(mosaic.len(), 4);
        for query in [
            "shuffle",
            "shuffle by artist",
            "shuffle by album",
            "shuffle by genre",
        ] {
            list.query = Some(format!("{query} limit 3"));
            for _ in 0..10 {
                let (count, first, mosaic) = db.playlist_summary(&list).unwrap();
                assert!((2..=3).contains(&count));
                assert_eq!(mosaic.len(), count);
                assert_eq!(mosaic.first(), first.as_ref());
                assert!(!mosaic.iter().any(|id| id == "5"));
            }
        }
        list.cover = Some("custom".into());
        list.query = Some("shuffle by artist".into());
        assert_eq!(db.playlist_summary(&list).unwrap(), (5, None, vec![]));
        list.query = Some("order by path desc limit 1".into());
        assert_eq!(db.playlist_summary(&list).unwrap(), (0, None, vec![]));
    }

    #[test]
    fn ratings_are_bounded_and_survive_rescans() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let track = Track {
            id: "t".into(),
            path: "/t.flac".into(),
            ..Default::default()
        };
        db.upsert(&track).unwrap();
        for rating in [0, 3, 5] {
            db.rate("t", rating).unwrap();
            assert_eq!(db.track("t").unwrap().unwrap().rating, rating);
        }
        assert!(db.rate("t", 6).is_err());
        assert!(db.rate("t", -1).is_err());
        let ids = ["t".to_string(), "not here".to_string()];
        db.rate_many(&ids, 2).unwrap();
        assert_eq!(db.track("t").unwrap().unwrap().rating, 2);
        db.connection().unwrap().execute_batch(
            "CREATE TRIGGER reject_noop BEFORE UPDATE OF rating ON tracks WHEN OLD.rating = NEW.rating
             BEGIN SELECT RAISE(FAIL,'redundant update'); END;"
        ).unwrap();
        db.rate_many(&ids, 2).unwrap();
        db.rate_many(&["t".to_string(), "t".to_string()], 4)
            .unwrap();
        assert!(db.rate_many(&ids, 6).is_err());
        assert_eq!(db.known_ids(&ids).unwrap(), HashSet::from(["t".into()]));
        db.rate("t", 5).unwrap();
        db.upsert(&track).unwrap();
        assert_eq!(db.track("t").unwrap().unwrap().rating, 5);
        assert_eq!(db.search("rating = 5").unwrap().len(), 1);
    }

    #[test]
    fn m3u_export_and_import_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(music.join("sub")).unwrap();
        let db = Library::open(dir.path().join("db")).unwrap();
        let mut ids = vec![];
        for name in ["one.wav", "sub/two.wav", "three.wav"] {
            let path = music.join(name);
            wav(&path, 800 + ids.len());
            crate::scan::import_one(&db, &path).unwrap();
            let track = db
                .track_by_path(&path.canonicalize().unwrap().to_string_lossy())
                .unwrap()
                .unwrap();
            ids.push(track.id);
        }
        let mut odd = db.track(&ids[1]).unwrap().unwrap();
        odd.title = "Line\nbreak".into();
        db.upsert(&odd).unwrap();
        let order = [ids[2].clone(), ids[0].clone(), ids[1].clone()];
        let list = Playlist {
            id: "p".into(),
            name: "Mix".into(),
            query: None,
            track_ids: order.to_vec(),
            updated_at: 1,
            ..Default::default()
        };
        let exported = music.join("Road trip.m3u8");
        db.export_playlist(&list, &exported).unwrap();
        let text = std::fs::read_to_string(&exported).unwrap();
        assert!(text.starts_with("#EXTM3U\n"));
        assert_eq!(text.lines().count(), 7);
        assert!(text.contains("#EXTINF:0, - Line break\n"));
        let imported = db.import_playlist(&exported).unwrap();
        assert_eq!(imported.name, "Road trip");
        assert_eq!(imported.track_ids, order);
        assert_ne!(imported.id, "p");
        assert_eq!(db.playlists().unwrap().len(), 1);

        let relative = music.join("relative.m3u");
        std::fs::write(
            &relative,
            "#EXTM3U\r\n\r\nsub/two.wav\r\n  one.wav  \r\nnot-there.wav\r\n",
        )
        .unwrap();
        assert_eq!(
            db.import_playlist(&relative).unwrap().track_ids,
            [ids[1].clone(), ids[0].clone()]
        );
        let nothing = music.join("nothing.m3u");
        std::fs::write(&nothing, "#EXTM3U\nmissing.wav\n").unwrap();
        assert!(db.import_playlist(&nothing).is_err());
        assert_eq!(db.playlists().unwrap().len(), 2);
    }

    #[test]
    fn a_removed_folder_takes_only_its_own_songs() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let song = |id: &str, path: &str| Track {
            id: id.into(),
            path: path.into(),
            title: id.into(),
            ..Default::default()
        };
        library.add_root("/music/rock").unwrap();
        library.add_root("/music/rockabilly").unwrap();
        for t in [
            song("a", "/music/rock/a.flac"),
            song("b", "/music/rock/deep/b.flac"),
            song("c", "/music/rockabilly/c.flac"),
            song("w", "/music/rock\\w.flac"),
            song("s", "source://subsonic/1"),
        ] {
            library.upsert(&t).unwrap();
        }
        assert_eq!(library.remove_root("/music/rock/").unwrap(), 3);
        assert_eq!(library.roots().unwrap(), ["/music/rockabilly"]);
        let left: Vec<String> = library
            .search("")
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        let mut left = left;
        left.sort();
        assert_eq!(left, ["c", "s"]);
    }

    #[test]
    fn songs_whose_file_is_gone_can_be_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        for (id, path, missing) in [
            ("gone", "/music/gone.flac", true),
            ("broken", "/music/broken.flac", false),
            ("fine", "/music/fine.flac", false),
            ("server", "source://nav/1", true),
        ] {
            db.upsert(&Track {
                id: id.into(),
                path: path.into(),
                title: id.into(),
                missing,
                content_hash: id.into(),
                ..Default::default()
            })
            .unwrap();
        }
        let forgotten = db.forget_missing(&["/music/broken.flac".into()]).unwrap();
        assert_eq!(forgotten, 2);
        assert!(db.track("gone").unwrap().is_none());
        assert!(db.track("broken").unwrap().is_none());
        assert!(db.track("fine").unwrap().is_some());
        assert!(db.track("server").unwrap().is_some(), "server songs stay");
    }

    #[test]
    fn missing_files_are_flagged_and_recovered() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir(&music).unwrap();
        let db = Library::open(dir.path().join("db")).unwrap();
        let (keep, lose) = (music.join("keep.wav"), music.join("lose.wav"));
        wav(&keep, 800);
        wav(&lose, 900);
        let scan = |db: &Library| {
            crate::scan::import(db, &music, std::sync::Arc::new(Default::default()), |_| {})
                .unwrap()
        };
        scan(&db);
        assert!(db.search("missing").unwrap().is_empty());
        let saved = std::fs::read(&lose).unwrap();
        std::fs::remove_file(&lose).unwrap();
        scan(&db);
        let missing = db.search("missing").unwrap();
        assert_eq!(missing.len(), 1);
        assert!(missing[0].missing);
        assert!(missing[0].path.ends_with("lose.wav"));
        assert_eq!(db.count().unwrap(), 2);
        assert_eq!(db.search("not missing and rating = 0").unwrap().len(), 1);
        std::fs::write(&lose, saved).unwrap();
        scan(&db);
        assert!(db.search("missing").unwrap().is_empty());
        assert_eq!(
            db.track(&missing[0].id).unwrap().unwrap().path,
            missing[0].path
        );
    }
}
