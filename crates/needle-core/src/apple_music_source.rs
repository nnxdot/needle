//! Apple Music as a catalogue source built into Needle, id [`ID`]: search, albums, artists,
//! playlists, a home page (recently played, recommendations), the listener's library, and its
//! songs, which an outside player plays ([`PLAYER`]; see `crate::outside`). It is stream-only.
//!
//! The developer token comes from a provider the app registers ([`start`]); the core holds no
//! key and signs nothing. The listener's Music User Token and storefront are kept with Needle's
//! secrets (the system's store), set by [`AppleMusicSource::sign_in`] after the app's sign-in
//! and cleared by [`AppleMusicSource::sign_out`]. The library's songs are copied into library
//! rows as a music server's are: at sign-in, at start (at most every 30 minutes), and on
//! "Update now"; a song gone from the listener's library is marked missing.
//!
//! The listener's library playlists come into Needle as a music server's playlists do (see
//! `crate::server_playlists`), synced with the library. Apple lets other apps only add songs at
//! a playlist's end: so each is `append_only`, songs added in Needle go to Apple (and wait for
//! the network when it is gone, as a server playlist's changes do), and renaming, reordering,
//! removing songs and deleting are refused with a line that ends "Do this in Apple Music."
//!
//! The source's mark: the apps draw Apple's own Apple Music mark for a built-in source with this
//! id ([`MARK_PLACEHOLDER`]); the core draws none.
use super::{AmAlbum, AmArtist, AmItem, AmPlaylist, AmSong, AppleMusic, Kind as AmKind};
use crate::server_playlists::{self, Listed, Remote, Server, ServerError};
use crate::{
    catalogue::{
        AlbumPage, ArtistPage, Capabilities, Catalogue, CatalogueAlbum, CatalogueArtist,
        CatalogueInfo, CataloguePlaylist, CatalogueSong, Change, HomePage, ItemSource, Kind,
        LibraryPage, PlaylistPage, SearchResults, Seed, Shelf, SignIn, Stream,
    },
    database::Library,
    sources::{self, Synced},
};
use anyhow::{Result, bail};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, LazyLock, Mutex, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// The source's id (and the prefix of its songs' library paths).
pub const ID: &str = "apple-music";
/// The outside player that plays its songs; each app registers its own under this name.
pub const PLAYER: &str = "apple-music";
pub const NAME: &str = "Apple Music";
/// What the apps draw as this source's mark: their own copy of Apple's Apple Music mark, used
/// as Apple's identity rules say (the coordinator checks them first). The core gives no mark.
pub const MARK_PLACEHOLDER: &str = "apple-music";
/// The owner of the secrets kept for the sign-in.
const SECRETS: &str = "apple-music";
const USER_TOKEN: &str = "user-token";
const STOREFRONT: &str = "storefront";
/// The library songs the last sync brought (only these can go missing at the next).
const SYNCED_KEY: &str = "apple-music-synced";
/// The least time between two syncs at start.
pub const SYNC_EVERY: i64 = 30 * 60;
/// Search results of each kind on a page.
const SEARCH_PAGE: u32 = 25;
/// Library and playlist songs on a page.
const LIST_PAGE: u32 = 100;
/// Top songs on an artist page (all of them: [`AppleMusicSource::artist_songs`]).
const TOP_SONGS: usize = 20;

/// Where the sign-in and the library stand, for the apps.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Status {
    pub signed_in: bool,
    pub storefront: String,
    /// Library songs in Needle (not counting missing ones).
    pub songs: usize,
    /// When the library was last synced (Unix seconds).
    pub last_sync: Option<i64>,
    pub syncing: bool,
    /// The last sync's problem, in plain words.
    pub error: Option<String>,
    /// This system has a player for its songs (the app registered one).
    pub has_player: bool,
}

pub struct AppleMusicSource {
    client: AppleMusic,
    library: Library,
    syncing: AtomicBool,
    error: Mutex<Option<String>>,
    /// Playlist changes made in Needle are on their way (one send at a time).
    sending: AtomicBool,
    /// A later try of changes that waited for the network is set, and how many tries in a
    /// row found none.
    retry_set: AtomicBool,
    retries: AtomicUsize,
}

static CURRENT: RwLock<Option<Arc<AppleMusicSource>>> = RwLock::new(None);

/// What the source tells the apps (the bridge passes it on with its other notices).
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// One plain line for the listener.
    Message(String),
    /// Songs or playlists changed: lists read again.
    LibraryChanged,
}

type Notifier = Arc<dyn Fn(Notice) + Send + Sync>;
static NOTIFY: RwLock<Option<Notifier>> = RwLock::new(None);

/// Where the source's notices go (the bridge sets it).
pub fn set_notifier(notify: impl Fn(Notice) + Send + Sync + 'static) {
    *NOTIFY.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(notify));
}

fn tell(notice: Notice) {
    let notify = NOTIFY.read().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(notify) = notify {
        notify(notice);
    }
}

/// Minutes until playlist changes that found no network try again: after the first failed try,
/// the second, and so on; then every hour (as a music server's playlists do).
const RETRY_MINUTES: [u64; 4] = [1, 5, 15, 60];

/// Start Apple Music: the source with the kept sign-in, its player's name, its songs' way to
/// the outside player; and a sync when the last one is over [`SYNC_EVERY`] old. `tokens` gives
/// the developer token (the app's provider). Starting again replaces it.
pub fn start(
    library: &Library,
    tokens: impl super::TokenProvider + 'static,
) -> Arc<AppleMusicSource> {
    let storefront = kept(STOREFRONT).unwrap_or_else(|| "us".into());
    let client = AppleMusic::new(tokens, &storefront);
    client.set_user_token(kept(USER_TOKEN));
    let source = AppleMusicSource::with_client(library, client);
    source.install();
    if source.client.signed_in() && source.sync_due() {
        source.sync_soon();
    }
    source
}

/// The running source, when the app started it.
pub fn current() -> Option<Arc<AppleMusicSource>> {
    CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The kept Music User Token, for the app's player (its page's `configure`). Never log it.
pub fn kept_user_token() -> Option<String> {
    kept(USER_TOKEN)
}

fn kept(key: &str) -> Option<String> {
    crate::secret_store::get(SECRETS, key)
        .ok()
        .flatten()
        .filter(|v| !v.trim().is_empty())
}

/// Its songs play in the outside player [`PLAYER`], which the listener knows as [`NAME`]; its
/// items carry its name and kind; its playlists refuse what Apple refuses, with Apple's line.
fn link_player() {
    crate::outside::set_player_name(PLAYER, NAME);
    crate::outside::set_source_player(ID, PLAYER, stream_id);
    crate::catalogue::describe_sources([mark()]);
    server_playlists::set_refusals(ID, refusal_line);
}

/// The player's id for a song of this source: a library-only song ("i.…") is a
/// "library-song", anything else a catalogue "song" (see `outside::LoadRequest`).
pub fn stream_id(id: &str) -> Option<String> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    Some(if id.starts_with("i.") {
        format!("library-song:{id}")
    } else {
        format!("song:{id}")
    })
}

impl AppleMusicSource {
    /// Every song of an artist (for Play and Shuffle of the whole artist), most played first:
    /// Apple's whole top-songs list (600 to 1,000 for a big artist), cut at
    /// [`crate::catalogue::ARTIST_SONGS_MOST`]. A library artist ("r.…") is its catalogue
    /// artist. Also `Catalogue::artist_songs`.
    pub fn all_artist_songs(&self, id: &str) -> Result<Vec<CatalogueSong>> {
        let id = if id.starts_with("r.") {
            self.client
                .library_artist_catalog_id(id)?
                .ok_or_else(|| anyhow::anyhow!("This artist is only in your Apple Music library"))?
        } else {
            id.to_string()
        };
        let mut all = songs(&self.client.artist_songs(&id)?);
        all.truncate(crate::catalogue::ARTIST_SONGS_MOST);
        Ok(all)
    }

