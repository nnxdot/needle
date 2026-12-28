//! Catalogue sources: sources that answer on demand (a search, an album, an artist, a
//! playlist, a home page, a radio), because their catalogue is far too large to copy into the
//! library as a music server's song list is.
//!
//! One interface ([`Catalogue`]) with two kinds of provider behind it: plugins (Rhai or
//! JavaScript, through the plugin thread: [`PluginCatalogue`]) and sources built into Needle
//! ([`register`]). A catalogue song is not in the library until the listener adds it
//! ([`add_to_library`]): then it is a row as a music server's songs are (path
//! `source://<source id>/<service id>`), so ratings, plays, playlists, history and scrobbles
//! work. Across the bridges a catalogue item is named `<source id>:<service id>`
//! ([`catalogue_id`]).
//!
//! # What a plugin defines
//!
//! A plugin is a catalogue source when it defines `catalogue()` and has the network
//! permission. All other functions are optional; `catalogue()` says which it has. Shapes are
//! maps (Rhai `#{ }`, JavaScript objects); every list is cut at [`MAX_ITEMS`].
//!
//! - `catalogue()` → `#{ name, capabilities: ["search", "album", "artist", "playlist",
//!   "home", "radio", "song", "library"], stream_only: true, sign_in: "none" }` (sign_in is
//!   "none", "form", "web" or "platform"; a sign-in on the service's own web page also gives
//!   `signed_in` and `web_sign_in`: see [`crate::web_sign_in`]).
//! - `find(query, kinds, page)` → `#{ songs, albums, artists, playlists, more }`; `kinds` is
//!   a list of "song", "album", "artist", "playlist"; pages count from 0.
//! - `album(id)` → an album with `songs`; `artist(id)` → an artist with `songs` (top songs),
//!   `albums`, `singles`, `related` (artists); `playlist(id, page)` → a playlist with `songs`
//!   and `more`.
//! - `home()` → a list of shelves `#{ title, songs, albums, artists, playlists }`.
//! - `radio(seed)` → a list of songs; `seed` is `#{ kind: "song" | "artist" | "album", id }`.
//! - `song(id)` → a song.
//! - `stream(id)` → a link (text, as today's sources), or `#{ url, expires_at, format,
//!   bitrate, headers, open_ended }` (`bitrate` in kbps, or in bits per second as YouTube's
//!   formats give it; shown beside the format), or `#{ outside: "<player>", id }` for a song only an outside player
//!   can play, or `#{ error: "a sentence", retry_after: 300 }` when the song cannot play now
//!   (the listener reads the sentence as it is; with `retry_after`, the source is not asked
//!   again for that many seconds). A link is read in bounded parts (`Range: bytes=a-b`) unless
//!   `open_ended` is true.
//! - `stream_failed(id, status)` (optional): told when a link failed while playing, before
//!   `stream(id)` is asked again.
//! - `library(page)` → `#{ songs, albums, playlists, more }`: the listener's own, when the
//!   source has a sign-in.
//!
//! A song is `#{ id, title, artist, artist_id, album, album_id, duration, cover, year, track,
//! disc, format, explicit }`; an album `#{ id, title, artist, artist_id, cover, year, count }`;
//! an artist `#{ id, name, cover }`; a playlist `#{ id, title, owner, cover, count }`. Only
//! `id` and a title (a name for an artist) are needed; numbers may come as text. Any item (a
//! video too) may give `web_url`: its own page on the service, which the apps offer to open in
//! the browser ("Open in <source>"). Only a plain https link of at most 500 characters is kept;
//! the core never opens it.
//!
//! A music video is `#{ id, title, artist, artist_id, duration, thumbnail, type, song_id,
//! song_duration }` (`type` "omv", "uvc", "ugc", "video" or "music_video"). A song may give
//! `video_id` (its music video) and `video_duration` (that video's length, seconds), a video
//! `song_id` and `song_duration`: the switch between them keeps the place when the two lengths
//! are within 2 s. Give the other version's length when it is not in the same answer; when it
//! is, or when it is missing, the core takes it from the pair in the answer.
use crate::{
    database::Library,
    model::Track,
    plugins::PluginHost,
    sources::{Link, Resolved},
};
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, RwLock},
};

/// The most items one list from a source may hold.
/// The most songs `Catalogue::artist_songs` gives, and the most playlist pages a plugin's
/// `songs_playlist` is read in for it.
pub const ARTIST_SONGS_MOST: usize = 1000;
pub const ARTIST_SONG_PAGES: u32 = 20;
pub const MAX_ITEMS: usize = 500;
/// The longest source mark (SVG path data) a plugin may bring, in bytes.
pub const MAX_MARK: usize = 2048;

/// What kind of source an item comes from, so the apps know which mark to draw when the
/// source brings none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A music server (Navidrome, Subsonic, a server plugin): the apps' server mark.
    #[default]
    Server,
    /// A catalogue plugin: its own mark, or the plain "plugin" mark.
    Catalogue,
    /// A catalogue source built into Needle: the apps draw that source's own mark.
    BuiltIn,
    /// Anything else that is not a file on the device (songs from Needle on a computer).
    Other,
}

impl SourceKind {
    pub fn name(self) -> &'static str {
        match self {
            SourceKind::Server => "server",
            SourceKind::Catalogue => "catalogue",
            SourceKind::BuiltIn => "built_in",
            SourceKind::Other => "other",
        }
    }
    pub fn from_name(name: &str) -> Self {
        match name {
            "catalogue" => SourceKind::Catalogue,
            "built_in" => SourceKind::BuiltIn,
            "other" => SourceKind::Other,
            _ => SourceKind::Server,
        }
    }
}

/// Where an item is from: every song, album, artist and playlist that is not a file on the
/// device carries one. `mark` is a one-colour SVG path (checked by [`valid_mark`]) the source
/// brings; without one the apps draw the mark for its `kind`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSource {
    pub id: String,
    pub name: String,
    pub mark: Option<String>,
    pub kind: SourceKind,
}

impl ItemSource {
    /// A source known by its id only (its name is its id until the plugins have loaded).
    pub fn plain(id: &str) -> Self {
        Self {
            id: id.to_string(),
            name: id.to_string(),
            mark: None,
            kind: SourceKind::Other,
        }
    }
}

/// Whether `mark` is a source mark Needle draws: SVG path data only (the path commands,
/// numbers, signs, commas and spaces), starting with a move, at most [`MAX_MARK`] bytes. No
/// markup can pass: `<`, quotes, letters other than path commands are refused.
pub fn valid_mark(mark: &str) -> Result<(), String> {
    let mark = mark.trim();
    if mark.is_empty() {
        return Err("The mark is empty".into());
    }
    if mark.len() > MAX_MARK {
        return Err(format!("The mark is over {MAX_MARK} bytes"));
    }
    if let Some(bad) = mark
        .chars()
        .find(|c| !(c.is_ascii_digit() || "MmLlHhVvCcSsQqTtAaZz.,-+eE \t\r\n".contains(*c)))
    {
        return Err(format!(
            "The mark may hold only SVG path data; it has \"{bad}\""
        ));
    }
    if !mark.starts_with(['M', 'm']) {
        return Err("The mark's path must start with a move (M or m)".into());
    }
    if !mark.chars().any(|c| c.is_ascii_digit()) {
        return Err("The mark's path has no points".into());
    }
    Ok(())
}

/// What each source is called and its mark, by id: kept as the plugins load (and kept for a
/// plugin turned off, so its songs still say where they are from).
static KNOWN: LazyLock<RwLock<HashMap<String, ItemSource>>> = LazyLock::new(Default::default);

static SOURCE_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn source_generation() -> u64 {
    SOURCE_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

/// Tell what these sources are called (the plugin host does, each time plugins load).
pub fn describe_sources(sources: impl IntoIterator<Item = ItemSource>) {
    let mut known = KNOWN.write().unwrap_or_else(|e| e.into_inner());
    for source in sources {
        if known.get(&source.id) != Some(&source) {
            known.insert(source.id.clone(), source);
            SOURCE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
    }
}

/// A source as it is described (a plugin that has loaded, a built-in source), when it is.
pub fn known_source(id: &str) -> Option<ItemSource> {
    KNOWN
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned()
}

/// Whether a library song comes from a catalogue source (a plugin's or a built-in one), not a
/// music server or a file.
pub fn is_catalogue_track(track: &Track) -> bool {
    track.source().is_some_and(|(id, _)| {
        KNOWN
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some_and(|s| matches!(s.kind, SourceKind::Catalogue | SourceKind::BuiltIn))
    })
}

/// What a source is called, when it is known (a plugin that has loaded, a built-in source).
pub fn source_name(id: &str) -> Option<String> {
    KNOWN
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .map(|s| s.name.clone())
}

/// The source of a library song (also one in the queue, or playing): `None` for a file on
/// the device.
pub fn source_of(track: &Track) -> Option<ItemSource> {
    if !track.path.starts_with(crate::sources::SCHEME) {
        return None;
    }
    let (id, _) = track.source()?;
    Some(
        KNOWN
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .unwrap_or_else(|| ItemSource::plain(id)),
    )
}

/// A playlist that lives on a service (a Navidrome playlist) holds only that service's songs.
/// `Err` with one plain line when one of `track_ids` comes from somewhere else; the apps
/// offer "Make a Needle playlist" in its place.
pub fn may_add_to_playlist(
    library: &Library,
    playlist: &crate::model::Playlist,
    track_ids: &[String],
) -> Result<()> {
    let Some(home) = playlist.server.as_ref().map(|s| s.plugin.as_str()) else {
        return Ok(());
    };
    for track in library.tracks_by_ids(track_ids)? {
        if track.source().is_none_or(|(owner, _)| owner != home) {
            bail!(only_its_own(&playlist.name, home));
        }
    }
    Ok(())
}

/// The plain line for a song from elsewhere added to a playlist that lives on `home`.
pub fn only_its_own(playlist: &str, home: &str) -> String {
    let name = source_name(home).unwrap_or_else(|| home.to_string());
    format!(
        "“{playlist}” lives on {name} and holds only songs from {name}. Make a Needle playlist for songs from other places."
    )
}
/// The most shelves a home page may have.
pub const MAX_SHELVES: usize = 30;

/// What a search looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Song,
    Album,
    Artist,
    Playlist,
    /// Music videos (a kind of their own: never in a song's place).
    Video,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Song,
        Kind::Album,
        Kind::Artist,
        Kind::Playlist,
        Kind::Video,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Song => "song",
            Kind::Album => "album",
            Kind::Artist => "artist",
            Kind::Playlist => "playlist",
            Kind::Video => "video",
        }
    }
}

