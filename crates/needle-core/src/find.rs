//! Search across the whole library at once, for the Search page: the best match, songs,
//! albums, artists, and lines of lyrics. And the lyrics index it reads: the words of every
//! song's own lyrics (the file beside it and its tags), read slowly in the background, plus
//! any lyrics shown since (from LRCLIB or a server). Nothing is fetched to fill it. And what
//! was looked for before: the words typed, and the results opened from Search.
use crate::{
    browse::{AlbumSummary, ArtistSummary},
    database::Library,
    media::Lyrics,
    model::Track,
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Duration,
};

/// The Search page's "Try a rule" chips: a name, and the rule it puts in the search field.
pub const RULE_EXAMPLES: [(&str, &str); 5] = [
    ("Favorites", "rating >= 4"),
    ("Played this month", "played(30d)"),
    ("Never played", "play_count = 0"),
    ("Hi-res", "bit_depth >= 24"),
    ("Before 2000", "year < 2000"),
];

/// From this many songs on, a search looks for albums, artists and lyrics at the same time.
const SIDE_BY_SIDE: usize = 1000;

/// Raised when what is kept for a song changes, so every song is read again.
const VERSION: i64 = 1;

pub(crate) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS lyrics_text(track_id TEXT PRIMARY KEY, hash TEXT NOT NULL, version INTEGER NOT NULL, text TEXT NOT NULL, index_row INTEGER);
         CREATE VIRTUAL TABLE IF NOT EXISTS lyrics_fts USING fts5(text, track_id UNINDEXED, tokenize='trigram');
         CREATE TABLE IF NOT EXISTS recent_searches(kind TEXT NOT NULL, key TEXT NOT NULL, UNIQUE(kind,key));",
    )?;
    let has_index_row = || -> rusqlite::Result<bool> {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('lyrics_text') WHERE name='index_row')",
            [],
            |row| row.get(0),
        )
    };
    if !has_index_row()? {
        let transaction = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
        // Another Needle may have opened the library since the first look.
        if !has_index_row()? {
            transaction.execute_batch(
                "ALTER TABLE lyrics_text ADD COLUMN index_row INTEGER;
                 UPDATE lyrics_text SET index_row=f.rowid FROM lyrics_fts f WHERE f.track_id=lyrics_text.track_id;",
            )?;
        }
        transaction.commit()?;
    }
    Ok(())
}

/// The match that heads the results.
#[derive(Clone, Debug, PartialEq)]
pub enum Best {
    Song(Box<Track>),
    Album(AlbumSummary),
    Artist(ArtistSummary),
}

/// A song whose lyrics hold the words, with the line they are in.
#[derive(Clone, Debug, PartialEq)]
pub struct LyricMatch {
    pub track: Track,
    pub line: String,
}

/// Everything a search finds, a few of each, and how many of each there are in all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub best: Option<Best>,
    pub songs: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub lyrics: Vec<LyricMatch>,
    /// All the songs the search matches, not only the ones in `songs`.
    pub song_count: usize,
    pub album_count: usize,
    pub artist_count: usize,
    /// All the songs whose lyrics hold the words.
    pub lyric_count: usize,
}

/// Something looked for before, for Search's Recent list.
#[derive(Clone, Debug, PartialEq)]
pub enum Recent {
    /// Words typed and then searched for with the keyboard's Search or Enter key.
    Words(String),
    /// A result opened or played from Search.
    Song(Box<Track>),
    Album(AlbumSummary),
    Artist(ArtistSummary),
}

/// The kinds [`Library::remember_search`] takes: what its key is for each is said there.
pub const RECENT_KINDS: [&str; 4] = ["words", "song", "album", "artist"];
/// How many recent searches are kept; an older one is dropped.
pub const RECENT_KEPT: usize = 20;

/// How well `name` answers `query` (both lowercase): the same, starting with it, or holding it.
fn closeness(name: &str, query: &str) -> u32 {
    let name = name.trim().to_lowercase();
    if name == query {
        3
    } else if name.starts_with(query) {
        2
    } else if name.contains(query) {
        1
    } else {
        0
    }
}

/// The songs a search matches, read only as far as their places in the answer need it.
#[derive(Default)]
struct Matches {
    any: bool,
    count: usize,
    limit: usize,
    // The least played and latest in rule order is the first to be evicted.
    songs: std::collections::BinaryHeap<(std::cmp::Reverse<i64>, usize, String)>,
    /// The song whose title answers the search most closely: how closely, its plays, and its id.
    best: Option<(u32, i64, String)>,
}