    fn with_client(library: &Library, client: AppleMusic) -> Arc<Self> {
        Arc::new(Self {
            client,
            library: library.clone(),
            syncing: AtomicBool::new(false),
            error: Mutex::new(None),
            sending: AtomicBool::new(false),
            retry_set: AtomicBool::new(false),
            retries: AtomicUsize::new(0),
        })
    }

    /// Make it one of the catalogue sources, the one [`current`] gives, and its songs the
    /// outside player's.
    fn install(self: &Arc<Self>) {
        link_player();
        crate::catalogue::register(self.clone());
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(self.clone());
        // Changes made in Needle to its playlists go to Apple from here.
        let me = Arc::downgrade(self);
        server_playlists::set_source_handler(ID, move |_| {
            if let Some(source) = me.upgrade() {
                source.send_soon();
            }
        });
        // A network back: changes that waited for it go.
        let me = Arc::downgrade(self);
        crate::network::on_change(move || {
            if let Some(source) = me.upgrade()
                && server_playlists::pending(&source.library, ID).unwrap_or(false)
            {
                source.send_soon();
            }
        });
    }

    pub fn client(&self) -> &AppleMusic {
        &self.client
    }

    /// The app's sign-in finished: keep the listener's token (and storefront, when the app
    /// knows it; else it is asked), and sync the library.
    pub fn sign_in(self: &Arc<Self>, user_token: &str, storefront: Option<&str>) -> Result<()> {
        let token = user_token.trim();
        if token.is_empty() {
            bail!("The Apple Music sign-in gave no token");
        }
        crate::secret_store::set(SECRETS, USER_TOKEN, token)?;
        self.client.set_user_token(Some(token.to_string()));
        if let Some(storefront) = storefront.map(str::trim).filter(|s| !s.is_empty()) {
            crate::secret_store::set(SECRETS, STOREFRONT, storefront)?;
            self.client.set_storefront(storefront);
        }
        self.sync_soon();
        Ok(())
    }

    /// Sign out: the kept token goes, the library's Apple Music songs are marked missing, and
    /// its playlists leave Needle (as a music server's do; signing in again brings them back).
    pub fn sign_out(&self) -> Result<()> {
        crate::secret_store::delete(SECRETS, USER_TOKEN)?;
        self.client.set_user_token(None);
        server_playlists::signing_out(&self.library, ID, true);
        let forgot = server_playlists::forget(&self.library, ID);
        server_playlists::signing_out(&self.library, ID, false);
        forgot?;
        sources::forget(&self.library, ID)?;
        tell(Notice::LibraryChanged);
        Ok(())
    }

    pub fn status(&self) -> Status {
        let (songs, last_sync) = sources::status(&self.library, ID);
        Status {
            signed_in: self.client.signed_in(),
            storefront: self.client.storefront(),
            songs,
            last_sync,
            syncing: self.syncing.load(Ordering::SeqCst),
            error: self.error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
            has_player: crate::outside::has_player(PLAYER),
        }
    }

    pub fn sync_due(&self) -> bool {
        let (_, last) = sources::status(&self.library, ID);
        last.is_none_or(|at| chrono::Utc::now().timestamp() - at >= SYNC_EVERY)
    }

    /// "Update now": sync on a thread of its own (once at a time), then fetch new covers.
    pub fn sync_soon(self: &Arc<Self>) {
        if !self.client.signed_in() || self.syncing.swap(true, Ordering::SeqCst) {
            return;
        }
        let source = self.clone();
        std::thread::spawn(move || {
            let result = source.sync();
            source.syncing.store(false, Ordering::SeqCst);
            let mut covers = vec![];
            let error = match result {
                Ok(synced) => {
                    covers = synced.covers;
                    // The playlists, with the songs the library sync just brought.
                    match source.sync_playlists(false) {
                        Ok(report) => {
                            covers.extend(report.covers.iter().cloned());
                            source.after_playlists(&report);
                            None
                        }
                        Err(error) => Some(error),
                    }
                }
                Err(error) => Some(error),
            };
            *source.error.lock().unwrap_or_else(|e| e.into_inner()) =
                error.as_ref().map(|e| format!("{e:#}"));
            if let Some(error) = error {
                crate::logfile::warn(format!("Apple Music sync: {error:#}"));
            }
            tell(Notice::LibraryChanged);
            if !covers.is_empty()
                && sources::fetch_covers(&source.library, &covers, || tell(Notice::LibraryChanged))
                    > 0
            {
                tell(Notice::LibraryChanged);
            }
        });
    }

    /// Bring the listener's Apple Music playlists in step with Needle's copies of them; with
    /// `only_edited`, only send the songs added in Needle (and let playlists gone from Apple
    /// go). Blocking.
    pub fn sync_playlists(&self, only_edited: bool) -> Result<server_playlists::Report> {
        if !self.client.signed_in() {
            bail!(super::AppleMusicError::NotSignedIn);
        }
        let server = Playlists::new(&self.client, &self.library);
        server_playlists::sync(&self.library, ID, &server, only_edited)
    }

    /// Tell what a playlist sync did, and try again later what waits for the network.
    fn after_playlists(self: &Arc<Self>, report: &server_playlists::Report) {
        for note in &report.notes {
            tell(Notice::Message(format!("{NAME}: {note}.")));
        }
        if report.waiting {
            let first = self.retries.fetch_add(1, Ordering::SeqCst) == 0;
            if first {
                for wait in &report.waits {
                    tell(Notice::Message(format!("{NAME}: {wait}.")));
                }
            }
            self.retry_later();
        } else {
            self.retries.store(0, Ordering::SeqCst);
        }
        if report.changed() {
            tell(Notice::LibraryChanged);
        }
    }

    /// Send the playlist changes made in Needle, two seconds from now (a run of quick edits
    /// goes as one), on a thread of its own.
    pub fn send_soon(self: &Arc<Self>) {
        if !self.client.signed_in() || self.sending.swap(true, Ordering::SeqCst) {
            return;
        }
        let source = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(2));
            source.sending.store(false, Ordering::SeqCst);
            if !server_playlists::pending(&source.library, ID).unwrap_or(true) {
                source.retries.store(0, Ordering::SeqCst);
                return;
            }
            match source.sync_playlists(true) {
                Ok(report) => {
                    source.after_playlists(&report);
                    if !report.covers.is_empty() {
                        sources::fetch_covers(&source.library, &report.covers, || {});
                    }
                }
                Err(error) => {
                    crate::logfile::warn(format!("Apple Music playlists: {error:#}"));
                    source.retry_later();
                }
            }
        });
    }

    /// Changes wait for the network: try again later (once; the wait grows with each try).
    fn retry_later(self: &Arc<Self>) {
        if self.retry_set.swap(true, Ordering::SeqCst) {
            return;
        }
        let tries = self.retries.load(Ordering::SeqCst).max(1);
        let wait = RETRY_MINUTES[tries.min(RETRY_MINUTES.len()) - 1];
        let source = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(60 * wait));
            source.retry_set.store(false, Ordering::SeqCst);
            source.send_soon();
        });
    }

    /// Bring the library's Apple Music songs in step with the listener's Apple Music library:
    /// every page, at the client's page size and pace. Songs the listener added in Needle (and
    /// not to their Apple Music library) stay as they are.
    pub fn sync(&self) -> Result<Synced> {
        if !self.client.signed_in() {
            bail!(super::AppleMusicError::NotSignedIn);
        }
        if kept(STOREFRONT).is_none()
            && let Ok(storefront) = self.client.listener_storefront()
        {
            self.client.set_storefront(&storefront.id);
            let _ = crate::secret_store::set(SECRETS, STOREFRONT, &storefront.id);
        }
        let songs = self.client.all_library_songs()?;
        let list: Vec<sources::Song> = songs.iter().map(source_song).collect();
        let ids: HashSet<String> = list.iter().map(|s| sources::track_id(ID, &s.id)).collect();
        let before: HashSet<String> = self.library.get_json(SYNCED_KEY)?.unwrap_or_default();
        // Rows of this source that no sync brought: added in Needle.
        let added_here: Vec<String> = self
            .library
            .search(&sources::rule(ID))?
            .into_iter()
            .filter(|t| !t.missing && !before.contains(&t.id) && !ids.contains(&t.id))
            .map(|t| t.id)
            .collect();
        let mut synced = sources::apply(&self.library, ID, &list)?;
        if !added_here.is_empty() {
            let db = self.library.connection()?;
            for id in &added_here {
                db.execute("UPDATE tracks SET missing=0 WHERE id=?", [id])?;
            }
            synced.gone = synced.gone.saturating_sub(added_here.len());
        }
        self.library.set_json(SYNCED_KEY, &ids)?;
        Ok(synced)
    }
}