/// How a source signs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    /// No account.
    #[default]
    None,
    /// A form in Needle (today's music servers).
    Form,
    /// A web page.
    WebPage,
    /// The platform's own sign-in.
    Platform,
}

/// What a source can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub search: bool,
    pub album: bool,
    pub artist: bool,
    pub playlist: bool,
    pub home: bool,
    pub radio: bool,
    pub song: bool,
    pub library: bool,
    /// It has music videos (`video(id)`).
    #[serde(default)]
    pub video: bool,
}

impl Capabilities {
    fn from_names(names: &[String]) -> Self {
        let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
        Self {
            search: has("search"),
            album: has("album"),
            artist: has("artist"),
            playlist: has("playlist"),
            home: has("home"),
            radio: has("radio"),
            song: has("song"),
            library: has("library"),
            video: has("video"),
        }
    }
}

/// A catalogue source as the apps show it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogueInfo {
    /// The source's id: the plugin's, or a built-in source's.
    pub id: String,
    pub name: String,
    pub capabilities: Capabilities,
    /// No "Save to my music", no "Keep on this device", no export. The stream cache holds
    /// its songs only to play them.
    pub stream_only: bool,
    pub sign_in: SignIn,
    /// Built into Needle, not a plugin.
    pub built_in: bool,
    /// Its mark (SVG path data), when it brings one.
    pub mark: Option<String>,
}

impl CatalogueInfo {
    /// Where this source's items are from.
    pub fn item_source(&self) -> ItemSource {
        ItemSource {
            id: self.id.clone(),
            name: self.name.clone(),
            mark: self.mark.clone(),
            kind: if self.built_in {
                SourceKind::BuiltIn
            } else {
                SourceKind::Catalogue
            },
        }
    }

