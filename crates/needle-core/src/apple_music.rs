//! The Apple Music API (api.music.apple.com): the catalogue, and the listener's own library,
//! history, recommendations and ratings. A plain client with its own plain types; the catalogue
//! interface maps them onto Needle's songs, albums, artists and playlists.
//!
//! Every request carries a developer token, which the client asks of a [`TokenProvider`]: it
//! never comes from a key inside the app. Requests about the listener also carry their Music
//! User Token. Neither token is ever logged, printed, or put in an error.
//!
//! What Apple's API cannot do (2026-11): remove anything from the library, delete or rename a
//! library playlist, remove or reorder a library playlist's songs, read or remove a favourite.
//! Only ratings (like, dislike) can be read and taken back.
use reqwest::{Method, StatusCode, Url, blocking::Client};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Where the API lives.
pub const API: &str = "https://api.music.apple.com";
/// The most one answer may hold, so a broken answer cannot fill the memory.
const MAX_ANSWER: u64 = 16 << 20;
/// The least time between two requests, from all clients together: 4 a second.
const PACE: Duration = Duration::from_millis(250);
/// The longest wait for a "Retry-After" that Needle honours with its one retry. A longer one
/// comes back as [`AppleMusicError::RateLimited`] at once.
const MAX_RETRY_AFTER: u64 = 10;
/// The wait before the retry when Apple says "too many requests" without saying how long.
const DEFAULT_RETRY_AFTER: u64 = 2;
/// The most pages read when reading to the end: 2,000 pages of 100 is 200,000 songs.
const MAX_PAGES: usize = 2_000;
/// The cover size, in pixels, when the caller does not choose one.
pub const DEFAULT_COVER: u32 = 600;
/// An artist's picture is shown large (the artist page's header): at least this wide.
pub const ARTIST_PICTURE: u32 = 1200;
/// The page Needle's developer token is made for: the token service signs it with this
/// `origin` (see `website/worker.js`, `signPass`), and Apple refuses such a token (401, with an
/// empty body) on a request that does not say this origin. Seen 2026-11-20: the same catalogue
/// request gave 401 without the header and 200 with it.
pub const ORIGIN: &str = "https://needle.localhost";
/// Apple's views of an artist that the artist page reads (Apple's names, from "Artists.Views").
const ARTIST_VIEWS: &str = "top-songs,full-albums,singles,live-albums,compilation-albums,appears-on-albums,similar-artists,latest-release";

/// When the last request went (or the next one may go), shared by every client.
static NEXT_SLOT: Mutex<Option<Instant>> = Mutex::new(None);

/// Gives the developer token. The app's bridge implements it: Needle's site, or a token put
/// into the release (the owner's choice). A closure `Fn(bool) -> Result<String, _>` is one.
pub trait TokenProvider: Send + Sync {
    /// A developer token now. `refused` is true when Apple has just refused the last one
    /// (401), so a cached token must not be given again.
    fn developer_token(&self, refused: bool) -> std::result::Result<String, AppleMusicError>;
}

impl<F> TokenProvider for F
where
    F: Fn(bool) -> std::result::Result<String, AppleMusicError> + Send + Sync,
{
    fn developer_token(&self, refused: bool) -> std::result::Result<String, AppleMusicError> {
        self(refused)
    }
}

/// What went wrong, in a form each app turns into plain words (see `Display`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppleMusicError {
    /// No connection, or no answer in time.
    NoNetwork(String),
    /// The token provider has no developer token to give.
    NoDeveloperToken(String),
    /// Apple refused the developer token (401), also after one fresh token.
    DeveloperTokenRefused,
    /// No Music User Token was given, or Apple refused it (403).
    NotSignedIn,
    /// The listener has no Apple Music plan. Apple documents no own error for this: Needle
    /// takes a 403 whose words name the subscription.
    NoPlan,
    /// Not in this country's catalogue (404 on a catalogue request).
    NotInCatalogue,
    /// Not in the listener's library (404 on a library request).
    NotInLibrary,
    /// The country code is not an Apple Music storefront.
    UnknownCountry,
    /// Too many requests (429), also after one calm retry. Seconds Apple asked to wait.
    RateLimited { retry_after: Option<u64> },
    /// Apple's server failed (5xx).
    ServerFailed(u16),
    /// Apple refused the request for another reason (400 and others), with Apple's words.
    Refused { status: u16, message: String },
    /// An id or link that cannot be sent (wrong characters, or a link to another server).
    BadRequest(String),
    /// An answer Needle could not read.
    BadAnswer(String),
}

impl std::fmt::Display for AppleMusicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoNetwork(why) => write!(f, "Could not reach Apple Music: {why}"),
            Self::NoDeveloperToken(why) => {
                write!(f, "Needle could not get its Apple Music key: {why}")
            }
            Self::DeveloperTokenRefused => write!(f, "Apple Music refused Needle's key"),
            Self::NotSignedIn => write!(f, "Sign in to Apple Music"),
            Self::NoPlan => write!(f, "This needs an Apple Music plan"),
            Self::NotInCatalogue => write!(f, "This is not in Apple Music in your country"),
            Self::NotInLibrary => write!(f, "This is not in your Apple Music library"),
            Self::UnknownCountry => write!(f, "Apple Music is not offered in this country"),
            Self::RateLimited { .. } => {
                write!(f, "Apple Music is busy. Try again in a moment")
            }
            Self::ServerFailed(status) => {
                write!(
                    f,
                    "Apple Music had a problem (HTTP {status}). Try again later"
                )
            }
            Self::Refused { status, message } => {
                write!(
                    f,
                    "Apple Music refused the request (HTTP {status}): {message}"
                )
            }
            Self::BadRequest(why) => write!(f, "Needle made a request it cannot send: {why}"),
            Self::BadAnswer(why) => {
                write!(f, "Apple Music gave an answer Needle cannot read: {why}")
            }
        }
    }
}

impl std::error::Error for AppleMusicError {}

type Result<T> = std::result::Result<T, AppleMusicError>;

/// A cover: Apple's link template and the largest size it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artwork {
    /// For example `https://…/{w}x{h}bb.jpg`.
    pub template: String,
    pub width: u32,
    pub height: u32,
}

impl Artwork {
    fn from_json(v: &Value) -> Option<Self> {
        let template = v["url"].as_str().filter(|u| !u.is_empty())?.to_string();
        let size = |key: &str| v[key].as_u64().unwrap_or(0).min(u32::MAX as u64) as u32;
        Some(Self {
            template,
            width: size("width"),
            height: size("height"),
        })
    }

    /// The link for a cover `size` pixels wide (never wider than Apple has it), keeping its
    /// shape.
    pub fn link(&self, size: u32) -> String {
        let width = if self.width > 0 {
            size.min(self.width)
        } else {
            size
        }
        .max(1);
        let height = if self.width > 0 && self.height > 0 {
            ((width as u64 * self.height as u64) / self.width as u64).max(1) as u32
        } else {
            width
        };
        self.template
            .replace("{w}", &width.to_string())
            .replace("{h}", &height.to_string())
            .replace("{c}", "bb")
            .replace("{f}", "jpg")
    }
}

/// A song from the catalogue or from the listener's library.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmSong {
    /// Apple's id: a catalogue id ("1097862231"), or a library id ("i.PkdJNdAIrQozOW").
    pub id: String,
    /// The catalogue id: the same as `id` for a catalogue song; for a library song, the
    /// catalogue song it is (`playParams.catalogId`), when there is one.
    pub catalog_id: Option<String>,
    /// It came from the listener's library.
    pub in_library: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album's artist when Apple gave the album; otherwise the song's artist.
    pub album_artist: String,
    pub year: i64,
    pub track_number: i64,
    pub disc: i64,
    /// Seconds.
    pub duration: f64,
    /// Apple's genres, without the catch-all "Music".
    pub genres: Vec<String>,
    /// The cover link at the client's cover size.
    pub cover: Option<String>,
    pub artwork: Option<Artwork>,
    pub explicit: bool,
    /// Apple gave `playParams`: it plays with an Apple Music plan.
    pub playable: bool,
    pub isrc: Option<String>,
    /// Its page on Apple Music: the API's `url`; for a library song, its catalogue song's
    /// (Apple gives a library item none of its own); "" when there is no catalogue song.
    pub url: String,
    /// The catalogue ids of its artist and album, when Apple gave them (a song's own answer
    /// does; a list gives the album's through the song's page link).
    pub artist_id: Option<String>,
    pub album_id: Option<String>,
    /// Its artists one by one (Apple's artists relationship, when it names them).
    pub artists: Vec<crate::model::ArtistCredit>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmAlbum {
    pub id: String,
    pub catalog_id: Option<String>,
    pub in_library: bool,
    pub title: String,
    pub artist: String,
    pub year: i64,
    pub genres: Vec<String>,
    pub cover: Option<String>,
    pub artwork: Option<Artwork>,
    pub track_count: i64,
    pub explicit: bool,
    pub playable: bool,
    pub compilation: bool,
    pub single: bool,
    /// Its page on Apple Music: the API's `url`, or for a library album its catalogue album's.
    pub url: String,
    /// "2024-04-19" or "2024" (Apple's `releaseDate`; a pre-release album's may be ahead).
    pub release_date: String,
    /// The catalogue id of its (first) artist, when Apple gave it.
    pub artist_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmArtist {
    pub id: String,
    pub in_library: bool,
    pub name: String,
    pub genres: Vec<String>,
    /// Its picture at [`ARTIST_PICTURE`] wide at least (shown large).
    pub cover: Option<String>,
    pub artwork: Option<Artwork>,
    /// Its page on Apple Music (the API's `url`; "" for a library item, which has none).
    pub url: String,
    /// Apple's words about the artist (`editorialNotes`), when it has some; "" else.
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmPlaylist {
    pub id: String,
    pub catalog_id: Option<String>,
    pub in_library: bool,
    pub name: String,
    /// Who made it ("Apple Music"); empty for the listener's own.
    pub curator: String,
    pub description: String,
    pub cover: Option<String>,
    pub artwork: Option<Artwork>,
    pub playable: bool,
    /// A library playlist the listener may add songs to.
    pub can_edit: bool,
    /// When it last changed (Apple's `lastModifiedDate`; "" when Apple does not say).
    pub modified: String,
    /// Its page on Apple Music: the API's `url`, or for a library playlist its catalogue
    /// playlist's; "" when there is none (the listener's own).
    pub url: String,
}

/// A radio station (recently played and recommendations hold them).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AmStation {
    pub id: String,
    pub name: String,
    pub cover: Option<String>,
    pub artwork: Option<Artwork>,
    pub live: bool,
}

/// One thing in a mixed list (recently played, a recommendation).
#[derive(Clone, Debug, PartialEq)]
pub enum AmItem {
    Song(AmSong),
    Album(AmAlbum),
    Artist(AmArtist),
    Playlist(AmPlaylist),
    Station(AmStation),
}

/// A recommendation for a home page: a title ("Made for You") and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct AmRecommendation {
    pub id: String,
    pub title: String,
    pub items: Vec<AmItem>,
}

/// An Apple Music country.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Storefront {
    /// The country code Apple uses: "us", "gb", "de".
    pub id: String,
    pub name: String,
    /// The language Apple answers in, as "en-US".
    pub language: String,
    /// Explicit songs may be shown.
    pub explicit_allowed: bool,
}

/// What a search looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Songs,
    Albums,
    Artists,
    Playlists,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Songs, Kind::Albums, Kind::Artists, Kind::Playlists];
    fn api(self) -> &'static str {
        match self {
            Kind::Songs => "songs",
            Kind::Albums => "albums",
            Kind::Artists => "artists",
            Kind::Playlists => "playlists",
        }
    }
}

/// Where the next page starts: Apple's `next` path, with the page size put back (Apple drops
/// it). Only a path on Apple's API (`/v1/…`) is ever followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageToken(pub String);

/// One page, and where the next one starts (`None` at the end).
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<PageToken>,
}