/// The plain line for a change Apple's API does not let other apps make.
pub fn refusal_line(change: Change) -> String {
    let what = match change {
        Change::RemoveFromLibrary => "remove songs or albums from your Apple Music library",
        Change::DeletePlaylist => "delete Apple Music playlists",
        Change::RenamePlaylist => "rename Apple Music playlists",
        Change::RemoveFromPlaylist => "take songs out of Apple Music playlists",
        Change::ReorderPlaylist => "change the order of Apple Music playlists",
        Change::RemoveFavourite => "take songs out of your Apple Music favourites",
    };
    format!("Apple Music does not let other apps {what}. Do this in Apple Music.")
}

/// Songs just added to a playlist on Apple, which Apple may take a while to show: by playlist
/// id, their ids and when. Shown as there meanwhile, so a sync does not take them back out.
type Added = HashMap<String, (Vec<String>, Instant)>;
static ADDED: LazyLock<Mutex<Added>> = LazyLock::new(Default::default);
/// How long songs just added are shown before Apple does.
const ADDED_SHOWN_FOR: Duration = Duration::from_secs(30 * 60);

/// The songs added in Needle that Apple does not show yet, at the end of `songs`.
fn with_added(playlist: &str, songs: &mut Vec<sources::Song>) {
    let mut added = ADDED.lock().unwrap_or_else(|e| e.into_inner());
    let Some((ids, at)) = added.get(playlist) else {
        return;
    };
    if at.elapsed() > ADDED_SHOWN_FOR {
        added.remove(playlist);
        return;
    }
    let shown: HashSet<&str> = songs.iter().map(|s| s.id.as_str()).collect();
    let missing: Vec<String> = ids
        .iter()
        .filter(|id| !shown.contains(id.as_str()))
        .cloned()
        .collect();
    if missing.is_empty() {
        added.remove(playlist);
        return;
    }
    for id in missing {
        songs.push(sources::Song {
            title: id.clone(),
            id,
            ..Default::default()
        });
    }
}

/// How a request's failure counts for a playlist sync: "no" from Apple, or no answer (the
/// change waits and is sent again).
fn server_error(error: super::AppleMusicError) -> ServerError {
    use super::AppleMusicError as E;
    match error {
        E::NoNetwork(_)
        | E::RateLimited { .. }
        | E::ServerFailed(_)
        | E::NotSignedIn
        | E::NoDeveloperToken(_)
        | E::DeveloperTokenRefused => ServerError::Unreachable(error.to_string()),
        other => ServerError::Refused(other.to_string()),
    }
}

/// The listener's Apple Music library playlists, as a server that keeps playlists.
struct Playlists<'a> {
    client: &'a AppleMusic,
    /// What the list said of each, for its name and words.
    listed: Mutex<HashMap<String, AmPlaylist>>,
    /// Which library this is for (songs just added are kept by library and playlist).
    library: String,
}

impl<'a> Playlists<'a> {
    fn new(client: &'a AppleMusic, library: &Library) -> Self {
        Self {
            client,
            listed: Mutex::default(),
            library: library.directory.to_string_lossy().into_owned(),
        }
    }

    /// The key songs just added to playlist `id` are kept under.
    fn added_key(&self, id: &str) -> String {
        format!("{}\0{id}", self.library)
    }

    fn songs(&self, id: &str) -> Result<Vec<sources::Song>, ServerError> {
        let found = self
            .client
            .all_library_playlist_songs(id)
            .map_err(server_error)?;
        let mut songs: Vec<sources::Song> = found.iter().map(source_song).collect();
        with_added(&self.added_key(id), &mut songs);
        Ok(songs)
    }
}

impl Server for Playlists<'_> {
    fn playlists(&self) -> Result<Vec<Listed>, ServerError> {
        let all = self.client.all_library_playlists().map_err(server_error)?;
        let mut listed = self.listed.lock().unwrap_or_else(|e| e.into_inner());
        listed.clear();
        Ok(all
            .into_iter()
            .map(|p| {
                let entry = Listed {
                    id: p.id.clone(),
                    read_only: !p.can_edit,
                    changed: p.modified.clone(),
                    song_count: None,
                };
                listed.insert(p.id.clone(), p);
                entry
            })
            .collect())
    }

    fn playlist(&self, id: &str) -> Result<Remote, ServerError> {
        let songs = self.songs(id)?;
        let info = self
            .listed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .unwrap_or_default();
        // With songs just added and not shown by Apple yet, it is read every time.
        let waiting = ADDED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&self.added_key(id));
        Ok(Remote {
            id: id.to_string(),
            name: info.name,
            comment: info.description,
            songs,
            unread: vec![],
            read_only: !info.can_edit,
            append_only: true,
            changed: if waiting {
                String::new()
            } else {
                info.modified
            },
            rights: None,
            songs_waiting: false,
            listed_count: 0,
        })
    }

    /// Apple takes only songs added at the end; anything else is refused with its line.
    fn save_playlist(
        &self,
        id: &str,
        name: Option<&str>,
        songs: &[String],
    ) -> Result<(), ServerError> {
        if name.is_some() {
            return Err(ServerError::Refused(refusal_line(Change::RenamePlaylist)));
        }
        let now: Vec<String> = self.songs(id)?.into_iter().map(|s| s.id).collect();
        if !songs.starts_with(&now) {
            let (mut mine, mut theirs) = (songs.to_vec(), now.clone());
            mine.sort();
            theirs.sort();
            let change = if mine == theirs {
                Change::ReorderPlaylist
            } else {
                Change::RemoveFromPlaylist
            };
            return Err(ServerError::Refused(refusal_line(change)));
        }
        let new: Vec<&str> = songs[now.len()..].iter().map(String::as_str).collect();
        if new.is_empty() {
            return Ok(());
        }
        self.client
            .add_to_playlist(id, &new)
            .map_err(server_error)?;
        let mut added = ADDED.lock().unwrap_or_else(|e| e.into_inner());
        let entry = added
            .entry(self.added_key(id))
            .or_insert_with(|| (vec![], Instant::now()));
        entry.0.extend(new.iter().map(|s| s.to_string()));
        entry.1 = Instant::now();
        Ok(())
    }

    fn delete_playlist(&self, _id: &str) -> Result<(), ServerError> {
        Err(ServerError::Refused(refusal_line(Change::DeletePlaylist)))
    }

    /// Apple says nothing that names the listener: nothing waiting is dropped at a new sign-in.
    fn account(&self) -> String {
        String::new()
    }
}