    /// Read what a plugin's `catalogue()` gave.
    pub fn from_value(id: &str, fallback_name: &str, value: &Value) -> Self {
        let names: Vec<String> = value["capabilities"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let sign_in = match value["sign_in"].as_str().unwrap_or("none") {
            "form" => SignIn::Form,
            "web" | "web_page" => SignIn::WebPage,
            "platform" => SignIn::Platform,
            _ => SignIn::None,
        };
        Self {
            id: id.to_string(),
            name: text(value, "name")
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| fallback_name.to_string()),
            capabilities: Capabilities::from_names(&names),
            stream_only: value["stream_only"].as_bool().unwrap_or(false),
            sign_in,
            built_in: false,
            mark: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CatalogueSong {
    pub source: ItemSource,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub album: String,
    pub album_id: String,
    /// Seconds.
    pub duration: f64,
    /// A link to the cover.
    pub cover: String,
    pub year: i64,
    pub track: i64,
    pub disc: i64,
    /// File type, such as "m4a", when the source knows it.
    pub format: String,
    pub explicit: bool,
    /// The song's music video on the source, when the source knows the pair.
    #[serde(default)]
    pub video_id: String,
    /// That video's length, when the same answer gave it.
    #[serde(default)]
    pub video_duration: f64,
    /// Its own page on the service (https only; "" when the source gave none): the apps' "Open
    /// in <source>" row opens it in the browser.
    #[serde(default)]
    pub web_url: String,
    /// It can play now (false: a song not out yet, shown greyed in its list). True when the
    /// source does not say.
    #[serde(default = "plays")]
    pub playable: bool,
    /// The track has no sound recording of its own: it is its music video's sound (an album
    /// can hold one). It never has a pair (no Song | Video switch).
    #[serde(default)]
    pub sound_of_video: bool,
    /// Its music video's wide picture (the video's still), when the source gives it with the
    /// pair: shown at once at a Song | Video switch (DESIGN part 17).
    #[serde(default)]
    pub video_cover: String,
    /// The artists one by one, in credit order, when the source gives them (`artist` and
    /// `artist_id` are the first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<crate::model::ArtistCredit>,
    /// Whether the source looked for the song's music video when it answered: `Some(true)` it
    /// looked (`video_id` is what it found, or there is none), `Some(false)` it could not look
    /// now (a failed request, no budget left: ask again later), `None` it does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_checked: Option<bool>,
}

fn plays() -> bool {
    true
}

impl Default for CatalogueSong {
    fn default() -> Self {
        Self {
            source: Default::default(),
            id: Default::default(),
            title: Default::default(),
            artist: Default::default(),
            artist_id: Default::default(),
            album: Default::default(),
            album_id: Default::default(),
            duration: Default::default(),
            cover: Default::default(),
            year: Default::default(),
            track: Default::default(),
            disc: Default::default(),
            format: Default::default(),
            explicit: Default::default(),
            video_id: Default::default(),
            video_duration: Default::default(),
            web_url: Default::default(),
            playable: true,
            sound_of_video: false,
            video_cover: String::new(),
            artists: vec![],
            video_checked: None,
        }
    }
}

/// A music video: a kind of its own, never in a song's place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogueVideo {
    pub source: ItemSource,
    pub id: String,
    pub title: String,
    pub artist: String,
    /// The artists one by one, in credit order, when the source gives them (`artist` and
    /// `artist_id` are the first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<crate::model::ArtistCredit>,
    pub artist_id: String,
    /// Seconds.
    pub duration: f64,
    /// A link to its wide (16:9) picture.
    pub cover: String,
    /// Its song on the source, when the source knows the pair.
    pub song_id: String,
    /// That song's length, when the same answer gave it.
    pub song_duration: f64,
    /// The source's word for it ("omv", an official video), when it says one.
    pub kind: String,
    pub explicit: bool,
    /// Its own page on the service (https only; "" when the source gave none): the apps' "Open
    /// in <source>" row opens it in the browser.
    #[serde(default)]
    pub web_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogueAlbum {
    pub source: ItemSource,
    pub id: String,
    pub title: String,
    pub artist: String,
    /// The artists one by one, in credit order, when the source gives them (`artist` and
    /// `artist_id` are the first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<crate::model::ArtistCredit>,
    pub artist_id: String,
    pub cover: String,
    pub year: i64,
    /// How many songs, when known.
    pub count: i64,
    /// Its own page on the service (https only; "" when the source gave none): the apps' "Open
    /// in <source>" row opens it in the browser.
    #[serde(default)]
    pub web_url: String,
    /// What kind of release it is: "album", "single", "ep" or "compilation" ("" when the
    /// source does not say).
    #[serde(default)]
    pub release: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CatalogueArtist {
    pub source: ItemSource,
    pub id: String,
    pub name: String,
    pub cover: String,
    /// Its own page on the service (https only; "" when the source gave none): the apps' "Open
    /// in <source>" row opens it in the browser.
    #[serde(default)]
    pub web_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CataloguePlaylist {
    pub source: ItemSource,
    pub id: String,
    pub title: String,
    pub owner: String,
    pub cover: String,
    pub count: i64,
    /// Its own page on the service (https only; "" when the source gave none): the apps' "Open
    /// in <source>" row opens it in the browser.
    #[serde(default)]
    pub web_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResults {
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub artists: Vec<CatalogueArtist>,
    pub playlists: Vec<CataloguePlaylist>,
    /// Another page has more.
    pub more: bool,
    #[serde(default)]
    pub videos: Vec<CatalogueVideo>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlbumPage {
    pub album: CatalogueAlbum,
    pub songs: Vec<CatalogueSong>,
    /// The album's tracks the source has only as music videos.
    #[serde(default)]
    pub videos: Vec<CatalogueVideo>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistPage {
    pub artist: CatalogueArtist,
    /// Top songs.
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub singles: Vec<CatalogueAlbum>,
    pub related: Vec<CatalogueArtist>,
    /// The artist's music videos (a shelf of their own).
    #[serde(default)]
    pub videos: Vec<CatalogueVideo>,
    /// The source's words about the artist ("" when none).
    #[serde(default)]
    pub description: String,
    /// A wide picture for the top of the artist's page (a link; "" when none).
    #[serde(default)]
    pub banner: String,
    /// The playlist of all the artist's songs, when the source has one (the "Show all" of its
    /// top songs): what `Catalogue::artist_songs` reads.
    /// (Boxed: an artist page stays small next to the other pages.)
    #[serde(default)]
    pub songs_playlist: Option<Box<CataloguePlaylist>>,
    /// Other artists' albums this artist is on.
    #[serde(default)]
    pub appears_on: Vec<CatalogueAlbum>,
    /// Short texts as the service shows them ("15.9M subscribers", "20M monthly audience");
    /// "" when none.
    #[serde(default)]
    pub subscribers: String,
    #[serde(default)]
    pub audience: String,
    /// Playlists by the artist, and playlists the artist is on ("Featured on").
    #[serde(default)]
    pub playlists: Vec<CataloguePlaylist>,
    #[serde(default)]
    pub featured_on: Vec<CataloguePlaylist>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaylistPage {
    pub playlist: CataloguePlaylist,
    pub songs: Vec<CatalogueSong>,
    pub more: bool,
    #[serde(default)]
    pub videos: Vec<CatalogueVideo>,
    /// This page's songs and music videos in one list, in the playlist's own order (`songs`
    /// and `videos` are the same items, apart). Empty from a source that gives none: then
    /// `songs` and `videos` are all there is.
    #[serde(default)]
    pub rows: Vec<PlaylistRow>,
    /// How many of the playlist's items the service says cannot play here (on its last page).
    #[serde(default)]
    pub unavailable: u32,
}

/// One item of a playlist page: a song or a music video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaylistRow {
    Song(CatalogueSong),
    Video(CatalogueVideo),
}

impl PlaylistRow {
    /// What it plays as: a song through its source, a video as a video item.
    pub fn track(&self) -> Track {
        match self {
            PlaylistRow::Song(song) => song_track(song),
            PlaylistRow::Video(video) => video_track(video),
        }
    }
}

/// A playlist page's rows (songs and videos) as queue items, in their order.
pub fn row_items(rows: &[PlaylistRow], reason: &str) -> Vec<crate::audio::QueueItem> {
    rows.iter()
        .map(|row| crate::audio::QueueItem {
            track: row.track().into(),
            reason: reason.to_string(),
        })
        .collect()
}

/// One row of a home page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shelf {
    pub title: String,
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub artists: Vec<CatalogueArtist>,
    pub playlists: Vec<CataloguePlaylist>,
    #[serde(default)]
    pub videos: Vec<CatalogueVideo>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HomePage {
    pub shelves: Vec<Shelf>,
}

/// A page of the listener's own saved music on the source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryPage {
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub playlists: Vec<CataloguePlaylist>,
    pub more: bool,
    /// The artists the listener follows on the service, when it gives them.
    #[serde(default)]
    pub artists: Vec<CatalogueArtist>,
}

/// Where a radio starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Seed {
    Song(String),
    Artist(String),
    Album(String),
}

impl Seed {
    fn to_value(&self) -> Value {
        let (kind, id) = match self {
            Seed::Song(id) => ("song", id),
            Seed::Artist(id) => ("artist", id),
            Seed::Album(id) => ("album", id),
        };
        serde_json::json!({ "kind": kind, "id": id })
    }
}

/// How a song plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Stream {
    /// Needle's own engine plays this link.
    Link(Link),
    /// Only a player outside the core can play it (copy protection); `player` names it.
    Outside { player: String, id: String },
}

/// A catalogue source: a plugin, or one built into Needle. Every call may take a while (the
/// network): call off the interface's thread.
pub trait Catalogue: Send + Sync {
    fn info(&self) -> CatalogueInfo;
    fn search(&self, query: &str, kinds: &[Kind], page: u32) -> Result<SearchResults>;
    fn album(&self, id: &str) -> Result<AlbumPage>;
    fn artist(&self, id: &str) -> Result<ArtistPage>;
    fn playlist(&self, id: &str, page: u32) -> Result<PlaylistPage>;
    /// All of an artist's songs (Play and Shuffle of the whole artist, "All songs"): the
    /// artist page's top songs, unless the source can give more (a plugin's `songs_playlist`,
    /// Apple Music's whole list). At most [`ARTIST_SONGS_MOST`].
    fn artist_songs(&self, id: &str) -> Result<Vec<CatalogueSong>> {
        Ok(self.artist(id)?.songs)
    }
    fn home(&self) -> Result<HomePage>;
    fn radio(&self, seed: &Seed) -> Result<Vec<CatalogueSong>>;
    fn song(&self, id: &str) -> Result<CatalogueSong>;
    /// How to play a song. `failed` is the status of a link that stopped working while
    /// playing (403), when this asks again.
    fn stream(&self, id: &str, failed: Option<u16>) -> Result<Stream>;
    fn library(&self, page: u32) -> Result<LibraryPage>;
    /// The account's recently played songs on the service, newest first (a source with
    /// "history" in its capabilities, signed in); none for any other.
    fn history(&self) -> Result<Vec<CatalogueSong>> {
        Ok(vec![])
    }
    /// A music video's links: its sound (for Needle's engine) and its picture (for the app).
    /// A source without music videos has none.
    fn video(&self, _id: &str) -> Result<crate::video::VideoLinks> {
        bail!("{} has no music videos", self.info().name)
    }
    /// When the source cannot make this change to the listener's own music on the service:
    /// one plain line for the listener (ending in where to do it instead).
    fn refuses(&self, _change: Change) -> Option<String> {
        None
    }
}

/// A change to the listener's own music on a service, which some services do not let other
/// apps make (see [`Catalogue::refuses`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Take a song or an album out of the listener's library on the service.
    RemoveFromLibrary,
    DeletePlaylist,
    RenamePlaylist,
    /// Take songs out of a playlist on the service.
    RemoveFromPlaylist,
    ReorderPlaylist,
    /// Take a song out of the favourites.
    RemoveFavourite,
}

impl Change {
    pub const ALL: [Change; 6] = [
        Change::RemoveFromLibrary,
        Change::DeletePlaylist,
        Change::RenamePlaylist,
        Change::RemoveFromPlaylist,
        Change::ReorderPlaylist,
        Change::RemoveFavourite,
    ];
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "remove_from_library" => Change::RemoveFromLibrary,
            "delete_playlist" => Change::DeletePlaylist,
            "rename_playlist" => Change::RenamePlaylist,
            "remove_from_playlist" => Change::RemoveFromPlaylist,
            "reorder_playlist" => Change::ReorderPlaylist,
            "remove_favourite" => Change::RemoveFavourite,
            _ => return None,
        })
    }
}

// ---- Reading what a plugin gave -----------------------------------------------------------

fn text(value: &Value, key: &str) -> Option<String> {
    match &value[key] {
        Value::String(s) => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A link to an item's own page on its service, as the apps may open it: a normal https
/// address of at most 500 characters; anything else is dropped ("").
pub fn web_url(link: &str) -> String {
    let link = link.trim();
    if link.len() > 500 || !link.starts_with("https://") || link[8..].starts_with('/') {
        return String::new();
    }
    match reqwest::Url::parse(link) {
        Ok(url)
            if url.scheme() == "https"
                && url.host_str().is_some_and(|h| h.contains('.'))
                && url.username().is_empty()
                && url.password().is_none()
                && !link.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            link.to_string()
        }
        _ => String::new(),
    }
}

/// An item's `web_url`, checked.
fn page(value: &Value) -> String {
    text(value, "web_url").map_or_else(String::new, |link| web_url(&link))
}

fn number(value: &Value, key: &str) -> f64 {
    match &value[key] {
        Value::Number(n) => n.as_f64().unwrap_or(0.),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .unwrap_or(0.),
        _ => 0.,
    }
    .max(0.)
}

fn list<T>(value: &Value, key: &str, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    value[key]
        .as_array()
        .map(|items| items.iter().filter_map(read).take(MAX_ITEMS).collect())
        .unwrap_or_default()
}

/// The source's words for a music video (a song's own sound recording is none of these): also
/// an official upload of a lyric or live video, and an artist's official video the service
/// files as an episode.
const VIDEO_KINDS: [&str; 7] = [
    "omv",
    "uvc",
    "ugc",
    "video",
    "music_video",
    "official_source_music",
    "official_episode",
];

/// Whether a list item the source gave is a music video, by its `type`.
fn is_video_item(value: &Value) -> bool {
    text(value, "type").is_some_and(|t| VIDEO_KINDS.contains(&t.to_lowercase().as_str()))
}

fn video_from(source: &ItemSource, value: &Value) -> Option<CatalogueVideo> {
    let video = CatalogueVideo {
        source: source.clone(),
        id: text(value, "id")?,
        title: text(value, "title")?,
        artist: text(value, "artist").unwrap_or_default(),
        artist_id: text(value, "artist_id").unwrap_or_default(),
        duration: number(value, "duration"),
        cover: text(value, "thumbnail")
            .filter(|c| !c.is_empty())
            .or_else(|| text(value, "picture"))
            .or_else(|| text(value, "cover"))
            .unwrap_or_default(),
        song_id: text(value, "song_id").unwrap_or_default(),
        song_duration: number(value, "song_duration"),
        kind: text(value, "type").unwrap_or_default().to_lowercase(),
        explicit: value["explicit"].as_bool().unwrap_or(false),
        web_url: page(value),
        artists: crate::model::artist_credits(&value["artists"]),
    };
    (!video.id.is_empty() && !video.title.is_empty()).then_some(video)
}

/// An answer's songs and its music videos: a song list never holds a video (an item whose
/// `type` says video goes with the videos), and the pairs know each other's length.
fn songs_and_videos(
    source: &ItemSource,
    value: &Value,
    key: &str,
) -> (Vec<CatalogueSong>, Vec<CatalogueVideo>) {
    let mut songs = vec![];
    let mut videos: Vec<CatalogueVideo> = vec![];
    for item in value[key].as_array().into_iter().flatten() {
        if is_video_item(item) {
            videos.extend(video_from(source, item));
        } else if let Some(song) = song_from(source, item) {
            songs.push(song);
        }
    }
    for video in list(value, "videos", |v| video_from(source, v)) {
        if !videos.iter().any(|v| v.id == video.id) {
            videos.push(video);
        }
    }
    songs.truncate(MAX_ITEMS);
    videos.truncate(MAX_ITEMS);
    // The other version's length, when the item did not give it: from its pair in the same
    // answer, else from what the source's lists gave lately.
    for song in &mut songs {
        if song.video_duration > 0. || song.video_id.is_empty() {
            continue;
        }
        song.video_duration = videos
            .iter()
            .find(|v| v.id == song.video_id)
            .map(|v| v.duration)
            .or_else(|| seen_video(&source.id, &song.video_id).map(|v| v.duration))
            .unwrap_or(0.);
    }
    for video in &mut videos {
        if video.song_duration > 0. || video.song_id.is_empty() {
            continue;
        }
        video.song_duration = songs
            .iter()
            .find(|s| s.id == video.song_id)
            .map(|s| s.duration)
            .or_else(|| seen_song(&source.id, &video.song_id).map(|s| s.duration))
            .unwrap_or(0.);
    }
    remember(&songs, &videos);
    (songs, videos)
}

/// The songs and music videos the sources' answers gave lately, by source and id: what a switch
/// between a song and its video knows of the other one without asking.
type Seen<T> = LazyLock<std::sync::Mutex<HashMap<(String, String), T>>>;
static SEEN_SONGS: Seen<CatalogueSong> = LazyLock::new(Default::default);
static SEEN_VIDEOS: Seen<CatalogueVideo> = LazyLock::new(Default::default);
/// The most of each kept (the oldest are let go all at once past it).
const SEEN_MOST: usize = 5000;

pub(crate) fn remember(songs: &[CatalogueSong], videos: &[CatalogueVideo]) {
    {
        let mut seen = SEEN_SONGS.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() + songs.len() > SEEN_MOST {
            seen.clear();
        }
        for song in songs {
            let key = (song.source.id.clone(), song.id.clone());
            let mut song = song.clone();
            // A later list that does not name the pair keeps the one seen before.
            if song.video_id.is_empty()
                && let Some(before) = seen.get(&key)
            {
                song.video_id.clone_from(&before.video_id);
                song.video_duration = before.video_duration;
                song.video_cover.clone_from(&before.video_cover);
            }
            seen.insert(key, song);
        }
    }
    let mut seen = SEEN_VIDEOS.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() + videos.len() > SEEN_MOST {
        seen.clear();
    }
    for video in videos {
        let key = (video.source.id.clone(), video.id.clone());
        let mut video = video.clone();
        if video.song_id.is_empty()
            && let Some(before) = seen.get(&key)
        {
            video.song_id.clone_from(&before.song_id);
            video.song_duration = before.song_duration;
        }
        seen.insert(key, video);
    }
}

/// A video's large still (its `video(id)` answer): on the list entry seen before, so a video
/// made from it later starts with it.
pub(crate) fn better_still(source: &str, id: &str, still: &str) {
    if let Some(seen) = SEEN_VIDEOS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_mut(&(source.to_string(), id.to_string()))
    {
        seen.cover = still.to_string();
    }
}

/// A song a source's answers gave lately.
pub fn seen_song(source: &str, id: &str) -> Option<CatalogueSong> {
    SEEN_SONGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(source.to_string(), id.to_string()))
        .cloned()
}

/// A music video a source's answers gave lately.
pub fn seen_video(source: &str, id: &str) -> Option<CatalogueVideo> {
    SEEN_VIDEOS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(source.to_string(), id.to_string()))
        .cloned()
}

