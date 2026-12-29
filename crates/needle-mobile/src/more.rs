//! More of Needle for the phone: favorites, folders, history and its numbers, Wrapped,
//! playlists to make and change, radio, and the A-B loop.
use crate::{Needle, NeedleError, PlaylistSaved, Result, Song, log};
use needle_core::{
    audio::{Command, QueueItem},
    model::Playlist,
    query,
};
use std::sync::atomic::Ordering;

#[derive(Clone, uniffi::Record)]
pub struct Folder {
    pub path: String,
    pub name: String,
    /// Songs in it and in its own folders.
    pub songs: u32,
    pub artwork: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct HistoryItem {
    /// The song, while it is still in the library.
    pub song: Option<Song>,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Unix seconds.
    pub started_at: i64,
    pub listened: f64,
    /// Played past half (or four minutes): it counts as a play.
    pub counted: bool,
    /// The link of its small cover as it played (see `Song::cover_url`), for a row with no
    /// `song` (a source's song not in the library): load it as it is; "" when there is none.
    #[uniffi(default = "")]
    pub cover_url: String,
}

#[derive(Clone, uniffi::Record)]
pub struct Ranked {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub plays: u32,
    pub seconds: f64,
    pub song_id: Option<String>,
    pub artwork: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct Day {
    /// `YYYY-MM-DD`, local.
    pub date: String,
    pub seconds: f64,
}

#[derive(Clone, uniffi::Record)]
pub struct Stats {
    pub listens: u32,
    pub plays: u32,
    pub seconds: f64,
    pub songs: u32,
    pub artists: u32,
    pub top_artists: Vec<Ranked>,
    pub top_albums: Vec<Ranked>,
    pub top_songs: Vec<Ranked>,
    pub days: Vec<Day>,
    /// Seconds listened in each hour of the day, 0 to 23.
    pub hours: Vec<f64>,
}

#[derive(Clone, uniffi::Record)]
pub struct Wrapped {
    pub year: i32,
    pub stats: Stats,
    /// Genres by listening time, most first.
    pub genres: Vec<String>,
    pub new_artists: Vec<String>,
    pub busiest_day: Option<Day>,
    pub streak: u32,
    pub peak_hour: Option<u8>,
    /// The year's most played songs, most first.
    pub top_songs: Vec<Song>,
}

#[derive(Clone, uniffi::Record)]
pub struct PlaylistDetail {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The rule of a smart playlist, as typed in search.
    pub rule: Option<String>,
    pub songs: Vec<Song>,
    /// Stored positions of visible occurrences, including repeated songs.
    pub positions: Vec<u32>,
    /// Its own picture, if it has one (else the page shows its songs' covers).
    #[uniffi(default = None)]
    pub artwork: Option<String>,
    /// It lives on a music server: changes to it, and deleting it, go to the server too.
    #[uniffi(default = false)]
    pub server: bool,
    /// The server lets this person only read it: its name and songs cannot change here, and it
    /// cannot be deleted (see `Playlist::read_only`).
    #[uniffi(default = false)]
    pub read_only: bool,
    /// Where it lives, for the mark (the same as a song's): `None` for Needle's own and for a
    /// music server not described yet.
    #[uniffi(default = None)]
    pub source: Option<crate::catalogue::SongSource>,
    /// What can be done to it here. All true for Needle's own playlists. A read-only server
    /// playlist: all false (an edit is saved as a copy). A playlist on Apple Music: only songs
    /// can be added (`can_add_songs`); leave out rename, reorder, remove a song and delete (they
    /// are refused with a line that ends "Do this in Apple Music.").
    #[uniffi(default = true)]
    pub can_rename: bool,
    #[uniffi(default = true)]
    pub can_reorder: bool,
    #[uniffi(default = true)]
    pub can_remove_songs: bool,
    #[uniffi(default = true)]
    pub can_delete: bool,
    #[uniffi(default = true)]
    pub can_add_songs: bool,
}

fn stats(s: needle_core::history::HistoryStats, library: &needle_core::database::Library) -> Stats {
    let artwork = |id: &Option<String>| {
        id.as_ref()
            .and_then(|id| library.track(id).ok().flatten())
            .and_then(|t| t.artwork)
    };
    // A song to play only while its file is there.
    let present = |id: Option<String>| {
        id.filter(|id| library.track(id).ok().flatten().is_some_and(|t| !t.missing))
    };
    // An artist's or album's row has no song: a cover of one of theirs.
    let cover_of = |t: &needle_core::history::HistoryTop| -> Option<String> {
        if t.track_id.is_some() {
            return artwork(&t.track_id);
        }
        let quote = query::quote;
        let rule = if !t.album.is_empty() {
            format!(
                "album = {} and artist = {}",
                quote(&t.album),
                quote(&t.artist)
            )
        } else if !t.artist.is_empty() {
            format!("artist = {}", quote(&t.artist))
        } else {
            return None;
        };
        library
            .available_page(&rule, 0, 20)
            .ok()?
            .into_iter()
            .find_map(|t| t.artwork)
    };
    let ranked = |list: Vec<needle_core::history::HistoryTop>| {
        list.into_iter()
            .map(|t| Ranked {
                artwork: cover_of(&t),
                title: t.title,
                artist: t.artist,
                album: t.album,
                plays: t.plays as u32,
                seconds: t.seconds,
                song_id: present(t.track_id),
            })
            .collect()
    };
    Stats {
        listens: s.listens as u32,
        plays: s.plays as u32,
        seconds: s.seconds,
        songs: s.distinct_tracks as u32,
        artists: s.distinct_artists as u32,
        top_artists: ranked(s.top_artists),
        top_albums: ranked(s.top_albums),
        top_songs: ranked(s.top_tracks),
        days: s
            .days
            .into_iter()
            .map(|d| Day {
                date: d.date,
                seconds: d.seconds,
            })
            .collect(),
        hours: s.hours.into_iter().map(|h| h.seconds).collect(),
    }
}

impl Needle {
    fn songs_matching(&self, rule: &str) -> Result<Vec<Song>> {
        Ok(self
            .library
            .search(rule)?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect())
    }