impl<T> Default for Page<T> {
    fn default() -> Self {
        Self {
            items: vec![],
            next: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchResults {
    pub songs: Page<AmSong>,
    pub albums: Page<AmAlbum>,
    pub artists: Page<AmArtist>,
    pub playlists: Page<AmPlaylist>,
}

/// An album and all its songs.
#[derive(Clone, Debug, PartialEq)]
pub struct AlbumPage {
    pub album: AmAlbum,
    /// Every song, in Apple's order, read to the last page. A song that cannot play yet (a
    /// pre-release) is here, with `playable` false.
    pub songs: Vec<AmSong>,
    /// The album's tracks that are music videos, left out of `songs`.
    pub videos_left_out: usize,
}

/// An artist, whole: every album and single (all pages), their top songs, similar artists.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtistPage {
    pub artist: AmArtist,
    /// The first page of Apple's top songs (its `top-songs` view); the rest through `next`,
    /// or all with [`AppleMusic::artist_songs`].
    pub top_songs: Page<AmSong>,
    /// Every album of the artist (live albums and compilations too), newest first. Apple's
    /// views alone leave many out (2026-11-20: 111 of Taylor Swift's 179 albums and singles), so
    /// this is the artist's whole `albums` list, read to the end.
    pub albums: Vec<AmAlbum>,
    /// Singles and EPs, newest first.
    pub singles: Vec<AmAlbum>,
    /// Other artists' albums this artist is on (Apple's `appears-on-albums`).
    pub appears_on: Vec<AmAlbum>,
    /// Apple's similar artists.
    pub similar: Vec<AmArtist>,
    /// Apple's latest release, while it is recent (also in `albums` or `singles`).
    pub latest_release: Option<AmAlbum>,
}

/// A playlist and the first page of its songs.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistPage {
    pub playlist: AmPlaylist,
    pub songs: Page<AmSong>,
}

/// A personal rating. Apple has only these two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    Like,
    Dislike,
}

/// The client. One is enough for the whole app; it is cheap to keep.
pub struct AppleMusic {
    tokens: Box<dyn TokenProvider>,
    developer_token: Mutex<Option<String>>,
    user_token: Mutex<Option<String>>,
    storefront: Mutex<String>,
    cover_size: u32,
    origin: Option<String>,
    base: String,
    pace: Duration,
}

impl std::fmt::Debug for AppleMusic {
    /// Never the tokens.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppleMusic")
            .field("storefront", &self.storefront())
            .field("signed_in", &self.signed_in())
            .field("cover_size", &self.cover_size)
            .finish()
    }
}

impl AppleMusic {
    /// A client for the catalogue of `storefront` (a country code, "us"), with no listener.
    pub fn new(tokens: impl TokenProvider + 'static, storefront: &str) -> Self {
        Self {
            tokens: Box::new(tokens),
            developer_token: Mutex::new(None),
            user_token: Mutex::new(None),
            storefront: Mutex::new(storefront.trim().to_ascii_lowercase()),
            cover_size: DEFAULT_COVER,
            origin: Some(ORIGIN.into()),
            base: API.into(),
            pace: PACE,
        }
    }

    /// Cover links at `pixels` wide.
    pub fn with_cover_size(mut self, pixels: u32) -> Self {
        self.cover_size = pixels.max(1);
        self
    }

    /// The origin the requests say (`Origin`): [`ORIGIN`] unless changed; `None` sends none
    /// (for a developer token made without an origin).
    pub fn with_origin(mut self, origin: Option<&str>) -> Self {
        self.origin = origin.map(str::to_string);
        self
    }

    /// The listener's Music User Token, or `None` to sign out.
    pub fn set_user_token(&self, token: Option<String>) {
        *lock(&self.user_token) = token.filter(|t| !t.trim().is_empty());
    }

    pub fn signed_in(&self) -> bool {
        lock(&self.user_token).is_some()
    }

    /// The country the catalogue requests ask.
    pub fn storefront(&self) -> String {
        lock(&self.storefront).clone()
    }

    pub fn set_storefront(&self, storefront: &str) {
        *lock(&self.storefront) = storefront.trim().to_ascii_lowercase();
    }

    // ---- Storefronts ----

    /// The listener's own country (`/v1/me/storefront`). It does not change the client's.
    pub fn listener_storefront(&self) -> Result<Storefront> {
        let answer = self.get("/v1/me/storefront", &[], true)?;
        first(&answer)
            .and_then(storefront)
            .ok_or_else(|| bad("no storefront in the answer"))
    }

    /// A country by its code, without a listener (`/v1/storefronts/{code}`).
    pub fn storefront_for(&self, code: &str) -> Result<Storefront> {
        let code = code.trim().to_ascii_lowercase();
        let code = id(&code)?;
        let answer = self
            .get(&format!("/v1/storefronts/{code}"), &[], false)
            .map_err(|e| match e {
                AppleMusicError::NotInCatalogue => AppleMusicError::UnknownCountry,
                e => e,
            })?;
        first(&answer)
            .and_then(storefront)
            .ok_or_else(|| bad("no storefront in the answer"))
    }

    // ---- The catalogue ----

    /// Search the catalogue: `limit` of each kind (at most 25), from `offset`.
    pub fn search(
        &self,
        term: &str,
        kinds: &[Kind],
        limit: u32,
        offset: u32,
    ) -> Result<SearchResults> {
        let mut results = SearchResults::default();
        let term = term.trim();
        if term.is_empty() || kinds.is_empty() {
            return Ok(results);
        }
        let limit = limit.clamp(1, 25);
        let types = kinds.iter().map(|k| k.api()).collect::<Vec<_>>().join(",");
        let answer = self.get(
            &format!("/v1/catalog/{}/search", self.sf()?),
            &[
                ("term", term.into()),
                ("types", types),
                ("limit", limit.to_string()),
                ("offset", offset.to_string()),
            ],
            false,
        )?;
        let found = &answer["results"];
        let cx = self.cx();
        results.songs = page(&found["songs"], limit, |v| song(v, &cx));
        results.albums = page(&found["albums"], limit, |v| album(v, &cx));
        results.artists = page(&found["artists"], limit, |v| artist(v, &cx));
        results.playlists = page(&found["playlists"], limit, |v| playlist(v, &cx));
        Ok(results)
    }

    /// One catalogue song, with its album (for the album artist).
    pub fn song(&self, song_id: &str) -> Result<AmSong> {
        let answer = self.get(
            &format!("/v1/catalog/{}/songs/{}", self.sf()?, id(song_id)?),
            &[("include", "albums".into())],
            false,
        )?;
        let v = first(&answer).ok_or_else(|| bad("no song in the answer"))?;
        let cx = self.cx();
        let mut found = song(v, &cx).ok_or_else(|| bad("not a song"))?;
        if let Some(artist) = v["relationships"]["albums"]["data"][0]["attributes"]["artistName"]
            .as_str()
            .filter(|a| !a.is_empty())
        {
            found.album_artist = artist.into();
        }
        Ok(found)
    }

    /// A song of the listener's library ("i.…"), with its catalogue song's id, page link and
    /// names when Apple knows the catalogue song (`include=catalog`).
    pub fn library_song(&self, song_id: &str) -> Result<AmSong> {
        let answer = self.get(
            &format!("/v1/me/library/songs/{}", id(song_id)?),
            &[("include", "catalog".into())],
            true,
        )?;
        let v = first(&answer).ok_or_else(|| bad("no song in the answer"))?;
        song(v, &self.cx()).ok_or_else(|| bad("not a song"))
    }

    /// A library album ("l.…") whole: its catalogue album with every song when Apple knows it,
    /// else the library album's own songs (one the listener brought, not in the catalogue).
    pub fn library_album(&self, album_id: &str) -> Result<AlbumPage> {
        let path = format!("/v1/me/library/albums/{}", id(album_id)?);
        let answer = self.get(&path, &[("include", "catalog".into())], true)?;
        let v = first(&answer).ok_or_else(|| bad("no album in the answer"))?;
        let found = album(v, &self.cx()).ok_or_else(|| bad("not an album"))?;
        if let Some(catalog) = found.catalog_id.as_deref().filter(|c| !is_library_id(c)) {
            match self.album(catalog) {
                Err(AppleMusicError::NotInCatalogue) => {}
                whole => return whole,
            }
        }
        self.album_from(v, found)
    }

    /// The catalogue id of a library artist ("r.…"), when Apple knows the catalogue artist.
    pub fn library_artist_catalog_id(&self, artist_id: &str) -> Result<Option<String>> {
        let answer = self.get(
            &format!("/v1/me/library/artists/{}", id(artist_id)?),
            &[("include", "catalog".into())],
            true,
        )?;
        Ok(first(&answer)
            .and_then(twin)
            .and_then(|t| t["id"].as_str())
            .filter(|c| !c.is_empty())
            .map(str::to_string))
    }

    /// A catalogue album and all its songs (music videos left out).
    pub fn album(&self, album_id: &str) -> Result<AlbumPage> {
        self.album_at(&format!(
            "/v1/catalog/{}/albums/{}",
            self.sf()?,
            id(album_id)?
        ))
    }

    /// An artist whole: every album and single (every page of the artist's albums, not the
    /// first 25), the first top songs, similar artists, and Apple's latest release. Apple's own
    /// views place an album as an album or a single where they hold it; the rest is placed by
    /// Apple's `isSingle` and its " - Single" and " - EP" names. A few requests: the artist,
    /// then the next pages of its albums and of the views that place them (100 a page).
    pub fn artist(&self, artist_id: &str) -> Result<ArtistPage> {
        let answer = self.get(
            &format!("/v1/catalog/{}/artists/{}", self.sf()?, id(artist_id)?),
            &[("views", ARTIST_VIEWS.into()), ("include", "albums".into())],
            false,
        )?;
        let v = first(&answer).ok_or_else(|| bad("no artist in the answer"))?;
        let cx = self.cx();
        let found = artist(v, &cx).ok_or_else(|| bad("not an artist"))?;
        let view = |name: &str| &v["views"][name];
        let first_page = |list: &Value| page(list, 100, |a| album(a, &cx));
        let ids =
            |list: Vec<AmAlbum>| -> HashSet<String> { list.into_iter().map(|a| a.id).collect() };
        let all = self.to_the_end(first_page(&v["relationships"]["albums"]), album)?;
        let singles = ids(self.to_the_end(first_page(view("singles")), album)?);
        let mut albums = ids(self.to_the_end(first_page(view("full-albums")), album)?);
        for name in ["live-albums", "compilation-albums"] {
            albums.extend(ids(first_page(view(name)).items));
        }
        let appears = first_page(view("appears-on-albums")).items;
        let appears_ids: HashSet<&str> = appears.iter().map(|a| a.id.as_str()).collect();
        let (mut own_albums, mut own_singles) = (vec![], vec![]);
        let mut seen = HashSet::new();
        for a in all {
            if appears_ids.contains(a.id.as_str()) || !seen.insert(a.id.clone()) {
                continue;
            }
            if is_single(&a, &singles, &albums) {
                own_singles.push(a);
            } else {
                own_albums.push(a);
            }
        }
        newest_first(&mut own_albums);
        newest_first(&mut own_singles);
        let mut similar = page(view("similar-artists"), 10, |a| artist(a, &cx)).items;
        similar.retain(|a| a.id != found.id);
        Ok(ArtistPage {
            top_songs: page(view("top-songs"), 100, |s| song(s, &cx)),
            albums: own_albums,
            singles: own_singles,
            appears_on: appears,
            similar,
            latest_release: first_page(view("latest-release")).items.into_iter().next(),
            artist: found,
        })
    }

    /// Every song of an artist, most played first: Apple's `top-songs` view read to its end
    /// (2026-11-20: 115 for IVE, between 600 and 1,000 for Taylor Swift), 100 a request. For
    /// "Play" and "Shuffle" of the whole artist.
    pub fn artist_songs(&self, artist_id: &str) -> Result<Vec<AmSong>> {
        let path = format!(
            "/v1/catalog/{}/artists/{}/view/top-songs",
            self.sf()?,
            id(artist_id)?
        );
        let first = self.list(&path, 100, 0, false, song)?;
        self.to_the_end(first, song)
    }