/// The version of the plugin behind each source, by source id (the plugin host keeps it).
static VERSIONS: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

/// Keep the plugins' versions (the plugin host, whenever its plugins change).
pub fn set_source_versions(versions: impl IntoIterator<Item = (String, String)>) {
    *VERSIONS.write().unwrap_or_else(|e| e.into_inner()) = Some(versions.into_iter().collect());
}

/// The version of the plugin behind a source now, when it is known.
pub fn source_version(source: &str) -> Option<String> {
    VERSIONS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(source)
        .cloned()
}

/// Asks a source for one song's own data (`song(id)`): the plugin host sets it. `None` when
/// it could not answer now (or the source has no music videos).
pub type SongFinder = dyn Fn(&str, &str) -> Option<CatalogueSong> + Send + Sync;
static SONG_FINDER: RwLock<Option<Arc<SongFinder>>> = RwLock::new(None);

pub fn set_song_finder(
    finder: impl Fn(&str, &str) -> Option<CatalogueSong> + Send + Sync + 'static,
) {
    *SONG_FINDER.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(finder));
}

/// The way to ask a source for one song (the plugin host's), when there is one.
pub fn song_finder() -> Option<Arc<SongFinder>> {
    SONG_FINDER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The source's own "this cannot be shown now" for a page: `{ error, retry_after }`.
fn page_error(value: &Value) -> Option<crate::sources::SourceError> {
    let message = value["error"].as_str().filter(|m| !m.trim().is_empty())?;
    Some(crate::sources::SourceError {
        message: message.trim().to_string(),
        retry_after: value["retry_after"]
            .as_f64()
            .filter(|s| s.is_finite() && *s > 0.)
            .map(|s| s.ceil() as u64),
    })
}

fn song_from(source: &ItemSource, value: &Value) -> Option<CatalogueSong> {
    if is_video_item(value) {
        return None;
    }
    let song = CatalogueSong {
        source: source.clone(),
        id: text(value, "id")?,
        title: text(value, "title")?,
        artist: text(value, "artist").unwrap_or_default(),
        artist_id: text(value, "artist_id").unwrap_or_default(),
        album: text(value, "album").unwrap_or_default(),
        album_id: text(value, "album_id").unwrap_or_default(),
        duration: number(value, "duration"),
        cover: text(value, "cover").unwrap_or_default(),
        year: number(value, "year") as i64,
        track: number(value, "track") as i64,
        disc: number(value, "disc") as i64,
        format: text(value, "format").unwrap_or_default().to_lowercase(),
        explicit: value["explicit"].as_bool().unwrap_or(false),
        video_id: text(value, "video_id").unwrap_or_default(),
        video_duration: number(value, "video_duration"),
        web_url: page(value),
        playable: value["playable"].as_bool().unwrap_or(true),
        sound_of_video: value["sound_of_video"].as_bool().unwrap_or(false),
        video_cover: text(value, "video_cover").unwrap_or_default(),
        artists: crate::model::artist_credits(&value["artists"]),
        video_checked: value["video_checked"].as_bool(),
    };
    // The account's mark, kept apart (see `crate::web_sign_in::liked`).
    if let Some(liked) = value["liked"].as_bool() {
        crate::web_sign_in::note_liked(&source.id, &song.id, liked);
    }
    // A video's sound in a song's place has no pair.
    let song = if song.sound_of_video {
        CatalogueSong {
            video_id: String::new(),
            video_duration: 0.,
            video_cover: String::new(),
            ..song
        }
    } else {
        song
    };
    (!song.id.is_empty() && !song.title.is_empty()).then_some(song)
}

fn album_from(source: &ItemSource, value: &Value) -> Option<CatalogueAlbum> {
    let album = CatalogueAlbum {
        source: source.clone(),
        id: text(value, "id")?,
        title: text(value, "title")?,
        artist: text(value, "artist").unwrap_or_default(),
        artist_id: text(value, "artist_id").unwrap_or_default(),
        cover: text(value, "cover").unwrap_or_default(),
        year: number(value, "year") as i64,
        count: number(value, "count") as i64,
        web_url: page(value),
        release: release_of(value),
        artists: crate::model::artist_credits(&value["artists"]),
    };
    (!album.id.is_empty() && !album.title.is_empty()).then_some(album)
}

/// The most characters of an artist's description, and of a short count text.
pub const DESCRIPTION_MOST: usize = 5000;
pub const COUNT_TEXT_MOST: usize = 80;

/// A text cut at `most` characters (on a character, never inside one).
fn short_text(value: &Value, key: &str, most: usize) -> String {
    let text = text(value, key).unwrap_or_default();
    match text.char_indices().nth(most) {
        Some((cut, _)) => text[..cut].trim_end().to_string(),
        None => text,
    }
}

/// What kind of release an album item says it is: its `release` ("album", "single", "ep",
/// "compilation"), else "single" when it says `single: true`.
fn release_of(value: &Value) -> String {
    let said = text(value, "release").unwrap_or_default().to_lowercase();
    if ["album", "single", "ep", "compilation"].contains(&said.as_str()) {
        return said;
    }
    if value["single"].as_bool() == Some(true) {
        return "single".into();
    }
    String::new()
}

fn artist_from(source: &ItemSource, value: &Value) -> Option<CatalogueArtist> {
    let artist = CatalogueArtist {
        source: source.clone(),
        id: text(value, "id")?,
        name: text(value, "name")?,
        cover: text(value, "cover").unwrap_or_default(),
        web_url: page(value),
    };
    (!artist.id.is_empty() && !artist.name.is_empty()).then_some(artist)
}

fn playlist_from(source: &ItemSource, value: &Value) -> Option<CataloguePlaylist> {
    let playlist = CataloguePlaylist {
        source: source.clone(),
        id: text(value, "id")?,
        title: text(value, "title")?,
        owner: text(value, "owner").unwrap_or_default(),
        cover: text(value, "cover").unwrap_or_default(),
        count: number(value, "count") as i64,
        web_url: page(value),
    };
    (!playlist.id.is_empty() && !playlist.title.is_empty()).then_some(playlist)
}

fn songs(source: &ItemSource, value: &Value, key: &str) -> Vec<CatalogueSong> {
    list(value, key, |v| song_from(source, v))
}

pub fn parse_search(source: &ItemSource, value: &Value) -> SearchResults {
    let (songs, videos) = songs_and_videos(source, value, "songs");
    SearchResults {
        songs,
        albums: list(value, "albums", |v| album_from(source, v)),
        artists: list(value, "artists", |v| artist_from(source, v)),
        playlists: list(value, "playlists", |v| playlist_from(source, v)),
        more: value["more"].as_bool().unwrap_or(false),
        videos,
    }
}

pub fn parse_album(source: &ItemSource, value: &Value) -> Result<AlbumPage> {
    let (songs, videos) = songs_and_videos(source, value, "songs");
    Ok(AlbumPage {
        album: album_from(source, value).ok_or_else(|| anyhow!("The source gave no album"))?,
        songs,
        videos,
    })
}

pub fn parse_artist(source: &ItemSource, value: &Value) -> Result<ArtistPage> {
    let (songs, videos) = songs_and_videos(source, value, "songs");
    // The account's mark, kept apart (see `crate::web_sign_in::subscribed`).
    if let (Some(id), Some(on)) = (text(value, "id"), value["subscribed"].as_bool()) {
        crate::web_sign_in::note_subscribed(&source.id, &id, on);
    }
    Ok(ArtistPage {
        artist: artist_from(source, value).ok_or_else(|| anyhow!("The source gave no artist"))?,
        songs,
        albums: list(value, "albums", |v| album_from(source, v)),
        singles: list(value, "singles", |v| album_from(source, v)),
        related: list(value, "related", |v| artist_from(source, v)),
        videos,
        description: short_text(value, "description", DESCRIPTION_MOST),
        // A wide picture: a plain https link, as an item's page.
        banner: text(value, "banner").map_or_else(String::new, |link| web_url(&link)),
        songs_playlist: playlist_from(source, &value["songs_playlist"]).map(Box::new),
        appears_on: list(value, "appears_on", |v| album_from(source, v)),
        subscribers: short_text(value, "subscribers", COUNT_TEXT_MOST),
        audience: short_text(value, "audience", COUNT_TEXT_MOST),
        playlists: list(value, "playlists", |v| playlist_from(source, v)),
        featured_on: list(value, "featured_on", |v| playlist_from(source, v)),
    })
}

pub fn parse_playlist(source: &ItemSource, value: &Value) -> Result<PlaylistPage> {
    let (songs, videos) = songs_and_videos(source, value, "songs");
    // The one list, in the playlist's order: the rows of `songs` (songs and videos), each as
    // read above; videos given apart come after them.
    let mut rows: Vec<PlaylistRow> = vec![];
    for item in value["songs"].as_array().into_iter().flatten() {
        let id = text(item, "id").unwrap_or_default();
        if is_video_item(item) {
            if let Some(video) = videos.iter().find(|v| v.id == id) {
                rows.push(PlaylistRow::Video(video.clone()));
            }
        } else if let Some(song) = songs.iter().find(|s| s.id == id) {
            rows.push(PlaylistRow::Song(song.clone()));
        }
    }
    for video in &videos {
        let listed = rows
            .iter()
            .any(|r| matches!(r, PlaylistRow::Video(v) if v.id == video.id));
        if !listed {
            rows.push(PlaylistRow::Video(video.clone()));
        }
    }
    rows.truncate(MAX_ITEMS * 2);
    Ok(PlaylistPage {
        playlist: playlist_from(source, value)
            .ok_or_else(|| anyhow!("The source gave no playlist"))?,
        songs,
        more: value["more"].as_bool().unwrap_or(false),
        videos,
        rows,
        unavailable: value["unavailable"]
            .as_u64()
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32,
    })
}

pub fn parse_home(source: &ItemSource, value: &Value) -> HomePage {
    let shelves = value
        .as_array()
        .or_else(|| value["shelves"].as_array())
        .map(|list| {
            list.iter()
                .filter_map(|shelf| {
                    let (songs, videos) = songs_and_videos(source, shelf, "songs");
                    let shelf = Shelf {
                        title: text(shelf, "title").unwrap_or_default(),
                        songs,
                        albums: self::list(shelf, "albums", |v| album_from(source, v)),
                        artists: self::list(shelf, "artists", |v| artist_from(source, v)),
                        playlists: self::list(shelf, "playlists", |v| playlist_from(source, v)),
                        videos,
                    };
                    let empty = shelf.songs.is_empty()
                        && shelf.albums.is_empty()
                        && shelf.artists.is_empty()
                        && shelf.playlists.is_empty()
                        && shelf.videos.is_empty();
                    (!empty).then_some(shelf)
                })
                .take(MAX_SHELVES)
                .collect()
        })
        .unwrap_or_default();
    HomePage { shelves }
}

pub fn parse_songs(source: &ItemSource, value: &Value) -> Vec<CatalogueSong> {
    value
        .as_array()
        .or_else(|| value["songs"].as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| song_from(source, v))
                .take(MAX_ITEMS)
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_library(source: &ItemSource, value: &Value) -> LibraryPage {
    LibraryPage {
        songs: songs(source, value, "songs"),
        albums: list(value, "albums", |v| album_from(source, v)),
        playlists: list(value, "playlists", |v| playlist_from(source, v)),
        more: value["more"].as_bool().unwrap_or(false),
        artists: list(value, "artists", |v| artist_from(source, v)),
    }
}

/// Read what a plugin's `stream(id)` gave: a link as text, a link with what goes with it, or
/// an outside player's song.
pub fn parse_stream(value: &Value) -> Result<Stream> {
    // The source's own "this cannot play now", maybe with how long to leave it alone.
    if let Some(message) = value["error"].as_str().filter(|m| !m.trim().is_empty()) {
        return Err(crate::sources::SourceError {
            message: message.trim().to_string(),
            retry_after: value["retry_after"]
                .as_f64()
                .filter(|s| s.is_finite() && *s > 0.)
                .map(|s| s.ceil() as u64),
        }
        .into());
    }
    if let Some(url) = value.as_str() {
        return Ok(Stream::Link(Link {
            url: url.to_string(),
            ..Default::default()
        }));
    }
    if let Some(player) = value["outside"].as_str().filter(|p| !p.is_empty()) {
        return Ok(Stream::Outside {
            player: player.to_string(),
            id: text(value, "id").unwrap_or_default(),
        });
    }
    let url = value["url"]
        .as_str()
        .filter(|u| !u.is_empty())
        .ok_or_else(|| anyhow!("The source gave no stream link"))?;
    let mut headers = vec![];
    if let Some(map) = value["headers"].as_object() {
        for (key, value) in map {
            if let Some(value) = value.as_str() {
                headers.push((key.clone(), value.to_string()));
            }
        }
    }
    Ok(Stream::Link(Link {
        url: url.to_string(),
        expires_at: value["expires_at"].as_f64().map(|t| t as i64),
        format: text(value, "format")
            .filter(|f| !f.is_empty())
            .map(|f| f.to_lowercase()),
        headers,
        open_ended: value["open_ended"].as_bool().unwrap_or(false),
        bitrate: crate::sources::kbps(value["bitrate"].as_f64()),
    }))
}

// ---- Plugins as catalogue sources ---------------------------------------------------------

#[path = "catalogue_pages.rs"]
mod pages;
pub(crate) use pages::forget_pages;

/// A plugin that is a catalogue source, asked through the plugin thread.
pub struct PluginCatalogue {
    host: PluginHost,
    info: CatalogueInfo,
    /// What its items carry as their source.
    tag: ItemSource,
}

impl PluginCatalogue {
    pub fn new(host: PluginHost, info: CatalogueInfo) -> Self {
        let tag = info.item_source();
        Self { host, info, tag }
    }

    /// Ask the plugin one of its page functions. What it says when it cannot answer (an error
    /// it throws, or `{ error, retry_after }`) is its own sentence, shown as it is.
    fn ask(&self, function: &'static str, can: bool, args: Vec<Value>) -> Result<Value> {
        if !can {
            bail!("{} cannot do that", self.info.name);
        }
        // While it rests (it asked, or Needle's own budget is used up): its line at once.
        if let Some(rest) = crate::sources::rest_line(&self.info.id) {
            return Err(rest.into());
        }
        let value = self
            .host
            .catalogue_call(&self.info.id, function, args)
            .map_err(|error| crate::sources::SourceError {
                message: format!("{error:#}"),
                retry_after: None,
            })?;
        if let Some(error) = page_error(&value) {
            // It asked to be left alone for a while: kept, so nothing asks it meanwhile.
            if let Some(seconds) = error.retry_after {
                crate::sources::rest(&self.info.id, seconds, &error.message);
            }
            return Err(error.into());
        }
        Ok(value)
    }
}

impl Catalogue for PluginCatalogue {
    fn info(&self) -> CatalogueInfo {
        self.info.clone()
    }
    fn search(&self, query: &str, kinds: &[Kind], page: u32) -> Result<SearchResults> {
        let kinds: Vec<Value> = kinds.iter().map(|k| Value::from(k.name())).collect();
        self.page(
            "find",
            self.info.capabilities.search,
            vec![query.into(), kinds.into(), page.into()],
            |v| Ok(parse_search(&self.tag, v)),
        )
    }
    fn album(&self, id: &str) -> Result<AlbumPage> {
        self.page(
            "album",
            self.info.capabilities.album,
            vec![id.into()],
            |v| parse_album(&self.tag, v),
        )
    }
    fn artist(&self, id: &str) -> Result<ArtistPage> {
        self.page(
            "artist",
            self.info.capabilities.artist,
            vec![id.into()],
            |v| parse_artist(&self.tag, v),
        )
    }
    /// The artist's `songs_playlist` read page by page (at most [`ARTIST_SONG_PAGES`] pages and
    /// [`ARTIST_SONGS_MOST`] songs; each page is one call with its own request budget), else
    /// the page's top songs.
    fn artist_songs(&self, id: &str) -> Result<Vec<CatalogueSong>> {
        let page = self.artist(id)?;
        let Some(list) = page.songs_playlist.clone() else {
            return Ok(page.songs);
        };
        let mut all: Vec<CatalogueSong> = vec![];
        let mut seen = std::collections::HashSet::new();
        for n in 0..ARTIST_SONG_PAGES {
            let part = match self.playlist(&list.id, n) {
                Ok(part) => part,
                // A later page that fails: what came so far.
                Err(_) if n > 0 => break,
                Err(error) => return Err(error),
            };
            for song in part.songs {
                if all.len() < ARTIST_SONGS_MOST && seen.insert(song.id.clone()) {
                    all.push(song);
                }
            }
            if !part.more || all.len() >= ARTIST_SONGS_MOST {
                break;
            }
        }
        Ok(if all.is_empty() { page.songs } else { all })
    }
    fn playlist(&self, id: &str, page: u32) -> Result<PlaylistPage> {
        self.page(
            "playlist",
            self.info.capabilities.playlist,
            vec![id.into(), page.into()],
            |v| parse_playlist(&self.tag, v),
        )
    }
    fn home(&self) -> Result<HomePage> {
        self.page("home", self.info.capabilities.home, vec![], |v| {
            Ok(parse_home(&self.tag, v))
        })
    }
    fn history(&self) -> Result<Vec<CatalogueSong>> {
        let can = crate::web_sign_in::account(&self.info.id).can().history;
        if !can {
            return Ok(vec![]);
        }
        self.page("history", true, vec![], |v| Ok(parse_songs(&self.tag, v)))
    }
    fn radio(&self, seed: &Seed) -> Result<Vec<CatalogueSong>> {
        let value = self.ask("radio", self.info.capabilities.radio, vec![seed.to_value()])?;
        Ok(parse_songs(&self.tag, &value))
    }
    fn song(&self, id: &str) -> Result<CatalogueSong> {
        let value = self.ask("song", self.info.capabilities.song, vec![id.into()])?;
        song_from(&self.tag, &value).ok_or_else(|| anyhow!("The source gave no song"))
    }
    fn stream(&self, id: &str, failed: Option<u16>) -> Result<Stream> {
        if let Some(status) = failed {
            // Only a notice: a plugin without it is asked for a link again all the same.
            let _ = self.host.catalogue_call(
                &self.info.id,
                "stream_failed",
                vec![id.into(), status.into()],
            );
        }
        // What the source says when it cannot give a link is its own sentence.
        let value = self
            .host
            .catalogue_call(&self.info.id, "stream", vec![id.into()])
            .map_err(|error| crate::sources::SourceError {
                message: format!("{error:#}"),
                retry_after: None,
            })?;
        parse_stream(&value)
    }
    fn library(&self, page: u32) -> Result<LibraryPage> {
        self.page(
            "library",
            self.info.capabilities.library,
            vec![page.into()],
            |v| Ok(parse_library(&self.tag, v)),
        )
    }
    fn video(&self, id: &str) -> Result<crate::video::VideoLinks> {
        let value = self.ask("video", self.info.capabilities.video, vec![id.into()])?;
        crate::video::parse_video(&value)
    }
}

// ---- All catalogue sources ----------------------------------------------------------------

/// Sources built into Needle, by id.
static BUILT_IN: LazyLock<RwLock<Vec<Arc<dyn Catalogue>>>> = LazyLock::new(Default::default);

/// Add a catalogue source built into Needle (it replaces one with the same id). Its songs
/// stream through it too.
pub fn register(source: Arc<dyn Catalogue>) {
    let mut all = BUILT_IN.write().unwrap_or_else(|e| e.into_inner());
    let info = source.info();
    all.retain(|s| s.info().id != info.id);
    if info.stream_only {
        crate::sources::set_stream_only(&info.id, true);
    }
    describe_sources([info.item_source()]);
    all.push(source);
}

/// The built-in source with this id.
pub fn built_in(id: &str) -> Option<Arc<dyn Catalogue>> {
    BUILT_IN
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|s| s.info().id == id)
        .cloned()
}

/// Whether the source `source` refuses `change` (see [`Catalogue::refuses`]): its plain line.
pub fn refusal(host: &PluginHost, source: &str, change: Change) -> Option<String> {
    self::source(host, source)?.refuses(change)
}

/// Whether a library song's source refuses `change` for it (a built-in source's song).
pub fn refusal_for(track: &Track, change: Change) -> Option<String> {
    let (source, _) = track.source()?;
    built_in(source)?.refuses(change)
}

/// Every catalogue source that is on: the built-in ones first, then the turned-on plugins.
pub fn all(host: &PluginHost) -> Vec<Arc<dyn Catalogue>> {
    let mut sources: Vec<Arc<dyn Catalogue>> =
        BUILT_IN.read().unwrap_or_else(|e| e.into_inner()).clone();
    for info in host.catalogues() {
        if !sources.iter().any(|s| s.info().id == info.id) {
            sources.push(Arc::new(PluginCatalogue::new(host.clone(), info)));
        }
    }
    sources
}

/// The catalogue source with this id, when it is on.
pub fn source(host: &PluginHost, id: &str) -> Option<Arc<dyn Catalogue>> {
    all(host).into_iter().find(|s| s.info().id == id)
}

/// One source's part of a search.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceResults {
    pub source: CatalogueInfo,
    pub results: Result<SearchResults, String>,
}