    pub(crate) fn playlist(&self, id: &str) -> Result<Playlist> {
        self.library
            .playlist_by_id(id)?
            .ok_or_else(|| NeedleError::Failed("That playlist is gone".into()))
    }
}

/// What adding a folder to a playlist did (`add_folder_to_playlist`).
#[derive(Clone, uniffi::Record)]
pub struct FolderAdded {
    /// Songs put at the playlist's end.
    pub added: u32,
    /// Songs of the folder in the playlist already (left where they are).
    pub already: u32,
    /// Songs of the folder whose files are missing (left out).
    pub missing: u32,
    /// Where the playlist was saved, as the other playlist calls say it.
    pub saved: PlaylistSaved,
}

#[uniffi::export]
impl Needle {
    // ---------- Favorites and ratings

    /// Sets a song's stars, 0 to 5 (4 and 5 make a favorite).
    /// A music video of a song: the heart and the stars act on the song's row (one heart for
    /// both); a video with no song in the library has none.
    pub fn rate(&self, id: String, stars: u8) -> Result<()> {
        let id = self.heart_id(&id);
        let stars = stars.min(5) as i64;
        self.library.rate(&id, stars)?;
        // The player's copies too, so the playing song shows its new stars at once.
        self.player.send(Command::Rated(vec![id.clone()], stars));
        self.rated(&id, stars);
        self.plugins.send(needle_core::plugins::PluginEvent::Rated {
            track_id: id,
            stars,
        });
        Ok(())
    }