/// A library song as a music server's song, with its catalogue ids and its page (so its row
/// links to its artist and album and has "Open in Apple Music").
fn source_song(song: &AmSong) -> sources::Song {
    sources::Song {
        ids: crate::model::CatalogueIds {
            artist_id: song.artist_id.clone().unwrap_or_default(),
            album_id: song.album_id.clone().unwrap_or_default(),
            web_url: crate::catalogue::web_url(&song.url),
            ..Default::default()
        },
        id: service_id(song),
        title: song.title.clone(),
        artist: song.artist.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        album_artist: song.album_artist.clone(),
        genre: song.genres.first().cloned().unwrap_or_default(),
        year: song.year,
        track: song.track_number,
        disc: song.disc,
        duration: song.duration,
        format: "aac".into(),
        cover: song.cover.clone().unwrap_or_default(),
        cover_id: song
            .artwork
            .as_ref()
            .map(|a| a.template.clone())
            .unwrap_or_default(),
        ..Default::default()
    }
}

/// The id Needle keeps a song by: its catalogue id, or its library id when it has none (a song
/// the listener brought themselves).
fn service_id(song: &AmSong) -> String {
    song.catalog_id.clone().unwrap_or_else(|| song.id.clone())
}

fn mark() -> ItemSource {
    ItemSource {
        id: ID.into(),
        name: NAME.into(),
        mark: None,
        kind: crate::catalogue::SourceKind::BuiltIn,
    }
}

/// A song as a catalogue song. Apple's music videos never come here (the client leaves them
/// out of every list), and `video_id` stays empty: Needle has no Apple Music video playback.
fn song(s: &AmSong) -> CatalogueSong {
    CatalogueSong {
        source: mark(),
        id: service_id(s),
        title: s.title.clone(),
        artist: name_or(&s.artist, &s.album_artist),
        artist_id: s.artist_id.clone().unwrap_or_default(),
        album: s.album.clone(),
        album_id: s.album_id.clone().unwrap_or_default(),
        duration: s.duration,
        cover: s.cover.clone().unwrap_or_default(),
        year: s.year,
        track: s.track_number,
        disc: s.disc,
        format: "aac".into(),
        explicit: s.explicit,
        web_url: crate::catalogue::web_url(&s.url),
        // A song not out yet (a pre-release track) stays in its list, greyed.
        playable: s.playable,
        artists: s.artists.clone(),
        ..Default::default()
    }
}

/// The first name that is not empty.
fn name_or(name: &str, other: &str) -> String {
    if name.trim().is_empty() {
        other.to_string()
    } else {
        name.to_string()
    }
}

/// An album as a catalogue album: by its catalogue id when it has one (so its page is the
/// whole catalogue album), else by its library id ("l.…").
fn album(a: &AmAlbum) -> CatalogueAlbum {
    CatalogueAlbum {
        source: mark(),
        id: a.catalog_id.clone().unwrap_or_else(|| a.id.clone()),
        title: a.title.clone(),
        artist: a.artist.clone(),
        artist_id: a.artist_id.clone().unwrap_or_default(),
        cover: a.cover.clone().unwrap_or_default(),
        year: a.year,
        count: a.track_count,
        web_url: crate::catalogue::web_url(&a.url),
        release: release_of(a),
        artists: vec![],
    }
}

/// What kind of release an Apple album is: a single, an EP (a single whose name says " - EP",
/// or any album that does), a compilation, else an album.
fn release_of(a: &AmAlbum) -> String {
    let title = a.title.trim_end();
    if title.ends_with(" - EP") || title.ends_with("(EP)") {
        "ep"
    } else if a.single {
        "single"
    } else if a.compilation {
        "compilation"
    } else {
        "album"
    }
    .into()
}

fn artist(a: &AmArtist) -> CatalogueArtist {
    CatalogueArtist {
        source: mark(),
        id: a.id.clone(),
        name: a.name.clone(),
        cover: a.cover.clone().unwrap_or_default(),
        web_url: crate::catalogue::web_url(&a.url),
    }
}

/// A library playlist keeps its library id ("p.…"): its songs are read from the library.
fn playlist(p: &AmPlaylist) -> CataloguePlaylist {
    CataloguePlaylist {
        source: mark(),
        id: p.id.clone(),
        title: p.name.clone(),
        owner: p.curator.clone(),
        cover: p.cover.clone().unwrap_or_default(),
        count: 0,
        web_url: crate::catalogue::web_url(&p.url),
    }
}

fn songs(list: &[AmSong]) -> Vec<CatalogueSong> {
    list.iter().map(song).collect()
}

/// A shelf of mixed things (recently played, a recommendation).
fn shelf(title: &str, items: &[AmItem]) -> Shelf {
    let mut shelf = Shelf {
        title: title.into(),
        ..Default::default()
    };
    for item in items {
        match item {
            AmItem::Song(s) => shelf.songs.push(song(s)),
            AmItem::Album(a) => shelf.albums.push(album(a)),
            AmItem::Artist(a) => shelf.artists.push(artist(a)),
            AmItem::Playlist(p) => shelf.playlists.push(playlist(p)),
            // Stations play in Apple's own radio, which Needle does not offer.
            AmItem::Station(_) => {}
        }
    }
    shelf
}

impl Catalogue for AppleMusicSource {
    fn info(&self) -> CatalogueInfo {
        CatalogueInfo {
            id: ID.into(),
            name: NAME.into(),
            capabilities: Capabilities {
                search: true,
                album: true,
                artist: true,
                playlist: true,
                home: true,
                radio: false,
                song: true,
                library: true,
                // Apple Music's videos are left out until part 11 is built for it.
                video: false,
            },
            stream_only: true,
            sign_in: if cfg!(target_os = "ios") {
                SignIn::Platform
            } else {
                SignIn::WebPage
            },
            built_in: true,
            mark: None,
        }
    }

    fn search(&self, query: &str, kinds: &[Kind], page: u32) -> Result<SearchResults> {
        let kinds: Vec<AmKind> = kinds
            .iter()
            .filter_map(|k| match k {
                Kind::Song => Some(AmKind::Songs),
                Kind::Album => Some(AmKind::Albums),
                Kind::Artist => Some(AmKind::Artists),
                Kind::Playlist => Some(AmKind::Playlists),
                // Not asked of Apple Music yet.
                Kind::Video => None,
            })
            .collect();
        let found = self
            .client
            .search(query, &kinds, SEARCH_PAGE, page * SEARCH_PAGE)?;
        Ok(SearchResults {
            videos: vec![],
            more: found.songs.next.is_some()
                || found.albums.next.is_some()
                || found.artists.next.is_some()
                || found.playlists.next.is_some(),
            songs: songs(&found.songs.items),
            albums: found.albums.items.iter().map(album).collect(),
            artists: found.artists.items.iter().map(artist).collect(),
            playlists: found.playlists.items.iter().map(playlist).collect(),
        })
    }

    /// The whole album, every song in one answer. A library album ("l.…") is its catalogue
    /// album when Apple knows one, else its own songs.
    fn album(&self, id: &str) -> Result<AlbumPage> {
        let page = if id.starts_with("l.") {
            self.client.library_album(id)?
        } else {
            self.client.album(id)?
        };
        if page.songs.is_empty() && page.videos_left_out > 0 {
            bail!(
                "This Apple Music album has only music videos, and Needle does not play Apple \
                 Music videos yet."
            );
        }
        let mut whole = album(&page.album);
        whole.count = page.songs.len() as i64;
        Ok(AlbumPage {
            videos: vec![],
            album: whole,
            songs: songs(&page.songs),
        })
    }