    /// A catalogue playlist and the first page of its songs.
    pub fn playlist(&self, playlist_id: &str) -> Result<PlaylistPage> {
        let answer = self.get(
            &format!("/v1/catalog/{}/playlists/{}", self.sf()?, id(playlist_id)?),
            &[],
            false,
        )?;
        let v = first(&answer).ok_or_else(|| bad("no playlist in the answer"))?;
        let cx = self.cx();
        Ok(PlaylistPage {
            playlist: playlist(v, &cx).ok_or_else(|| bad("not a playlist"))?,
            songs: page(&v["relationships"]["tracks"], 100, |s| song(s, &cx)),
        })
    }

    /// A page of a catalogue playlist's songs: `limit` (at most 100) from `offset`.
    pub fn playlist_songs(
        &self,
        playlist_id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<AmSong>> {
        let path = format!(
            "/v1/catalog/{}/playlists/{}/tracks",
            self.sf()?,
            id(playlist_id)?
        );
        self.list(&path, limit.clamp(1, 100), offset, false, song)
    }

    // ---- The listener's library ----

    /// A page of the listener's library songs (at most 100 a page).
    pub fn library_songs(&self, limit: u32, offset: u32) -> Result<Page<AmSong>> {
        self.list_with(
            "/v1/me/library/songs",
            CATALOG,
            limit.clamp(1, 100),
            offset,
            true,
            song,
        )
    }

    pub fn library_albums(&self, limit: u32, offset: u32) -> Result<Page<AmAlbum>> {
        self.list_with(
            "/v1/me/library/albums",
            CATALOG,
            limit.clamp(1, 100),
            offset,
            true,
            album,
        )
    }

    pub fn library_playlists(&self, limit: u32, offset: u32) -> Result<Page<AmPlaylist>> {
        self.list_with(
            "/v1/me/library/playlists",
            CATALOG,
            limit.clamp(1, 100),
            offset,
            true,
            playlist,
        )
    }

    /// One library playlist ("p.…"), with its catalogue playlist's page link when it has one.
    pub fn library_playlist(&self, playlist_id: &str) -> Result<AmPlaylist> {
        let answer = self.get(
            &format!("/v1/me/library/playlists/{}", id(playlist_id)?),
            &[("include", "catalog".into())],
            true,
        )?;
        let v = first(&answer).ok_or_else(|| bad("no playlist in the answer"))?;
        playlist(v, &self.cx()).ok_or_else(|| bad("not a playlist"))
    }

    pub fn library_playlist_songs(
        &self,
        playlist_id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<AmSong>> {
        let path = format!("/v1/me/library/playlists/{}/tracks", id(playlist_id)?);
        self.list_with(&path, CATALOG, limit.clamp(1, 100), offset, true, song)
    }

    /// All the listener's library songs, page after page to the end.
    pub fn all_library_songs(&self) -> Result<Vec<AmSong>> {
        let first = self.library_songs(100, 0)?;
        self.to_the_end(first, song)
    }

    pub fn all_library_albums(&self) -> Result<Vec<AmAlbum>> {
        let first = self.library_albums(100, 0)?;
        self.to_the_end(first, album)
    }

    pub fn all_library_playlists(&self) -> Result<Vec<AmPlaylist>> {
        let first = self.library_playlists(100, 0)?;
        self.to_the_end(first, playlist)
    }

    pub fn all_library_playlist_songs(&self, playlist_id: &str) -> Result<Vec<AmSong>> {
        let first = self.library_playlist_songs(playlist_id, 100, 0)?;
        self.to_the_end(first, song)
    }

    /// All a catalogue playlist's songs, to the end.
    pub fn all_playlist_songs(&self, playlist_id: &str) -> Result<Vec<AmSong>> {
        let first = self.playlist_songs(playlist_id, 100, 0)?;
        self.to_the_end(first, song)
    }

    // ---- The next page, for any list ----

    pub fn more_songs(&self, next: &PageToken) -> Result<Page<AmSong>> {
        self.more(next, song)
    }

    pub fn more_albums(&self, next: &PageToken) -> Result<Page<AmAlbum>> {
        self.more(next, album)
    }

    pub fn more_artists(&self, next: &PageToken) -> Result<Page<AmArtist>> {
        self.more(next, artist)
    }

    pub fn more_playlists(&self, next: &PageToken) -> Result<Page<AmPlaylist>> {
        self.more(next, playlist)
    }

    // ---- Home: history and recommendations ----

    /// The songs the listener played last (at most 30, Apple's limit).
    pub fn recently_played_songs(&self, limit: u32) -> Result<Vec<AmSong>> {
        let answer = self.get(
            "/v1/me/recent/played/tracks",
            &[
                ("types", "songs,library-songs".into()),
                ("limit", limit.clamp(1, 30).to_string()),
            ],
            true,
        )?;
        let cx = self.cx();
        Ok(data(&answer).iter().filter_map(|v| song(v, &cx)).collect())
    }

    /// The albums, playlists and stations the listener played last (at most 10, Apple's
    /// limit).
    pub fn recently_played(&self, limit: u32) -> Result<Vec<AmItem>> {
        let answer = self.get(
            "/v1/me/recent/played",
            &[("limit", limit.clamp(1, 10).to_string())],
            true,
        )?;
        let cx = self.cx();
        Ok(data(&answer).iter().filter_map(|v| item(v, &cx)).collect())
    }

    /// The listener's recommendations: "Made for You" and others.
    pub fn recommendations(&self) -> Result<Vec<AmRecommendation>> {
        let answer = self.get("/v1/me/recommendations", &[], true)?;
        let cx = self.cx();
        Ok(data(&answer)
            .iter()
            .map(|v| AmRecommendation {
                id: text(v, "id"),
                title: v["attributes"]["title"]["stringForDisplay"]
                    .as_str()
                    .unwrap_or_default()
                    .into(),
                items: v["relationships"]["contents"]["data"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|i| item(i, &cx)).collect())
                    .unwrap_or_default(),
            })
            .collect())
    }

    // ---- Ratings, favourites, and changes to the library ----

    /// The listener's rating for a song (a catalogue id, or a library id "i.…"). `None` when
    /// they gave none.
    pub fn song_rating(&self, song_id: &str) -> Result<Option<Rating>> {
        match self.get(&rating_path(song_id)?, &[], true) {
            Ok(answer) => {
                Ok(
                    first(&answer).and_then(|r| match r["attributes"]["value"].as_i64() {
                        Some(1) => Some(Rating::Like),
                        Some(-1) => Some(Rating::Dislike),
                        _ => None,
                    }),
                )
            }
            Err(AppleMusicError::NotInCatalogue | AppleMusicError::NotInLibrary) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Like, dislike, or (`None`) take the rating back.
    pub fn set_song_rating(&self, song_id: &str, rating: Option<Rating>) -> Result<()> {
        let path = rating_path(song_id)?;
        match rating {
            Some(rating) => {
                let value = if rating == Rating::Like { 1 } else { -1 };
                let body = json!({ "type": "rating", "attributes": { "value": value } });
                self.send(Method::PUT, &path, &[], Some(&body), true)?;
            }
            None => match self.send(Method::DELETE, &path, &[], None, true) {
                Ok(_) | Err(AppleMusicError::NotInCatalogue | AppleMusicError::NotInLibrary) => {}
                Err(e) => return Err(e),
            },
        }
        Ok(())
    }

    /// Mark catalogue songs as favourites (`POST /v1/me/favorites`): they go into the
    /// listener's "Favorite Songs". Apple cannot read or remove a favourite through the API.
    pub fn favourite_songs(&self, song_ids: &[&str]) -> Result<()> {
        if song_ids.is_empty() {
            return Ok(());
        }
        self.send(
            Method::POST,
            "/v1/me/favorites",
            &[("ids[songs]", ids(song_ids)?)],
            None,
            true,
        )?;
        Ok(())
    }

    /// Add catalogue songs and albums to the listener's library. Apple answers at once but
    /// may take a while to show them, and it skips ids it cannot add.
    pub fn add_to_library(&self, song_ids: &[&str], album_ids: &[&str]) -> Result<()> {
        let mut query = vec![];
        if !song_ids.is_empty() {
            query.push(("ids[songs]", ids(song_ids)?));
        }
        if !album_ids.is_empty() {
            query.push(("ids[albums]", ids(album_ids)?));
        }
        if query.is_empty() {
            return Ok(());
        }
        self.send(Method::POST, "/v1/me/library", &query, None, true)?;
        Ok(())
    }

    /// Add songs to the end of a library playlist. A song id is a catalogue id or a library id
    /// ("i.…").
    pub fn add_to_playlist(&self, playlist_id: &str, song_ids: &[&str]) -> Result<()> {
        if song_ids.is_empty() {
            return Ok(());
        }
        let path = format!("/v1/me/library/playlists/{}/tracks", id(playlist_id)?);
        let body = json!({ "data": track_refs(song_ids)? });
        self.send(Method::POST, &path, &[], Some(&body), true)?;
        Ok(())
    }

    /// Make a library playlist, with songs in it when given.
    pub fn create_playlist(
        &self,
        name: &str,
        description: &str,
        song_ids: &[&str],
    ) -> Result<AmPlaylist> {
        let mut body = json!({ "attributes": { "name": name, "description": description } });
        if !song_ids.is_empty() {
            body["relationships"] = json!({ "tracks": { "data": track_refs(song_ids)? } });
        }
        let answer = self.send(
            Method::POST,
            "/v1/me/library/playlists",
            &[],
            Some(&body),
            true,
        )?;
        let cx = self.cx();
        answer
            .as_ref()
            .and_then(first)
            .and_then(|v| playlist(v, &cx))
            .ok_or_else(|| bad("no playlist in the answer"))
    }

    // ---- Requests ----

    fn cx(&self) -> Cx {
        Cx {
            cover: self.cover_size,
        }
    }

    fn sf(&self) -> Result<String> {
        let sf = self.storefront();
        if sf.is_empty() {
            return Err(AppleMusicError::UnknownCountry);
        }
        id(&sf).map(str::to_string)
    }

    fn album_at(&self, path: &str) -> Result<AlbumPage> {
        let answer = self.get(path, &[], false)?;
        let v = first(&answer).ok_or_else(|| bad("no album in the answer"))?;
        let found = album(v, &self.cx()).ok_or_else(|| bad("not an album"))?;
        self.album_from(v, found)
    }

    /// An album's songs from its answer `v`: its `tracks`, every page (300 a page, Apple's
    /// most), the music videos left out and counted, each song with the album's ids.
    fn album_from(&self, v: &Value, found: AmAlbum) -> Result<AlbumPage> {
        let cx = self.cx();
        let tracks = &v["relationships"]["tracks"];
        let videos_here = data(tracks)
            .iter()
            .filter(|t| kind_of(t).0 == "music-videos")
            .count();
        let mut songs = self.to_the_end(page(tracks, 300, |s| song(s, &cx)), song)?;
        // Apple's track count holds the videos too (2026-11-20: "The Life of a Showgirl" 13
        // tracks, 12 songs and 1 video).
        let count = usize::try_from(found.track_count).unwrap_or(0);
        let videos_left_out = videos_here.max(count.saturating_sub(songs.len()).min(count));
        let album_id = found.catalog_id.clone().or_else(|| Some(found.id.clone()));
        for s in &mut songs {
            s.album_artist = found.artist.clone();
            if s.album.is_empty() {
                s.album = found.title.clone();
            }
            if s.artist.is_empty() {
                s.artist = found.artist.clone();
            }
            if s.album_id.is_none() && s.in_library == found.in_library {
                s.album_id = album_id.clone();
            }
            if s.artist_id.is_none() {
                s.artist_id = found.artist_id.clone();
            }
        }
        Ok(AlbumPage {
            album: found,
            songs,
            videos_left_out,
        })
    }

    fn list<T>(
        &self,
        path: &str,
        limit: u32,
        offset: u32,
        user: bool,
        parse: fn(&Value, &Cx) -> Option<T>,
    ) -> Result<Page<T>> {
        self.list_with(path, &[], limit, offset, user, parse)
    }

    /// A page of a list, with `extra` asked (and kept on the next page's link). A page past
    /// the end is an empty last page: Apple answers it with 404 "No related resources" (code
    /// 40403, seen 2026-11-20), which is not "not in the catalogue".
    fn list_with<T>(
        &self,
        path: &str,
        extra: &[(&str, &str)],
        limit: u32,
        offset: u32,
        user: bool,
        parse: fn(&Value, &Cx) -> Option<T>,
    ) -> Result<Page<T>> {
        let mut query = vec![("limit", limit.to_string()), ("offset", offset.to_string())];
        query.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
        let answer = match self.get(path, &query, user) {
            Err(AppleMusicError::NotInCatalogue | AppleMusicError::NotInLibrary) if offset > 0 => {
                return Ok(Page::default());
            }
            answer => answer?,
        };
        let cx = self.cx();
        let mut found = page(&answer, limit, |v| parse(v, &cx));
        found.next = found.next.map(|n| keep_query(n, extra));
        Ok(found)
    }

    fn more<T>(&self, next: &PageToken, parse: fn(&Value, &Cx) -> Option<T>) -> Result<Page<T>> {
        let path = &next.0;
        if !path.starts_with("/v1/") || path.contains("://") || path.contains("..") {
            return Err(AppleMusicError::BadRequest(
                "a next page outside Apple's API".into(),
            ));
        }
        let user = path.starts_with("/v1/me/");
        let answer = match self.send(Method::GET, path, &[], None, user) {
            // Past the end (404, code 40403): the end.
            Err(AppleMusicError::NotInCatalogue | AppleMusicError::NotInLibrary) => {
                return Ok(Page::default());
            }
            answer => answer?.unwrap_or(Value::Null),
        };
        let limit = limit_of(path).unwrap_or(25);
        let cx = self.cx();
        // A search's next page holds its one kind under `results`.
        let list = match answer["results"].as_object() {
            Some(results) => results.values().next().cloned().unwrap_or(Value::Null),
            None => answer,
        };
        let mut found = page(&list, limit, |v| parse(v, &cx));
        // What was asked with the list (`include=catalog`) is asked on each next page too.
        if let Some(include) = query_value(path, "include") {
            found.next = found.next.map(|n| keep_query(n, &[("include", include)]));
        }
        Ok(found)
    }

    /// Follow `next` links from `first` to the end, and stop cleanly: at the last page, at a
    /// link seen before, or after [`MAX_PAGES`].
    fn to_the_end<T>(&self, first: Page<T>, parse: fn(&Value, &Cx) -> Option<T>) -> Result<Vec<T>> {
        let mut items = first.items;
        let mut next = first.next;
        let mut seen = std::collections::HashSet::new();
        let mut pages = 1;
        while let Some(token) = next {
            if pages >= MAX_PAGES || !seen.insert(token.0.clone()) {
                break;
            }
            let page = self.more(&token, parse)?;
            pages += 1;
            if page.items.is_empty() {
                break;
            }
            items.extend(page.items);
            next = page.next;
        }
        Ok(items)
    }

    fn get(&self, path: &str, query: &[(&str, String)], user: bool) -> Result<Value> {
        Ok(self
            .send(Method::GET, path, query, None, user)?
            .unwrap_or(Value::Null))
    }

    /// One request, with one fresh developer token after a 401 and one calm retry after a 429.
    /// `None` for an answer with no body (202, 204).
    fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        user: bool,
    ) -> Result<Option<Value>> {
        let mut url = Url::parse(&format!("{}{path}", self.base))
            .map_err(|_| AppleMusicError::BadRequest("not a link".into()))?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
        }
        let user_token = if user {
            Some(
                lock(&self.user_token)
                    .clone()
                    .ok_or(AppleMusicError::NotSignedIn)?,
            )
        } else {
            None
        };
        let mut refused = false;
        let mut rate_retried = false;
        loop {
            let token = self.developer_token(refused)?;
            self.wait_turn();
            let mut request = http()?
                .request(method.clone(), url.clone())
                .bearer_auth(&token);
            if let Some(user_token) = &user_token {
                request = request.header("Music-User-Token", user_token);
            }
            if let Some(origin) = &self.origin {
                request = request.header(reqwest::header::ORIGIN, origin);
            }
            if let Some(body) = body {
                request = request.json(body);
            }
            let response = request
                .send()
                .map_err(|e| AppleMusicError::NoNetwork(crate::sources::http_error(&e)))?;
            let status = response.status();
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            let answer = read(response)?;
            match status {
                s if s.is_success() => return Ok(answer),
                StatusCode::UNAUTHORIZED if !refused => {
                    *lock(&self.developer_token) = None;
                    refused = true;
                }
                StatusCode::UNAUTHORIZED => {
                    *lock(&self.developer_token) = None;
                    return Err(AppleMusicError::DeveloperTokenRefused);
                }
                StatusCode::TOO_MANY_REQUESTS => {
                    let wait = retry_after.unwrap_or(DEFAULT_RETRY_AFTER);
                    if rate_retried || wait > MAX_RETRY_AFTER {
                        return Err(AppleMusicError::RateLimited { retry_after });
                    }
                    rate_retried = true;
                    std::thread::sleep(Duration::from_secs(wait));
                }
                _ => return Err(failure(status, path, answer.as_ref())),
            }
        }
    }

    fn developer_token(&self, refused: bool) -> Result<String> {
        if !refused && let Some(token) = lock(&self.developer_token).clone() {
            return Ok(token);
        }
        let token = self.tokens.developer_token(refused)?;
        let token = token.trim().to_string();
        if token.is_empty() {
            return Err(AppleMusicError::NoDeveloperToken("it was empty".into()));
        }
        *lock(&self.developer_token) = Some(token.clone());
        Ok(token)
    }

    /// Keep to the pace: take the next free moment, and wait for it.
    fn wait_turn(&self) {
        if self.pace.is_zero() {
            return;
        }
        let at = {
            let mut next = lock(&NEXT_SLOT);
            let now = Instant::now();
            let at = next.map_or(now, |n| n.max(now));
            *next = Some(at + self.pace);
            at
        };
        let now = Instant::now();
        if at > now {
            std::thread::sleep(at - now);
        }
    }
}

/// What parsing needs to know.
struct Cx {
    cover: u32,
}

/// Library lists ask for each item's catalogue twin (Apple's `catalog` relationship; the
/// library list calls take `include`, Apple's documentation, 2026-11-20): its catalogue id, its
/// page link, and names or a cover the library item lacks.
const CATALOG: &[(&str, &str)] = &[("include", "catalog")];

/// A library item's catalogue twin, when Apple gave it (`include=catalog`).
fn twin(v: &Value) -> Option<&Value> {
    data(&v["relationships"]["catalog"])
        .first()
        .filter(|t| t["id"].as_str().is_some_and(|i| !i.is_empty()))
}

/// The value of `key` in a path's query.
fn query_value<'a>(path: &'a str, key: &str) -> Option<&'a str> {
    path.split_once('?')?
        .1
        .split('&')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