impl Matches {
    fn add(&mut self, words: &str, id: &str, title: &str, plays: i64, missing: bool) {
        self.any = true;
        if missing {
            return;
        }
        let rank = std::cmp::Reverse(plays);
        if self.songs.len() < self.limit {
            self.songs.push((rank, self.count, id.into()));
        } else if let Some(mut worst) = self.songs.peek_mut()
            && rank < worst.0
        {
            *worst = (rank, self.count, id.into());
        }
        self.count += 1;
        let close = closeness(title, words);
        let best = self.best.as_ref().map(|best| (best.0, best.1));
        if close > 0 && best.is_none_or(|best| (close, plays) >= best) {
            self.best = Some((close, plays, id.into()));
        }
    }
}

fn joined<T>(part: std::thread::ScopedJoinHandle<'_, T>) -> T {
    part.join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The lyrics as plain text, one line each.
fn words_of(lyrics: &Lyrics) -> String {
    if lyrics.lines.is_empty() {
        lyrics.plain.trim().to_string()
    } else {
        lyrics
            .lines
            .iter()
            .map(|l| l.text.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Library {
    /// Keeps a song's lyrics for searching (`None`: it has none). Replaces what was kept.
    pub fn keep_lyrics(&self, track: &Track, lyrics: Option<&Lyrics>) -> Result<()> {
        let text = lyrics.map(words_of).unwrap_or_default();
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        // Finding an index row by its track id reads every row, so its number is kept.
        let indexed: Option<Option<i64>> = tx
            .query_row(
                "SELECT index_row FROM lyrics_text WHERE track_id=? AND text<>''",
                [&track.id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(index_row) = indexed {
            let removed = tx.execute(
                "DELETE FROM lyrics_fts WHERE rowid=? AND track_id=?",
                params![index_row, track.id],
            )?;
            // An older Needle wrote the row and did not keep its number.
            if removed == 0 {
                tx.execute("DELETE FROM lyrics_fts WHERE track_id=?", [&track.id])?;
            }
        }
        let mut index_row = None;
        if !text.is_empty() {
            tx.execute(
                "INSERT INTO lyrics_fts(text,track_id) VALUES(?,?)",
                params![text, track.id],
            )?;
            index_row = Some(tx.last_insert_rowid());
        }
        tx.execute(
            "INSERT INTO lyrics_text(track_id,hash,version,text,index_row) VALUES(?,?,?,?,?) ON CONFLICT(track_id) DO UPDATE SET hash=excluded.hash,version=excluded.version,text=excluded.text,index_row=excluded.index_row",
            params![track.id, track.content_hash, VERSION, text, index_row],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Songs on this device whose own lyrics are not read yet (or changed since), at most
    /// `limit`.
    pub fn lyrics_unread(&self, limit: usize) -> Result<Vec<Track>> {
        Ok(self.lyrics_after(i64::MIN, limit)?.0)
    }

    fn lyrics_after(&self, cursor: i64, limit: usize) -> Result<(Vec<Track>, i64)> {
        let db = self.connection()?;
        let mut stmt = db.prepare_cached(
            "SELECT t.data,t.rating,t.play_count,t.last_played,t.missing,t.rowid FROM tracks t
             LEFT JOIN lyrics_text l ON l.track_id=t.id
             WHERE t.rowid>? AND t.missing=0 AND t.path NOT LIKE 'source://%' AND t.path NOT LIKE 'http%'
             AND (l.track_id IS NULL OR l.version<>? OR l.hash<>t.content_hash)
             ORDER BY t.rowid LIMIT ?",
        )?;
        let mut last = cursor;
        let mut rows = stmt.query(params![cursor, VERSION, limit as i64])?;
        let mut tracks = Vec::new();
        while let Some(row) = rows.next()? {
            last = row.get(5)?;
            tracks.push(Self::row_track(row)?);
        }
        Ok((tracks, last))
    }

    /// Reads the own lyrics of up to `limit` songs not read yet. Returns how many it read.
    pub fn read_lyrics(&self, limit: usize) -> Result<usize> {
        let mut cursor = i64::MIN;
        self.read_lyrics_after(limit, &mut cursor)
    }

    fn read_lyrics_after(&self, limit: usize, cursor: &mut i64) -> Result<usize> {
        let (mut tracks, mut last) = self.lyrics_after(*cursor, limit)?;
        if tracks.is_empty() && *cursor != i64::MIN {
            // A file in the processed prefix could have changed during the sweep.
            (tracks, last) = self.lyrics_after(i64::MIN, limit)?;
        }
        for track in &tracks {
            self.keep_lyrics(track, crate::media::local_lyrics(track).as_ref())?;
        }
        *cursor = last;
        Ok(tracks.len())
    }

    /// Songs whose kept lyrics hold `query` (three letters or more), with the line it is in.
    pub fn lyric_matches(&self, query: &str, limit: usize) -> Result<Vec<LyricMatch>> {
        let query = query.trim();
        if query.chars().count() < 3 {
            return Ok(vec![]);
        }
        let phrase = format!("\"{}\"", query.replace('"', "\"\""));
        let rows: Vec<(String, String)> = self
            .connection()?
            .prepare("SELECT track_id,text FROM lyrics_fts WHERE lyrics_fts MATCH ? LIMIT ?")?
            .query_map(params![phrase, limit as i64 * 4], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let wanted = query.to_lowercase();
        let ids: Vec<String> = rows.iter().map(|(id, _)| id.clone()).collect();
        let mut tracks = self.tracks_by_ids(&ids)?;
        tracks.retain(|t| !t.missing);
        let mut found = vec![];
        for (id, text) in rows {
            let Some(track) = tracks.iter().find(|t| t.id == id) else {
                continue;
            };
            let Some(line) = text.lines().find(|l| l.to_lowercase().contains(&wanted)) else {
                continue;
            };
            found.push(LyricMatch {
                track: track.clone(),
                line: line.trim().to_string(),
            });
            if found.len() == limit {
                break;
            }
        }
        Ok(found)
    }

    /// How many songs' kept lyrics hold `query` (three letters or more).
    pub fn lyric_count(&self, query: &str) -> Result<usize> {
        let query = query.trim();
        if query.chars().count() < 3 {
            return Ok(0);
        }
        let phrase = format!("\"{}\"", query.replace('"', "\"\""));
        let count: i64 = self.connection()?.query_row(
            "SELECT count(*) FROM lyrics_fts f JOIN tracks t ON t.id=f.track_id WHERE lyrics_fts MATCH ? AND t.missing=0",
            [phrase],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Keeps something looked for, as the newest: `kind` "words" (`key`: the words typed),
    /// "song" (a song's id), "album" ([`AlbumSummary::key`]), or "artist" (the name). The one
    /// kept before under the same kind and key moves to the front; only the newest
    /// [`RECENT_KEPT`] stay.
    pub fn remember_search(&self, kind: &str, key: &str) -> Result<()> {
        let key = key.trim();
        if !RECENT_KINDS.contains(&kind) {
            anyhow::bail!("A recent search is \"words\", \"song\", \"album\", or \"artist\"");
        }
        if key.is_empty() || key.chars().count() > 300 {
            return Ok(());
        }
        let mut db = self.connection()?;
        let tx = db.transaction()?;
        // Words are one search whatever their case.
        if kind == "words" {
            tx.execute(
                "DELETE FROM recent_searches WHERE kind='words' AND key=? COLLATE NOCASE",
                [key],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO recent_searches(kind,key) VALUES(?,?)",
            params![kind, key],
        )?;
        tx.execute(
            "DELETE FROM recent_searches WHERE rowid NOT IN (SELECT rowid FROM recent_searches ORDER BY rowid DESC LIMIT ?)",
            [RECENT_KEPT as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Drops one recent search (the Recent list's ×).
    pub fn forget_search(&self, kind: &str, key: &str) -> Result<()> {
        self.connection()?.execute(
            "DELETE FROM recent_searches WHERE kind=? AND key=? COLLATE NOCASE",
            params![kind, key.trim()],
        )?;
        Ok(())
    }

    /// Drops every recent search (the Recent list's Clear).
    pub fn clear_searches(&self) -> Result<()> {
        self.connection()?
            .execute("DELETE FROM recent_searches", [])?;
        Ok(())
    }

    /// What was looked for, the newest first, at most `limit`. A song, album, or artist that
    /// is no longer in the library is left out (it stays kept, and shows again if it returns).
    pub fn recent_searches(&self, limit: usize) -> Result<Vec<Recent>> {
        let rows: Vec<(String, String)> = self
            .connection()?
            .prepare("SELECT kind,key FROM recent_searches ORDER BY rowid DESC")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut recent = vec![];
        for (kind, key) in rows {
            if recent.len() >= limit {
                break;
            }
            let found = match kind.as_str() {
                "words" => Some(Recent::Words(key)),
                "song" => self
                    .tracks_by_ids(&[key])?
                    .into_iter()
                    .find(|t| !t.missing)
                    .map(|t| Recent::Song(Box::new(t))),
                "album" => self.album_by_key(&key).ok().flatten().map(Recent::Album),
                "artist" => {
                    let name = crate::query::quote(&key);
                    let wanted = key.to_lowercase();
                    // A guest is found in a credit ("Maker feat. Guest"), where no tag is the
                    // name alone: look in the credits, as the search that found them did.
                    self.artists(&format!(
                        "artist contains {name} or album_artist contains {name}"
                    ))
                    .unwrap_or_default()
                    .into_iter()
                    .find(|a| a.name.to_lowercase() == wanted)
                    .map(Recent::Artist)
                }
                _ => None,
            };
            recent.extend(found);
        }
        Ok(recent)
    }

    /// What `query` finds: songs, albums, and artists it matches (it may be a rule), lines of
    /// lyrics that hold it, and the best of them. `limit` of each, and how many there are.
    pub fn find(&self, query: &str, limit: usize) -> Result<Found> {
        Ok(self.find_while(query, limit, || true)?.unwrap_or_default())
    }

    /// As [`Library::find`], but stops with `None` once `wanted` says a newer search is here.
    pub fn find_while(
        &self,
        query: &str,
        limit: usize,
        wanted: impl Fn() -> bool,
    ) -> Result<Option<Found>> {
        if self.canceled() || !wanted() {
            return Ok(None);
        }
        let result = self.find_request(query, limit, &wanted);
        if self.canceled() {
            return Ok(None);
        }
        result
    }

    fn find_request(
        &self,
        query: &str,
        limit: usize,
        wanted: &impl Fn() -> bool,
    ) -> Result<Option<Found>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Some(Found::default()));
        }
        let words = query.to_lowercase();
        let Some(matches) = self.matches(query, &words, limit, wanted)? else {
            return Ok(None);
        };
        // The most played first, then the order the rule gives.
        let song_count = matches.count;
        let shown = matches
            .songs
            .into_sorted_vec()
            .into_iter()
            .map(|song| song.2);
        let songs = self.tracks_by_ids(&shown.collect::<Vec<_>>())?;
        if self.canceled() || !wanted() {
            return Ok(None);
        }
        let lyrics = || -> Result<_> {
            let lyrics = self.lyric_matches(query, limit)?;
            // The preview scans a bounded set, and missing songs can fill that set.
            let count = self.lyric_count(query)?.max(lyrics.len());
            Ok((lyrics, count))
        };
        let (albums, artists, lyrics) = if song_count >= SIDE_BY_SIDE {
            std::thread::scope(|scope| {
                let albums = scope.spawn(|| self.albums(query));
                let artists = scope.spawn(|| self.artists(query));
                let lyrics = lyrics();
                (joined(albums), joined(artists), lyrics)
            })
        } else if matches.any {
            (self.albums(query), self.artists(query), lyrics())
        } else {
            (Ok(vec![]), Ok(vec![]), lyrics())
        };
        if self.canceled() || !wanted() {
            return Ok(None);
        }
        let (mut albums, mut artists, (lyrics, lyric_count)) = (albums?, artists?, lyrics?);
        albums.sort_by_key(|a| std::cmp::Reverse(a.play_count));
        artists.sort_by_key(|a| std::cmp::Reverse(a.play_count));
        let (album_count, artist_count) = (albums.len(), artists.len());

        // The best: a name that answers the search most closely; albums, then artists, then
        // songs when two answer as closely, and the most played of each.
        let album = albums
            .iter()
            .map(|a| (closeness(&a.album, &words), a))
            .filter(|(c, _)| *c > 0)
            .max_by_key(|(c, a)| (*c, a.play_count));
        let artist = artists
            .iter()
            .map(|a| (closeness(&a.name, &words), a))
            .filter(|(c, _)| *c > 0)
            .max_by_key(|(c, a)| (*c, a.play_count));
        let mut best: Option<(u32, u32, Best)> = None;
        let mut offer = |score: u32, rank: u32, found: Best| {
            if best
                .as_ref()
                .is_none_or(|(s, r, _)| (score, rank) > (*s, *r))
            {
                best = Some((score, rank, found));
            }
        };
        if let Some((c, a)) = album {
            offer(c, 3, Best::Album(a.clone()));
        }
        if let Some((c, a)) = artist {
            offer(c, 2, Best::Artist(a.clone()));
        }
        if let Some((c, _, id)) = matches.best
            && let Some(track) = self.track(&id)?
        {
            offer(c, 1, Best::Song(Box::new(track)));
        }
        albums.truncate(limit);
        artists.truncate(limit);
        Ok(Some(Found {
            best: best.map(|(_, _, b)| b),
            songs,
            albums,
            artists,
            lyrics,
            song_count,
            album_count,
            artist_count,
            lyric_count,
        }))
    }

    /// Every song `query` matches; `None` once `wanted` says no.
    fn matches(
        &self,
        query: &str,
        words: &str,
        limit: usize,
        wanted: &impl Fn() -> bool,
    ) -> Result<Option<Matches>> {
        let mut matches = Matches {
            limit,
            ..Default::default()
        };
        let rule = crate::query::compile(query, chrono::Utc::now().timestamp())?;
        if rule.spread.is_some() {
            for t in self.search(query)? {
                if self.canceled() {
                    return Ok(None);
                }
                matches.add(words, &t.id, &t.title, t.play_count, t.missing);
            }
            return Ok(wanted().then_some(matches));
        }
        let db = self.connection()?;
        let mut statement = db.prepare_cached(&format!(
            "SELECT t.id,t.title,t.play_count,t.missing FROM {} WHERE ({}) ORDER BY {} LIMIT {}",
            rule.from(),
            rule.filter(),
            rule.order,
            rule.limit
        ))?;
        let mut rows = statement.query(rusqlite::params_from_iter(rule.parameters))?;
        while let Some(row) = rows.next()? {
            let (id, title) = (row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?);
            matches.add(words, id, title, row.get(2)?, row.get(3)?);
            if matches.count % 1000 == 999 && (self.canceled() || !wanted()) {
                return Ok(None);
            }
        }
        Ok(wanted().then_some(matches))
    }
}

/// Reads every song's own lyrics into the index, slowly, on a thread of its own: started
/// once for each library folder however often it is asked.
pub fn start_reading_lyrics(library: Library) {
    static STARTED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    let started = STARTED.get_or_init(Default::default);
    if !started
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(library.directory.clone())
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("lyrics-index".into())
        .spawn(move || {
            // Not while Needle starts and its first scan runs.
            std::thread::sleep(Duration::from_secs(20));
            let watcher = library.connection();
            let mut settled = None;
            let mut cursor = i64::MIN;
            loop {
                // This number changes when any other connection saves: the same one means nothing new to read.
                let saves: Option<i64> = watcher.as_ref().ok().and_then(|connection| {
                    connection
                        .query_row("PRAGMA data_version", [], |row| row.get(0))
                        .ok()
                });
                if saves.is_some() && saves == settled {
                    std::thread::sleep(Duration::from_secs(60));
                    continue;
                }
                let pause = match library.read_lyrics_after(40, &mut cursor) {
                    Ok(0) => {
                        settled = saves;
                        Duration::from_secs(60)
                    }
                    Ok(_) => Duration::from_millis(250),
                    Err(problem) => {
                        crate::logfile::warn(format!("Reading lyrics for search: {problem:#}"));
                        Duration::from_secs(300)
                    }
                };
                std::thread::sleep(pause);
            }
        });
}

/// Whether the song's lyrics were read for the index (for tests).
#[cfg(test)]
fn kept(library: &Library, id: &str) -> Option<String> {
    use rusqlite::OptionalExtension;
    library
        .connection()
        .ok()?
        .query_row("SELECT text FROM lyrics_text WHERE track_id=?", [id], |r| {
            r.get(0)
        })
        .optional()
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(
        dir: &std::path::Path,
        id: &str,
        title: &str,
        artist: &str,
        album: &str,
        plays: i64,
    ) -> Track {
        let path = dir.join(format!("{id}.flac"));
        std::fs::write(&path, b"").unwrap();
        Track {
            id: id.into(),
            path: path.to_string_lossy().into(),
            title: title.into(),
            artist: artist.into(),
            album_artist: artist.into(),
            album: album.into(),
            content_hash: format!("h-{id}"),
            play_count: plays,
            ..Default::default()
        }
    }

    #[test]
    fn bounded_song_matches_keep_first_rows_and_last_best_tie() {
        let mut matches = Matches {
            limit: 2,
            ..Default::default()
        };
        for (i, plays) in [0, 3, 3, 3, 10].into_iter().enumerate() {
            matches.add("hit", &i.to_string(), "hit", plays, i == 4);
        }
        assert_eq!(matches.count, 4);
        assert_eq!(matches.best.unwrap().2, "3");
        assert_eq!(
            matches
                .songs
                .into_sorted_vec()
                .into_iter()
                .map(|r| r.2)
                .collect::<Vec<_>>(),
            ["1", "2"]
        );
    }

    #[test]
    fn a_canceled_sql_query_does_not_interrupt_the_next_request() {
        use std::sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        };
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let epoch = Arc::new(AtomicU64::new(1));
        let request = lib.with_cancel(epoch.clone(), 1);
        let db = request.connection().unwrap();
        epoch.store(2, Ordering::Relaxed);
        let query = "WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<50000) SELECT max(i) FROM n";
        let failure = db.query_row(query, [], |r| r.get::<_, i64>(0)).unwrap_err();
        assert_eq!(
            failure.sqlite_error_code(),
            Some(rusqlite::ErrorCode::OperationInterrupted)
        );
        drop(db);
        assert!(request.find_while("song", 5, || true).unwrap().is_none());
        assert_eq!(
            lib.connection()
                .unwrap()
                .query_row(query, [], |r| r.get::<_, i64>(0))
                .unwrap(),
            50000
        );
    }

    #[test]
    #[ignore = "compares selection of 10k lyric documents, excluding writes"]
    fn review_lyrics_sweep() {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let mut db = lib.connection().unwrap();
        let tx = db.transaction().unwrap();
        for n in 0..10000 {
            let t = Track {
                id: n.to_string(),
                path: format!("/fixture/{n}"),
                content_hash: format!("q1:{n}"),
                ..Default::default()
            };
            Library::upsert_on(&tx, &t).unwrap();
        }
        tx.commit().unwrap();
        let mut sweep = |advance: bool| {
            db.execute("DELETE FROM lyrics_text", []).unwrap();
            let mut cursor = i64::MIN;
            let mut elapsed = Duration::ZERO;
            let mut all = Vec::new();
            loop {
                let start = Instant::now();
                let mut batch = if advance {
                    let (mut batch, last) = lib.lyrics_after(cursor, 40).unwrap();
                    if batch.is_empty() && cursor != i64::MIN {
                        batch = lib.lyrics_after(i64::MIN, 40).unwrap().0;
                    }
                    cursor = last;
                    batch
                } else {
                    let ids = db.prepare_cached(
                        "SELECT t.id FROM tracks t LEFT JOIN lyrics_text l ON l.track_id=t.id
                         WHERE t.missing=0 AND t.path NOT LIKE 'source://%' AND t.path NOT LIKE 'http%'
                         AND (l.track_id IS NULL OR l.version<>? OR l.hash<>t.content_hash) LIMIT 40"
                    ).unwrap().query_map([VERSION],|r| r.get(0)).unwrap().collect::<rusqlite::Result<Vec<String>>>().unwrap();
                    lib.tracks_by_ids(&ids).unwrap()
                };
                elapsed += start.elapsed();
                if batch.is_empty() {
                    break;
                }
                let tx = db.transaction().unwrap();
                for track in batch.drain(..) {
                    tx.execute(
                        "INSERT INTO lyrics_text(track_id,hash,version,text) VALUES(?,?,?,'')",
                        params![track.id, track.content_hash, VERSION],
                    )
                    .unwrap();
                    all.push(track.id);
                }
                tx.commit().unwrap();
            }
            assert_eq!(all.len(), 10000);
            println!("10k lyrics including document reads, cursor={advance}: {elapsed:?}");
            all
        };
        assert_eq!(sweep(false), sweep(true));
    }

    #[test]
    fn lyric_sweep_wraps_to_changes_behind_the_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let mut a = song(dir.path(), "a", "First", "Band", "Record", 0);
        let b = song(dir.path(), "b", "Last", "Band", "Record", 0);
        lib.upsert(&a).unwrap();
        lib.upsert(&b).unwrap();
        let mut cursor = i64::MIN;
        assert_eq!(lib.read_lyrics_after(1, &mut cursor).unwrap(), 1);
        a.content_hash = "changed".into();
        lib.upsert(&a).unwrap();
        assert_eq!(lib.read_lyrics_after(1, &mut cursor).unwrap(), 1);
        assert!(kept(&lib, "b").is_some());
        assert_eq!(lib.lyrics_unread(10).unwrap().len(), 1);
        assert_eq!(lib.read_lyrics_after(1, &mut cursor).unwrap(), 1);
        assert_eq!(lib.read_lyrics_after(1, &mut cursor).unwrap(), 0);
    }

    #[test]
    fn the_rule_chips_are_rules() {
        for (_, rule) in RULE_EXAMPLES {
            crate::query::compile(rule, 0).unwrap();
        }
    }

    #[test]
    fn finds_names_lyrics_and_the_best() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        let tracks = [
            song(&music, "a", "Opening", "Mara Quinn", "Harbor Lights", 9),
            song(
                &music,
                "b",
                "Harbor Lights",
                "Mara Quinn",
                "Harbor Lights",
                3,
            ),
            song(&music, "c", "Hard Light", "Sol Arden", "Low Desert", 1),
        ];
        for t in &tracks {
            library.upsert(t).unwrap();
        }
        // The song's own lyrics, in a file beside it, are read by the index.
        std::fs::write(
            music.join("a.lrc"),
            "[00:01.00]Harbor lights are coming on\n[00:05.00]The tide is turning slow\n",
        )
        .unwrap();
        assert_eq!(library.read_lyrics(10).unwrap(), 3);
        assert_eq!(library.read_lyrics(10).unwrap(), 0, "read once");
        assert!(kept(&library, "a").unwrap().contains("tide is turning"));

        let found = library.find("harbor", 5).unwrap();
        // The album named exactly so wins over the song of the same name.
        assert!(matches!(found.best, Some(Best::Album(ref a)) if a.album == "Harbor Lights"));
        assert_eq!(found.lyrics.len(), 1);
        assert_eq!(found.lyrics[0].track.id, "a");
        assert_eq!(found.lyrics[0].line, "Harbor lights are coming on");

        // Only the lyrics hold "tide".
        let found = library.find("tide", 5).unwrap();
        assert!(found.songs.is_empty());
        assert_eq!(found.lyrics[0].line, "The tide is turning slow");
        assert!(found.best.is_none());

        // An artist's name.
        let found = library.find("sol arden", 5).unwrap();
        assert!(matches!(found.best, Some(Best::Artist(ref a)) if a.name == "Sol Arden"));

        // Shown lyrics replace the file's; a changed file is read again.
        let other = Lyrics {
            lines: vec![],
            plain: "Sand and slow heat".into(),
            instrumental: false,
            source: crate::media::LyricsSource::Lrclib,
            provider: String::new(),
        };
        library.keep_lyrics(&tracks[2], Some(&other)).unwrap();
        assert_eq!(
            library.lyric_matches("slow heat", 5).unwrap()[0].track.id,
            "c"
        );
        let mut changed = tracks[2].clone();
        changed.content_hash = "h-c2".into();
        library.upsert(&changed).unwrap();
        assert_eq!(library.lyrics_unread(10).unwrap().len(), 1);
        // Two letters are too few to look for.
        assert!(library.lyric_matches("ha", 5).unwrap().is_empty());
    }

    #[test]
    fn an_older_needle_and_this_one_keep_one_lyrics_index() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let library = Library::open(&data).unwrap();
        let tracks =
            ["a", "b", "c"].map(|id| song(dir.path(), id, id, "Mara Quinn", "Harbor Lights", 0));
        for track in &tracks {
            library.upsert(track).unwrap();
        }
        // The tables as an older Needle left them, with index rows in an order of their own.
        library
            .connection()
            .unwrap()
            .execute_batch(
                "DROP TABLE lyrics_text; DROP TABLE lyrics_fts;
                 CREATE TABLE lyrics_text(track_id TEXT PRIMARY KEY, hash TEXT NOT NULL, version INTEGER NOT NULL, text TEXT NOT NULL);
                 CREATE VIRTUAL TABLE lyrics_fts USING fts5(text, track_id UNINDEXED, tokenize='trigram');
                 INSERT INTO lyrics_text VALUES('a','h-a',1,'slow heat'),('b','h-b',1,''),('c','h-c',1,'cold river');
                 INSERT INTO lyrics_fts(rowid,text,track_id) VALUES(7,'cold river','c'),(9,'slow heat','a');",
            )
            .unwrap();
        drop(library);
        let library = Library::open(&data).unwrap();
        assert!(library.lyrics_unread(10).unwrap().is_empty());
        let index = || -> Vec<(i64, String, String)> {
            let connection = library.connection().unwrap();
            let mut statement = connection
                .prepare(
                    "SELECT coalesce(l.index_row,0),f.track_id,f.text FROM lyrics_fts f
                     JOIN lyrics_text l ON l.track_id=f.track_id ORDER BY f.track_id",
                )
                .unwrap();
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let row = |number: i64, id: &str, text: &str| (number, id.to_string(), text.to_string());
        assert_eq!(
            index(),
            [row(9, "a", "slow heat"), row(7, "c", "cold river")]
        );
        let keep = |track: &Track, words: &str| {
            let lyrics = Lyrics {
                lines: vec![],
                plain: words.into(),
                instrumental: false,
                source: crate::media::LyricsSource::Lrclib,
                provider: String::new(),
            };
            library.keep_lyrics(track, Some(&lyrics)).unwrap();
        };
        keep(&tracks[0], "warm rain");
        keep(&tracks[1], "warm rain too");
        library.keep_lyrics(&tracks[2], None).unwrap();
        assert_eq!(
            index(),
            [row(8, "a", "warm rain"), row(9, "b", "warm rain too")]
        );
        // An older Needle reads "a" again, so its number now belongs to another song or to none.
        library
            .connection()
            .unwrap()
            .execute_batch(
                "DELETE FROM lyrics_fts WHERE track_id IN ('a','b');
                 INSERT INTO lyrics_fts(rowid,text,track_id) VALUES(8,'warm rain too','b'),(9,'early frost','a');
                 UPDATE lyrics_text SET text='early frost' WHERE track_id='a';",
            )
            .unwrap();
        keep(&tracks[0], "late sun");
        assert_eq!(
            index(),
            [row(9, "a", "late sun"), row(9, "b", "warm rain too")]
        );
        keep(&tracks[1], "north wind");
        let words = |query: &str| library.lyric_matches(query, 5).unwrap().len();
        assert_eq!(words("late sun"), 1);
        assert_eq!(words("north wind"), 1);
        assert_eq!(words("warm rain") + words("early frost"), 0);
    }

    #[test]
    fn a_newer_search_stops_an_older_one() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path()).unwrap();
        let first = song(
            directory.path(),
            "s",
            "Ember",
            "Glass Rivers",
            "Slow Tide",
            0,
        );
        {
            let mut db = library.connection().unwrap();
            let tx = db.transaction().unwrap();
            for number in 0..2500 {
                let track = Track {
                    id: format!("s{number}"),
                    path: format!("/{number}.flac"),
                    ..first.clone()
                };
                Library::upsert_on(&tx, &track).unwrap();
            }
            tx.commit().unwrap();
        }
        let asked = std::cell::Cell::new(0);
        let stopped = library.find_while("ember", 5, || {
            asked.set(asked.get() + 1);
            asked.get() < 2
        });
        // The second look, still among the songs.
        assert_eq!((stopped.unwrap(), asked.get()), (None, 2));
        for rule in ["ember", "ember shuffle by album"] {
            assert_eq!(library.find_while(rule, 5, || false).unwrap(), None);
        }
        let found = library.find_while("ember", 5, || true).unwrap();
        assert_eq!(found, Some(library.find("ember", 5).unwrap()));
        assert_eq!(found.unwrap().song_count, 2500);
    }

    #[test]
    fn counts_all_that_match_not_only_what_it_gives() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        for i in 0..7 {
            let t = song(
                &music,
                &format!("s{i}"),
                &format!("Moon {i}"),
                &format!("Artist {i}"),
                &format!("Moon Album {i}"),
                i,
            );
            library.upsert(&t).unwrap();
            std::fs::write(
                music.join(format!("s{i}.lrc")),
                "[00:01.00]Under the moon\n",
            )
            .unwrap();
        }
        library.read_lyrics(20).unwrap();
        let found = library.find("moon", 3).unwrap();
        assert_eq!(
            (found.songs.len(), found.albums.len(), found.lyrics.len()),
            (3, 3, 3)
        );
        assert_eq!(
            (found.song_count, found.album_count, found.lyric_count),
            (7, 7, 7)
        );
        // Artists are the ones the matching songs credit: more than `limit` here too.
        assert_eq!((found.artists.len(), found.artist_count), (3, 7));
        assert_eq!(library.find("", 3).unwrap().song_count, 0);
    }

    #[test]
    fn decades_are_counted_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        for (id, year) in [("a", 2021), ("b", 2024), ("c", 1998), ("d", 0)] {
            let mut t = song(&music, id, id, "Artist", "Album", 0);
            t.year = year;
            library.upsert(&t).unwrap();
        }
        // The song with no year is in no decade.
        assert_eq!(library.decades().unwrap(), [(2020, 2), (1990, 1)]);
        // The rule the apps open a decade with finds the same songs.
        assert_eq!(
            library
                .search("year >= 2020 and year < 2030")
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn keeps_recent_searches_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        let track = song(&music, "a", "Opening", "Mara Quinn", "Harbor Lights", 2);
        library.upsert(&track).unwrap();
        let album = library.albums("").unwrap().remove(0);

        library.remember_search("words", "harbor").unwrap();
        library.remember_search("song", "a").unwrap();
        library.remember_search("album", &album.key).unwrap();
        library.remember_search("artist", "Mara Quinn").unwrap();
        // Gone from the library: kept, but not shown.
        library.remember_search("song", "nothing").unwrap();
        // The same words again, in another case: one search, now the newest.
        library.remember_search("words", "Harbor").unwrap();
        assert!(library.remember_search("genre", "x").is_err());
        library.remember_search("words", "  ").unwrap();

        let recent = library.recent_searches(10).unwrap();
        assert_eq!(recent.len(), 4);
        assert_eq!(recent[0], Recent::Words("Harbor".into()));
        assert!(matches!(&recent[1], Recent::Artist(a) if a.name == "Mara Quinn"));
        assert!(matches!(&recent[2], Recent::Album(a) if a.key == album.key));
        assert!(matches!(&recent[3], Recent::Song(t) if t.id == "a"));
        assert_eq!(library.recent_searches(2).unwrap().len(), 2);

        library.forget_search("artist", "Mara Quinn").unwrap();
        assert_eq!(library.recent_searches(10).unwrap().len(), 3);

        // Only the newest are kept.
        for i in 0..RECENT_KEPT + 5 {
            library
                .remember_search("words", &format!("search {i}"))
                .unwrap();
        }
        let recent = library.recent_searches(100).unwrap();
        assert_eq!(recent.len(), RECENT_KEPT);
        assert_eq!(
            recent[0],
            Recent::Words(format!("search {}", RECENT_KEPT + 4))
        );

        library.clear_searches().unwrap();
        assert!(library.recent_searches(10).unwrap().is_empty());
    }

    #[test]
    fn a_guest_found_in_a_credit_stays_in_recent() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("data")).unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        let track = song(
            &music,
            "a",
            "Duet",
            "Mara Quinn feat. Sol Arden",
            "Pairs",
            1,
        );
        library.upsert(&track).unwrap();
        // The search finds the guest by the credit; no tag is the guest's name alone.
        let found = library.find("Sol Arden", 5).unwrap();
        let guest = found
            .artists
            .iter()
            .find(|a| a.name == "Sol Arden")
            .expect("the guest is found by the credit");
        library.remember_search("artist", &guest.name).unwrap();
        let recent = library.recent_searches(10).unwrap();
        assert!(matches!(&recent[..], [Recent::Artist(a)] if a.name == "Sol Arden"));
    }
}
