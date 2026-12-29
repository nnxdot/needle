//! Catalogue sources and plugins from a link, for the apps (Kotlin and Swift through UniFFI):
//! search with results by source, the album / artist / playlist / home / radio / library
//! pages, Add to library, playing catalogue songs, and a plugin from a link (look, install,
//! update). Every call that asks a source may take seconds (the network): call it off the
//! interface's thread.
use crate::{Needle, NeedleError, Result};
use needle_core::{
    audio::{Command, QueueItem},
    catalogue::{self as core, ItemSource, Kind, Seed, SignIn, SourceKind, SourceResults},
    plugin_link::{self, repositories},
    plugins::{PluginEvent, PluginHost},
};

fn failed(error: impl std::fmt::Display) -> NeedleError {
    NeedleError::Failed(error.to_string())
}

/// "Play next" (`next`) or "Add to queue" for source songs, as the Windows app does for the same
/// menu rows (`crates/needle/src/ui/mod.rs`, `play_next` / `enqueue`): each song as its track,
/// with the same reason. `None` when there is nothing to queue.
pub(crate) fn queue_command(songs: &[core::CatalogueSong], next: bool) -> Option<Command> {
    let reason = if next {
        "Chosen to play next by you"
    } else {
        "Added to the queue by you"
    };
    let items: Vec<QueueItem> = songs
        .iter()
        .map(|song| QueueItem {
            track: core::song_track(song).into(),
            reason: reason.into(),
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    Some(if next {
        Command::PlayNext(items)
    } else {
        Command::Enqueue(items)
    })
}

/// One source's search answer on its own (as each source answers on its own in the Windows
/// app's Search): `None` when the source is not on or does not search. A source that fails
/// gives its own sentence, as `search_all` does. Safe from several threads at once.
pub(crate) fn search_one(
    host: &PluginHost,
    source: &str,
    query: &str,
    page: u32,
) -> Option<SourceResults> {
    let catalogue = core::source(host, source)?;
    let info = catalogue.info();
    if !info.capabilities.search {
        return None;
    }
    let results = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        catalogue
            .search(query, &Kind::ALL, page)
            .map_err(|e| format!("{e:#}"))
    }))
    .unwrap_or_else(|_| Err("The search failed".into()));
    Some(SourceResults {
        source: info,
        results,
    })
}

/// What the bridges say when a source is not on (or cannot search).
pub(crate) const NOT_ON: &str = "That music source is not on. Turn it on in Settings › Plugins.";

/// Where an item is from. Draw `mark` (one-colour SVG path data, already checked) in the
/// place and size of the Navidrome mark; without one, draw the mark for `kind`: "server" (the
/// server mark of today), "catalogue" (the plain "plugin" mark), "built_in" (that source's own
/// mark), "other".
#[derive(Clone, uniffi::Record)]
pub struct SongSource {
    pub id: String,
    pub name: String,
    pub mark: Option<String>,
    pub kind: String,
}

impl From<ItemSource> for SongSource {
    fn from(source: ItemSource) -> Self {
        Self {
            id: source.id,
            name: source.name,
            mark: source.mark,
            kind: source.kind.name().into(),
        }
    }
}

impl SongSource {
    pub(crate) fn to_core_source(&self) -> ItemSource {
        self.to_core()
    }
    fn to_core(&self) -> ItemSource {
        ItemSource {
            id: self.id.clone(),
            name: self.name.clone(),
            mark: self.mark.clone(),
            kind: SourceKind::from_name(&self.kind),
        }
    }
}

/// A catalogue source as Settings and Search show it.
#[derive(Clone, uniffi::Record)]
pub struct CatalogueSource {
    pub id: String,
    pub name: String,
    /// No Save to my music, no Keep on this device, no export: grey those out, with the
    /// reason "This source's songs can only be streamed".
    pub stream_only: bool,
    /// "none", "form", "web_page" or "platform".
    pub sign_in: String,
    pub can_search: bool,
    pub can_album: bool,
    pub can_artist: bool,
    pub can_playlist: bool,
    pub can_home: bool,
    pub can_radio: bool,
    pub can_song: bool,
    pub can_library: bool,
    /// Built into Needle, not a plugin.
    pub built_in: bool,
    /// What its items carry as their source (its name and mark).
    pub source: SongSource,
    /// It has music videos (`videos` on its pages, `play_catalogue_videos`).
    #[uniffi(default = false)]
    pub can_video: bool,
    /// Its sign-in on the service's own web page, when it has one (`sign_in` is then
    /// "web_page"). See [`WebSignIn`] for what the app does.
    #[uniffi(default = None)]
    pub web_sign_in: Option<WebSignIn>,
    /// A plugin source with an account now (Apple Music has `apple_music_status`).
    #[uniffi(default = false)]
    pub signed_in: bool,
    /// Show it beside the source's sign-in: why the last sign-in did not work, or "Signed out
    /// of <source>. Sign in again." after its session ended (then the app also got it as a
    /// message). `None` after a sign-in that worked and after a sign-out.
    #[uniffi(default = None)]
    pub sign_in_error: Option<String>,
    /// How often the source's answers changed in this run (a sign-in, a sign-out, a session
    /// that ended). When it is not the number the app saw: throw away this source's Home
    /// shelves, open pages, results and library page, and ask again at once (also inside the
    /// "once a minute" rule for Home).
    #[uniffi(default = 0)]
    pub account_changes: u64,
    /// Signed in, with the account's recently played songs: `catalogue_history`.
    #[uniffi(default = false)]
    pub can_history: bool,
    /// Signed in, and the heart on its songs likes them on the service (`toggle_favorite`; a
    /// song's `liked` is the service's state).
    #[uniffi(default = false)]
    pub can_like: bool,
    /// Signed in, and the account's playlists are Needle playlists, read and written (their
    /// `can_*` say what each allows); `catalogue_create_playlist` makes one there.
    #[uniffi(default = false)]
    pub can_edit_playlists: bool,
    /// The source asked Needle to wait (or Needle waits for its request budget): the seconds
    /// left, 0 when it does not rest. Show "<name> asked Needle to wait. Try again in N s."
    /// without asking it; its calls give that line meanwhile.
    #[uniffi(default = 0)]
    pub resting_seconds: u32,
    /// The account's playlist sync, for the account part (no ids): "Playlists synced 2 min ago
    /// · 30 playlists", "Syncing playlists…", "Playlists not synced yet", "Playlist sync
    /// failed: <why>. Needle tries again in 5 min.". "" for a source without account playlists
    /// or signed out.
    #[uniffi(default = "")]
    pub sync_status: String,
}