    /// One selection is one database transaction and one pass over the player's queue.
    pub fn rate_batch(&self, mut ids: Vec<String>, stars: u8) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let known = self.library.known_ids(&ids)?;
        if ids.iter().any(|id| !known.contains(id)) {
            let state = self.player.state();
            let mut videos = std::collections::HashMap::new();
            for item in state.current.iter().chain(state.queue.iter()) {
                videos.entry(item.track.id.as_str()).or_insert(&item.track);
            }
            for id in &mut ids {
                if !known.contains(id)
                    && let Some(track) = videos.get(id.as_str())
                    && let Some(heart) = needle_core::video::heart_id(&self.library, track)
                {
                    *id = heart;
                }
            }
        }
        let stars = stars.min(5) as i64;
        self.library.rate_many(&ids, stars)?;
        self.player.send(Command::Rated(ids.clone(), stars));
        for id in ids {
            self.rated(&id, stars);
            self.plugins.send(needle_core::plugins::PluginEvent::Rated {
                track_id: id,
                stars,
            });
        }
        Ok(())
    }

    /// Makes a song a favorite (five stars), or takes it out of them. A song of a source that
    /// takes likes now (its `can_like`): the heart likes it on the service (one request), and a
    /// song in the library is a favorite too. `Err` with the plain line ("<source> did not take
    /// the like."): put the heart back.
    pub fn toggle_favorite(&self, id: String) -> Result<bool> {
        if let Some(track) = self.like_target(&id) {
            let row = self.library.track(&track.id)?.filter(|t| !t.missing);
            let now = needle_core::likes::liked(&track)
                .unwrap_or_else(|| row.as_ref().is_some_and(|t| t.rating >= 4));
            let liked = !now;
            needle_core::likes::like(&self.plugins, &track, liked)?;
            if let Some(row) = row {
                self.rate(row.id, if liked { 5 } else { 0 })?;
            }
            return Ok(liked);
        }
        let id = self.heart_id(&id);
        let rating = self.library.track(&id)?.map_or(0, |t| t.rating);
        let favorite = rating < 4;
        self.rate(id, if favorite { 5 } else { 0 })?;
        Ok(favorite)
    }

    /// A song's stars now (0 to 5); the song a list or the player holds may be older.
    pub fn rating(&self, id: String) -> u8 {
        let id = self.heart_id(&id);
        self.library
            .track(&id)
            .ok()
            .flatten()
            .map_or(0, |t| t.rating.clamp(0, 5) as u8)
    }

    pub fn is_favorite(&self, id: String) -> bool {
        if let Some(track) = self.like_target(&id)
            && let Some(liked) = needle_core::likes::liked(&track)
        {
            return liked;
        }
        let id = self.heart_id(&id);
        self.library
            .track(&id)
            .ok()
            .flatten()
            .is_some_and(|t| t.rating >= 4)
    }

    pub fn favorites(&self) -> Result<Vec<Song>> {
        self.songs_matching("rating >= 4 order by title")
    }

    /// Songs added in the last 30 days, newest first.
    pub fn recently_added(&self) -> Result<Vec<Song>> {
        self.songs_matching("recent(30d) order by added_at desc")
    }

    // ---------- Folders

    /// The folders inside `path` (a music folder or one of its folders).
    pub fn subfolders(&self, path: String) -> Result<Vec<Folder>> {
        Ok(self
            .library
            .subfolders(&path)?
            .into_iter()
            .map(|f| Folder {
                path: f.path,
                name: f.name,
                songs: f.tracks as u32,
                artwork: f.artwork,
            })
            .collect())
    }

    /// Adds every song of a folder and its own folders (`path`, as the Folders page gives it) to
    /// a playlist's end, in ONE change: one save, one sync to a music server. The order: folder
    /// by folder in path order; inside an album folder (every song numbered) by disc and track,
    /// else by file name. Songs in the playlist already and songs whose files are missing are left
    /// out and counted. Refused with a plain line: a smart playlist ("A smart playlist picks its
    /// own songs"), and a playlist on a service or a music server (it holds only its own songs).
    /// A big folder takes a moment: call it off the main thread.
    pub fn add_folder_to_playlist(&self, id: String, path: String) -> Result<FolderAdded> {
        let done = needle_core::folder_playlist::add_folder_to_playlist(&self.library, &id, &path)?;
        Ok(FolderAdded {
            added: done.added as u32,
            already: done.already as u32,
            missing: done.missing as u32,
            saved: PlaylistSaved::new(done.saved, done.added as u32),
        })
    }