/// Search every catalogue source that searches, each on its own thread; one group per source,
/// in the order of [`all`]. A source that fails gives its error, not an empty group.
pub fn search_all(host: &PluginHost, query: &str, kinds: &[Kind], page: u32) -> Vec<SourceResults> {
    let sources: Vec<_> = all(host)
        .into_iter()
        .filter(|s| s.info().capabilities.search)
        .collect();
    std::thread::scope(|scope| {
        let running: Vec<_> = sources
            .iter()
            .map(|source| {
                scope.spawn(move || SourceResults {
                    source: source.info(),
                    results: source
                        .search(query, kinds, page)
                        .map_err(|e| format!("{e:#}")),
                })
            })
            .collect();
        running
            .into_iter()
            .zip(&sources)
            .map(|(job, source)| {
                job.join().unwrap_or_else(|_| SourceResults {
                    source: source.info(),
                    results: Err("The search failed".into()),
                })
            })
            .collect()
    })
}

/// How the core plays a catalogue song (for `sources`): `None` when `source` is not a
/// catalogue source that is on, so today's music servers keep their own way.
pub fn resolve(
    host: &PluginHost,
    source: &str,
    id: &str,
    failed: Option<u16>,
) -> Option<Result<Resolved>> {
    let catalogue = self::source(host, source)?;
    if let Some(video) = id.strip_prefix(crate::video::PREFIX) {
        return Some(resolve_video(&*catalogue, source, video));
    }
    Some(catalogue.stream(id, failed).map(|stream| match stream {
        Stream::Link(link) => Resolved::Link(link),
        Stream::Outside { player, id } => Resolved::Outside { player, id },
    }))
}