/// A sign-in on the service's own web page (a plugin's `web_sign_in`): all three are https.
///
/// The app: open `start_url` in a web window that keeps its own cookies and storage (not the
/// browser's, not another source's). When the window reaches `done_url` (the same scheme and
/// host, and a path that starts with its path) and, when `done_cookie` is not "", that cookie
/// is on `cookie_site` (else the sign-in is not done yet: keep waiting), read the cookies of
/// `cookie_site` only (also the HttpOnly ones), as one `Cookie:` header text (`name=value; name=value`), and give them
/// with `source_sign_in(<source id>, {"cookies": <text>})`; add `"auth_user": <n>` when the
/// done page's link has `authuser=<n>` (the account's number; digits). Then clear the window's cookies and
/// storage and close it. Never show, log or keep the text. Read `catalogue_sources` until its
/// `account_changes` goes up: `signed_in`, or `sign_in_error`. Sign out: `source_sign_out(<source
/// id>)`, and clear the window's cookie store again.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct WebSignIn {
    /// The page to open first.
    pub start_url: String,
    /// The page that says the sign-in is done.
    pub done_url: String,
    /// The site whose cookies the plugin needs: `https://<host>`.
    pub cookie_site: String,
    /// That site's host, for the window's words: "Sign in to <host> for <plugin name>". It is
    /// the site the listener said yes to.
    #[uniffi(default = "")]
    pub host: String,
    /// A cookie that must be on `cookie_site` before the sign-in counts as done (the service's
    /// own session cookie, such as "SAPISID"): at `done_url`, read the site's cookies; while
    /// this one is not there, the sign-in is not done yet (keep the window open, wait for the
    /// next page or a cookie change). "" = the address alone says done.
    #[uniffi(default = "")]
    pub done_cookie: String,
    /// Values to read on the done page and send beside the cookies: each field's dotted path of
    /// `window` properties (`yt.config_.DATASYNC_ID`). Read them by walking those names only
    /// (strings or numbers), after the page settled (at load, then each second for up to 5 s),
    /// and add each as `"<field>": <value>` to `source_sign_in`'s fields. A `page_values`
    /// `auth_user` wins over the done link's `authuser`. Empty: none.
    #[uniffi(default)]
    pub page_values: std::collections::HashMap<String, String>,
}

impl From<core::CatalogueInfo> for CatalogueSource {
    fn from(info: core::CatalogueInfo) -> Self {
        let c = info.capabilities;
        let account = needle_core::web_sign_in::account(&info.id);
        let can = account.can();
        let resting_seconds = needle_core::sources::resting(&info.id)
            .and_then(|r| r.retry_after)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        Self {
            source: info.item_source().into(),
            sign_in: match info.sign_in {
                SignIn::None => "none",
                SignIn::Form => "form",
                SignIn::WebPage => "web_page",
                SignIn::Platform => "platform",
            }
            .into(),
            id: info.id,
            name: info.name,
            stream_only: info.stream_only,
            can_search: c.search,
            can_album: c.album,
            can_artist: c.artist,
            can_playlist: c.playlist,
            can_home: c.home,
            can_radio: c.radio,
            can_song: c.song,
            can_library: c.library,
            built_in: info.built_in,
            can_video: c.video,
            web_sign_in: account.web_sign_in.map(|web| WebSignIn {
                host: web.cookie_site.trim_start_matches("https://").to_string(),
                done_cookie: web.done_cookie,
                page_values: web.page_values.into_iter().collect(),
                start_url: web.start_url,
                done_url: web.done_url,
                cookie_site: web.cookie_site,
            }),
            signed_in: account.signed_in,
            sign_in_error: account.sign_in_error,
            account_changes: account.changes,
            can_history: can.history,
            can_like: can.like,
            can_edit_playlists: can.playlists,
            resting_seconds,
            sync_status: String::new(),
        }
    }
}