    /// The artist whole: every album and single (all pages), top songs, similar artists. A
    /// library artist ("r.…") is its catalogue artist.
    fn artist(&self, id: &str) -> Result<ArtistPage> {
        let id = if id.starts_with("r.") {
            self.client
                .library_artist_catalog_id(id)?
                .ok_or_else(|| anyhow::anyhow!("This artist is only in your Apple Music library"))?
        } else {
            id.to_string()
        };
        let page = self.client.artist(&id)?;
        let with_artist = |a: &AmAlbum| {
            let mut a = album(a);
            if a.artist_id.is_empty() {
                a.artist_id = page.artist.id.clone();
            }
            a
        };
        let mut top = songs(&page.top_songs.items);
        top.truncate(TOP_SONGS);
        Ok(ArtistPage {
            videos: vec![],
            artist: artist(&page.artist),
            songs: top,
            albums: page.albums.iter().map(with_artist).collect(),
            // Apple's own list of singles and EPs: what is on it is one of the two.
            singles: page
                .singles
                .iter()
                .map(|a| {
                    let mut a = with_artist(a);
                    if a.release != "ep" {
                        a.release = "single".into();
                    }
                    a
                })
                .collect(),
            related: page.similar.iter().map(artist).collect(),
            description: page.artist.description.clone(),
            // Apple gives no wide picture for an artist.
            banner: String::new(),
            // All its songs come from `artist_songs`, not from a playlist.
            songs_playlist: None,
            appears_on: page.appears_on.iter().map(album).collect(),
            ..Default::default()
        })
    }

    fn artist_songs(&self, id: &str) -> Result<Vec<CatalogueSong>> {
        self.all_artist_songs(id)
    }

    fn playlist(&self, id: &str, page: u32) -> Result<PlaylistPage> {
        let only = |id: &str| CataloguePlaylist {
            source: mark(),
            id: id.into(),
            ..Default::default()
        };
        if id.starts_with("p.") {
            let found = self
                .client
                .library_playlist_songs(id, LIST_PAGE, page * LIST_PAGE)?;
            // The first page carries the playlist's name and cover.
            let info = if page == 0 {
                self.client
                    .library_playlist(id)
                    .map(|p| playlist(&p))
                    .unwrap_or_else(|_| only(id))
            } else {
                only(id)
            };
            return Ok(PlaylistPage {
                videos: vec![],
                playlist: info,
                more: found.next.is_some(),
                rows: vec![],
                unavailable: 0,
                songs: songs(&found.items),
            });
        }
        if page == 0 {
            let found = self.client.playlist(id)?;
            return Ok(PlaylistPage {
                videos: vec![],
                playlist: playlist(&found.playlist),
                more: found.songs.next.is_some(),
                rows: vec![],
                unavailable: 0,
                songs: songs(&found.songs.items),
            });
        }
        let found = self
            .client
            .playlist_songs(id, LIST_PAGE, page * LIST_PAGE)?;
        Ok(PlaylistPage {
            videos: vec![],
            playlist: only(id),
            more: found.next.is_some(),
            rows: vec![],
            unavailable: 0,
            songs: songs(&found.items),
        })
    }

    fn home(&self) -> Result<HomePage> {
        let recent = self.client.recently_played_songs(30)?;
        let lately = self.client.recently_played(10)?;
        let mut shelves = vec![];
        if !recent.is_empty() {
            shelves.push(Shelf {
                title: "Recently played".into(),
                songs: songs(&recent),
                ..Default::default()
            });
        }
        let lately = shelf("Played lately", &lately);
        if !(lately.albums.is_empty() && lately.playlists.is_empty() && lately.artists.is_empty()) {
            shelves.push(lately);
        }
        for recommendation in self.client.recommendations()? {
            let shelf = shelf(&recommendation.title, &recommendation.items);
            if !(shelf.songs.is_empty()
                && shelf.albums.is_empty()
                && shelf.artists.is_empty()
                && shelf.playlists.is_empty())
            {
                shelves.push(shelf);
            }
        }
        shelves.truncate(crate::catalogue::MAX_SHELVES);
        Ok(HomePage { shelves })
    }

    fn radio(&self, _seed: &Seed) -> Result<Vec<CatalogueSong>> {
        bail!("Apple Music radio is not in Needle")
    }

    /// One song, with its artist's and album's ids. A library song ("i.…") is its catalogue
    /// song when Apple knows one, else the library song itself.
    fn song(&self, id: &str) -> Result<CatalogueSong> {
        if id.starts_with("i.") {
            let own = self.client.library_song(id)?;
            return Ok(match own.catalog_id.as_deref() {
                Some(catalog) => match self.client.song(catalog) {
                    Ok(found) => song(&found),
                    Err(_) => song(&own),
                },
                None => song(&own),
            });
        }
        Ok(song(&self.client.song(id)?))
    }

    fn stream(&self, id: &str, _failed: Option<u16>) -> Result<Stream> {
        Ok(Stream::Outside {
            player: PLAYER.into(),
            id: stream_id(id).ok_or_else(|| anyhow::anyhow!("This song has no id"))?,
        })
    }

    fn library(&self, page: u32) -> Result<LibraryPage> {
        let offset = page * LIST_PAGE;
        let found = self.client.library_songs(LIST_PAGE, offset)?;
        let albums = self.client.library_albums(LIST_PAGE, offset)?;
        let playlists = self.client.library_playlists(LIST_PAGE, offset)?;
        Ok(LibraryPage {
            more: found.next.is_some() || albums.next.is_some() || playlists.next.is_some(),
            songs: songs(&found.items),
            albums: albums.items.iter().map(album).collect(),
            playlists: playlists.items.iter().map(playlist).collect(),
            artists: vec![],
        })
    }

    fn refuses(&self, change: Change) -> Option<String> {
        Some(refusal_line(change))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fake, ok, seen, status};
    use super::*;
    use std::time::Duration;

    /// Apple's page links reach the catalogue items (a bad one is dropped).
    #[test]
    fn apple_pages_are_the_items_web_links() {
        let page = "https://music.apple.com/us/album/creep/1097862062?i=1097862231";
        let am_song = AmSong {
            id: "1097862231".into(),
            title: "Creep".into(),
            url: page.into(),
            ..Default::default()
        };
        assert_eq!(song(&am_song).web_url, page);
        let album_page = "https://music.apple.com/us/album/ok-computer/1097861387";
        let am_album = AmAlbum {
            id: "1097861387".into(),
            url: album_page.into(),
            ..Default::default()
        };
        assert_eq!(album(&am_album).web_url, album_page);
        let am_artist = AmArtist {
            id: "657515".into(),
            url: "https://music.apple.com/us/artist/radiohead/657515".into(),
            ..Default::default()
        };
        assert!(artist(&am_artist).web_url.ends_with("/657515"));
        let am_playlist = AmPlaylist {
            id: "pl.1".into(),
            url: "http://music.apple.com/us/playlist/x/pl.1".into(),
            ..Default::default()
        };
        assert_eq!(
            super::playlist(&am_playlist).web_url,
            "",
            "not https: dropped"
        );
        // A library song has no page.
        assert_eq!(song(&AmSong::default()).web_url, "");
    }