/// A next page's link with `keep` put back where Apple dropped it.
fn keep_query(next: PageToken, keep: &[(&str, &str)]) -> PageToken {
    let mut path = next.0;
    for (key, value) in keep {
        if query_value(&path, key).is_none() {
            let joiner = if path.contains('?') { '&' } else { '?' };
            path = format!("{path}{joiner}{key}={value}");
        }
    }
    PageToken(path)
}

/// The album id in a song's page link ("…/album/<name>/<album id>?i=<song id>").
fn album_id_from_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let (before, last) = path.rsplit_once('/')?;
    before.rsplit_once('/')?;
    (path.contains("/album/") && !last.is_empty() && last.chars().all(|c| c.is_ascii_digit()))
        .then(|| last.to_string())
}

/// An album is a single (or an EP) where Apple's own views say so; else by Apple's
/// `isSingle` and the " - Single" and " - EP" Apple puts on such names.
fn is_single(a: &AmAlbum, singles: &HashSet<String>, albums: &HashSet<String>) -> bool {
    if singles.contains(&a.id) {
        return true;
    }
    if albums.contains(&a.id) {
        return false;
    }
    a.single || a.title.ends_with(" - Single") || a.title.ends_with(" - EP")
}

/// Newest first, by Apple's release date; the same date keeps Apple's order.
fn newest_first(albums: &mut [AmAlbum]) {
    albums.sort_by(|a, b| b.release_date.cmp(&a.release_date));
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn http() -> Result<&'static Client> {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let made =
        crate::integrations::client().map_err(|e| AppleMusicError::NoNetwork(e.to_string()))?;
    Ok(CLIENT.get_or_init(|| made))
}

fn read(response: reqwest::blocking::Response) -> Result<Option<Value>> {
    use std::io::Read;
    let mut body = vec![];
    response
        .take(MAX_ANSWER)
        .read_to_end(&mut body)
        .map_err(|_| AppleMusicError::NoNetwork("the connection broke".into()))?;
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|_| bad("not JSON"))
}

/// A failed answer as an error. Apple's own words come from `errors[0]`.
fn failure(status: StatusCode, path: &str, answer: Option<&Value>) -> AppleMusicError {
    let error = answer.map(|a| &a["errors"][0]).unwrap_or(&Value::Null);
    let words = |key: &str| error[key].as_str().unwrap_or_default().to_string();
    let message = [words("detail"), words("title")]
        .into_iter()
        .find(|m| !m.is_empty())
        .unwrap_or_else(|| status.to_string());
    match status.as_u16() {
        403 => {
            let lower = format!("{} {}", words("title"), words("detail")).to_lowercase();
            if lower.contains("subscription") || lower.contains("subscriber") {
                AppleMusicError::NoPlan
            } else {
                AppleMusicError::NotSignedIn
            }
        }
        404 if path.starts_with("/v1/me/") => AppleMusicError::NotInLibrary,
        404 => AppleMusicError::NotInCatalogue,
        400 if words("code") == "40009" => AppleMusicError::UnknownCountry,
        s @ 500..=599 => AppleMusicError::ServerFailed(s),
        s => AppleMusicError::Refused { status: s, message },
    }
}

fn bad(why: &str) -> AppleMusicError {
    AppleMusicError::BadAnswer(why.into())
}

/// An id safe to put in a path: letters, digits, `.`, `-` and `_` only.
fn id(id: &str) -> Result<&str> {
    if !id.is_empty()
        && id.len() <= 200
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        Ok(id)
    } else {
        Err(AppleMusicError::BadRequest(
            "an id with characters Apple does not use".into(),
        ))
    }
}

fn ids(list: &[&str]) -> Result<String> {
    Ok(list
        .iter()
        .map(|i| id(i))
        .collect::<Result<Vec<_>>>()?
        .join(","))
}

fn is_library_id(song_id: &str) -> bool {
    song_id.starts_with("i.")
}

fn rating_path(song_id: &str) -> Result<String> {
    let kind = if is_library_id(song_id) {
        "library-songs"
    } else {
        "songs"
    };
    Ok(format!("/v1/me/ratings/{kind}/{}", id(song_id)?))
}

fn track_refs(song_ids: &[&str]) -> Result<Vec<Value>> {
    song_ids
        .iter()
        .map(|s| {
            let kind = if is_library_id(s) {
                "library-songs"
            } else {
                "songs"
            };
            Ok(json!({ "id": id(s)?, "type": kind }))
        })
        .collect()
}

fn limit_of(path: &str) -> Option<u32> {
    let query = path.split_once('?')?.1;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("limit="))
        .and_then(|v| v.parse().ok())
}

/// A page from a list answer (`data` and `next`). Apple's `next` drops the page size, so it is
/// put back, to read the next pages at the same size.
fn page<T>(list: &Value, limit: u32, parse: impl Fn(&Value) -> Option<T>) -> Page<T> {
    let items = data(list).iter().filter_map(parse).collect();
    let next = list["next"]
        .as_str()
        .filter(|n| n.starts_with("/v1/"))
        .map(|n| {
            if limit_of(n).is_some() {
                n.to_string()
            } else {
                let joiner = if n.contains('?') { '&' } else { '?' };
                format!("{n}{joiner}limit={limit}")
            }
        })
        .map(PageToken);
    Page { items, next }
}