/// A song of a catalogue (not in the library unless `library_id` is set). Give it back as it
/// is to play it or add it.
#[derive(Clone, uniffi::Record)]
pub struct CatalogueSong {
    /// `<source id>:<service id>`.
    pub key: String,
    pub source: SongSource,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub album: String,
    pub album_id: String,
    pub duration: f64,
    pub cover: String,
    pub year: i64,
    pub track: i64,
    pub disc: i64,
    pub format: String,
    pub explicit: bool,
    /// Its id in the library, when it was added.
    pub library_id: Option<String>,
    /// Its music video on the source ("" when not known): offer the Song | Video switch.
    #[uniffi(default = "")]
    pub video_id: String,
    #[uniffi(default = 0.0)]
    pub video_duration: f64,
    /// Its own page on the service (https; "" when there is none): show "Open in <source
    /// name>" and open it in the system's browser.
    #[uniffi(default = "")]
    pub web_url: String,
    /// It can play now (false: a song not out yet: show it greyed, skip it in Play and
    /// Shuffle).
    #[uniffi(default = true)]
    pub playable: bool,
    /// The track is its music video's sound (no sound recording of its own); never a pair.
    #[uniffi(default = false)]
    pub sound_of_video: bool,
    /// Its music video's still (wide picture), when the source gave it with the pair.
    #[uniffi(default = "")]
    pub video_cover: String,
    /// The artists one by one, in credit order, when the source gives them (`artist` and
    /// `artist_id` are the first); empty: one artist, or a source that does not say.
    #[uniffi(default = [])]
    pub artists: Vec<crate::SongArtist>,
    /// The account likes it (true) or not (false), as its source says while signed in; `None`
    /// when the source does not say: the heart then shows Needle's own favourite.
    #[uniffi(default = None)]
    pub liked: Option<bool>,
}

/// An app's artist list, back as the core's.
pub(crate) fn core_artists(list: &[crate::SongArtist]) -> Vec<needle_core::model::ArtistCredit> {
    list.iter()
        .map(|a| needle_core::model::ArtistCredit {
            id: a.id.clone(),
            name: a.name.clone(),
        })
        .collect()
}