    /// A new playlist from a folder and its own folders; `name` "" gives the folder's own name.
    /// `follow` false: a playlist of its songs now (in the order of `add_folder_to_playlist`).
    /// `follow` true: a smart playlist with the folder's rule (`path starts with "<path>/"`), so
    /// songs that come into the folder later join by themselves. Its id. A big folder takes a
    /// moment: call it off the main thread.
    pub fn new_playlist_from_folder(
        &self,
        path: String,
        name: String,
        follow: bool,
    ) -> Result<String> {
        Ok(needle_core::folder_playlist::new_playlist_from_folder(
            &self.library,
            &path,
            &name,
            follow,
        )?)
    }

    /// Read the songs of an account playlist whose songs wait (`Playlist.songs_waiting`) now,
    /// when it is opened or played: it goes first, and one read already under way is not read
    /// twice. Returns its id once its songs are there (then read the playlist again); `Err`
    /// with a plain line when they cannot be read now (the source asked Needle to wait, no
    /// network). A playlist that does not wait returns at once. Waits up to a minute: call it
    /// off the main thread.
    pub fn read_server_playlist(&self, id: String) -> Result<String> {
        self.plugins.read_playlist_now(&self.library, &id)?;
        Ok(id)
    }

    /// These songs show now (library ids): their covers are fetched before the others that
    /// wait (an account's songs get their covers a few at a time).
    pub fn want_covers(&self, ids: Vec<String>) {
        needle_core::cover_line::want(&ids);
    }

    /// Every song in a folder and its own folders, by path.
    pub fn folder_songs(&self, path: String) -> Result<Vec<Song>> {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        self.songs_matching(&format!(
            "path starts with {} order by path",
            query::quote(&prefix)
        ))
    }

    // ---------- History, numbers, and Wrapped

    pub fn history(&self, offset: u32, limit: u32) -> Result<Vec<HistoryItem>> {
        let listens = self
            .library
            .history_page(offset as usize, limit.min(500) as usize)?;
        let ids: Vec<String> = listens.iter().map(|l| l.track_id.clone()).collect();
        let tracks = self.library.tracks_by_ids(&ids)?;
        Ok(listens
            .into_iter()
            .map(|l| HistoryItem {
                song: tracks
                    .iter()
                    .find(|t| t.id == l.track_id && !t.missing)
                    .map(Song::from),
                title: l.title,
                artist: l.artist,
                album: l.album,
                started_at: l.started_at,
                listened: l.listened_seconds,
                counted: l.qualified,
                cover_url: l.cover,
            })
            .collect())
    }

    /// Listening numbers over the last `days` days, or all time with none.
    pub fn stats(&self, days: Option<u32>) -> Result<Stats> {
        let since = days.map(|d| chrono::Utc::now().timestamp() - d as i64 * 86_400);
        Ok(stats(self.library.history_stats(since)?, &self.library))
    }

    pub fn wrapped_years(&self) -> Result<Vec<i32>> {
        Ok(self.library.listening_years()?)
    }

    pub fn wrapped(&self, year: i32) -> Result<Wrapped> {
        let w = self.library.wrapped(year)?;
        let top_songs = w
            .top_track_ids
            .iter()
            .filter_map(|id| w.tracks.get(id))
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect();
        Ok(Wrapped {
            year: w.year,
            stats: stats(w.stats, &self.library),
            genres: w.genres.into_iter().map(|(g, _)| g).collect(),
            new_artists: w.new_artists.into_iter().map(|a| a.artist).collect(),
            busiest_day: w.busiest_day.map(|d| Day {
                date: d.date,
                seconds: d.seconds,
            }),
            streak: w.streak as u32,
            peak_hour: w.peak_hour,
            top_songs,
        })
    }

    // ---------- Playlists