/// How a music video plays: its own sound through Needle's engine (a link, as a song's), its
/// picture kept for the app. Asked again (an expired or refused sound link), the picture comes
/// fresh too. A video with only picture and sound in one file, or an app that can only play
/// them together, is an outside stream for the video player (not built).
pub fn resolve_video(catalogue: &dyn Catalogue, source: &str, id: &str) -> Result<Resolved> {
    let links = catalogue.video(id)?;
    crate::plugin_calls::switch_step("video(id) answered");
    crate::video::keep(source, id, &links);
    match links.sound {
        Some(sound) if crate::video::shape() != crate::video::Shape::Together => {
            Ok(Resolved::Link(sound))
        }
        _ => Ok(Resolved::Outside {
            player: crate::video::OUTSIDE_PLAYER.into(),
            id: catalogue_id(source, id),
        }),
    }
}

/// The name of a catalogue item across the bridges: `<source id>:<service id>`.
pub fn catalogue_id(source: &str, id: &str) -> String {
    format!("{source}:{id}")
}

/// The source and the service's id of a catalogue item's name.
pub fn parse_catalogue_id(name: &str) -> Option<(&str, &str)> {
    name.split_once(':')
        .filter(|(s, i)| !s.is_empty() && !i.is_empty())
}

/// A library track for a catalogue song (not stored): it plays through its source. It keeps the
/// source's artist and album ids and its music video's id.
pub fn song_track(song: &CatalogueSong) -> Track {
    let mut track = song_track_plain(song);
    // Its video's still: as the source gave it with the pair, else from its lists.
    let video_still = if !song.video_cover.is_empty() || song.video_id.is_empty() {
        song.video_cover.clone()
    } else {
        seen_video(&song.source.id, &song.video_id)
            .map(|v| v.cover)
            .unwrap_or_default()
    };
    let ids = crate::model::CatalogueIds {
        artist_id: song.artist_id.clone(),
        album_id: song.album_id.clone(),
        video_id: song.video_id.clone(),
        other_length: song.video_duration,
        picture: song.cover.clone(),
        web_url: web_url(&song.web_url),
        other_picture: video_still,
        ..Default::default()
    };
    if ids != crate::model::CatalogueIds::default() {
        track.catalogue = Some(ids);
    }
    track
}