fn data(v: &Value) -> &[Value] {
    v["data"].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn first(v: &Value) -> Option<&Value> {
    data(v).first()
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn storefront(v: &Value) -> Option<Storefront> {
    let a = &v["attributes"];
    Some(Storefront {
        id: v["id"].as_str().filter(|i| !i.is_empty())?.into(),
        name: text(a, "name"),
        language: text(a, "defaultLanguageTag"),
        explicit_allowed: a["explicitContentPolicy"].as_str() != Some("prohibited"),
    })
}

fn year(a: &Value) -> i64 {
    a["releaseDate"]
        .as_str()
        .and_then(|d| d.get(..4))
        .and_then(|y| y.parse().ok())
        .unwrap_or(0)
}

fn genres(a: &Value) -> Vec<String> {
    a["genreNames"]
        .as_array()
        .map(|g| {
            g.iter()
                .filter_map(Value::as_str)
                .filter(|g| *g != "Music")
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The cover at `size` wide: the item's own artwork, else (a library item with none, such as
/// one the listener brought without a picture) its catalogue twin's.
fn cover_at(v: &Value, size: u32) -> (Option<String>, Option<Artwork>) {
    let artwork = Artwork::from_json(&v["attributes"]["artwork"])
        .or_else(|| twin(v).and_then(|t| Artwork::from_json(&t["attributes"]["artwork"])));
    (artwork.as_ref().map(|w| w.link(size)), artwork)
}

fn cover(v: &Value, cx: &Cx) -> (Option<String>, Option<Artwork>) {
    cover_at(v, cx.cover)
}

/// The catalogue id: a catalogue resource's own; a library one's `playParams.catalogId`, else
/// its catalogue twin's id (`include=catalog`).
fn catalog_id(v: &Value, library: bool) -> Option<String> {
    if library {
        v["attributes"]["playParams"]["catalogId"]
            .as_str()
            .filter(|c| !c.is_empty())
            .or_else(|| twin(v).and_then(|t| t["id"].as_str()))
            .map(str::to_string)
    } else {
        v["id"].as_str().map(str::to_string)
    }
}

/// A text attribute, else the catalogue twin's (a library item's may be missing or empty).
fn text_or_twin(v: &Value, key: &str) -> String {
    let own = text(&v["attributes"], key);
    if !own.trim().is_empty() {
        return own;
    }
    twin(v)
        .map(|t| text(&t["attributes"], key))
        .unwrap_or_default()
}

/// The first id of a relationship (`artists`, `albums`), when Apple gave it.
/// Every artist of the artists relationship that has a name (Apple names them when it includes
/// them); fewer than two: none (the joined text says it all).
fn all_artists(v: &Value) -> Vec<crate::model::ArtistCredit> {
    let list: Vec<crate::model::ArtistCredit> = data(&v["relationships"]["artists"])
        .iter()
        .filter_map(|r| {
            let name = r["attributes"]["name"].as_str()?.trim();
            (!name.is_empty()).then(|| crate::model::ArtistCredit {
                id: r["id"].as_str().unwrap_or_default().to_string(),
                name: name.to_string(),
            })
        })
        .collect();
    if list.len() > 1 { list } else { vec![] }
}

fn first_id(v: &Value, relationship: &str) -> Option<String> {
    data(&v["relationships"][relationship])
        .first()
        .and_then(|r| r["id"].as_str())
        .filter(|i| !i.is_empty())
        .map(str::to_string)
}

fn kind_of(v: &Value) -> (&str, bool) {
    let kind = v["type"].as_str().unwrap_or_default();
    match kind.strip_prefix("library-") {
        Some(rest) => (rest, true),
        None => (kind, false),
    }
}

fn song(v: &Value, cx: &Cx) -> Option<AmSong> {
    let (kind, library) = kind_of(v);
    if kind != "songs" {
        return None;
    }
    let a = &v["attributes"];
    let (cover, artwork) = cover(v, cx);
    let artist = text_or_twin(v, "artistName");
    // A library song's page and ids are its catalogue twin's.
    let catalogue = if library { twin(v) } else { Some(v) };
    let url = catalogue
        .map(|c| text(&c["attributes"], "url"))
        .unwrap_or_default();
    Some(AmSong {
        id: v["id"].as_str().filter(|i| !i.is_empty())?.into(),
        catalog_id: catalog_id(v, library),
        in_library: library,
        title: text_or_twin(v, "name"),
        album_artist: artist.clone(),
        artist,
        album: text_or_twin(v, "albumName"),
        year: year(a),
        track_number: a["trackNumber"].as_i64().unwrap_or(0),
        disc: a["discNumber"].as_i64().unwrap_or(0),
        duration: a["durationInMillis"].as_f64().unwrap_or(0.0) / 1000.0,
        genres: genres(a),
        cover,
        artwork,
        explicit: a["contentRating"].as_str() == Some("explicit"),
        playable: a["playParams"].is_object(),
        isrc: a["isrc"]
            .as_str()
            .or_else(|| twin(v).and_then(|t| t["attributes"]["isrc"].as_str()))
            .map(str::to_string),
        artist_id: catalogue.and_then(|c| first_id(c, "artists")),
        album_id: catalogue
            .and_then(|c| first_id(c, "albums"))
            .or_else(|| album_id_from_url(&url)),
        artists: catalogue.map(all_artists).unwrap_or_default(),
        url,
    })
}

fn album(v: &Value, cx: &Cx) -> Option<AmAlbum> {
    let (kind, library) = kind_of(v);
    if kind != "albums" {
        return None;
    }
    let a = &v["attributes"];
    let (cover, artwork) = cover(v, cx);
    let catalogue = if library { twin(v) } else { Some(v) };
    Some(AmAlbum {
        id: v["id"].as_str().filter(|i| !i.is_empty())?.into(),
        catalog_id: catalog_id(v, library),
        in_library: library,
        title: text_or_twin(v, "name"),
        artist: text_or_twin(v, "artistName"),
        year: year(a),
        genres: genres(a),
        cover,
        artwork,
        track_count: a["trackCount"].as_i64().unwrap_or(0),
        explicit: a["contentRating"].as_str() == Some("explicit"),
        playable: a["playParams"].is_object(),
        compilation: a["isCompilation"].as_bool().unwrap_or(false),
        single: a["isSingle"].as_bool().unwrap_or(false),
        url: catalogue
            .map(|c| text(&c["attributes"], "url"))
            .unwrap_or_default(),
        release_date: text(a, "releaseDate"),
        artist_id: catalogue.and_then(|c| first_id(c, "artists")),
    })
}

fn artist(v: &Value, cx: &Cx) -> Option<AmArtist> {
    let (kind, library) = kind_of(v);
    if kind != "artists" {
        return None;
    }
    let a = &v["attributes"];
    let (cover, artwork) = cover_at(v, cx.cover.max(ARTIST_PICTURE));
    let notes = &a["editorialNotes"];
    let description = [&notes["standard"], &notes["short"]]
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|n| !n.is_empty())
        .unwrap_or_default()
        .to_string();
    Some(AmArtist {
        id: v["id"].as_str().filter(|i| !i.is_empty())?.into(),
        in_library: library,
        name: text_or_twin(v, "name"),
        genres: genres(a),
        cover,
        artwork,
        url: if library {
            twin(v)
                .map(|t| text(&t["attributes"], "url"))
                .unwrap_or_default()
        } else {
            text(a, "url")
        },
        description,
    })
}

fn playlist(v: &Value, cx: &Cx) -> Option<AmPlaylist> {
    let (kind, library) = kind_of(v);
    if kind != "playlists" {
        return None;
    }
    let a = &v["attributes"];
    let (cover, artwork) = cover(v, cx);
    let description = a["description"]["standard"]
        .as_str()
        .or_else(|| a["description"]["short"].as_str())
        .unwrap_or_default()
        .to_string();
    Some(AmPlaylist {
        id: v["id"].as_str().filter(|i| !i.is_empty())?.into(),
        catalog_id: if library {
            a["playParams"]["globalId"]
                .as_str()
                .filter(|g| !g.is_empty())
                .or_else(|| twin(v).and_then(|t| t["id"].as_str()))
                .map(str::to_string)
        } else {
            v["id"].as_str().map(str::to_string)
        },
        in_library: library,
        name: text(a, "name"),
        curator: text(a, "curatorName"),
        description,
        cover,
        artwork,
        playable: a["playParams"].is_object(),
        can_edit: library && a["canEdit"].as_bool().unwrap_or(false),
        modified: text(a, "lastModifiedDate"),
        url: if library {
            twin(v)
                .map(|t| text(&t["attributes"], "url"))
                .unwrap_or_default()
        } else {
            text(a, "url")
        },
    })
}

fn station(v: &Value, cx: &Cx) -> Option<AmStation> {
    if v["type"].as_str() != Some("stations") {
        return None;
    }
    let a = &v["attributes"];
    let (cover, artwork) = cover(v, cx);
    Some(AmStation {
        id: v["id"].as_str().filter(|i| !i.is_empty())?.into(),
        name: text(a, "name"),
        cover,
        artwork,
        live: a["isLive"].as_bool().unwrap_or(false),
    })
}

fn item(v: &Value, cx: &Cx) -> Option<AmItem> {
    match kind_of(v).0 {
        "songs" => song(v, cx).map(AmItem::Song),
        "albums" => album(v, cx).map(AmItem::Album),
        "artists" => artist(v, cx).map(AmItem::Artist),
        "playlists" => playlist(v, cx).map(AmItem::Playlist),
        "stations" => station(v, cx).map(AmItem::Station),
        _ => None,
    }
}

/// Apple Music as one of Needle's catalogue sources, with the listener's sign-in and library.
#[path = "apple_music_source.rs"]
pub mod source;

#[cfg(test)]
impl AppleMusic {
    /// The same client against a fake server, at its own pace.
    fn at(mut self, base: &str, pace: Duration) -> Self {
        self.base = base.into();
        self.pace = pace;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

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

    /// What the fake server was asked.
    #[derive(Clone, Debug)]
    pub(super) struct Seen {
        pub(super) method: String,
        pub(super) target: String,
        pub(super) bearer: String,
        pub(super) user_token: Option<String>,
        pub(super) origin: Option<String>,
        pub(super) body: String,
    }

    pub(super) struct Reply {
        status: u16,
        headers: Vec<(&'static str, String)>,
        body: String,
    }

    pub(super) fn ok(body: &str) -> Reply {
        status(200, body)
    }

    pub(super) fn status(status: u16, body: &str) -> Reply {
        Reply {
            status,
            headers: vec![],
            body: body.into(),
        }
    }

    pub(super) type Log = Arc<Mutex<Vec<Seen>>>;

    /// A fake Apple Music API on this computer: it gives `replies` in order (then 500s), and
    /// writes down each request.
    pub(super) fn fake(replies: Vec<Reply>) -> (String, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log: Log = Arc::default();
        let seen = log.clone();
        std::thread::spawn(move || {
            let mut replies = replies.into_iter();
            for mut connection in listener.incoming().flatten() {
                let mut reader = BufReader::new(connection.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or_default().to_string();
                let target = parts.next().unwrap_or_default().to_string();
                let (mut length, mut bearer, mut user_token, mut origin) =
                    (0, String::new(), None, None);
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    let value = value.trim().to_string();
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => length = value.parse().unwrap(),
                        "authorization" => bearer = value.trim_start_matches("Bearer ").into(),
                        "music-user-token" => user_token = Some(value),
                        "origin" => origin = Some(value),
                        _ => {}
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                seen.lock().unwrap().push(Seen {
                    method,
                    target,
                    bearer,
                    user_token,
                    origin,
                    body: String::from_utf8_lossy(&body).into(),
                });
                let reply = replies.next().unwrap_or_else(|| status(500, ""));
                let mut head = format!(
                    "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.body.len()
                );
                for (name, value) in reply.headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                let _ = write!(connection, "{head}\r\n{}", reply.body);
            }
        });
        (base, log)
    }

    fn client(base: &str) -> AppleMusic {
        AppleMusic::new(|_| Ok("dev-token".to_string()), "us")
            .with_cover_size(300)
            .at(base, Duration::ZERO)
    }

    fn signed_in(base: &str) -> AppleMusic {
        let am = client(base);
        am.set_user_token(Some("user-token".into()));
        am
    }

    pub(super) fn seen(log: &Log) -> Vec<Seen> {
        log.lock().unwrap().clone()
    }

    // ---- Recorded catalogue answers ----

    #[test]
    fn search_reads_every_kind_and_pages_each() {
        let (base, log) = fake(vec![
            ok(fixture!("search")),
            ok(fixture!("search_songs_p2")),
        ]);
        let am = client(&base);
        let found = am.search("radiohead", &Kind::ALL, 3, 0).unwrap();
        assert_eq!(found.songs.items.len(), 3);
        assert_eq!(found.albums.items.len(), 3);
        assert_eq!(found.artists.items.len(), 3);
        assert_eq!(found.playlists.items.len(), 3);

        let creep = &found.songs.items[0];
        assert_eq!(creep.id, "1097862231");
        assert_eq!(creep.catalog_id.as_deref(), Some("1097862231"));
        assert_eq!(creep.title, "Creep");
        assert_eq!(creep.artist, "Radiohead");
        assert_eq!(creep.album, "Pablo Honey");
        assert_eq!(creep.year, 1992);
        assert_eq!((creep.track_number, creep.disc), (2, 1));
        assert!((creep.duration - 238.64).abs() < 1e-9);
        assert_eq!(creep.genres, ["Alternative"]);
        assert!(creep.explicit && creep.playable && !creep.in_library);
        assert_eq!(creep.isrc.as_deref(), Some("GBAYE9200070"));
        assert_eq!(creep.album_id.as_deref(), Some("1097862062"));
        let cover = creep.cover.as_deref().unwrap();
        assert!(cover.ends_with("/300x300bb.jpg"), "{cover}");
        assert!(!cover.contains('{'));

        // Each item's own page, from Apple's `url`.
        assert_eq!(
            creep.url,
            "https://music.apple.com/us/album/creep/1097862062?i=1097862231"
        );
        assert_eq!(
            found.albums.items[0].url,
            "https://music.apple.com/us/album/ok-computer/1097861387"
        );
        assert_eq!(
            found.artists.items[0].url,
            "https://music.apple.com/us/artist/radiohead/657515"
        );
        assert!(
            found.playlists.items[0]
                .url
                .starts_with("https://music.apple.com/us/playlist/radiohead-essentials/")
        );

        assert_eq!(found.albums.items[0].title, "OK Computer");
        assert_eq!(found.artists.items[0].name, "Radiohead");
        assert_eq!(found.playlists.items[0].name, "Radiohead Essentials");
        assert_eq!(found.playlists.items[0].curator, "Apple Music Alternative");

        let request = &seen(&log)[0];
        assert_eq!(request.method, "GET");
        assert!(request.target.starts_with("/v1/catalog/us/search?"));
        assert!(request.target.contains("term=radiohead"));
        assert!(
            request
                .target
                .contains("types=songs%2Calbums%2Cartists%2Cplaylists")
        );
        assert_eq!(request.bearer, "dev-token");
        assert_eq!(request.user_token, None, "the catalogue needs no listener");

        // The next page of songs: Apple's link, with the page size put back.
        let next = found.songs.next.clone().unwrap();
        assert_eq!(
            next.0,
            "/v1/catalog/us/search?offset=3&term=radiohead&types=songs&limit=3"
        );
        let more = am.more_songs(&next).unwrap();
        let titles: Vec<_> = more.items.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["No Surprises", "All I Need", "Karma Police"]);
        assert!(more.next.unwrap().0.contains("offset=6"));
        assert_eq!(seen(&log)[1].target, next.0);
    }

    #[test]
    fn empty_search_asks_nothing() {
        let (base, log) = fake(vec![]);
        let found = client(&base).search("  ", &Kind::ALL, 10, 0).unwrap();
        assert!(found.songs.items.is_empty());
        assert!(seen(&log).is_empty());
    }

    /// Recorded 2026-11-20: a song's own answer names its album and artist.
    #[test]
    fn a_song_knows_its_artist_and_album() {
        let (base, _) = fake(vec![ok(fixture!("song_with_ids"))]);
        let song = client(&base).song("1097862231").unwrap();
        assert_eq!(song.artist_id.as_deref(), Some("657515"));
        assert_eq!(song.album_id.as_deref(), Some("1097862062"));
        assert_eq!(album_id_from_url(&song.url).as_deref(), Some("1097862062"));
        assert_eq!(
            album_id_from_url("https://music.apple.com/us/artist/x/657515"),
            None
        );
    }

    /// Recorded 2026-11-20: "The Life of a Showgirl" has 13 tracks, 12 songs and 1 music video.
    #[test]
    fn an_album_leaves_its_videos_out_and_gives_its_ids() {
        let (base, _) = fake(vec![ok(fixture!("album_showgirl"))]);
        let page = client(&base).album("1833328839").unwrap();
        assert_eq!(page.album.track_count, 13);
        assert_eq!(page.songs.len(), 12);
        assert_eq!(page.videos_left_out, 1);
        assert_eq!(page.album.artist_id.as_deref(), Some("159260351"));
        assert!(page.songs.iter().all(|s| {
            s.album_id.as_deref() == Some("1833328839")
                && s.artist_id.as_deref() == Some("159260351")
                && s.playable
                && !s.artist.is_empty()
                && !s.url.is_empty()
        }));
        let covers: Vec<_> = page
            .songs
            .iter()
            .map(|s| s.cover.clone().unwrap())
            .collect();
        assert!(
            covers.iter().all(|c| c.ends_with("/300x300bb.jpg")),
            "{covers:?}"
        );
    }

    /// Every request says the origin Needle's token is made for; with none set, none.
    #[test]
    fn requests_say_needles_origin() {
        let (base, log) = fake(vec![ok(fixture!("storefront")), ok(fixture!("storefront"))]);
        client(&base).storefront_for("us").unwrap();
        client(&base)
            .with_origin(None)
            .storefront_for("us")
            .unwrap();
        let log = seen(&log);
        assert_eq!(log[0].origin.as_deref(), Some(ORIGIN));
        assert_eq!(log[1].origin, None);
    }

    #[test]
    fn a_song_takes_its_album_artist_from_its_album() {
        let (base, log) = fake(vec![ok(fixture!("song"))]);
        let song = client(&base).song("1097862231").unwrap();
        assert_eq!(song.title, "Creep");
        assert_eq!(song.album_artist, "Radiohead");
        assert_eq!(
            seen(&log)[0].target,
            "/v1/catalog/us/songs/1097862231?include=albums"
        );
    }

    #[test]
    fn an_album_has_all_its_songs() {
        let (base, _) = fake(vec![ok(fixture!("album"))]);
        let page = client(&base).album("1097861387").unwrap();
        assert_eq!(page.album.title, "OK Computer");
        assert_eq!(page.album.artist, "Radiohead");
        assert_eq!((page.album.year, page.album.track_count), (1997, 12));
        assert!(!page.album.compilation && !page.album.single && page.album.playable);
        assert_eq!(page.songs.len(), 12);
        let numbers: Vec<_> = page.songs.iter().map(|s| s.track_number).collect();
        assert_eq!(numbers, (1..=12).collect::<Vec<_>>());
        assert_eq!(page.songs[1].title, "Paranoid Android");
        assert!(page.songs.iter().all(|s| s.album_artist == "Radiohead"));
    }

    /// Recorded 2026-11-20 (IVE, storefront us): 40 albums and singles in two pages of the
    /// artist's albums; Apple's views hold only 34 of them.
    #[test]
    fn an_artist_is_whole_every_album_and_single() {
        let (base, log) = fake(vec![
            ok(fixture!("artist_ive")),
            ok(fixture!("artist_ive_albums_p2")),
            ok(fixture!("artist_ive_singles_p2")),
        ]);
        let page = client(&base).artist("1594159996").unwrap();
        assert_eq!(page.artist.name, "IVE");
        let picture = page.artist.cover.as_deref().unwrap();
        assert!(picture.ends_with("/1200x1200bb.jpg"), "{picture}");
        assert_eq!(page.artist.description, "", "Apple has no words about IVE");
        // Every album and single: both pages of the artist's albums, none twice.
        assert_eq!(page.albums.len() + page.singles.len(), 40);
        let mut ids: Vec<_> = page
            .albums
            .iter()
            .chain(&page.singles)
            .map(|a| &a.id)
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 40);
        assert_eq!(page.albums.len(), 6, "{:?}", titles(&page.albums));
        assert_eq!(page.singles.len(), 34);
        let albums = titles(&page.albums);
        assert!(albums.contains(&"I've IVE"), "{albums:?}");
        // Not in any of Apple's views: placed by its name.
        assert!(titles(&page.singles).contains(&"Supernova Love - Single"));
        assert!(albums.contains(&"Looks Can Kill (Sped Up Edition)"));
        // Newest first.
        for list in [&page.albums, &page.singles] {
            assert!(
                list.windows(2)
                    .all(|w| w[0].release_date >= w[1].release_date)
            );
        }
        assert!(
            page.albums
                .iter()
                .all(|a| !a.url.is_empty() && a.cover.is_some())
        );
        assert!(page.appears_on.is_empty());
        assert_eq!(page.similar.len(), 10);
        assert!(
            page.similar
                .iter()
                .all(|a| !a.url.is_empty() && a.cover.is_some())
        );
        assert!(page.latest_release.is_some());
        assert_eq!(page.top_songs.items.len(), 10);
        assert!(
            page.top_songs
                .next
                .as_ref()
                .unwrap()
                .0
                .ends_with("offset=10&limit=100")
        );
        let targets: Vec<_> = seen(&log).into_iter().map(|s| s.target).collect();
        assert!(
            targets[0].starts_with("/v1/catalog/us/artists/1594159996?views=top-songs%2Cfull-albums%2Csingles%2Clive-albums%2Ccompilation-albums%2Cappears-on-albums%2Csimilar-artists%2Clatest-release&include=albums"),
            "{}",
            targets[0]
        );
        assert_eq!(
            targets[1..],
            [
                "/v1/catalog/us/artists/1594159996/albums?offset=25&limit=100",
                "/v1/catalog/us/artists/1594159996/view/singles?offset=10&limit=100",
            ]
        );
    }

    fn titles(list: &[AmAlbum]) -> Vec<&str> {
        list.iter().map(|a| a.title.as_str()).collect()
    }

    /// Recorded 2026-11-20: IVE's `top-songs` view ends after 115 songs.
    #[test]
    fn every_song_of_an_artist() {
        let (base, log) = fake(vec![
            ok(fixture!("artist_ive_top_p1")),
            ok(fixture!("artist_ive_top_p2")),
        ]);
        let songs = client(&base).artist_songs("1594159996").unwrap();
        assert_eq!(songs.len(), 115);
        assert!(songs.iter().all(|s| s.playable && !s.artist.is_empty()));
        assert!(
            songs.iter().all(|s| s.album_id.is_some()),
            "from each song's page link"
        );
        let targets: Vec<_> = seen(&log).into_iter().map(|s| s.target).collect();
        assert_eq!(
            targets,
            [
                "/v1/catalog/us/artists/1594159996/view/top-songs?limit=100&offset=0",
                "/v1/catalog/us/artists/1594159996/view/top-songs?offset=100&limit=100",
            ]
        );
    }

    /// Apple's views place a few albums against their names (recorded 2026-11-20, Taylor
    /// Swift): the views win; the names place the rest.
    #[test]
    fn singles_and_albums_are_told_apart() {
        let album = |id: &str, title: &str, single: bool| AmAlbum {
            id: id.into(),
            title: title.into(),
            single,
            ..Default::default()
        };
        let singles: HashSet<String> = ["1".to_string()].into();
        let albums: HashSet<String> = ["2".to_string()].into();
        assert!(is_single(
            &album("1", "Elizabeth Taylor", false),
            &singles,
            &albums
        ));
        assert!(!is_single(
            &album(
                "2",
                "Opalite (Official Music Video Extended Versions) - Single",
                true
            ),
            &singles,
            &albums
        ));
        for (title, single) in [
            ("folklore: the saltbox house chapter - EP", false),
            ("Lavender Haze (Remixes) - Single", false),
            ("All Night", true),
        ] {
            assert!(
                is_single(&album("9", title, single), &singles, &albums),
                "{title}"
            );
        }
        assert!(!is_single(
            &album("9", "Midnights", false),
            &singles,
            &albums
        ));
    }

    #[test]
    fn a_page_past_the_end_is_the_end() {
        // An artist whose albums' next page is past the end (404, code 40403).
        let (base, _) = fake(vec![
            ok(fixture!("artist")),
            status(404, fixture!("page_end")),
            status(404, fixture!("page_end")),
            status(404, fixture!("page_end")),
        ]);
        let am = client(&base);
        let page = am.artist("657515").unwrap();
        assert_eq!(page.albums.len() + page.singles.len(), 3);
        assert!(titles(&page.albums).contains(&"OK Computer"));
        // A list's later page past the end is empty; its first page is not found.
        assert_eq!(
            am.playlist_songs("pl.x", 100, 100).unwrap(),
            Page::default()
        );
        assert_eq!(
            am.playlist_songs("pl.x", 100, 0),
            Err(AppleMusicError::NotInCatalogue)
        );
    }

    #[test]
    fn a_playlist_and_its_songs_to_the_end() {
        let (base, log) = fake(vec![
            ok(fixture!("playlist")),
            ok(fixture!("pl_tracks_p1")),
            ok(fixture!("pl_tracks_p2")),
        ]);
        let am = client(&base);
        let page = am.playlist("pl.fdc21e2843764a8a99076ad5b6c40f4d").unwrap();
        assert_eq!(page.playlist.name, "Radiohead Essentials");
        assert!(page.playlist.description.starts_with("As hard as it is"));
        assert!(!page.playlist.in_library && !page.playlist.can_edit);
        assert_eq!(page.songs.items.len(), 3);
        assert_eq!(page.songs.next, None);

        let all = am
            .all_playlist_songs("pl.fdc21e2843764a8a99076ad5b6c40f4d")
            .unwrap();
        let titles: Vec<_> = all.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Paranoid Android",
                "Everything In Its Right Place",
                "Weird Fishes / Arpeggi",
                "How to Disappear Completely",
                "Burn the Witch"
            ]
        );
        let targets: Vec<_> = seen(&log).into_iter().map(|s| s.target).collect();
        assert_eq!(
            targets[1],
            "/v1/catalog/us/playlists/pl.fdc21e2843764a8a99076ad5b6c40f4d/tracks?limit=100&offset=0"
        );
        assert_eq!(
            targets[2],
            "/v1/catalog/us/playlists/pl.fdc21e2843764a8a99076ad5b6c40f4d/tracks?offset=20&limit=100"
        );
        assert_eq!(targets.len(), 3, "it stops at the page without a next link");
    }

    #[test]
    fn storefronts() {
        let (base, log) = fake(vec![
            ok(fixture!("storefront")),
            ok(fixture!("hand_me_storefront")),
            status(400, fixture!("bad_storefront")),
        ]);
        let am = signed_in(&base);
        let us = am.storefront_for(" US ").unwrap();
        assert_eq!(us.id, "us");
        assert_eq!(us.name, "United States");
        assert_eq!(us.language, "en-US");
        assert!(us.explicit_allowed);
        let gb = am.listener_storefront().unwrap();
        assert_eq!(gb.id, "gb");
        am.set_storefront(&gb.id);
        assert_eq!(am.storefront(), "gb");
        assert_eq!(
            am.song("1097862231"),
            Err(AppleMusicError::UnknownCountry),
            "40009 is Apple's 'Unknown storefront'"
        );
        let log = seen(&log);
        assert_eq!(log[0].target, "/v1/storefronts/us");
        assert_eq!(log[1].target, "/v1/me/storefront");
        assert_eq!(log[1].user_token.as_deref(), Some("user-token"));
        assert!(log[2].target.starts_with("/v1/catalog/gb/songs/"));
    }

    #[test]
    fn not_in_this_countrys_catalogue() {
        let (base, _) = fake(vec![status(404, fixture!("song_404"))]);
        assert_eq!(
            client(&base).song("1"),
            Err(AppleMusicError::NotInCatalogue)
        );
    }

    // ---- The listener's library (hand-written answers) ----

    #[test]
    fn library_songs_to_the_end_with_their_catalogue_ids() {
        let (base, log) = fake(vec![
            ok(fixture!("hand_library_songs_p1")),
            ok(fixture!("hand_library_songs_p2")),
        ]);
        let songs = signed_in(&base).all_library_songs().unwrap();
        assert_eq!(songs.len(), 3);
        assert!(songs.iter().all(|s| s.in_library && s.playable));
        assert_eq!(songs[0].id, "i.PkdJNdAIrQozOW");
        assert_eq!(songs[0].catalog_id.as_deref(), Some("1097862231"));
        assert!(songs[0].explicit);
        assert_eq!(
            songs[1].catalog_id, None,
            "a song from a disc is not in the catalogue"
        );
        assert_eq!(songs[1].year, 0);
        assert_eq!(songs[2].title, "Airbag");
        let log = seen(&log);
        assert_eq!(
            log[0].target,
            "/v1/me/library/songs?limit=100&offset=0&include=catalog"
        );
        assert_eq!(
            log[1].target,
            "/v1/me/library/songs?offset=2&limit=100&include=catalog"
        );
        assert!(
            log.iter()
                .all(|s| s.user_token.as_deref() == Some("user-token"))
        );
    }

    /// Library items carry their catalogue twin (`include=catalog`, hand-written from Apple's
    /// documentation): its id, page link, names and cover where the library item has none.
    #[test]
    fn library_items_carry_their_catalogue_twin() {
        let (base, log) = fake(vec![
            ok(fixture!("hand_library_with_catalog")),
            ok(fixture!("hand_library_songs_p2")),
            ok(fixture!("hand_library_album_with_catalog")),
            ok(fixture!("album")),
            ok(fixture!("hand_library_album_with_catalog")),
            status(404, ""),
        ]);
        let am = signed_in(&base);
        let songs = am.all_library_songs().unwrap();
        let creep = &songs[0];
        assert_eq!(creep.catalog_id.as_deref(), Some("1097862231"));
        assert_eq!(
            creep.artist, "Radiohead",
            "the twin's name for an empty one"
        );
        assert_eq!(creep.isrc.as_deref(), Some("GBAYE9200070"));
        assert_eq!(
            creep.url,
            "https://music.apple.com/us/album/creep/1097862062?i=1097862231"
        );
        assert_eq!(creep.album_id.as_deref(), Some("1097862062"));
        assert!(creep.cover.as_deref().unwrap().ends_with("/300x300bb.jpg"));
        let own = &songs[1];
        assert_eq!((own.catalog_id.as_deref(), own.url.as_str()), (None, ""));
        assert_eq!(own.cover, None, "no picture: none, not a broken one");
        let log_now = seen(&log);
        assert_eq!(
            log_now[0].target,
            "/v1/me/library/songs?limit=100&offset=0&include=catalog"
        );
        assert_eq!(
            log_now[1].target,
            "/v1/me/library/songs?offset=2&limit=100&include=catalog"
        );

        // A library album opens as its whole catalogue album.
        let whole = am.library_album("l.gACheFi").unwrap();
        assert_eq!(whole.album.id, "1097861387");
        assert_eq!(whole.songs.len(), 12);
        // Its catalogue album gone from this country: its own songs.
        let own = am.library_album("l.gACheFi").unwrap();
        assert_eq!(own.album.catalog_id.as_deref(), Some("1097861387"));
        assert_eq!(
            own.album.url,
            "https://music.apple.com/us/album/ok-computer/1097861387"
        );
        assert_eq!(own.songs.len(), 1);
        assert_eq!(own.songs[0].catalog_id.as_deref(), Some("1097861700"));
        let log = seen(&log);
        assert_eq!(
            log[2].target,
            "/v1/me/library/albums/l.gACheFi?include=catalog"
        );
        assert_eq!(log[3].target, "/v1/catalog/us/albums/1097861387");
    }

    #[test]
    fn library_albums_playlists_and_a_playlists_songs() {
        let (base, log) = fake(vec![
            ok(fixture!("hand_library_albums")),
            ok(fixture!("hand_library_playlists")),
            ok(fixture!("hand_library_songs_p2")),
        ]);
        let am = signed_in(&base);
        let albums = am.all_library_albums().unwrap();
        assert_eq!(albums[0].title, "OK Computer");
        assert!(albums[0].in_library && albums[0].playable);
        assert_eq!(albums[0].catalog_id, None);
        let playlists = am.all_library_playlists().unwrap();
        assert_eq!(playlists.len(), 2);
        assert!(playlists[0].can_edit && playlists[0].in_library);
        assert_eq!(playlists[0].description, "For the car");
        assert!(playlists[0].cover.is_none());
        assert!(!playlists[1].can_edit);
        assert_eq!(
            playlists[1].catalog_id.as_deref(),
            Some("pl.fdc21e2843764a8a99076ad5b6c40f4d")
        );
        let songs = am.all_library_playlist_songs("p.RB1AARBIv74Zkl").unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(
            seen(&log)[2].target,
            "/v1/me/library/playlists/p.RB1AARBIv74Zkl/tracks?limit=100&offset=0&include=catalog"
        );
    }

    #[test]
    fn home_history_and_recommendations() {
        let (base, log) = fake(vec![
            ok(fixture!("hand_recent_tracks")),
            ok(fixture!("hand_recent_played")),
            ok(fixture!("hand_recommendations")),
        ]);
        let am = signed_in(&base);
        let songs = am.recently_played_songs(50).unwrap();
        assert_eq!(songs.len(), 2);
        assert!(!songs[0].in_library && songs[1].in_library);
        let played = am.recently_played(10).unwrap();
        assert_eq!(played.len(), 3, "the music video is left out");
        let AmItem::Station(station) = &played[0] else {
            panic!("{played:?}")
        };
        assert!(station.live);
        assert!(station.cover.as_deref().unwrap().ends_with("/300x75sr.jpg"));
        assert!(matches!(&played[1], AmItem::Album(a) if a.title == "OK Computer"));
        assert!(matches!(&played[2], AmItem::Playlist(p) if p.in_library));
        let recs = am.recommendations().unwrap();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].title, "Made for You");
        assert!(matches!(&recs[0].items[0], AmItem::Playlist(p) if p.name == "Favourites Mix"));
        assert!(matches!(&recs[1].items[0], AmItem::Album(_)));
        let log = seen(&log);
        assert_eq!(
            log[0].target,
            "/v1/me/recent/played/tracks?types=songs%2Clibrary-songs&limit=30"
        );
        assert_eq!(log[1].target, "/v1/me/recent/played?limit=10");
        assert_eq!(log[2].target, "/v1/me/recommendations");
    }

    #[test]
    fn ratings_read_set_and_take_back() {
        let (base, log) = fake(vec![
            ok(fixture!("hand_rating")),
            status(404, ""),
            ok(fixture!("hand_rating")),
            status(204, ""),
            status(204, ""),
        ]);
        let am = signed_in(&base);
        assert_eq!(am.song_rating("1097862231"), Ok(Some(Rating::Like)));
        assert_eq!(
            am.song_rating("i.PkdJNdAIrQozOW"),
            Ok(None),
            "404: no rating"
        );
        am.set_song_rating("1097862231", Some(Rating::Dislike))
            .unwrap();
        am.set_song_rating("1097862231", None).unwrap();
        am.set_song_rating("i.PkdJNdAIrQozOW", None).unwrap();
        let log = seen(&log);
        assert_eq!(
            log[1].target,
            "/v1/me/ratings/library-songs/i.PkdJNdAIrQozOW"
        );
        assert_eq!(log[2].method, "PUT");
        let body: Value = serde_json::from_str(&log[2].body).unwrap();
        assert_eq!(
            body,
            json!({ "type": "rating", "attributes": { "value": -1 } })
        );
        assert_eq!(log[3].method, "DELETE");
        assert_eq!(log[3].target, "/v1/me/ratings/songs/1097862231");
    }

    #[test]
    fn library_changes() {
        let (base, log) = fake(vec![
            status(202, ""),
            status(202, ""),
            status(204, ""),
            status(201, fixture!("hand_created_playlist")),
        ]);
        let am = signed_in(&base);
        am.add_to_library(&["1097862231", "1097861834"], &["1097861387"])
            .unwrap();
        am.favourite_songs(&["1097862231"]).unwrap();
        am.add_to_playlist("p.RB1AARBIv74Zkl", &["1097862231", "i.LVk4NkKT2bV0qR"])
            .unwrap();
        let made = am
            .create_playlist("New one", "Made in Needle", &["1097862231"])
            .unwrap();
        assert_eq!(made.id, "p.eoGxA8pi9Zxv");
        assert!(made.in_library && made.can_edit);
        assert_eq!(made.description, "Made in Needle");
        // Nothing to add: no request.
        am.add_to_library(&[], &[]).unwrap();
        am.favourite_songs(&[]).unwrap();
        am.add_to_playlist("p.RB1AARBIv74Zkl", &[]).unwrap();

        let log = seen(&log);
        assert_eq!(log.len(), 4);
        assert_eq!(log[0].method, "POST");
        assert_eq!(
            log[0].target,
            "/v1/me/library?ids%5Bsongs%5D=1097862231%2C1097861834&ids%5Balbums%5D=1097861387"
        );
        assert_eq!(log[1].target, "/v1/me/favorites?ids%5Bsongs%5D=1097862231");
        assert_eq!(
            log[2].target,
            "/v1/me/library/playlists/p.RB1AARBIv74Zkl/tracks"
        );
        let body: Value = serde_json::from_str(&log[2].body).unwrap();
        assert_eq!(
            body,
            json!({ "data": [
                { "id": "1097862231", "type": "songs" },
                { "id": "i.LVk4NkKT2bV0qR", "type": "library-songs" },
            ] })
        );
        let body: Value = serde_json::from_str(&log[3].body).unwrap();
        assert_eq!(body["attributes"]["name"], "New one");
        assert_eq!(
            body["relationships"]["tracks"]["data"][0],
            json!({ "id": "1097862231", "type": "songs" })
        );
    }

    // ---- Errors ----

    #[test]
    fn no_listener_means_no_request() {
        let (base, log) = fake(vec![]);
        let am = client(&base);
        assert!(!am.signed_in());
        assert_eq!(am.library_songs(10, 0), Err(AppleMusicError::NotSignedIn));
        am.set_user_token(Some("  ".into()));
        assert_eq!(am.recommendations(), Err(AppleMusicError::NotSignedIn));
        assert!(seen(&log).is_empty());
    }

    #[test]
    fn a_refused_developer_token_is_asked_again_once() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        let provider = move |refused: bool| {
            let n = counter.fetch_add(1, Ordering::SeqCst);
            assert_eq!(refused, n > 0);
            Ok(format!("dev-{n}"))
        };
        let (base, log) = fake(vec![
            status(401, ""),
            ok(fixture!("storefront")),
            ok(fixture!("storefront")),
            status(401, ""),
            status(401, ""),
        ]);
        let am = AppleMusic::new(provider, "us").at(&base, Duration::ZERO);
        assert_eq!(am.storefront_for("us").unwrap().id, "us");
        // The fresh token is kept for the next request.
        assert_eq!(am.storefront_for("us").unwrap().id, "us");
        assert_eq!(
            am.storefront_for("us"),
            Err(AppleMusicError::DeveloperTokenRefused)
        );
        let bearers: Vec<_> = seen(&log).into_iter().map(|s| s.bearer).collect();
        assert_eq!(bearers, ["dev-0", "dev-1", "dev-1", "dev-1", "dev-2"]);
        assert_eq!(asked.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_provider_without_a_token() {
        let (base, log) = fake(vec![]);
        let am = AppleMusic::new(
            |_| Err(AppleMusicError::NoDeveloperToken("offline".into())),
            "us",
        )
        .at(&base, Duration::ZERO);
        assert_eq!(
            am.song("1"),
            Err(AppleMusicError::NoDeveloperToken("offline".into()))
        );
        let am = AppleMusic::new(|_| Ok(" ".to_string()), "us").at(&base, Duration::ZERO);
        assert!(matches!(
            am.song("1"),
            Err(AppleMusicError::NoDeveloperToken(_))
        ));
        assert!(seen(&log).is_empty());
    }

    #[test]
    fn forbidden_is_not_signed_in_or_no_plan() {
        let (base, _) = fake(vec![
            status(
                403,
                r#"{"errors":[{"status":"403","code":"40300","title":"Forbidden","detail":"Invalid authentication"}]}"#,
            ),
            status(
                403,
                r#"{"errors":[{"status":"403","title":"Forbidden","detail":"No active subscription"}]}"#,
            ),
        ]);
        let am = signed_in(&base);
        assert_eq!(am.library_songs(10, 0), Err(AppleMusicError::NotSignedIn));
        assert_eq!(am.library_songs(10, 0), Err(AppleMusicError::NoPlan));
    }

    #[test]
    fn too_many_requests_waits_once_as_asked() {
        let wait = |seconds: &str| Reply {
            status: 429,
            headers: vec![("Retry-After", seconds.into())],
            body: String::new(),
        };
        let (base, log) = fake(vec![
            wait("1"),
            ok(fixture!("storefront")),
            wait("1"),
            wait("1"),
            wait("120"),
        ]);
        let am = client(&base);
        let started = Instant::now();
        assert_eq!(am.storefront_for("us").unwrap().id, "us");
        assert!(started.elapsed() >= Duration::from_secs(1));
        assert_eq!(
            am.storefront_for("us"),
            Err(AppleMusicError::RateLimited {
                retry_after: Some(1)
            })
        );
        // Too long a wait: no retry, the app says "busy".
        let started = Instant::now();
        assert_eq!(
            am.storefront_for("us"),
            Err(AppleMusicError::RateLimited {
                retry_after: Some(120)
            })
        );
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(seen(&log).len(), 5);
    }

    #[test]
    fn server_failures_and_other_refusals() {
        let (base, _) = fake(vec![
            status(503, ""),
            status(
                400,
                r#"{"errors":[{"status":"400","code":"40005","title":"Invalid Parameter Value","detail":"Value of 'limit' is too large"}]}"#,
            ),
            status(200, "<html>not json</html>"),
        ]);
        let am = client(&base);
        assert_eq!(am.song("1"), Err(AppleMusicError::ServerFailed(503)));
        assert_eq!(
            am.song("1"),
            Err(AppleMusicError::Refused {
                status: 400,
                message: "Value of 'limit' is too large".into()
            })
        );
        assert!(matches!(am.song("1"), Err(AppleMusicError::BadAnswer(_))));
    }

    #[test]
    fn no_network() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let am = client(&format!("http://127.0.0.1:{port}"));
        let error = am.song("1").unwrap_err();
        assert!(matches!(error, AppleMusicError::NoNetwork(_)), "{error:?}");
        assert!(!error.to_string().contains("dev-token"));
    }

    // ---- Paging, pace, and safety ----

    #[test]
    fn paging_stops_cleanly() {
        let repeat = r#"{"next":"/v1/me/library/songs?offset=1&limit=1","data":[{"id":"i.a","type":"library-songs","attributes":{"name":"A"}}]}"#;
        let empty = r#"{"next":"/v1/me/library/songs?offset=9&limit=1","data":[]}"#;
        let (base, log) = fake(vec![ok(repeat), ok(repeat), ok(repeat), ok(empty)]);
        let am = signed_in(&base);
        // A link seen before ends it.
        assert_eq!(am.all_library_songs().unwrap().len(), 2);
        assert_eq!(seen(&log).len(), 2);
        // An empty page ends it.
        let first = am.library_songs(1, 0).unwrap();
        assert_eq!(first.items.len(), 1);
        let last = am.more_songs(first.next.as_ref().unwrap()).unwrap();
        assert!(last.items.is_empty());
    }

    #[test]
    fn a_next_link_off_apples_api_is_never_followed() {
        let (base, log) = fake(vec![]);
        let am = signed_in(&base);
        for link in [
            "https://elsewhere.example/v1/me/library/songs",
            "//elsewhere.example/v1/me",
            "/v1/../../x",
            "v1/me/library/songs",
        ] {
            assert!(matches!(
                am.more_songs(&PageToken(link.into())),
                Err(AppleMusicError::BadRequest(_))
            ));
        }
        // And an answer's own link off the API is dropped.
        let found = page(
            &json!({ "next": "https://elsewhere.example/x", "data": [] }),
            5,
            |_| Some(()),
        );
        assert_eq!(found.next, None);
        assert!(seen(&log).is_empty());
    }

    #[test]
    fn ids_with_strange_characters_are_refused() {
        let (base, log) = fake(vec![]);
        let am = signed_in(&base);
        for bad in ["", "1/../../me", "1?x=1", "a b", "1#"] {
            assert!(
                matches!(am.song(bad), Err(AppleMusicError::BadRequest(_))),
                "{bad}"
            );
        }
        assert!(matches!(
            am.add_to_library(&["1", "2&ids[albums]=3"], &[]),
            Err(AppleMusicError::BadRequest(_))
        ));
        assert!(seen(&log).is_empty());
    }

    #[test]
    fn a_polite_pace() {
        let (base, log) = fake(vec![
            ok(fixture!("storefront")),
            ok(fixture!("storefront")),
            ok(fixture!("storefront")),
        ]);
        let am = AppleMusic::new(|_| Ok("dev-token".to_string()), "us")
            .at(&base, Duration::from_millis(150));
        let started = Instant::now();
        for _ in 0..3 {
            am.storefront_for("us").unwrap();
        }
        assert!(started.elapsed() >= Duration::from_millis(300));
        assert_eq!(seen(&log).len(), 3);
    }

    #[test]
    fn cover_links() {
        let square = Artwork {
            template: "https://x/{w}x{h}bb.jpg".into(),
            width: 1000,
            height: 1000,
        };
        assert_eq!(square.link(300), "https://x/300x300bb.jpg");
        assert_eq!(
            square.link(5000),
            "https://x/1000x1000bb.jpg",
            "never wider than Apple has it"
        );
        let wide = Artwork {
            template: "https://x/{w}x{h}{c}.{f}".into(),
            width: 4320,
            height: 1080,
        };
        assert_eq!(wide.link(400), "https://x/400x100bb.jpg");
        let unknown = Artwork {
            template: "https://x/{w}x{h}.jpg".into(),
            width: 0,
            height: 0,
        };
        assert_eq!(unknown.link(0), "https://x/1x1.jpg");
    }

    #[test]
    fn tokens_never_show() {
        let am = AppleMusic::new(|_| Ok("secret-dev".to_string()), "us");
        am.set_user_token(Some("secret-user".into()));
        let printed = format!("{am:?}");
        assert!(!printed.contains("secret"), "{printed}");
        assert!(printed.contains("signed_in: true"));
    }

    #[test]
    fn every_error_has_plain_words() {
        for error in [
            AppleMusicError::NoNetwork("x".into()),
            AppleMusicError::NoDeveloperToken("x".into()),
            AppleMusicError::DeveloperTokenRefused,
            AppleMusicError::NotSignedIn,
            AppleMusicError::NoPlan,
            AppleMusicError::NotInCatalogue,
            AppleMusicError::NotInLibrary,
            AppleMusicError::UnknownCountry,
            AppleMusicError::RateLimited { retry_after: None },
            AppleMusicError::ServerFailed(500),
            AppleMusicError::Refused {
                status: 400,
                message: "x".into(),
            },
            AppleMusicError::BadRequest("x".into()),
            AppleMusicError::BadAnswer("x".into()),
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}