    pub fn playlist_detail(&self, id: String) -> Result<PlaylistDetail> {
        let playlist = self.playlist(&id)?;
        let (songs, positions) = if playlist.query.is_some() || playlist.rules.is_some() {
            let songs: Vec<_> = self
                .library
                .playlist_tracks(&playlist)?
                .iter()
                .filter(|t| !t.missing)
                .map(Song::from)
                .collect();
            let positions = (0..songs.len() as u32).collect();
            (songs, positions)
        } else {
            let tracks: std::collections::HashMap<_, _> = self
                .library
                .tracks_by_ids(&playlist.track_ids)?
                .into_iter()
                .map(|t| (t.id.clone(), t))
                .collect();
            playlist
                .track_ids
                .iter()
                .enumerate()
                .filter_map(|(i, id)| {
                    tracks
                        .get(id)
                        .filter(|t| !t.missing)
                        .map(|t| (Song::from(t), i as u32))
                })
                .unzip()
        };
        let can = crate::playlist_can(&playlist);
        Ok(PlaylistDetail {
            source: crate::playlist_source(&playlist),
            can_rename: can.rename,
            can_reorder: can.reorder,
            can_remove_songs: can.remove_songs,
            can_delete: can.delete,
            can_add_songs: can.add_songs,
            server: playlist.server.is_some(),
            read_only: crate::read_only(&playlist),
            artwork: playlist.cover.clone(),
            id: playlist.id,
            name: playlist.name,
            description: playlist.description,
            rule: playlist.query,
            songs,
            positions,
        })
    }

    /// Makes a playlist: of `songs`, or with `rule` a smart one. Returns its id.
    pub fn create_playlist(
        &self,
        name: String,
        description: String,
        songs: Vec<String>,
        rule: Option<String>,
    ) -> Result<String> {
        let playlist = Playlist {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.trim().to_string(),
            description: description.trim().to_string(),
            query: rule.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()),
            track_ids: songs,
            updated_at: chrono::Utc::now().timestamp(),
            ..Default::default()
        };
        self.library.save_playlist(&playlist)?;
        Ok(playlist.id)
    }

