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
//! The source's mark: the apps draw Apple's own Apple Music mark for a built-in source with this
//! id ([`MARK_PLACEHOLDER`]); the core draws none.
use super::{AmAlbum, AmArtist, AmItem, AmPlaylist, AmSong, AppleMusic, Kind as AmKind};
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
    collections::HashSet,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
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
}

static CURRENT: RwLock<Option<Arc<AppleMusicSource>>> = RwLock::new(None);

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

/// Its songs play in the outside player [`PLAYER`], which the listener knows as [`NAME`].
fn link_player() {
    crate::outside::set_player_name(PLAYER, NAME);
    crate::outside::set_source_player(ID, PLAYER, stream_id);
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
    fn with_client(library: &Library, client: AppleMusic) -> Arc<Self> {
        Arc::new(Self {
            client,
            library: library.clone(),
            syncing: AtomicBool::new(false),
            error: Mutex::new(None),
        })
    }

    /// Make it one of the catalogue sources, the one [`current`] gives, and its songs the
    /// outside player's.
    fn install(self: &Arc<Self>) {
        link_player();
        crate::catalogue::register(self.clone());
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(self.clone());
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

    /// Sign out: the kept token goes, and the library's Apple Music songs are marked missing
    /// (signing in again brings them back).
    pub fn sign_out(&self) -> Result<()> {
        crate::secret_store::delete(SECRETS, USER_TOKEN)?;
        self.client.set_user_token(None);
        sources::forget(&self.library, ID)?;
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

    fn sync_due(&self) -> bool {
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
            *source.error.lock().unwrap_or_else(|e| e.into_inner()) =
                result.as_ref().err().map(|e| format!("{e:#}"));
            source.syncing.store(false, Ordering::SeqCst);
            match result {
                Ok(synced) if !synced.covers.is_empty() => {
                    sources::fetch_covers(&source.library, &synced.covers, || {});
                }
                Ok(_) => {}
                Err(error) => crate::logfile::warn(format!("Apple Music sync: {error:#}")),
            }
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

/// A library song as a music server's song.
fn source_song(song: &AmSong) -> sources::Song {
    sources::Song {
        id: service_id(song),
        title: song.title.clone(),
        artist: song.artist.clone(),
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

fn song(s: &AmSong) -> CatalogueSong {
    CatalogueSong {
        source: mark(),
        id: service_id(s),
        title: s.title.clone(),
        artist: s.artist.clone(),
        album: s.album.clone(),
        duration: s.duration,
        cover: s.cover.clone().unwrap_or_default(),
        year: s.year,
        track: s.track_number,
        disc: s.disc,
        format: "aac".into(),
        explicit: s.explicit,
        ..Default::default()
    }
}

fn album(a: &AmAlbum) -> CatalogueAlbum {
    CatalogueAlbum {
        source: mark(),
        id: a.catalog_id.clone().unwrap_or_else(|| a.id.clone()),
        title: a.title.clone(),
        artist: a.artist.clone(),
        cover: a.cover.clone().unwrap_or_default(),
        year: a.year,
        count: a.track_count,
        ..Default::default()
    }
}

fn artist(a: &AmArtist) -> CatalogueArtist {
    CatalogueArtist {
        source: mark(),
        id: a.id.clone(),
        name: a.name.clone(),
        cover: a.cover.clone().unwrap_or_default(),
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
            .map(|k| match k {
                Kind::Song => AmKind::Songs,
                Kind::Album => AmKind::Albums,
                Kind::Artist => AmKind::Artists,
                Kind::Playlist => AmKind::Playlists,
            })
            .collect();
        let found = self
            .client
            .search(query, &kinds, SEARCH_PAGE, page * SEARCH_PAGE)?;
        Ok(SearchResults {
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

    fn album(&self, id: &str) -> Result<AlbumPage> {
        let page = self.client.album(id)?;
        Ok(AlbumPage {
            album: album(&page.album),
            songs: songs(&page.songs),
        })
    }

    fn artist(&self, id: &str) -> Result<ArtistPage> {
        let page = self.client.artist(id)?;
        let (singles, albums): (Vec<_>, Vec<_>) = page.albums.items.iter().partition(|a| a.single);
        Ok(ArtistPage {
            artist: artist(&page.artist),
            songs: songs(&page.top_songs.items),
            albums: albums.into_iter().map(album).collect(),
            singles: singles.into_iter().map(album).collect(),
            related: vec![],
        })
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
            return Ok(PlaylistPage {
                playlist: only(id),
                more: found.next.is_some(),
                songs: songs(&found.items),
            });
        }
        if page == 0 {
            let found = self.client.playlist(id)?;
            return Ok(PlaylistPage {
                playlist: playlist(&found.playlist),
                more: found.songs.next.is_some(),
                songs: songs(&found.songs.items),
            });
        }
        let found = self
            .client
            .playlist_songs(id, LIST_PAGE, page * LIST_PAGE)?;
        Ok(PlaylistPage {
            playlist: only(id),
            more: found.next.is_some(),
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

    fn song(&self, id: &str) -> Result<CatalogueSong> {
        if id.starts_with("i.") {
            bail!("This song is only in your Apple Music library; Needle finds it there")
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
        })
    }

    fn refuses(&self, change: Change) -> Option<String> {
        let what = match change {
            Change::RemoveFromLibrary => "remove songs or albums from your Apple Music library",
            Change::DeletePlaylist => "delete Apple Music playlists",
            Change::RenamePlaylist => "rename Apple Music playlists",
            Change::RemoveFromPlaylist => "take songs out of Apple Music playlists",
            Change::ReorderPlaylist => "change the order of Apple Music playlists",
            Change::RemoveFavourite => "take songs out of your Apple Music favourites",
        };
        Some(format!(
            "Apple Music does not let other apps {what}. Do this in Apple Music."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fake, ok, seen};
    use super::*;
    use std::time::Duration;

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
}