/// A queue item for a music video (never a library row): its sound plays through its source
/// (`video(id)`), and it knows its song.
pub fn video_track(video: &CatalogueVideo) -> Track {
    let mut track = crate::sources::to_track(
        &video.source.id,
        &crate::sources::Song {
            id: format!("{}{}", crate::video::PREFIX, video.id),
            title: video.title.clone(),
            artist: video.artist.clone(),
            artists: video.artists.clone(),
            duration: video.duration,
            ..Default::default()
        },
        chrono::Utc::now().timestamp(),
    );
    track.catalogue = Some(crate::model::CatalogueIds {
        artist_id: video.artist_id.clone(),
        song_id: video.song_id.clone(),
        other_length: video.song_duration,
        picture: video.cover.clone(),
        web_url: web_url(&video.web_url),
        ..Default::default()
    });
    // A video from an artist's own list often has no artist of its own: its song's names.
    if !video.song_id.is_empty()
        && let Some(song) = seen_song(&video.source.id, &video.song_id)
    {
        crate::video::fill_from_song(&mut track, &song_track(&song));
    }
    track
}

fn song_track_plain(song: &CatalogueSong) -> Track {
    crate::sources::to_track(
        &song.source.id,
        &crate::sources::Song {
            id: song.id.clone(),
            title: song.title.clone(),
            artist: song.artist.clone(),
            artists: song.artists.clone(),
            album: song.album.clone(),
            album_artist: String::new(),
            year: song.year,
            track: song.track,
            disc: song.disc,
            duration: song.duration,
            format: song.format.clone(),
            ..Default::default()
        },
        chrono::Utc::now().timestamp(),
    )
}

/// A row of a plugin's playlist, as a server playlist's entry: a song, or a music video (a map
/// with a video `type`, as in other lists; its id then starts with `crate::video::PREFIX`, the
/// id its video item has everywhere). `None` for a row Needle cannot read (no title).
/// Whether a list row is a music video (its `type`).
pub(crate) fn is_video_row(row: &Value) -> bool {
    is_video_item(row)
}