    /// Renames a playlist, changes its words, or (for a smart one) its rule. `before_name` and
    /// `before_description` are what the editor showed at first: only what the person changed
    /// is saved, so a change a sync made meanwhile (a rename on the server) is not undone.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_playlist(
        &self,
        id: String,
        name: String,
        description: String,
        rule: Option<String>,
        before_name: String,
        before_description: String,
    ) -> Result<PlaylistSaved> {
        let mut playlist = self.playlist(&id)?;
        if name.trim() != before_name.trim() {
            playlist.name = name.trim().to_string();
        }
        if description.trim() != before_description.trim() {
            playlist.description = description.trim().to_string();
        }
        if playlist.query.is_some() {
            playlist.query = rule.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
            playlist.rules = None;
        }
        playlist.updated_at = chrono::Utc::now().timestamp();
        let saved = self.library.save_playlist_saved(&playlist)?;
        Ok(PlaylistSaved::new(saved, 0))
    }

    /// Adds songs at the end. Says where they went (a copy, when the server's playlist changed
    /// meanwhile or is read-only there).
    pub fn add_to_playlist(&self, id: String, songs: Vec<String>) -> Result<PlaylistSaved> {
        let mut playlist = self.playlist(&id)?;
        if playlist.query.is_some() {
            return Err(NeedleError::Failed(
                "A smart playlist picks its own songs".into(),
            ));
        }
        let count = songs.len() as u32;
        // A music video playing or queued (no library row): kept for playlists first.
        let state = self.player.state();
        for id in &songs {
            if self.library.track(id)?.is_none()
                && let Some(item) = state
                    .current
                    .iter()
                    .chain(state.queue.iter())
                    .find(|i| i.track.id == *id && needle_core::video::is_video(&i.track))
            {
                self.library.keep_playlist_video(&item.track)?;
            }
        }
        playlist.track_ids.extend(songs);
        playlist.updated_at = chrono::Utc::now().timestamp();
        let saved = self.library.save_playlist_saved(&playlist)?;
        Ok(PlaylistSaved::new(saved, count))
    }

    /// Takes out the song at `index`; `song` is the song the screen showed there. When the
    /// playlist changed meanwhile (a sync), nothing is taken out.
    pub fn remove_from_playlist(
        &self,
        id: String,
        index: u32,
        song: String,
    ) -> Result<PlaylistSaved> {
        let mut playlist = self.playlist(&id)?;
        changed_meanwhile(&playlist, index, &song)?;
        if (index as usize) < playlist.track_ids.len() {
            playlist.track_ids.remove(index as usize);
            playlist.updated_at = chrono::Utc::now().timestamp();
            let saved = self.library.save_playlist_saved(&playlist)?;
            return Ok(PlaylistSaved::new(saved, 1));
        }
        Ok(PlaylistSaved::unchanged(id))
    }

    /// Moves the song at `from` to `to`; `song` is the song the screen showed at `from`.
    pub fn move_in_playlist(
        &self,
        id: String,
        from: u32,
        to: u32,
        song: String,
    ) -> Result<PlaylistSaved> {
        let mut playlist = self.playlist(&id)?;
        changed_meanwhile(&playlist, from, &song)?;
        let (from, to) = (from as usize, to as usize);
        if from < playlist.track_ids.len() && to < playlist.track_ids.len() {
            let song = playlist.track_ids.remove(from);
            playlist.track_ids.insert(to, song);
            playlist.updated_at = chrono::Utc::now().timestamp();
            let saved = self.library.save_playlist_saved(&playlist)?;
            return Ok(PlaylistSaved::new(saved, 0));
        }
        Ok(PlaylistSaved::unchanged(id))
    }

    pub fn delete_playlist(&self, id: String) -> Result<()> {
        let cover = self
            .library
            .playlists()?
            .into_iter()
            .find(|p| p.id == id)
            .and_then(|p| p.cover);
        self.library.delete_playlist(&id)?;
        // Its own picture goes with it.
        if let Some(cover) = cover {
            self.library.forget_playlist_picture(&cover);
        }
        Ok(())
    }

    /// Whether a smart playlist's rule is one Needle understands (`None`), or what is wrong.
    pub fn check_rule(&self, rule: String) -> Option<String> {
        query::compile(&rule, chrono::Utc::now().timestamp())
            .err()
            .map(|e| format!("{e:#}"))
    }

    // ---------- Radio and the loop

    /// Plays a station that sounds like this song: it first, then songs that flow from it.
    pub fn start_radio(&self, id: String) -> Result<()> {
        let Some(track) = self.library.track(&id)? else {
            return Err(NeedleError::Failed(
                "That song is not in the library".into(),
            ));
        };
        if track.missing {
            return Err(NeedleError::Failed(
                "That song's file is gone, so it cannot start a radio".into(),
            ));
        }
        let (library, player) = (self.library.clone(), self.player.clone());
        let notices = self.plugin_state.clone();
        self.measuring.store(true, Ordering::SeqCst);
        let measuring = self.measuring.clone();
        std::thread::spawn(move || {
            let station = library.radio(std::slice::from_ref(&track), 49);
            measuring.store(false, Ordering::SeqCst);
            match station {
                Ok(songs) => {
                    let items = std::iter::once(track)
                        .chain(songs)
                        .map(|track| QueueItem {
                            track: track.into(),
                            reason: "Radio".into(),
                        })
                        .collect();
                    player.send(Command::Play(items));
                }
                Err(e) => {
                    log(true, &format!("Radio: {e:#}"));
                    notices
                        .notices
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(crate::plugins::Notice::Message {
                            text: "Needle could not make a radio from this song.".into(),
                        });
                }
            }
        });
        self.measure_in_background();
        Ok(())
    }

    /// A station from an artist's songs, with others that sound like them.
    pub fn start_artist_radio(&self, name: String) {
        let (library, player) = (self.library.clone(), self.player.clone());
        std::thread::spawn(move || match library.artist_radio(&name, 50) {
            Ok(songs) => {
                let items = songs
                    .into_iter()
                    .map(|track| QueueItem {
                        track: track.into(),
                        reason: "Radio".into(),
                    })
                    .collect();
                player.send(Command::Play(items));
            }
            Err(e) => log(true, &format!("Artist radio: {e:#}")),
        });
        self.measure_in_background();
    }

    /// How many songs are measured for radio, of how many.
    pub fn measured(&self) -> Vec<u32> {
        let (done, all) = self.library.measured_count().unwrap_or((0, 0));
        vec![done as u32, all as u32]
    }

    /// Measures how songs sound, in the background, a few at a time, for radio.
    pub fn measure_in_background(&self) {
        if self.analysing.swap(true, Ordering::SeqCst) {
            return;
        }
        let (library, analysing) = (self.library.clone(), self.analysing.clone());
        std::thread::spawn(move || {
            loop {
                let batch = library.unmeasured(20).unwrap_or_default();
                if batch.is_empty() {
                    break;
                }
                for track in batch {
                    // One that cannot be measured is stored as such, so it is not tried again.
                    let features = needle_core::radio::analyze(&track).unwrap_or(
                        needle_core::radio::Features {
                            version: needle_core::radio::VERSION,
                            ..Default::default()
                        },
                    );
                    let _ = library.save_features(&track.id, &features);
                }
            }
            analysing.store(false, Ordering::SeqCst);
        });
    }

    /// Repeats the stretch from `start` to `end` seconds of the song playing; `None` stops it.
    pub fn set_loop(&self, start: Option<f64>, end: Option<f64>) {
        let range = start.zip(end).filter(|(a, b)| b > a);
        self.player.send(Command::Loop(range));
    }

    pub fn loop_range(&self) -> Vec<f64> {
        self.player
            .state()
            .loop_range
            .map_or(vec![], |(a, b)| vec![a, b])
    }
}