    const P1: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/hand_library_songs_p1.json"
    ));
    const P2: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/hand_library_songs_p2.json"
    ));
    const SEARCH: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/search.json"
    ));
    const RECENT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/hand_recent_tracks.json"
    ));
    const PLAYED: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/hand_recent_played.json"
    ));
    const RECOMMENDATIONS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/hand_recommendations.json"
    ));

    fn source(base: &str, dir: &tempfile::TempDir) -> Arc<AppleMusicSource> {
        let library = Library::open(dir.path().join("library")).unwrap();
        let client = AppleMusic::new(|_| Ok("dev-token".to_string()), "us")
            .with_cover_size(300)
            .at(base, Duration::ZERO);
        // Not registered as a catalogue source: other tests count those.
        link_player();
        AppleMusicSource::with_client(&library, client)
    }

    #[test]
    fn a_built_in_source_whose_songs_play_outside() {
        let (base, log) = fake(vec![ok(SEARCH)]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        let info = am.info();
        assert!(info.built_in && info.stream_only && !info.capabilities.radio);
        let found = am.search("radiohead", &Kind::ALL, 1).unwrap();
        assert!(!found.songs.is_empty() && !found.albums.is_empty());
        let first = &found.songs[0];
        assert_eq!(first.source.id, ID);
        assert_eq!(first.source.name, NAME);
        assert_eq!(first.source.kind, crate::catalogue::SourceKind::BuiltIn);
        assert!(first.source.mark.is_none(), "the apps draw Apple's mark");
        assert!(found.videos.is_empty());
        assert!(
            found
                .songs
                .iter()
                .all(|s| s.video_id.is_empty() && !s.web_url.is_empty())
        );
        assert_eq!(first.album_id, "1097862062", "from the song's page link");
        // Page 1 asks from the 25th of each kind.
        let asked = &seen(&log)[0].target;
        assert!(
            asked.contains("offset=25") && asked.contains("limit=25"),
            "{asked}"
        );
        // Every song plays in the outside player, with no request.
        assert_eq!(
            am.stream("1097862231", None).unwrap(),
            Stream::Outside {
                player: PLAYER.into(),
                id: "song:1097862231".into()
            }
        );
        assert_eq!(
            am.stream("i.LVk4NkKT2bV0qR", None).unwrap(),
            Stream::Outside {
                player: PLAYER.into(),
                id: "library-song:i.LVk4NkKT2bV0qR".into()
            }
        );
        let track = crate::catalogue::song_track(first);
        assert_eq!(
            crate::outside::kind_of(&track),
            crate::outside::StreamKind::Outside(PLAYER.into())
        );
        assert_eq!(
            crate::outside::direct(&track).unwrap().id,
            format!("song:{}", first.id)
        );
        assert_eq!(seen(&log).len(), 1);
        // Signed out: the listener's pages ask nothing.
        assert!(am.home().is_err());
        assert!(am.library(0).is_err());
        assert_eq!(seen(&log).len(), 1);
    }

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/apple_music/",
                $name,
                ".json"
            ))
        };
    }

    /// No Apple item is a video, none carries a video, none lacks its name or "Open in".
    fn plain_song(s: &CatalogueSong) {
        assert!(s.video_id.is_empty() && s.video_duration == 0.0, "{s:?}");
        assert!(!s.title.is_empty() && !s.artist.is_empty(), "{s:?}");
        assert!(s.web_url.starts_with("https://music.apple.com/"), "{s:?}");
        assert!(!s.cover.is_empty() && !s.cover.contains('{'), "{s:?}");
    }

    /// The artist page the app gets (recorded 2026-11-20, IVE): every album and single, top
    /// songs, related artists, each with its ids, picture and page.
    #[test]
    fn an_artist_page_has_apples_words() {
        // The same answer with notes about the artist (the first attributes are the artist's).
        let with_notes = fixture!("artist_ive").replacen(
            "\"attributes\": {",
            "\"attributes\": { \"editorialNotes\": { \"standard\": \"Five words about IVE.\" },",
            1,
        );
        let (base, _) = fake(vec![
            ok(&with_notes),
            ok(fixture!("artist_ive_albums_p2")),
            ok(fixture!("artist_ive_singles_p2")),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let page = source(&base, &dir).artist("1594159996").unwrap();
        assert_eq!(page.description, "Five words about IVE.");
    }

    #[test]
    fn an_artist_page_is_whole() {
        let (base, _) = fake(vec![
            ok(fixture!("artist_ive")),
            ok(fixture!("artist_ive_albums_p2")),
            ok(fixture!("artist_ive_singles_p2")),
            ok(fixture!("artist_ive_top_p1")),
            ok(fixture!("artist_ive_top_p2")),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        let page = am.artist("1594159996").unwrap();
        assert_eq!(page.artist.name, "IVE");
        assert!(page.artist.web_url.ends_with("/artist/ive/1594159996"));
        assert!(page.artist.cover.ends_with("/1200x1200bb.jpg"));
        assert_eq!((page.albums.len(), page.singles.len()), (6, 34));
        assert_eq!(page.related.len(), 10);
        assert!(page.videos.is_empty());
        assert_eq!(page.songs.len(), 10);
        page.songs.iter().for_each(plain_song);
        for a in page.albums.iter().chain(&page.singles) {
            assert!(!a.title.is_empty() && !a.artist.is_empty(), "{a:?}");
            assert!(a.web_url.starts_with("https://music.apple.com/"), "{a:?}");
            assert!(!a.cover.is_empty() && !a.cover.contains('{'), "{a:?}");
            assert_eq!(a.artist_id, "1594159996");
        }
        for a in &page.related {
            assert!(!a.name.is_empty() && !a.cover.is_empty() && !a.web_url.is_empty());
        }
        // Each album's kind: albums, EPs ("… - EP"), singles.
        assert!(
            page.albums
                .iter()
                .all(|a| ["album", "compilation", "ep"].contains(&a.release.as_str()))
        );
        assert!(
            page.singles
                .iter()
                .all(|a| ["single", "ep"].contains(&a.release.as_str()))
        );
        assert!(
            page.albums
                .iter()
                .chain(&page.singles)
                .any(|a| a.release == "ep")
        );
        assert!(
            page.albums
                .iter()
                .chain(&page.singles)
                .any(|a| a.release == "single")
        );
        // Apple has no words about IVE and no "appears on" albums in this recording.
        assert_eq!(page.description, "");
        assert!(page.appears_on.is_empty());
        assert!(page.songs_playlist.is_none() && page.banner.is_empty());
        assert!(page.songs.iter().all(|s| s.playable));
        // Play and Shuffle of the whole artist (the shared call).
        let all = crate::catalogue::Catalogue::artist_songs(&*am, "1594159996").unwrap();
        assert_eq!(all.len(), 115);
        all.iter().for_each(plain_song);
    }

    /// A library song from the sync keeps its catalogue ids and its page on its row; a song not
    /// out yet is marked so.
    #[test]
    fn a_library_row_keeps_its_ids_and_page() {
        let song = AmSong {
            id: "i.x".into(),
            catalog_id: Some("123".into()),
            title: "Song".into(),
            artist_id: Some("r1".into()),
            album_id: Some("a1".into()),
            url: "https://music.apple.com/us/song/song/123".into(),
            ..Default::default()
        };
        let row = sources::to_track(ID, &source_song(&song), 0);
        let ids = row.catalogue.unwrap();
        assert_eq!(
            (ids.artist_id.as_str(), ids.album_id.as_str()),
            ("r1", "a1")
        );
        assert_eq!(ids.web_url, "https://music.apple.com/us/song/song/123");
        assert!(
            !self::song(&AmSong {
                playable: false,
                ..song.clone()
            })
            .playable
        );
        assert!(
            self::song(&AmSong {
                playable: true,
                ..song
            })
            .playable
        );
    }

    /// The album page the app gets (recorded 2026-11-20): every song in one answer, its music
    /// video left out, each song with its album's and artist's ids.
    #[test]
    fn an_album_page_is_whole_and_has_no_video() {
        let only_videos = r#"{"data":[{"id":"9","type":"albums","attributes":{"name":"Videos","artistName":"X","trackCount":2},
            "relationships":{"tracks":{"data":[{"id":"v1","type":"music-videos","attributes":{"name":"A"}},
            {"id":"v2","type":"music-videos","attributes":{"name":"B"}}]}}}]}"#;
        let (base, _) = fake(vec![ok(fixture!("album_showgirl")), ok(only_videos)]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        let page = am.album("1833328839").unwrap();
        assert_eq!(page.album.title, "The Life of a Showgirl");
        assert_eq!(
            page.album.count, 12,
            "songs, not Apple's 13 tracks with the video"
        );
        assert_eq!(page.songs.len(), 12);
        assert!(page.videos.is_empty());
        page.songs.iter().for_each(plain_song);
        assert!(
            page.songs
                .iter()
                .all(|s| s.album_id == "1833328839" && s.artist_id == "159260351")
        );
        let numbers: Vec<_> = page.songs.iter().map(|s| s.track).collect();
        assert_eq!(numbers, (1..=12).collect::<Vec<_>>());
        // An album of music videos only: a plain line, not an empty page.
        let error = am.album("9").unwrap_err().to_string();
        assert!(error.contains("only music videos"), "{error}");
    }

    /// A library song opens as its catalogue song, with the ids its artist and album pages
    /// need (hand-written library answer; the catalogue answer recorded 2026-11-20).
    #[test]
    fn a_library_song_finds_its_catalogue_song() {
        let library_song = r#"{"data":[{"id":"i.NoCatalogId","type":"library-songs","attributes":{"name":"Creep","artistName":"Radiohead","playParams":{"id":"i.NoCatalogId","kind":"song","isLibrary":true}},
            "relationships":{"catalog":{"data":[{"id":"1097862231","type":"songs","attributes":{"name":"Creep","artistName":"Radiohead","url":"https://music.apple.com/us/album/creep/1097862062?i=1097862231"}}]}}}]}"#;
        let (base, log) = fake(vec![ok(library_song), ok(fixture!("song_with_ids"))]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        am.client.set_user_token(Some("user".into()));
        let found = am.song("i.NoCatalogId").unwrap();
        assert_eq!(found.id, "1097862231");
        assert_eq!(
            (found.artist_id.as_str(), found.album_id.as_str()),
            ("657515", "1097862062")
        );
        plain_song(&found);
        let log = seen(&log);
        assert_eq!(
            log[0].target,
            "/v1/me/library/songs/i.NoCatalogId?include=catalog"
        );
        assert_eq!(
            log[1].target,
            "/v1/catalog/us/songs/1097862231?include=albums"
        );
    }

    #[test]
    fn home_has_recently_played_and_recommendations() {
        let (base, _) = fake(vec![ok(RECENT), ok(PLAYED), ok(RECOMMENDATIONS)]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        am.client.set_user_token(Some("user".into()));
        let home = am.home().unwrap();
        assert_eq!(home.shelves[0].title, "Recently played");
        assert!(!home.shelves[0].songs.is_empty());
        assert!(home.shelves.len() >= 2, "{:?}", home.shelves);
    }

    #[test]
    fn the_library_syncs_into_rows_and_a_song_gone_is_missing() {
        let one_page = P1.replacen("\"next\": \"/v1/me/library/songs?offset=2\",", "", 1);
        assert_ne!(one_page, P1);
        let (base, log) = fake(vec![ok(P1), ok(P2), ok(&one_page)]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        // Not signed in: nothing is asked.
        assert!(am.sync().is_err());
        assert!(seen(&log).is_empty());
        am.client.set_user_token(Some("user".into()));
        // A kept storefront is not asked again.
        crate::secret_store::set(SECRETS, STOREFRONT, "us").unwrap();
        let synced = am.sync().unwrap();
        assert_eq!(synced.added, 3);
        // Two pages of 100, not a request per song.
        assert_eq!(seen(&log).len(), 2);
        assert!(seen(&log)[0].target.contains("limit=100"));
        let library = &am.library;
        let rows = library.search(&sources::rule(ID)).unwrap();
        assert_eq!(rows.len(), 3);
        // A song with a catalogue id is kept by it; one the listener brought by its library id.
        let creep = sources::track_id(ID, "1097862231");
        let own = sources::track_id(ID, "i.LVk4NkKT2bV0qR");
        let airbag = sources::track_id(ID, "1097861700");
        assert!(rows.iter().any(|t| t.id == creep && t.format == "AAC"));
        assert!(rows.iter().any(|t| t.id == own));
        // A song added in Needle from the catalogue (not to the Apple Music library).
        let added = crate::catalogue::add_to_library(
            library,
            &[CatalogueSong {
                source: mark(),
                id: "555".into(),
                title: "Added in Needle".into(),
                ..Default::default()
            }],
        )
        .unwrap();
        // The second sync: Airbag left the Apple Music library.
        let synced = am.sync().unwrap();
        assert_eq!(synced.gone, 1);
        let track = |id: &str| library.track(id).unwrap().unwrap();
        assert!(track(&airbag).missing);
        assert!(!track(&creep).missing && !track(&own).missing);
        assert!(!track(&added[0]).missing, "a song added in Needle stays");
        assert_eq!(am.status().songs, 3);
        assert!(am.status().last_sync.is_some());
        // The songs play outside.
        assert_eq!(
            crate::outside::direct(&track(&own)).unwrap().id,
            "library-song:i.LVk4NkKT2bV0qR"
        );
        // Signing out marks them missing; the token is gone.
        am.sign_out().unwrap();
        assert!(!am.status().signed_in);
        assert!(track(&creep).missing);
        assert!(kept(USER_TOKEN).is_none());
    }

    #[test]
    fn signing_in_keeps_the_token_and_the_storefront() {
        let (base, _) = fake(vec![]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        assert!(am.sign_in("  ", None).is_err());
        am.sign_in("music-user-token", Some("gb")).unwrap();
        assert_eq!(kept(USER_TOKEN).as_deref(), Some("music-user-token"));
        assert_eq!(kept(STOREFRONT).as_deref(), Some("gb"));
        assert!(am.status().signed_in);
        assert_eq!(am.status().storefront, "gb");
        // The token never shows.
        assert!(!format!("{:?}", am.client).contains("music-user-token"));
        let status = format!("{:?}", am.status());
        assert!(!status.contains("music-user-token"));
    }

    #[test]
    fn what_apple_music_cannot_do_is_refused_plainly() {
        let (base, _) = fake(vec![]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        for change in Change::ALL {
            let line = am.refuses(change).unwrap();
            assert!(line.ends_with("Do this in Apple Music."), "{line}");
        }
        // A file is not refused.
        let file = crate::model::Track {
            path: "/music/a.flac".into(),
            ..Default::default()
        };
        assert!(crate::catalogue::refusal_for(&file, Change::RemoveFromLibrary).is_none());
        assert_eq!(
            Change::from_name("reorder_playlist"),
            Some(Change::ReorderPlaylist)
        );
    }
    const PLAYLISTS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/apple_music/hand_library_playlists.json"
    ));
    const ROAD_TRIP: &str = "p.RB1AARBIv74Zkl";
    const ESSENTIALS: &str = "p.ZOAXxMmCNPpdPL";

    /// A library playlist's songs: (library id, catalogue id, title).
    fn tracks(songs: &[(&str, Option<&str>, &str)]) -> String {
        let data: Vec<serde_json::Value> = songs
            .iter()
            .map(|(id, catalog, title)| {
                let mut play = serde_json::json!({ "id": id, "kind": "song", "isLibrary": true });
                if let Some(catalog) = catalog {
                    play["catalogId"] = serde_json::json!(catalog);
                }
                serde_json::json!({
                    "id": id,
                    "type": "library-songs",
                    "attributes": {
                        "name": title,
                        "artistName": "Radiohead",
                        "albumName": "An album",
                        "durationInMillis": 200000,
                        "playParams": play,
                    }
                })
            })
            .collect();
        serde_json::json!({ "data": data }).to_string()
    }

    fn road_trip() -> String {
        tracks(&[
            ("i.A1", Some("1097862231"), "Creep"),
            ("i.A2", Some("1097861700"), "Airbag"),
        ])
    }

    fn essentials() -> String {
        tracks(&[("i.B1", None, "A Song From A Disc")])
    }

    /// Signed in, with the listener's two playlists synced in.
    fn with_playlists(
        replies: Vec<super::super::tests::Reply>,
    ) -> (
        Arc<AppleMusicSource>,
        tempfile::TempDir,
        super::super::tests::Log,
    ) {
        let mut all = vec![ok(PLAYLISTS), ok(&road_trip()), ok(&essentials())];
        all.extend(replies);
        let (base, log) = fake(all);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        am.client.set_user_token(Some("user".into()));
        let report = am.sync_playlists(false).unwrap();
        assert_eq!(report.added, 2, "{report:?}");
        (am, dir, log)
    }

    fn playlist(am: &AppleMusicSource, id: &str) -> crate::model::Playlist {
        am.library
            .playlist_by_id(&server_playlists::playlist_id(ID, id))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn library_playlists_come_in_as_server_playlists() {
        let (am, _dir, log) = with_playlists(vec![]);
        assert_eq!(seen(&log).len(), 3);
        assert!(
            seen(&log)[0]
                .target
                .starts_with("/v1/me/library/playlists?")
        );
        assert!(
            seen(&log)[1]
                .target
                .contains(&format!("/playlists/{ROAD_TRIP}/tracks"))
        );
        let road = playlist(&am, ROAD_TRIP);
        assert_eq!(road.name, "Road trip");
        assert_eq!(road.description, "For the car");
        let link = road.server.clone().unwrap();
        assert_eq!(link.plugin, ID);
        assert!(link.append_only && !link.read_only);
        // Its songs are library rows of Apple Music, made for it when not there yet.
        assert_eq!(
            road.track_ids,
            [
                sources::track_id(ID, "1097862231"),
                sources::track_id(ID, "1097861700")
            ]
        );
        let creep = am.library.track(&road.track_ids[0]).unwrap().unwrap();
        assert_eq!(creep.title, "Creep");
        let from = crate::catalogue::source_of(&creep).unwrap();
        assert_eq!((from.id.as_str(), from.name.as_str()), (ID, NAME));
        // One the listener may not change on Apple is read-only, as a server's.
        let essentials = playlist(&am, ESSENTIALS);
        assert!(essentials.server.as_ref().unwrap().read_only);
        assert_eq!(
            essentials.track_ids,
            [sources::track_id(ID, "i.B1")],
            "a song with no catalogue id is kept by its library id"
        );
    }

    #[test]
    fn songs_added_in_needle_go_to_apple() {
        let (am, _dir, log) = with_playlists(vec![
            ok(PLAYLISTS),
            ok(&road_trip()),
            ok(&road_trip()),
            status(204, ""),
            // Apple does not show the new song yet.
            ok(&road_trip()),
        ]);
        let added = crate::catalogue::add_to_library(
            &am.library,
            &[CatalogueSong {
                source: mark(),
                id: "555".into(),
                title: "Added in Needle".into(),
                ..Default::default()
            }],
        )
        .unwrap();
        let mut road = playlist(&am, ROAD_TRIP);
        // Another source's song is refused by the playlist check, with its plain line.
        am.library
            .upsert(&crate::model::Track {
                id: "file".into(),
                path: "/music/file.flac".into(),
                title: "A file".into(),
                ..Default::default()
            })
            .unwrap();
        let refused = crate::catalogue::may_add_to_playlist(&am.library, &road, &["file".into()])
            .unwrap_err()
            .to_string();
        assert!(refused.contains("lives on Apple Music"), "{refused}");
        assert!(crate::catalogue::may_add_to_playlist(&am.library, &road, &added).is_ok());
        // And by the save itself, with the same line.
        let mut foreign = road.clone();
        foreign.track_ids.push("file".into());
        assert_eq!(
            am.library.save_playlist(&foreign).unwrap_err().to_string(),
            refused
        );
        road.track_ids.extend(added.clone());
        am.library.save_playlist(&road).unwrap();
        assert!(server_playlists::pending(&am.library, ID).unwrap());
        let report = am.sync_playlists(true).unwrap();
        assert_eq!(report.sent, 1, "{report:?}");
        assert!(report.notes.is_empty(), "{report:?}");
        let post = seen(&log).into_iter().find(|s| s.method == "POST").unwrap();
        assert_eq!(
            post.target,
            format!("/v1/me/library/playlists/{ROAD_TRIP}/tracks")
        );
        assert!(post.body.contains("555"), "{}", post.body);
        let road = playlist(&am, ROAD_TRIP);
        assert_eq!(road.track_ids.last(), added.last());
        assert!(!road.edited_here());
        assert!(!server_playlists::pending(&am.library, ID).unwrap());
    }

    #[test]
    fn an_add_waits_for_the_network() {
        // The list, then the playlist; then Apple stops answering (500s).
        let (am, _dir, log) = with_playlists(vec![ok(PLAYLISTS), ok(&road_trip())]);
        let added = crate::catalogue::add_to_library(
            &am.library,
            &[CatalogueSong {
                source: mark(),
                id: "556".into(),
                title: "Added offline".into(),
                ..Default::default()
            }],
        )
        .unwrap();
        let mut road = playlist(&am, ROAD_TRIP);
        road.track_ids.extend(added.clone());
        am.library.save_playlist(&road).unwrap();
        let report = am.sync_playlists(true).unwrap();
        assert!(report.waiting, "{report:?}");
        assert!(!report.waits.is_empty());
        assert!(seen(&log).iter().all(|s| s.method == "GET"));
        // Nothing is lost: the song stays, and waits to be sent.
        assert_eq!(playlist(&am, ROAD_TRIP).track_ids.last(), added.last());
        assert!(server_playlists::pending(&am.library, ID).unwrap());
    }

    #[test]
    fn what_apple_refuses_for_its_playlists() {
        let (am, _dir, _) = with_playlists(vec![]);
        let road = playlist(&am, ROAD_TRIP);
        let refused = |result: Result<()>| {
            let line = result.unwrap_err().to_string();
            assert!(line.ends_with("Do this in Apple Music."), "{line}");
            line
        };
        let renamed = crate::model::Playlist {
            name: "Another name".into(),
            ..road.clone()
        };
        assert!(refused(am.library.save_playlist(&renamed)).contains("rename"));
        let mut reordered = road.clone();
        reordered.track_ids.reverse();
        assert!(refused(am.library.save_playlist(&reordered)).contains("order"));
        let mut removed = road.clone();
        removed.track_ids.pop();
        assert!(refused(am.library.save_playlist(&removed)).contains("take songs out"));
        // The editor's way too.
        assert!(
            am.library
                .save_playlist_changes(&road, &removed)
                .unwrap_err()
                .to_string()
                .ends_with("Do this in Apple Music.")
        );
        assert!(refused(am.library.delete_playlist(&road.id)).contains("delete"));
        // Nothing changed, and nothing waits.
        let now = playlist(&am, ROAD_TRIP);
        assert_eq!(
            (now.name, now.track_ids),
            (road.name.clone(), road.track_ids.clone())
        );
        assert!(!server_playlists::pending(&am.library, ID).unwrap());
        // Its own words may change: they are Needle's.
        let worded = crate::model::Playlist {
            description: "Mine".into(),
            ..road.clone()
        };
        am.library.save_playlist(&worded).unwrap();
        assert_eq!(playlist(&am, ROAD_TRIP).description, "Mine");
    }

    #[test]
    fn a_playlist_gone_from_apple_leaves() {
        let (am, _dir, _) = with_playlists(vec![
            ok(&PLAYLISTS.replacen(ESSENTIALS, "p.gone-placeholder", 1)),
            ok(&road_trip()),
            ok(&essentials()),
        ]);
        // The second list no longer has "Radiohead Essentials" (its id changed: it is another).
        let report = am.sync_playlists(false).unwrap();
        assert_eq!(report.removed, 1, "{report:?}");
        assert!(
            am.library
                .playlist_by_id(&server_playlists::playlist_id(ID, ESSENTIALS))
                .unwrap()
                .is_none()
        );
        assert!(
            am.library
                .playlist_by_id(&server_playlists::playlist_id(ID, ROAD_TRIP))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_sync_at_start_waits_30_minutes() {
        let (base, _) = fake(vec![]);
        let dir = tempfile::tempdir().unwrap();
        let am = source(&base, &dir);
        assert!(am.sync_due(), "never synced");
        let now = chrono::Utc::now().timestamp();
        let key = format!("source-synced:{ID}");
        am.library.set_json(&key, &(now - 60)).unwrap();
        assert!(!am.sync_due());
        am.library.set_json(&key, &(now - SYNC_EVERY - 1)).unwrap();
        assert!(am.sync_due());
    }
}