pub(crate) fn source_song_of(source: &ItemSource, row: &Value) -> Option<crate::sources::Song> {
    if is_video_item(row) {
        let video = video_from(source, row)?;
        return Some(crate::sources::Song {
            id: format!("{}{}", crate::video::PREFIX, video.id),
            title: video.title.clone(),
            artist: video.artist.clone(),
            artists: video.artists.clone(),
            duration: video.duration,
            ids: crate::model::CatalogueIds {
                artist_id: video.artist_id.clone(),
                song_id: video.song_id.clone(),
                other_length: video.song_duration,
                picture: video.cover.clone(),
                web_url: web_url(&video.web_url),
                ..Default::default()
            },
            ..Default::default()
        });
    }
    let song = song_from(source, row)?;
    Some(crate::sources::Song {
        id: song.id.clone(),
        title: song.title.clone(),
        artist: song.artist.clone(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        year: song.year,
        track: song.track,
        disc: song.disc,
        duration: song.duration,
        format: song.format.clone(),
        cover: song.cover.clone(),
        ids: crate::model::CatalogueIds {
            artist_id: song.artist_id.clone(),
            album_id: song.album_id.clone(),
            video_id: song.video_id.clone(),
            web_url: web_url(&song.web_url),
            ..Default::default()
        },
        ..Default::default()
    })
}

/// Add catalogue songs to the library ("Add to library"): each becomes a row as a music
/// server's songs are. A song already there keeps its ratings and plays (and comes back if
/// it was marked missing). Covers are fetched beside. Returns the library ids, in order.
pub fn add_to_library(library: &Library, songs: &[CatalogueSong]) -> Result<Vec<String>> {
    let mut ids = vec![];
    let mut covers = vec![];
    for song in songs {
        if song.source.id.is_empty() || song.id.is_empty() {
            continue;
        }
        let mut track = song_track(song);
        match library.track(&track.id)? {
            Some(old) => {
                track.added_at = old.added_at;
                track.rating = old.rating;
                track.play_count = old.play_count;
                track.last_played = old.last_played;
                track.artwork = old.artwork.clone();
                track.replay_gain = old.replay_gain;
                track.replay_peak = old.replay_peak;
                track.bpm = old.bpm;
                // The type and bitrate its link gave (the player's chip, `note_chip`) stay
                // when the list says none.
                if track.format.is_empty() {
                    track.format = old.format.clone();
                }
                if track.bitrate <= 0 {
                    track.bitrate = old.bitrate;
                }
                // Added again from a list that does not carry its video (an album page, say):
                // the pair, the page and the ids it had stay.
                track.catalogue = crate::model::CatalogueIds::merged(
                    old.catalogue.as_ref(),
                    track.catalogue.as_ref(),
                );
                if old.artwork.is_none() && !song.cover.is_empty() {
                    covers.push((track.id.clone(), song.cover.clone(), song.cover.clone()));
                }
            }
            None if !song.cover.is_empty() => {
                covers.push((track.id.clone(), song.cover.clone(), song.cover.clone()));
            }
            None => {}
        }
        library.upsert(&track)?;
        ids.push(track.id);
    }
    if !covers.is_empty() {
        let library = library.clone();
        std::thread::spawn(move || {
            crate::sources::fetch_covers(&library, &covers, || {});
        });
    }
    Ok(ids)
}

/// Group catalogue songs by source (for the apps' "On your server" part and play queues).
pub fn by_source(songs: &[CatalogueSong]) -> HashMap<String, Vec<CatalogueSong>> {
    let mut groups: HashMap<String, Vec<CatalogueSong>> = HashMap::new();
    for song in songs {
        groups
            .entry(song.source.id.clone())
            .or_default()
            .push(song.clone());
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plugin_answers_are_read_leniently() {
        let cat = ItemSource::plain("cat");
        let found = parse_search(
            &cat,
            &json!({
                "songs": [
                    { "id": "s1", "title": "One", "duration": "61.5", "year": 2001, "format": "M4A" },
                    { "id": "", "title": "no id" },
                    { "title": "no id at all" },
                    { "id": 7, "title": "A number id" },
                ],
                "albums": [{ "id": "a1", "title": "Album", "count": "12" }],
                "artists": [{ "id": "r1", "name": "Artist" }, { "id": "r2" }],
                "playlists": [{ "id": "p1", "title": "Mix", "owner": "me" }],
                "more": true,
            }),
        );
        assert_eq!(found.songs.len(), 2);
        assert_eq!(found.songs[0].duration, 61.5);
        assert_eq!(found.songs[0].format, "m4a");
        assert_eq!(found.songs[1].id, "7");
        assert_eq!(found.albums[0].count, 12);
        assert_eq!(found.artists.len(), 1);
        assert!(found.more);
        let many: Vec<Value> = (0..MAX_ITEMS + 10)
            .map(|i| json!({ "id": i.to_string(), "title": "x" }))
            .collect();
        assert_eq!(parse_songs(&cat, &json!(many)).len(), MAX_ITEMS);
        assert!(parse_album(&cat, &json!({ "songs": [] })).is_err());
        assert_eq!(
            found.songs[0].source, cat,
            "every item says where it is from"
        );
        assert_eq!(found.albums[0].source, cat);
        let home = parse_home(
            &cat,
            &json!([{ "title": "New", "albums": [{ "id": "a", "title": "A" }] }, { "title": "Empty" }]),
        );
        assert_eq!(home.shelves.len(), 1);
    }

    /// An item's own page: a normal https link of at most 500 characters; anything else is
    /// dropped. It goes through every kind of answer.
    #[test]
    fn items_carry_their_own_web_page() {
        let ok = "https://music.example.com/watch?v=abc&list=x";
        assert_eq!(web_url(ok), ok);
        assert_eq!(web_url(&format!("  {ok}  ")), ok);
        for bad in [
            "http://music.example.com/a",
            "javascript:alert(1)",
            "https://",
            "https:///nothing",
            "https://user:secret@music.example.com/a",
            "https://music.example.com/a b",
            "ftp://music.example.com/a",
            "",
        ] {
            assert_eq!(web_url(bad), "", "{bad}");
        }
        let long = format!("https://music.example.com/{}", "a".repeat(480));
        assert_eq!(web_url(&long), "", "over 500 characters");
        let short = format!("https://music.example.com/{}", "a".repeat(400));
        assert_eq!(web_url(&short), short);

        let cat = ItemSource::plain("cat");
        let page = |s: &str| format!("https://music.example.com/{s}");
        let found = parse_search(
            &cat,
            &json!({
                "songs": [
                    { "id": "s1", "title": "One", "web_url": page("s1"), "video_id": "v1" },
                    { "id": "s2", "title": "Two", "web_url": "http://music.example.com/s2" },
                    { "id": "s3", "title": "Three", "web_url": long },
                ],
                "videos": [{ "id": "v1", "title": "One (Video)", "type": "omv", "web_url": page("v1") }],
                "albums": [{ "id": "a1", "title": "Album", "web_url": page("a1") }],
                "artists": [{ "id": "r1", "name": "Artist", "web_url": page("r1") }],
                "playlists": [{ "id": "p1", "title": "Mix", "web_url": page("p1") }],
            }),
        );
        assert_eq!(found.songs[0].web_url, page("s1"));
        assert_eq!(found.songs[1].web_url, "", "not https");
        assert_eq!(found.songs[2].web_url, "", "too long");
        assert_eq!(found.videos[0].web_url, page("v1"));
        assert_eq!(found.albums[0].web_url, page("a1"));
        assert_eq!(found.artists[0].web_url, page("r1"));
        assert_eq!(found.playlists[0].web_url, page("p1"));
        let album = parse_album(
            &cat,
            &json!({ "id": "a1", "title": "Album", "web_url": page("a1"),
                     "songs": [{ "id": "s1", "title": "One", "web_url": page("s1") }] }),
        )
        .unwrap();
        assert_eq!(album.album.web_url, page("a1"));
        assert_eq!(album.songs[0].web_url, page("s1"));
        let artist = parse_artist(
            &cat,
            &json!({ "id": "r1", "name": "Artist", "web_url": page("r1"),
                     "songs": [{ "id": "s1", "title": "One", "web_url": page("s1") }] }),
        )
        .unwrap();
        assert_eq!(artist.artist.web_url, page("r1"));
        assert_eq!(artist.songs[0].web_url, page("s1"));
        // The playing item and the queue item (a song's and a video's) carry it.
        let track = song_track(&found.songs[0]);
        assert_eq!(track.catalogue.as_ref().unwrap().web_url, page("s1"));
        let video = video_track(&found.videos[0]);
        assert_eq!(video.catalogue.as_ref().unwrap().web_url, page("v1"));
        // Its other version does not take it: its page is its own.
        assert_eq!(
            crate::video::other_version(&track)
                .unwrap()
                .catalogue
                .unwrap()
                .web_url,
            ""
        );
        // Kept on the library row made from it ("Add to library"), with its ids.
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let ids = add_to_library(&library, &found.songs[..1]).unwrap();
        let row = library.track(&ids[0]).unwrap().unwrap();
        assert_eq!(row.catalogue.unwrap().web_url, page("s1"));
    }

    /// A song may give its video's length and a video its song's: kept when the pair is not in
    /// the same answer, and the pairing never overwrites a length the item gave.
    #[test]
    fn items_give_the_other_versions_length() {
        let cat = ItemSource::plain("lengths-test");
        let found = parse_search(
            &cat,
            &json!({
                "songs": [
                    { "id": "s1", "title": "Love", "duration": 177, "video_id": "v1", "video_duration": "178.5" },
                    { "id": "s2", "title": "Paired", "duration": 200, "video_id": "v2" },
                    { "id": "s3", "title": "Own", "duration": 200, "video_id": "v2", "video_duration": 190 },
                ],
                "videos": [
                    { "id": "v2", "title": "Paired (Video)", "duration": 201, "song_id": "s2" },
                    { "id": "v9", "title": "Lone (Video)", "duration": 60, "song_id": "s9", "song_duration": 58 },
                ],
            }),
        );
        assert_eq!(
            found.songs[0].video_duration, 178.5,
            "given, its video not in the answer"
        );
        assert_eq!(
            found.songs[1].video_duration, 201.,
            "from the pair in the answer"
        );
        assert_eq!(
            found.songs[2].video_duration, 190.,
            "a given length is not overwritten"
        );
        assert_eq!(found.videos[0].song_duration, 200.);
        assert_eq!(found.videos[1].song_duration, 58.);
        let track = song_track(&found.songs[0]);
        assert_eq!(track.catalogue.as_ref().unwrap().other_length, 178.5);
        // The video's own track then has a length for the bar and the same-second rule.
        let other = crate::video::other_version(&track).unwrap();
        assert_eq!(other.duration, 178.5);
        // What the lists gave lately fills a later answer that lacks it.
        let later = parse_search(
            &cat,
            &json!({ "songs": [{ "id": "s5", "title": "Later", "video_id": "v2" }] }),
        );
        assert_eq!(later.songs[0].video_duration, 201.);
    }

    #[test]
    fn a_source_can_say_a_song_cannot_play_now() {
        let error = parse_stream(
            &json!({ "error": "Too many requests. Try in a while.", "retry_after": 299.5 }),
        )
        .unwrap_err();
        let error = crate::sources::source_error(&error).unwrap();
        assert_eq!(error.message, "Too many requests. Try in a while.");
        assert_eq!(error.retry_after, Some(300));
        let plain = parse_stream(&json!({ "error": "Not here." })).unwrap_err();
        assert_eq!(plain.to_string(), "Not here.");
        assert!(
            crate::sources::source_error(&plain)
                .unwrap()
                .retry_after
                .is_none()
        );
        let Stream::Link(link) =
            parse_stream(&json!({ "url": "https://x/c", "open_ended": true })).unwrap()
        else {
            panic!("a link")
        };
        assert!(link.open_ended);
        let Stream::Link(link) = parse_stream(&json!({ "url": "https://x/c" })).unwrap() else {
            panic!("a link")
        };
        assert!(!link.open_ended, "bounded parts by default");
    }

    #[test]
    fn streams_are_links_with_their_details_or_outside_songs() {
        assert_eq!(
            parse_stream(&json!("https://x/a.m4a")).unwrap(),
            Stream::Link(Link {
                url: "https://x/a.m4a".into(),
                ..Default::default()
            })
        );
        let Stream::Link(link) = parse_stream(&json!({
            "url": "https://x/b", "expires_at": 1700000000, "format": "M4A",
            "headers": { "User-Agent": "test", "X-Bad": 3 },
        }))
        .unwrap() else {
            panic!("a link")
        };
        assert_eq!(link.expires_at, Some(1_700_000_000));
        assert_eq!(link.format.as_deref(), Some("m4a"));
        assert_eq!(link.bitrate, None);
        // A bitrate in kbps, or in bits per second as YouTube's formats give it.
        for (said, kbps) in [
            (json!(160), Some(160)),
            (json!(131_687), Some(132)),
            (json!(0), None),
            (json!("x"), None),
        ] {
            let Stream::Link(link) =
                parse_stream(&json!({ "url": "https://x/c", "bitrate": said })).unwrap()
            else {
                panic!("a link")
            };
            assert_eq!(link.bitrate, kbps);
        }
        assert_eq!(
            link.headers,
            [("User-Agent".to_string(), "test".to_string())]
        );
        assert_eq!(
            parse_stream(&json!({ "outside": "some-player", "id": "42" })).unwrap(),
            Stream::Outside {
                player: "some-player".into(),
                id: "42".into()
            }
        );
        assert!(parse_stream(&json!({})).is_err());
        assert_eq!(parse_catalogue_id("cat:a:b"), Some(("cat", "a:b")));
        assert_eq!(parse_catalogue_id(":x"), None);
    }

    #[test]
    fn marks_are_path_data_only() {
        assert!(valid_mark("M0 0L10 10H5V2Z").is_ok());
        assert!(valid_mark("m1.5,2.5 c-1e-3 .5 1 1 2 2 z").is_ok());
        assert!(valid_mark("M 12 2 a 10 10 0 1 0 0.001 0 Z").is_ok());
        for bad in [
            "",
            "   ",
            "<svg><path d='M0 0'/></svg>",
            "M0 0 L10 10\" onload=\"x",
            "M0 0 <script>",
            "url(#a)",
            "L0 0",
            "M",
            "M0 0 X5 5",
        ] {
            assert!(valid_mark(bad).is_err(), "{bad:?} must be refused");
        }
        assert!(
            valid_mark(&format!("M0 0{}", " L1 1".repeat(MAX_MARK))).is_err(),
            "too long"
        );
        assert!(valid_mark(&format!("M0 0{}", " L1 1".repeat(100))).is_ok());
    }

    #[test]
    fn library_songs_from_a_source_say_which() {
        let file = Track {
            path: "C:/Music/a.flac".into(),
            ..Default::default()
        };
        assert_eq!(source_of(&file), None, "files on the device have no source");
        let song = crate::sources::to_track(
            "mark-test-server",
            &crate::sources::Song {
                id: "1".into(),
                title: "A".into(),
                ..Default::default()
            },
            0,
        );
        assert_eq!(source_of(&song).unwrap().name, "mark-test-server");
        describe_sources([ItemSource {
            id: "mark-test-server".into(),
            name: "My server".into(),
            mark: None,
            kind: SourceKind::Server,
        }]);
        let source = source_of(&song).unwrap();
        assert_eq!(
            (source.name.as_str(), source.kind),
            ("My server", SourceKind::Server)
        );
    }

    #[test]
    fn info_says_what_a_source_can_do() {
        let info = CatalogueInfo::from_value(
            "cat",
            "Plugin name",
            &json!({ "capabilities": ["search", "Album", "stream"], "stream_only": true, "sign_in": "web" }),
        );
        assert_eq!(info.name, "Plugin name");
        assert!(info.capabilities.search && info.capabilities.album && !info.capabilities.home);
        assert!(info.stream_only);
        assert_eq!(info.sign_in, SignIn::WebPage);
    }
}