/// The song a screen showed at `index` is not there now: the playlist changed since the
/// screen read it (a sync brought or took songs), so its places are not the ones meant.
fn changed_meanwhile(
    playlist: &needle_core::model::Playlist,
    index: u32,
    song: &str,
) -> Result<()> {
    if playlist.track_ids.get(index as usize).map(String::as_str) != Some(song) {
        return Err(NeedleError::Failed(
            "The playlist changed. Try again.".into(),
        ));
    }
    Ok(())
}

impl Needle {
    /// The song a heart on `id` likes on its source's account, when its source takes likes now
    /// (see `needle_core::likes`): a library row, a queue item (a music video: its song), or a
    /// catalogue key `<source id>:<service id>` of a song its source's answers gave.
    pub(crate) fn like_target(&self, id: &str) -> Option<needle_core::model::Track> {
        let track = self
            .library
            .track(id)
            .ok()
            .flatten()
            .or_else(|| {
                let state = self.player.state();
                let item = state
                    .current
                    .iter()
                    .chain(state.queue.iter())
                    .find(|i| i.track.id == id)?
                    .track
                    .clone()
                    .into_track();
                if needle_core::video::is_video(&item) {
                    needle_core::video::other_version(&item)
                } else {
                    Some(item)
                }
            })
            .or_else(|| {
                let (source, service) = needle_core::catalogue::parse_catalogue_id(id)?;
                needle_core::catalogue::seen_song(source, service)
                    .map(|song| needle_core::catalogue::song_track(&song))
            })?;
        needle_core::likes::target(&track).map(|_| track)
    }

    /// The library id a heart or stars on `id` act on: its own row, else (a music video playing
    /// or queued) its song's row; else `id` itself (nothing happens to it).
    pub(crate) fn heart_id(&self, id: &str) -> String {
        if self.library.track(id).ok().flatten().is_some() {
            return id.to_string();
        }
        let state = self.player.state();
        state
            .current
            .iter()
            .chain(state.queue.iter())
            .find(|i| i.track.id == id)
            .and_then(|i| needle_core::video::heart_id(&self.library, &i.track))
            .unwrap_or_else(|| id.to_string())
    }
}