impl CatalogueSong {
    pub(crate) fn to_core(&self) -> core::CatalogueSong {
        core::CatalogueSong {
            source: self.source.to_core(),
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            artist_id: self.artist_id.clone(),
            album: self.album.clone(),
            album_id: self.album_id.clone(),
            duration: self.duration,
            cover: self.cover.clone(),
            year: self.year,
            track: self.track,
            disc: self.disc,
            format: self.format.clone(),
            explicit: self.explicit,
            video_id: self.video_id.clone(),
            video_duration: self.video_duration,
            web_url: core::web_url(&self.web_url),
            playable: self.playable,
            sound_of_video: self.sound_of_video,
            video_cover: self.video_cover.clone(),
            artists: core_artists(&self.artists),
            video_checked: None,
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct CatalogueAlbum {
    pub key: String,
    /// Where it is from.
    pub source: SongSource,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub cover: String,
    pub year: i64,
    pub count: i64,
    /// Its own page on the service (https; "" when there is none): show "Open in <source
    /// name>" and open it in the system's browser.
    #[uniffi(default = "")]
    pub web_url: String,
    /// "album", "single", "ep" or "compilation" ("" when the source does not say).
    #[uniffi(default = "")]
    pub release: String,
}

#[derive(Clone, uniffi::Record)]
pub struct CatalogueArtist {
    pub key: String,
    /// Where it is from.
    pub source: SongSource,
    pub id: String,
    pub name: String,
    pub cover: String,
    /// Its own page on the service (https; "" when there is none): show "Open in <source
    /// name>" and open it in the system's browser.
    #[uniffi(default = "")]
    pub web_url: String,
}

#[derive(Clone, uniffi::Record)]
pub struct CataloguePlaylist {
    pub key: String,
    /// Where it is from.
    pub source: SongSource,
    pub id: String,
    pub title: String,
    pub owner: String,
    pub cover: String,
    pub count: i64,
    /// Its own page on the service (https; "" when there is none): show "Open in <source
    /// name>" and open it in the system's browser.
    #[uniffi(default = "")]
    pub web_url: String,
}

/// One source's part of a search (Search shows one group per source, beside "On your
/// server").
#[derive(Clone, uniffi::Record)]
pub struct CatalogueGroup {
    pub source: CatalogueSource,
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub artists: Vec<CatalogueArtist>,
    pub playlists: Vec<CataloguePlaylist>,
    pub more: bool,
    /// What went wrong with this source (its lists are then empty).
    pub error: Option<String>,
    /// Music videos (a kind of their own; never in a song list).
    #[uniffi(default = [])]
    pub videos: Vec<crate::video::CatalogueVideo>,
}

#[derive(Clone, uniffi::Record)]
pub struct CatalogueAlbumPage {
    pub album: CatalogueAlbum,
    pub songs: Vec<CatalogueSong>,
    /// Music videos (a kind of their own; never in a song list).
    #[uniffi(default = [])]
    pub videos: Vec<crate::video::CatalogueVideo>,
}

#[derive(Clone, uniffi::Record)]
pub struct CatalogueArtistPage {
    pub artist: CatalogueArtist,
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub singles: Vec<CatalogueAlbum>,
    pub related: Vec<CatalogueArtist>,
    /// Music videos (a kind of their own; never in a song list).
    #[uniffi(default = [])]
    pub videos: Vec<crate::video::CatalogueVideo>,
    /// The source's words about the artist ("" when none).
    #[uniffi(default = "")]
    pub description: String,
    /// A wide picture for the top of the page (a link; "" when none).
    #[uniffi(default = "")]
    pub banner: String,
    /// The playlist of all the artist's songs, when the source has one ("Show all").
    #[uniffi(default = None)]
    pub songs_playlist: Option<CataloguePlaylist>,
    /// Other artists' albums this artist is on ("Appears on").
    #[uniffi(default = [])]
    pub appears_on: Vec<CatalogueAlbum>,
    /// Short texts as the service shows them ("15.9M subscribers"); "" when none.
    #[uniffi(default = "")]
    pub subscribers: String,
    #[uniffi(default = "")]
    pub audience: String,
    /// Playlists by the artist, and playlists the artist is on ("Featured on").
    #[uniffi(default = [])]
    pub playlists: Vec<CataloguePlaylist>,
    #[uniffi(default = [])]
    pub featured_on: Vec<CataloguePlaylist>,
    /// The account follows the artist (true) or not (false), as its source says while signed
    /// in; `None` when it does not say.
    #[uniffi(default = None)]
    pub subscribed: Option<bool>,
}

#[derive(Clone, uniffi::Record)]
pub struct CataloguePlaylistPage {
    pub playlist: CataloguePlaylist,
    pub songs: Vec<CatalogueSong>,
    pub more: bool,
    /// Music videos (a kind of their own; never in a song list).
    #[uniffi(default = [])]
    pub videos: Vec<crate::video::CatalogueVideo>,
    /// This page's songs and music videos in ONE list, in the playlist's own order: show this
    /// (the same items as `songs` and `videos`, which stay for older callers). Empty only when
    /// the page has neither.
    #[uniffi(default = [])]
    pub rows: Vec<CataloguePlaylistRow>,
    /// How many of the playlist's items the service says cannot play here (on its last page):
    /// "N items are not available".
    #[uniffi(default = 0)]
    pub unavailable: u32,
}

/// One item of a playlist page: a song, or a music video (plays as a video item).
#[derive(Clone, uniffi::Enum)]
pub enum CataloguePlaylistRow {
    Song { song: CatalogueSong },
    Video { video: crate::video::CatalogueVideo },
}

impl CataloguePlaylistRow {
    fn to_core(&self) -> core::PlaylistRow {
        match self {
            CataloguePlaylistRow::Song { song } => core::PlaylistRow::Song(song.to_core()),
            CataloguePlaylistRow::Video { video } => core::PlaylistRow::Video(video.core()),
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct CatalogueShelf {
    pub title: String,
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub artists: Vec<CatalogueArtist>,
    pub playlists: Vec<CataloguePlaylist>,
    /// Music videos (a kind of their own; never in a song list).
    #[uniffi(default = [])]
    pub videos: Vec<crate::video::CatalogueVideo>,
}

#[derive(Clone, uniffi::Record)]
pub struct CatalogueLibraryPage {
    pub songs: Vec<CatalogueSong>,
    pub albums: Vec<CatalogueAlbum>,
    pub playlists: Vec<CataloguePlaylist>,
    pub more: bool,
    /// The artists the listener follows on the service, when it gives them.
    #[uniffi(default = [])]
    pub artists: Vec<CatalogueArtist>,
}

/// What a plugin from a link would install (or an update), to show before the yes.
#[derive(Clone, uniffi::Record)]
pub struct PluginOffer {
    /// Give it back to `install_plugin_offer` or `forget_plugin_offer`.
    pub token: String,
    pub link: String,
    /// Where it comes from, such as "plugins.example.org".
    pub from: String,
    /// The link and its files came over https.
    pub secure: bool,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    /// What it may do, as the listener reads it.
    pub permissions: Vec<String>,
    /// It may use more memory for a few seconds at a time (`heavy_text` says it).
    pub heavy: bool,
    pub heavy_text: String,
    /// The version installed now, for an update.
    pub installed_version: Option<String>,
    /// What an update may do that the installed version may not.
    pub new_permissions: Vec<String>,
    /// Ask before installing: a new plugin, or an update that may do more.
    pub needs_yes: bool,
    /// The mark it brings (SVG path data), to show with its name.
    pub mark: Option<String>,
    /// From Needle's own site. When false, show `plugin_warning()`'s title and text in this
    /// view, before Add (Add still works).
    #[uniffi(default = false)]
    pub verified: bool,
}

/// The words every app shows for an unverified plugin (the same everywhere).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PluginWarning {
    /// The small label beside the plugin's name in the plugins list: "Unverified".
    pub label: String,
    /// The warning's title in the offer view: "Unverified plugin".
    pub title: String,
    /// The warning's text in the offer view.
    pub text: String,
}

#[derive(Clone, uniffi::Record)]
pub struct PluginRepository {
    pub name: String,
    pub link: String,
    pub plugins: Vec<RepositoryPlugin>,
}
#[derive(Clone, uniffi::Record)]
pub struct RepositoryPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub url: String,
    pub mark: Option<String>,
    pub installed: Option<String>,
}

/// The words for an unverified plugin (`PluginItem::verified` / `PluginOffer::verified` false).
#[uniffi::export]
pub fn plugin_warning() -> PluginWarning {
    PluginWarning {
        label: needle_core::plugins::UNVERIFIED_LABEL.into(),
        title: needle_core::plugins::UNVERIFIED_TITLE.into(),
        text: needle_core::plugins::UNVERIFIED_TEXT.into(),
    }
}

impl From<plugin_link::Offer> for PluginOffer {
    fn from(offer: plugin_link::Offer) -> Self {
        Self {
            token: offer.token,
            link: offer.link,
            from: offer.from,
            secure: offer.secure,
            id: offer.id,
            name: offer.name,
            version: offer.version,
            description: offer.description,
            author: offer.author,
            permissions: offer.permission_texts,
            heavy: offer.heavy,
            heavy_text: needle_core::plugins::HEAVY_DESCRIPTION.into(),
            installed_version: offer.installed_version,
            new_permissions: offer.new_permissions,
            needs_yes: offer.needs_yes,
            mark: offer.mark,
            verified: offer.verified,
        }
    }
}

/// What "Update now" did.
#[derive(Clone, uniffi::Record)]
pub struct PluginUpdates {
    /// "Name 1.2.0" for each plugin updated (they may do nothing more).
    pub applied: Vec<String>,
    /// Updates that may do more: show each, and install it only after a yes.
    pub waiting: Vec<PluginOffer>,
    /// "id: what went wrong" for each link that could not be checked.
    pub failed: Vec<String>,
}

/// What a plugin's turn-on question must say beyond its permissions, and where it is from.
#[derive(Clone, uniffi::Record)]
pub struct PluginExtras {
    pub id: String,
    /// `heavy = true`: say `heavy_text` when the listener turns it on.
    pub heavy: bool,
    pub heavy_text: String,
    /// Set when it is a catalogue source and turned on.
    pub catalogue: Option<CatalogueSource>,
    /// The link it was installed from, if it was.
    pub link: Option<String>,
    pub link_version: Option<String>,
}

impl Needle {
    fn bridge_song(&self, song: core::CatalogueSong) -> CatalogueSong {
        let track = core::song_track(&song);
        let library_id = self
            .library
            .track(&track.id)
            .ok()
            .flatten()
            .filter(|t| !t.missing)
            .map(|t| t.id);
        let liked = needle_core::web_sign_in::liked(&song.source.id, &song.id);
        CatalogueSong {
            liked,
            key: core::catalogue_id(&song.source.id, &song.id),
            source: song.source.into(),
            id: song.id,
            title: song.title,
            artist: song.artist,
            artist_id: song.artist_id,
            album: song.album,
            album_id: song.album_id,
            duration: song.duration,
            cover: song.cover,
            year: song.year,
            track: song.track,
            disc: song.disc,
            format: song.format,
            explicit: song.explicit,
            library_id,
            video_id: song.video_id,
            video_duration: song.video_duration,
            web_url: song.web_url,
            playable: song.playable,
            sound_of_video: song.sound_of_video,
            video_cover: song.video_cover,
            artists: song.artists.iter().map(Into::into).collect(),
        }
    }

    fn bridge_songs(&self, songs: Vec<core::CatalogueSong>) -> Vec<CatalogueSong> {
        songs.into_iter().map(|s| self.bridge_song(s)).collect()
    }

    fn catalogue_named(&self, source: &str) -> Result<std::sync::Arc<dyn core::Catalogue>> {
        core::source(&self.plugins, source).ok_or_else(|| failed(NOT_ON))
    }

    fn group(&self, group: SourceResults) -> CatalogueGroup {
        let (found, error) = match group.results {
            Ok(found) => (found, None),
            Err(error) => (Default::default(), Some(error)),
        };
        CatalogueGroup {
            source: group.source.into(),
            songs: self.bridge_songs(found.songs),
            albums: albums(found.albums),
            artists: found.artists.into_iter().map(artist).collect(),
            playlists: found.playlists.into_iter().map(playlist).collect(),
            more: found.more,
            error,
            videos: crate::video::videos(found.videos),
        }
    }
}

fn album(a: core::CatalogueAlbum) -> CatalogueAlbum {
    CatalogueAlbum {
        key: core::catalogue_id(&a.source.id, &a.id),
        source: a.source.into(),
        id: a.id,
        title: a.title,
        artist: a.artist,
        artist_id: a.artist_id,
        cover: a.cover,
        year: a.year,
        count: a.count,
        web_url: a.web_url,
        release: a.release,
    }
}

fn artist(a: core::CatalogueArtist) -> CatalogueArtist {
    CatalogueArtist {
        key: core::catalogue_id(&a.source.id, &a.id),
        source: a.source.into(),
        id: a.id,
        name: a.name,
        cover: a.cover,
        web_url: a.web_url,
    }
}

fn playlist(p: core::CataloguePlaylist) -> CataloguePlaylist {
    CataloguePlaylist {
        key: core::catalogue_id(&p.source.id, &p.id),
        source: p.source.into(),
        id: p.id,
        title: p.title,
        owner: p.owner,
        cover: p.cover,
        count: p.count,
        web_url: p.web_url,
    }
}

fn albums(list: Vec<core::CatalogueAlbum>) -> Vec<CatalogueAlbum> {
    list.into_iter().map(album).collect()
}

#[uniffi::export]
impl Needle {
    // ---------- Catalogue sources

    /// The catalogue sources that are on (built-in ones first, then plugins).
    pub fn catalogue_sources(&self) -> Vec<CatalogueSource> {
        let now = chrono::Utc::now().timestamp();
        core::all(&self.plugins)
            .into_iter()
            .map(|s| {
                let mut source: CatalogueSource = s.info().into();
                if source.can_edit_playlists {
                    source.sync_status = needle_core::account_sync::status_line(
                        &self.library,
                        &source.id,
                        needle_core::plugins::playlists_syncing(&source.id),
                        now,
                    );
                }
                source
            })
            .collect()
    }

    /// A full sync of a source's account playlists now (`can_edit_playlists`): it lists them,
    /// and their songs then come one playlist at a time. Returns at once; `sync_status` says
    /// how it goes. `Err` with a plain line while one is under way, while the source asked
    /// Needle to wait (with the seconds left), or while it is signed out.
    pub fn source_sync_playlists(&self, plugin: String) -> Result<()> {
        Ok(self.plugins.sync_playlists_now(&plugin)?)
    }

    /// Search every catalogue source that searches, for songs, albums, artists and
    /// playlists: one group per source. Takes a while; call off the main thread.
    pub fn catalogue_search(&self, query: String, page: u32) -> Vec<CatalogueGroup> {
        core::search_all(&self.plugins, &query, &Kind::ALL, page)
            .into_iter()
            .map(|group| self.group(group))
            .collect()
    }

    /// Search ONE source (`source` is its id, from `catalogue_sources`), for Search's groups that
    /// each come on their own: ask every source that searches at once, each from its own thread,
    /// and show each group when it comes (placeholders for the ones still out after 300 ms; a
    /// group never moves once shown). A source that fails gives a group with its own sentence
    /// in `error`. An error (no group) only when the source is not on or cannot search. Skip
    /// Apple Music while not signed in to it (`apple_music_status`), as the Windows app does.
    pub fn catalogue_search_source(
        &self,
        source: String,
        query: String,
        page: u32,
    ) -> Result<CatalogueGroup> {
        search_one(&self.plugins, &source, &query, page)
            .map(|group| self.group(group))
            .ok_or_else(|| failed(NOT_ON))
    }

    /// One song of a source by its id on the source, with its artist's and album's ids (one
    /// request): for a library row that does not know them yet (`Song.source_artist_id` "").
    pub fn catalogue_song(&self, source: String, id: String) -> Result<CatalogueSong> {
        let song = self.catalogue_named(&source)?.song(&id)?;
        Ok(self.bridge_song(song))
    }

    pub fn catalogue_album(&self, source: String, id: String) -> Result<CatalogueAlbumPage> {
        let page = self.catalogue_named(&source)?.album(&id)?;
        Ok(CatalogueAlbumPage {
            album: album(page.album),
            songs: self.bridge_songs(page.songs),
            videos: crate::video::videos(page.videos),
        })
    }

    pub fn catalogue_artist(&self, source: String, id: String) -> Result<CatalogueArtistPage> {
        let page = self.catalogue_named(&source)?.artist(&id)?;
        let subscribed = needle_core::web_sign_in::subscribed(&source, &page.artist.id);
        Ok(CatalogueArtistPage {
            subscribed,
            artist: artist(page.artist),
            songs: self.bridge_songs(page.songs),
            albums: albums(page.albums),
            singles: albums(page.singles),
            related: page.related.into_iter().map(artist).collect(),
            videos: crate::video::videos(page.videos),
            description: page.description,
            banner: page.banner,
            songs_playlist: page.songs_playlist.map(|p| playlist(*p)),
            appears_on: albums(page.appears_on),
            subscribers: page.subscribers,
            audience: page.audience,
            playlists: page.playlists.into_iter().map(playlist).collect(),
            featured_on: page.featured_on.into_iter().map(playlist).collect(),
        })
    }

    /// All of an artist's songs, for Play and Shuffle of the whole artist and "All songs": the
    /// source's whole list (Apple Music's, a plugin's `songs_playlist` read page by page), else
    /// the page's top songs; at most 1,000. Asks the source (several requests): call off the
    /// main thread. Skip the ones with `playable` false when playing.
    pub fn catalogue_artist_songs(&self, source: String, id: String) -> Result<Vec<CatalogueSong>> {
        let all = self.catalogue_named(&source)?.artist_songs(&id)?;
        Ok(self.bridge_songs(all))
    }

    pub fn catalogue_playlist(
        &self,
        source: String,
        id: String,
        page: u32,
    ) -> Result<CataloguePlaylistPage> {
        let found = self.catalogue_named(&source)?.playlist(&id, page)?;
        // One list in the playlist's order; a source that gives none: its songs, then videos.
        let rows: Vec<core::PlaylistRow> = if found.rows.is_empty() {
            found
                .songs
                .iter()
                .cloned()
                .map(core::PlaylistRow::Song)
                .chain(found.videos.iter().cloned().map(core::PlaylistRow::Video))
                .collect()
        } else {
            found.rows.clone()
        };
        Ok(CataloguePlaylistPage {
            playlist: playlist(found.playlist),
            songs: self.bridge_songs(found.songs),
            more: found.more,
            videos: crate::video::videos(found.videos),
            rows: rows
                .into_iter()
                .map(|row| match row {
                    core::PlaylistRow::Song(song) => CataloguePlaylistRow::Song {
                        song: self.bridge_song(song),
                    },
                    core::PlaylistRow::Video(video) => CataloguePlaylistRow::Video {
                        video: video.into(),
                    },
                })
                .collect(),
            unavailable: found.unavailable,
        })
    }

    pub fn catalogue_home(&self, source: String) -> Result<Vec<CatalogueShelf>> {
        let home = self.catalogue_named(&source)?.home()?;
        Ok(home
            .shelves
            .into_iter()
            .map(|shelf| CatalogueShelf {
                title: shelf.title,
                songs: self.bridge_songs(shelf.songs),
                albums: albums(shelf.albums),
                artists: shelf.artists.into_iter().map(artist).collect(),
                playlists: shelf.playlists.into_iter().map(playlist).collect(),
                videos: crate::video::videos(shelf.videos),
            })
            .collect())
    }

    /// Songs to play after a song, an artist or an album: `seed_kind` is "song", "artist"
    /// or "album".
    pub fn catalogue_radio(
        &self,
        source: String,
        seed_kind: String,
        seed_id: String,
    ) -> Result<Vec<CatalogueSong>> {
        // A music video playing or queued starts its song's radio.
        let seed_id = if seed_kind == "song" && seed_id.starts_with(needle_core::video::PREFIX) {
            let state = self.player.state();
            state
                .current
                .iter()
                .chain(state.queue.iter())
                .find(|i| i.track.source().is_some_and(|(_, id)| id == seed_id))
                .and_then(|i| needle_core::video::radio_seed(&i.track))
                .map_or(seed_id, |seed| match seed {
                    Seed::Song(id) => id,
                    _ => unreachable!(),
                })
        } else {
            seed_id
        };
        let seed = match seed_kind.as_str() {
            "song" => Seed::Song(seed_id),
            "artist" => Seed::Artist(seed_id),
            "album" => Seed::Album(seed_id),
            other => return Err(failed(format!("A radio cannot start from a {other}"))),
        };
        Ok(self.bridge_songs(self.catalogue_named(&source)?.radio(&seed)?))
    }

    /// The listener's own saved music on a source with a sign-in.
    pub fn catalogue_library(&self, source: String, page: u32) -> Result<CatalogueLibraryPage> {
        let found = self.catalogue_named(&source)?.library(page)?;
        Ok(CatalogueLibraryPage {
            songs: self.bridge_songs(found.songs),
            albums: albums(found.albums),
            playlists: found.playlists.into_iter().map(playlist).collect(),
            more: found.more,
            artists: found.artists.into_iter().map(artist).collect(),
        })
    }

    /// The account's recently played songs on a source (`can_history`), newest first; none for
    /// a source without them. Asks the source: call off the main thread.
    pub fn catalogue_history(&self, source: String) -> Result<Vec<CatalogueSong>> {
        let found = self.catalogue_named(&source)?.history()?;
        Ok(self.bridge_songs(found))
    }

    /// Make a playlist on a source's account (`can_edit_playlists`) with these songs (library
    /// ids, or catalogue keys `<source id>:<service id>`, all of that source): one request. Its
    /// Needle playlist id: the playlist shows in Needle's playlists once the source's playlists
    /// are read (at once, beside). Asks the source: call off the main thread.
    pub fn catalogue_create_playlist(
        &self,
        source: String,
        name: String,
        songs: Vec<String>,
    ) -> Result<String> {
        let mut ids = vec![];
        for song in &songs {
            let own = match core::parse_catalogue_id(song) {
                Some((from, id)) if from == source => Some(id.to_string()),
                _ => self
                    .library
                    .track(song)?
                    .and_then(|t| t.source().map(|(from, id)| (from.to_string(), id)))
                    .filter(|(from, _)| *from == source)
                    .map(|(_, id)| id),
            };
            match own {
                Some(id) => ids.push(id),
                None => return Err(failed(core::only_its_own(&name, &source))),
            }
        }
        Ok(needle_core::plugin_playlists::create(
            &self.plugins,
            &source,
            &name,
            &ids,
        )?)
    }

    /// "Add to library": the songs become library songs (ratings, plays, playlists work).
    /// Returns their library ids, in order.
    pub fn catalogue_add_to_library(&self, songs: Vec<CatalogueSong>) -> Result<Vec<String>> {
        let songs: Vec<_> = songs.iter().map(CatalogueSong::to_core).collect();
        Ok(core::add_to_library(&self.library, &songs)?)
    }

    /// Music videos for a playlist (a service's playlist holds songs and videos): each is kept
    /// for playlists (never a library song: Songs, Albums and Artists do not show it) and plays
    /// as a video item. Returns their ids, in order, for `add_to_playlist`.
    pub fn catalogue_keep_videos(
        &self,
        videos: Vec<crate::video::CatalogueVideo>,
    ) -> Result<Vec<String>> {
        let mut ids = vec![];
        for video in &videos {
            let track = core::video_track(&video.core());
            self.library.keep_playlist_video(&track)?;
            ids.push(track.id);
        }
        Ok(ids)
    }

    /// Play catalogue songs (in the library or not) from `start`. A song only an outside
    /// player can play fails when it comes up, with that reason.
    pub fn play_catalogue_songs(&self, songs: Vec<CatalogueSong>, start: u32) {
        let items: Vec<QueueItem> = songs
            .iter()
            .map(|song| QueueItem {
                track: core::song_track(&song.to_core()).into(),
                reason: "From a music source".into(),
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let start = (start as usize).min(items.len() - 1);
        self.player.send(Command::PlayAt(items, start));
    }

    /// Play a source playlist's rows (`CataloguePlaylistPage.rows`: songs and music videos) in
    /// their order, from the row at `start`: a video plays as a video item.
    pub fn play_catalogue_rows(&self, rows: Vec<CataloguePlaylistRow>, start: u32) {
        let rows: Vec<core::PlaylistRow> = rows.iter().map(CataloguePlaylistRow::to_core).collect();
        let items = core::row_items(&rows, "From a music source");
        if items.is_empty() {
            return;
        }
        let start = (start as usize).min(items.len() - 1);
        self.player.send(Command::PlayAt(items, start));
    }

    /// "Play next" (`next` true) or "Add to queue" for a source playlist's rows, songs and
    /// videos in their order. Returns how many were queued.
    pub fn queue_catalogue_rows(&self, rows: Vec<CataloguePlaylistRow>, next: bool) -> u32 {
        let rows: Vec<core::PlaylistRow> = rows.iter().map(CataloguePlaylistRow::to_core).collect();
        let reason = if next {
            "Chosen to play next by you"
        } else {
            "Added to the queue by you"
        };
        let items = core::row_items(&rows, reason);
        let count = items.len() as u32;
        if count > 0 {
            self.player.send(if next {
                Command::PlayNext(items)
            } else {
                Command::Enqueue(items)
            });
        }
        count
    }

    /// "Play next" (`next` true) or "Add to queue" (`next` false) for source songs, in the
    /// library or not (the same as `play_next` / `enqueue` do for library songs). Returns how
    /// many were queued ("Playing next." for 1, "3 tracks play next.", "Added to the queue.",
    /// "Added 3 tracks to the queue."). With nothing playing, they start playing.
    pub fn queue_catalogue_songs(&self, songs: Vec<CatalogueSong>, next: bool) -> u32 {
        let songs: Vec<_> = songs.iter().map(CatalogueSong::to_core).collect();
        let Some(command) = queue_command(&songs, next) else {
            return 0;
        };
        self.player.send(command);
        songs.len() as u32
    }

    pub fn open_plugin_source(
        &self,
        link: String,
        expected: Option<String>,
        refresh: bool,
    ) -> Result<Option<PluginOffer>> {
        Ok(repositories::open(
            &self.library.directory.join("plugins"),
            &link,
            expected.as_deref(),
            refresh,
        )?
        .map(Into::into))
    }
    pub fn plugin_repositories(&self) -> Vec<PluginRepository> {
        repositories::list(&self.library.directory.join("plugins"))
            .into_iter()
            .map(|r| PluginRepository {
                name: r.name,
                link: r.link,
                plugins: r
                    .plugins
                    .into_iter()
                    .map(|p| RepositoryPlugin {
                        id: p.id,
                        name: p.name,
                        author: p.author,
                        version: p.version,
                        description: p.description,
                        url: p.url,
                        mark: p.mark,
                        installed: p.installed,
                    })
                    .collect(),
            })
            .collect()
    }
    pub fn remove_plugin_repository(&self, link: String) -> Result<()> {
        Ok(repositories::remove(
            &self.library.directory.join("plugins"),
            &link,
        )?)
    }
    pub fn uninstall_linked_plugin(&self, id: String, link: String) -> Result<()> {
        repositories::uninstall(&self.library.directory.join("plugins"), &id, &link)?;
        self.plugins.send(PluginEvent::Enable(id, false));
        self.plugins.send(PluginEvent::Reload);
        Ok(())
    }

    // ---------- A plugin from a link

    /// Fetch a plugin's list file and its files, check each hash, and say what would be
    /// installed. Nothing is installed or run yet. Takes a while; call off the main thread.
    pub fn look_at_plugin_link(&self, link: String) -> Result<PluginOffer> {
        let folder = self.library.directory.join("plugins");
        std::fs::create_dir_all(&folder).map_err(failed)?;
        Ok(plugin_link::look(&folder, &link)?.into())
    }

    /// The listener said yes: install what was looked at (turned off). Returns its id.
    pub fn install_plugin_offer(&self, token: String) -> Result<String> {
        let id = plugin_link::install(&self.library.directory.join("plugins"), &token)?;
        self.plugins.send(PluginEvent::Reload);
        Ok(id)
    }

    /// The listener said no.
    pub fn forget_plugin_offer(&self, token: String) {
        plugin_link::forget(&token);
    }

    /// "Update now": look at every plugin's link. Updates that may do nothing more are
    /// installed; ones that may do more come back in `waiting`. Call off the main thread.
    pub fn update_linked_plugins(&self) -> PluginUpdates {
        let updates = plugin_link::check_updates(
            &self.library.directory.join("plugins"),
            true,
            chrono::Utc::now().timestamp(),
        );
        if !updates.applied.is_empty() {
            self.plugins.send(PluginEvent::Reload);
        }
        PluginUpdates {
            applied: updates
                .applied
                .into_iter()
                .map(|(name, version)| format!("{name} {version}"))
                .collect(),
            waiting: updates.waiting.into_iter().map(Into::into).collect(),
            failed: updates
                .failed
                .into_iter()
                .map(|(id, error)| format!("{id}: {error}"))
                .collect(),
        }
    }

    /// Updates found by the daily check that wait for a yes.
    pub fn waiting_plugin_updates(&self) -> Vec<PluginOffer> {
        plugin_link::waiting_updates()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// What a plugin's turn-on question must add (heavy work), and where it came from.
    pub fn plugin_extras(&self, id: String) -> Option<PluginExtras> {
        let plugin = self
            .plugins
            .plugins()
            .into_iter()
            .find(|p| p.manifest.id == id)?;
        let record = plugin_link::record(&plugin.folder);
        Some(PluginExtras {
            id,
            heavy: plugin.manifest.heavy,
            heavy_text: needle_core::plugins::HEAVY_DESCRIPTION.into(),
            catalogue: plugin.catalogue.map(Into::into),
            link_version: record.as_ref().map(|r| r.version.clone()),
            link: record.map(|r| r.link),
        })
    }

    /// Where songs are from, by library id (`None` for a file on the device, or an id not in
    /// the library), for lists that do not carry `Song::source`.
    pub fn song_sources(&self, ids: Vec<String>) -> Vec<Option<SongSource>> {
        let tracks = self.library.tracks_by_ids(&ids).unwrap_or_default();
        ids.iter()
            .map(|id| {
                tracks
                    .iter()
                    .find(|t| t.id == *id)
                    .and_then(core::source_of)
                    .map(Into::into)
            })
            .collect()
    }

    /// Whether these songs may go into this playlist: `None` when they may, else one plain
    /// line (a playlist that lives on a server holds only that server's songs; offer "Make a
    /// Needle playlist" in its place).
    pub fn playlist_refuses(&self, playlist_id: String, song_ids: Vec<String>) -> Option<String> {
        let playlist = self
            .library
            .playlists()
            .ok()?
            .into_iter()
            .find(|p| p.id == playlist_id)?;
        core::may_add_to_playlist(&self.library, &playlist, &song_ids)
            .err()
            .map(|e| e.to_string())
    }

    /// Tell the plugins how much memory this device has, in bytes (at start). Heavy work is
    /// refused under 3 GB.
    pub fn set_device_memory(&self, bytes: u64) {
        needle_core::js::set_device_memory(bytes);
    }
}
