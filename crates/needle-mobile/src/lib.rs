//! Needle's core for the phone apps. The app makes one [`Needle`] with its data folder and
//! calls it for the library, playback, and lyrics; everything is plain data, so the Kotlin
//! (and later Swift) side only draws it.
use needle_core::{
    audio::{Command, Player, QueueItem, Repeat},
    browse::AlbumSummary,
    database::Library,
    model::Track,
    scan,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

uniffi::setup_scaffolding!();

#[cfg(target_os = "android")]
mod android;
mod app;
#[cfg(test)]
mod audit_tests;
mod catalogue;
mod connect;
mod core2;
mod discord;
mod ios;
#[cfg(feature = "desktop")]
mod mac;
#[cfg(feature = "desktop")]
mod mac_catalogue;
#[cfg(feature = "desktop")]
mod mac_outside;
#[cfg(feature = "desktop")]
mod mac_video;
mod media;
mod more;
mod outside;
#[cfg(test)]
mod phone_bridge_tests;
#[cfg(test)]
mod platform_output_tests;
mod plugins;
mod security;
mod settings;
mod shared;
mod tools;
mod usb_dac;
mod video;
mod year_story;

/// Android's log (logcat), for crashes on the Rust side, which would otherwise go nowhere.
#[cfg(target_os = "android")]
mod logcat {
    use std::ffi::{CString, c_char, c_int};

    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    pub fn write(error: bool, text: &str) {
        let (Ok(tag), Ok(text)) = (
            CString::new("Needle"),
            CString::new(text.replace(char::MIN, " ")),
        ) else {
            return;
        };
        // 6 is ANDROID_LOG_ERROR, 4 is ANDROID_LOG_INFO.
        // SAFETY: two valid C strings.
        unsafe { __android_log_write(if error { 6 } else { 4 }, tag.as_ptr(), text.as_ptr()) };
    }
}

/// Android's log (or the terminal), with web links cut to their host as in Needle's own log:
/// a Subsonic link's sign-in (`u=`, `t=`, `s=`) never reaches it.
fn log(error: bool, text: &str) {
    let text = &needle_core::logfile::hide_links(text);
    #[cfg(target_os = "android")]
    logcat::write(error, text);
    #[cfg(not(target_os = "android"))]
    eprintln!("{text}");
    let _ = error;
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum NeedleError {
    #[error("{0}")]
    Failed(String),
}

impl From<anyhow::Error> for NeedleError {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(format!("{error:#}"))
    }
}

type Result<T> = std::result::Result<T, NeedleError>;

#[derive(Clone, uniffi::Record)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub track_number: i64,
    pub format: String,
    /// A picture file for the cover, if the song has one.
    pub artwork: Option<String>,
    pub rating: i64,
    /// The short format text every app shows ("FLAC 24/48", "MP3 320", "DSD64"; see
    /// `Track::quality`). `format` stays the bare format ("FLAC"); empty for a song built by
    /// the app itself (one on the computer).
    #[uniffi(default = "")]
    pub quality: String,
    /// Where the song is from (a music server, a catalogue source): the apps draw its mark.
    /// `None` for a file on the device.
    #[uniffi(default = None)]
    pub source: Option<catalogue::SongSource>,
    /// What the song can do now (see `SongAbilities`): given with the playing song and the
    /// songs up next; `None` in other lists (ask `song_abilities`).
    #[uniffi(default = None)]
    pub abilities: Option<outside::SongAbilities>,
    /// A music video (its picture: `Playback.picture`), not a song.
    #[uniffi(default = false)]
    pub is_video: bool,
    /// Its own page on its catalogue source's service (https; "" when there is none): show
    /// "Open in <source name>" and open it in the system's browser.
    #[uniffi(default = "")]
    pub web_url: String,
    /// The title to show and to give the system's media controls: for a music video of a song,
    /// the SONG's title (`title` stays the video's own upload title); "" for anything else (show
    /// `title`).
    #[uniffi(default = "")]
    pub shown_title: String,
    /// Its own id on its source (with `source`; "" for a file on the device). A music video's
    /// id starts with "video:": give it as it is to `catalogue_radio` ("song").
    #[uniffi(default = "")]
    pub source_item_id: String,
    /// Its artist's id on its source: open the artist's page with `catalogue_artist(source.id,
    /// this)` ("" when not known: an older library row; ask `catalogue_song` once).
    #[uniffi(default = "")]
    pub source_artist_id: String,
    /// Its album's id on its source: `catalogue_album(source.id, this)` ("" when not known; a
    /// music video has none).
    #[uniffi(default = "")]
    pub source_album_id: String,
    /// The link of its small cover, for a song with no `artwork` file (a source's song not in the
    /// library, a music video: its song's cover): show `artwork` when it is set, else load this
    /// link as it is (it is the size to show), else the letter tile. "" when there is none. Kept
    /// with the song, so the playing song and a queue restored after a restart have it too.
    #[uniffi(default = "")]
    pub cover_url: String,
    /// The quality badge: "hi-res-lossless", "lossless", or "" for a lossy format (show
    /// `quality` as today). The hover shows `quality`.
    #[uniffi(default = "")]
    pub quality_level: String,
    /// The artists one by one, in credit order, when the song names more than one
    /// ("LE SSERAFIM, ILLIT, KATSEYE" → three): show each as its own link where the app shows
    /// an artist link today (`id` opens a source's artist page; "" opens the library's page by
    /// `name`). Empty when the song names one artist: show `artist` as today.
    #[uniffi(default = [])]
    pub artists: Vec<SongArtist>,
}

/// One artist of a song (see `Song::artists`).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SongArtist {
    /// Its id on the song's source ("" when not known: a file, a guessed split).
    pub id: String,
    pub name: String,
}

/// A song's artists one by one (`artists::names_of`), with their ids on its source when the
/// source gave them; none when it names one artist.
pub(crate) fn song_artists(track: &Track) -> Vec<SongArtist> {
    let names = needle_core::artists::names_of(track);
    if names.len() < 2 {
        return vec![];
    }
    names
        .into_iter()
        .map(|name| SongArtist {
            id: track
                .artists
                .iter()
                .find(|a| a.name == name)
                .map(|a| a.id.clone())
                .unwrap_or_default(),
            name,
        })
        .collect()
}

impl From<&needle_core::model::ArtistCredit> for SongArtist {
    fn from(a: &needle_core::model::ArtistCredit) -> Self {
        Self {
            id: a.id.clone(),
            name: a.name.clone(),
        }
    }
}

/// A track's ids on its source: its own, its artist's, its album's ("" when not known).
pub(crate) fn source_ids(track: &Track) -> (String, String, String) {
    let item = track.source().map(|(_, id)| id).unwrap_or_default();
    let ids = track.catalogue.clone().unwrap_or_default();
    (item, ids.artist_id, ids.album_id)
}

impl From<&Track> for Song {
    fn from(track: &Track) -> Self {
        let (source_item_id, source_artist_id, source_album_id) = source_ids(track);
        Self {
            id: track.id.clone(),
            title: track.title.clone(),
            artist: track.display_artist().to_string(),
            album: track.album.clone(),
            duration: track.duration,
            track_number: track.track_number,
            format: track.format.clone(),
            artwork: track.artwork.clone(),
            rating: track.rating,
            quality: track.quality(),
            source: needle_core::catalogue::source_of(track).map(Into::into),
            abilities: None,
            is_video: needle_core::video::is_video(track),
            web_url: track
                .catalogue
                .as_ref()
                .map(|c| c.web_url.clone())
                .unwrap_or_default(),
            shown_title: needle_core::video::song_id_of(track)
                .map(|_| needle_core::video::shown_title(track))
                .unwrap_or_default(),
            source_item_id,
            source_artist_id,
            source_album_id,
            cover_url: needle_core::video::small_cover_link(track).unwrap_or_default(),
            quality_level: track.quality_level().into(),
            artists: song_artists(track),
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct Album {
    /// Pass to [`Needle::album_songs`].
    pub key: String,
    pub title: String,
    pub artist: String,
    pub year: i64,
    pub songs: u32,
    pub duration: f64,
    pub artwork: Option<String>,
    /// When it came into the library (Unix seconds).
    pub added_at: i64,
}

impl From<AlbumSummary> for Album {
    fn from(a: AlbumSummary) -> Self {
        Self {
            key: a.key,
            title: a.album,
            artist: a.artist,
            year: a.year,
            songs: a.tracks as u32,
            duration: a.duration,
            artwork: a.artwork,
            added_at: a.added_at,
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct Artist {
    pub name: String,
    pub albums: u32,
    pub songs: u32,
    pub artwork: Option<String>,
    /// Its place in an A–Z bar ("A"–"Z", "#", or another script's letter).
    #[uniffi(default = "")]
    pub letter: String,
    /// How often their songs were played.
    #[uniffi(default = 0)]
    pub plays: i64,
}

#[derive(Clone, uniffi::Record)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: String,
    /// A smart playlist follows a rule instead of a list of songs.
    pub smart: bool,
    /// Its own picture, or the first cover among its songs.
    pub artwork: Option<String>,
    pub songs: u32,
    /// Up to four different covers of its songs, for a mosaic when it has no picture of its own.
    pub mosaic: Vec<String>,
    /// Its own picture, chosen for it (`artwork` is this, or else a song's cover).
    #[uniffi(default = None)]
    pub picture: Option<String>,
    /// It lives on a music server (a Navidrome playlist): changes to it go to the server too.
    /// Shown with the small server icon, when Mark server songs is on.
    #[uniffi(default = false)]
    pub server: bool,
    /// A server playlist the server lets this person only read (another person's, or a smart
    /// one): its name and songs cannot change, and it cannot be deleted. An edit is saved as a
    /// playlist of the person's own (see `PlaylistSaved`).
    #[uniffi(default = false)]
    pub read_only: bool,
    /// Where it lives, for the mark (the same as a song's): `None` for Needle's own and for a
    /// music server not described yet.
    #[uniffi(default = None)]
    pub source: Option<catalogue::SongSource>,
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
    /// An account playlist whose songs are not read yet (its list said `listed_count`): show
    /// "<count> songs" greyed, and on open call `read_server_playlist` ("Loading songs…"). It
    /// cannot be changed until its songs are there (all `can_*` are false).
    #[uniffi(default = false)]
    pub songs_waiting: bool,
    #[uniffi(default = 0)]
    pub listed_count: u32,
}

/// Where a playlist save went. When `note` is set, tell the person: the save did not go just
/// as asked (the server's playlist changed meanwhile, it is read-only on the server, or it
/// left Needle).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlaylistSaved {
    /// The id the playlist is saved under (a new one when it became the person's own).
    pub id: String,
    /// The person's version, saved as a playlist of their own instead: its id and name.
    pub copy_id: Option<String>,
    pub copy_name: Option<String>,
    /// What to tell the person, in words; `None` when it was saved as asked.
    pub note: Option<String>,
    /// Songs added or taken out, for the calls that add or take out songs (else 0).
    pub changed: u32,
}

impl PlaylistSaved {
    pub(crate) fn new(saved: needle_core::database::Saved, changed: u32) -> Self {
        let (copy_id, copy_name) = match saved.copy {
            Some(copy) => (Some(copy.id), Some(copy.name)),
            None => (None, None),
        };
        Self {
            id: saved.id,
            copy_id,
            copy_name,
            note: saved.note,
            changed,
        }
    }

    /// Nothing was saved: the playlist stays as it is.
    pub(crate) fn unchanged(id: String) -> Self {
        Self {
            id,
            copy_id: None,
            copy_name: None,
            note: None,
            changed: 0,
        }
    }
}

/// Whether a playlist lives on a music server that lets this person only read it.
pub(crate) fn read_only(playlist: &needle_core::model::Playlist) -> bool {
    playlist.server.as_ref().is_some_and(|s| s.read_only)
}

/// What can be done to a playlist here (see `Playlist::can_rename`).
#[derive(Clone, Copy)]
pub(crate) struct PlaylistCan {
    pub rename: bool,
    pub reorder: bool,
    pub remove_songs: bool,
    pub delete: bool,
    pub add_songs: bool,
}

pub(crate) fn playlist_can(playlist: &needle_core::model::Playlist) -> PlaylistCan {
    // Its songs not read yet: nothing until they are.
    if playlist.server.as_ref().is_some_and(|s| s.songs_waiting) {
        return PlaylistCan {
            rename: false,
            reorder: false,
            remove_songs: false,
            delete: false,
            add_songs: false,
        };
    }
    // A service that says what it allows (a plugin source's account playlists).
    if let Some(r) = playlist.server.as_ref().and_then(|s| s.rights) {
        return PlaylistCan {
            rename: r.rename,
            reorder: r.reorder,
            remove_songs: r.remove,
            delete: r.delete,
            add_songs: r.add,
        };
    }
    let read_only = read_only(playlist);
    let append_only = playlist.server.as_ref().is_some_and(|s| s.append_only);
    let edit = !read_only && !append_only;
    PlaylistCan {
        rename: edit,
        reorder: edit,
        remove_songs: edit,
        delete: edit,
        add_songs: !read_only,
    }
}

/// Where a playlist lives, for its mark.
pub(crate) fn playlist_source(
    playlist: &needle_core::model::Playlist,
) -> Option<catalogue::SongSource> {
    let plugin = playlist.server.as_ref()?.plugin.as_str();
    needle_core::catalogue::known_source(plugin).map(Into::into)
}

/// A decade that has songs, for Search's Browse: `year` is its first year (2020), `label` what
/// to show ("2020s"), `rule` what finds its songs ("year >= 2020 and year < 2030": put it in the
/// search field, or open the Songs page with it).
#[derive(Clone, uniffi::Record)]
pub struct Decade {
    pub year: i64,
    pub label: String,
    pub songs: u32,
    /// A cover from the decade, for its tile.
    pub artwork: Option<String>,
    pub rule: String,
}

#[derive(Clone, uniffi::Record)]
pub struct Genre {
    pub name: String,
    pub songs: u32,
    /// A cover from the genre, for its tile.
    pub artwork: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct Home {
    pub recent: Vec<Album>,
    pub added: Vec<Album>,
    pub most_played: Vec<Album>,
}

#[derive(Clone, Copy, uniffi::Enum)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(Clone, uniffi::Record)]
pub struct Playback {
    pub current: Option<Song>,
    pub playing: bool,
    pub position: f64,
    pub volume: f32,
    pub repeat: RepeatMode,
    /// Shuffle stays on (see `set_shuffle`).
    pub shuffle: bool,
    /// How many songs are up next.
    pub up_next: u32,
    /// Changes whenever the songs up next change.
    pub queue_version: u64,
    pub loading: bool,
    pub error: Option<String>,
    /// The A-B loop the core plays, if any: its start and end, in seconds.
    #[uniffi(default = None)]
    pub loop_start: Option<f64>,
    #[uniffi(default = None)]
    pub loop_end: Option<f64>,
    /// The music plays to speakers on the network (Chromecast, DLNA): keep the network awake
    /// (Android's Wi-Fi lock), as for a song from a server.
    #[uniffi(default = false)]
    pub network_output: bool,
    /// The playing song is in an outside player (Apple Music): which, and what it does.
    #[uniffi(default = None)]
    pub outside: Option<outside::OutsideNow>,
    /// What kind `error` is: "source" (a music source's own sentence: show it as it is),
    /// "file" (a file here that cannot be read), or "playback" (anything else).
    #[uniffi(default = "playback")]
    pub error_kind: String,
    /// The playing video's picture link, for the app to show (see `video.rs`).
    #[uniffi(default = None)]
    pub picture: Option<video::PictureLink>,
    /// The other version of the playing item: offer the Song | Video switch.
    #[uniffi(default = None)]
    pub other_version: Option<video::OtherVersion>,
    /// Where a switch between the song and its video is: "none", "getting_ready" (the other
    /// version opens, or waits for its picture's first frame), "blending" (the two sounds
    /// cross over). The control can show it.
    #[uniffi(default = "none")]
    pub switch_state: String,
    /// The picture of the video a switch goes to, from the moment it gets ready: load its
    /// first frame (and say `picture_state(true)`) before the blend.
    #[uniffi(default = None)]
    pub switch_picture: Option<video::PictureLink>,
    /// The playing song or video waits for the network (DESIGN part 18): show it (a small
    /// "Waiting for the network" by the time, not an error). The sound goes on by itself when
    /// the network is back; `error` says "No connection. Needle tries again when it is back."
    /// once it has stopped to wait. Say each network change with `set_metered` (it also tells
    /// the core that the network changed, so it tries again at once).
    #[uniffi(default = false)]
    pub waiting_for_network: bool,
    /// Seconds to ADD to `position` for the time on the lyrics' clock (DESIGN part 20): light
    /// the lyric line (and word) at `position + lyrics_shift`. 0 for a song. On a music video it
    /// changes from part to part of the video (and moment by moment in a scene the song does not
    /// have, to hold the line): add it at each frame, never keep an old one.
    #[uniffi(default = 0.0)]
    pub lyrics_shift: f64,
    /// False while the playing video's shift at this place is not known yet: show its lyrics
    /// with no lit line (as plain lyrics). True in every other case.
    #[uniffi(default = true)]
    pub lyrics_timed: bool,
    /// The playing item's sound is being downloaded now (DESIGN part 22): run the seek bar's
    /// loading wave over the dots while it is true; it stops (ends its pass) when false. Ask
    /// `waveform_shape` again then: the new bars of the shape rise.
    #[uniffi(default = false)]
    pub sound_loading: bool,
    /// The playing video's best still (a large wide picture, once its source gave one), to show
    /// before its live frame when it was started directly; it changes once a better one comes:
    /// swap it in. `None` for a song, or while none is known.
    #[uniffi(default = None)]
    pub still: Option<String>,
    /// The playing song's bitrate in kbps, to show beside its format ("OPUS · 160 kbps")
    /// where the song's format shows. `None` when it is not known (Apple Music's songs).
    #[uniffi(default = None)]
    pub bitrate_kbps: Option<u32>,
    /// Seconds of the song a second while it plays: the speed it plays at now (1 on
    /// bit-perfect output, an outside player's own rate). Move `position` on by this between
    /// reads, and count every lead or delay in real seconds as that many times this in the song.
    #[uniffi(default = 1.0)]
    pub rate: f64,
    /// What the output still holds, in real seconds (Bluetooth's delay and the like): the song
    /// heard is `position - output_latency × rate`.
    #[uniffi(default = 0.0)]
    pub output_latency: f64,
    /// The Record look's record can be scratched now (DJ mode: `scratch_begin`): a song
    /// Needle's own engine plays on the shared output. False for a video, an outside player's
    /// song (Apple Music), and bit-perfect or the USB driver's output: there the record only
    /// turns, and its arm is play and pause.
    #[uniffi(default = false)]
    pub can_scratch: bool,
}

#[derive(Clone, Default, uniffi::Record)]
pub struct ScanStatus {
    pub running: bool,
    pub scanned: u32,
    pub imported: u32,
    pub current: String,
    pub error: Option<String>,
    /// Scans finished since the app started: one too short to be seen running still counts.
    #[uniffi(default = 0)]
    pub finished: u64,
    /// Scans since the app started that found something new, changed, or gone: lists load
    /// again only after these.
    #[uniffi(default = 0)]
    pub changes: u64,
}

/// Folders removed while a scan may be reading them: the scan takes them out again after.
pub(crate) static REMOVED_ROOTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A scan asked for while one runs: it runs again when that one ends, so what changed in the
/// meantime (songs just imported) is read.
static SCAN_AGAIN: AtomicBool = AtomicBool::new(false);

#[derive(uniffi::Object)]
pub struct Needle {
    library: Library,
    player: Player,
    scan: Arc<Mutex<ScanStatus>>,
    scanning: Arc<AtomicBool>,
    /// A radio station is being worked out.
    measuring: Arc<AtomicBool>,
    /// Songs are being measured for radio.
    analysing: Arc<AtomicBool>,
    plugins: needle_core::plugins::PluginHost,
    plugin_state: Arc<plugins::PluginState>,
    /// Sends listens to Last.fm and ListenBrainz when they are on.
    _scrobbler: needle_core::integrations::ScrobbleWorker,
    /// Tells Last.fm and ListenBrainz what plays now (each play once), on its own thread: no
    /// call from the app, in the background too.
    _now_playing: needle_core::integrations::NowPlayingWorker,
    /// The playing item's stars, read from the library off the caller's thread (see
    /// `playing_rating`): `playback` never waits on the library.
    hearts: Arc<Mutex<Hearts>>,
}

/// The playing item's stars as the library has them (a video of a song: the song's).
#[derive(Default)]
pub(crate) struct Hearts {
    /// The item they are for, the row the heart acts on, and its stars once read.
    item: String,
    heart: Option<String>,
    rating: Option<i64>,
}

impl Needle {
    /// The playing item's stars for `playback`, with no wait on the library: what was read for
    /// it, else the queue's copy while the library is read on a helper thread (once an item).
    fn playing_rating(&self, track: &Track) -> i64 {
        let mut hearts = self.hearts.lock().unwrap_or_else(|e| e.into_inner());
        if hearts.item == track.id {
            return hearts.rating.unwrap_or(track.rating);
        }
        *hearts = Hearts {
            item: track.id.clone(),
            ..Default::default()
        };
        drop(hearts);
        let now = track.rating;
        let (cache, library, track) = (self.hearts.clone(), self.library.clone(), track.clone());
        std::thread::spawn(move || {
            let heart = needle_core::video::heart_id(&library, &track);
            let rating = heart
                .as_deref()
                .and_then(|id| library.track(id).ok().flatten())
                .map_or(track.rating, |row| row.rating);
            let mut hearts = cache.lock().unwrap_or_else(|e| e.into_inner());
            if hearts.item == track.id {
                hearts.heart = heart;
                hearts.rating = Some(rating);
            }
        });
        now
    }

    /// A rating was set on `heart` (a row): the playing item that acts on it shows it at once.
    pub(crate) fn rated(&self, heart: &str, stars: i64) {
        let mut hearts = self.hearts.lock().unwrap_or_else(|e| e.into_inner());
        if hearts.heart.as_deref() == Some(heart) || hearts.item == heart {
            hearts.rating = Some(stars);
        }
    }

    fn open(data_dir: String, read_lyrics: bool) -> Result<Arc<Self>> {
        // Needle's log and crash reports, as on desktop; crashes also go to Android's log.
        needle_core::logfile::init(std::path::Path::new(&data_dir));
        let earlier = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            log(true, &format!("Needle stopped: {info}"));
            earlier(info);
        }));
        log(false, &format!("starting in {data_dir}"));
        #[cfg(target_os = "android")]
        needle_core::set_android_folder(PathBuf::from(&data_dir));
        // A test copy's library with a secrets.json keeps its secrets there (see needle-core).
        #[cfg(not(target_os = "android"))]
        needle_core::set_secrets_folder(PathBuf::from(&data_dir));
        let library = Library::open(PathBuf::from(data_dir))?;
        // The songs' own lyrics, read slowly for Search › In the lyrics.
        if read_lyrics {
            needle_core::find::start_reading_lyrics(library.clone());
        }
        // On a phone the phone's own volume is the one volume: Needle's (the desktop's slider,
        // 65% to start) stays at full, or Needle would play quieter than other apps at the same
        // volume. Set before the player starts, so it opens at full. The Mac keeps its slider's.
        #[cfg(not(feature = "desktop"))]
        let _ = library.update_settings(|s| s.volume = 1.0);
        let player = Player::new(library.clone());
        log(false, "player started");
        let plugin_state = Arc::new(plugins::PluginState::default());
        let host = plugins::start(&library, &player, plugin_state.clone());
        // Songs streamed from Needle on a computer (Connect) go by their own name; the rest
        // are the plugins' music servers.
        {
            let host = host.clone();
            needle_core::sources::set_resolver(move |plugin, id| {
                if plugin == connect::PC {
                    connect::stream_link(id)
                } else {
                    host.stream_link(plugin, id)
                }
            });
        }
        plugins::follow_playback(
            player.clone(),
            library.clone(),
            host.clone(),
            Arc::new(AtomicBool::new(false)),
        );
        Ok(Arc::new(Self {
            plugins: host,
            plugin_state,
            _scrobbler: needle_core::integrations::ScrobbleWorker::start(library.clone()),
            _now_playing: needle_core::integrations::NowPlayingWorker::start(
                player.clone(),
                library.clone(),
            ),
            hearts: Arc::default(),
            library,
            player,
            scan: Arc::default(),
            scanning: Arc::default(),
            measuring: Arc::default(),
            analysing: Arc::default(),
        }))
    }
}

#[uniffi::export]
impl Needle {
    /// Opens (or makes) Needle's library in `data_dir`, the app's own files folder.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>> {
        Self::open(data_dir, true)
    }

    /// As [`Needle::new`], with no reading in the background yet: for an app that may start
    /// with no screen (a phone's restart, a widget), which then calls
    /// [`Needle::start_reading_lyrics`] when someone opens it.
    #[uniffi::constructor]
    pub fn new_quiet(data_dir: String) -> Result<Arc<Self>> {
        Self::open(data_dir, false)
    }

    /// Starts reading the songs' own lyrics for Search (once; see [`Needle::new_quiet`]).
    pub fn start_reading_lyrics(&self) {
        needle_core::find::start_reading_lyrics(self.library.clone());
    }

    /// The music folders Needle reads.
    pub fn folders(&self) -> Result<Vec<String>> {
        Ok(self.library.roots()?)
    }

    /// Adds a music folder and reads it (in the background; see [`Needle::scan_status`]).
    pub fn add_folder(&self, path: String) -> Result<()> {
        // Removed and added again while a scan runs: it stays.
        let real = needle_core::database::canonical_root(&path);
        REMOVED_ROOTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|r| *r != path && *r != real);
        self.library.add_root(&path)?;
        self.rescan();
        Ok(())
    }

    /// Reads every music folder again, in the background, unless a scan runs already.
    pub fn rescan(&self) {
        if self.scanning.swap(true, Ordering::SeqCst) {
            SCAN_AGAIN.store(true, Ordering::SeqCst);
            return;
        }
        let (library, status, scanning) = (
            self.library.clone(),
            self.scan.clone(),
            self.scanning.clone(),
        );
        {
            let mut s = status.lock().unwrap_or_else(|e| e.into_inner());
            *s = ScanStatus {
                running: true,
                finished: s.finished,
                changes: s.changes,
                ..Default::default()
            };
        }
        std::thread::spawn(move || {
            loop {
                SCAN_AGAIN.store(false, Ordering::SeqCst);
                let mut error = None;
                // Songs that are there: a file gone is kept, marked missing, so all rows would not change.
                let present = || library.available_count("").unwrap_or(0);
                let before = present();
                let mut changed = false;
                // The whole scan's counts, every folder's (progress comes only now and then).
                let (mut scanned, mut imported) = (0usize, 0usize);
                REMOVED_ROOTS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
                for root in library.roots().unwrap_or_default() {
                    // Not there now (a drive unplugged): passed over, its songs kept as they are.
                    if !std::path::Path::new(&root).exists() {
                        continue;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    // A panic must not leave the scan "running" (and its notice up) for good.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        scan::import(&library, &PathBuf::from(&root), cancel, |p| {
                            let mut s = status.lock().unwrap_or_else(|e| e.into_inner());
                            s.scanned = p.scanned as u32;
                            s.imported = p.imported as u32;
                            s.current = p.current.clone();
                        })
                    }));
                    match result {
                        Ok(Err(e)) => error = Some(format!("{e:#}")),
                        Err(_) => error = Some(format!("Needle stopped reading {root}")),
                        Ok(Ok(done)) => {
                            changed |= done.imported > 0;
                            scanned += done.scanned;
                            imported += done.imported;
                        }
                    }
                }
                // Removed while this scan read them: out again (the scan had put them back).
                for gone in
                    std::mem::take(&mut *REMOVED_ROOTS.lock().unwrap_or_else(|e| e.into_inner()))
                {
                    if let Ok(db) = library.connection() {
                        let _ = db.execute("DELETE FROM roots WHERE path=?", [&gone]);
                        let prefix = format!("{}/", gone.trim_end_matches('/'));
                        let _ = db.execute(
                            "DELETE FROM tracks WHERE substr(path,1,length(?1))=?1",
                            [&prefix],
                        );
                    }
                }
                changed |= present() != before;
                let mut s = status.lock().unwrap_or_else(|e| e.into_inner());
                s.current.clear();
                s.error = error;
                s.scanned = scanned as u32;
                s.imported = imported as u32;
                s.finished += 1;
                if changed {
                    s.changes += 1;
                }
                if SCAN_AGAIN.load(Ordering::SeqCst) {
                    // Asked for again meanwhile: once more, still running.
                    continue;
                }
                s.running = false;
                drop(s);
                scanning.store(false, Ordering::SeqCst);
                // Asked for between the look above and now (it saw a scan running): once more.
                if SCAN_AGAIN.load(Ordering::SeqCst) && !scanning.swap(true, Ordering::SeqCst) {
                    status.lock().unwrap_or_else(|e| e.into_inner()).running = true;
                    continue;
                }
                break;
            }
        });
    }

    pub fn scan_status(&self) -> ScanStatus {
        self.scan.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn song_count(&self) -> Result<u32> {
        Ok(self.library.count()? as u32)
    }

    pub fn home(&self) -> Result<Home> {
        let home = self.library.home(20)?;
        let albums = |list: Vec<AlbumSummary>| list.into_iter().map(Album::from).collect();
        Ok(Home {
            recent: albums(home.recent),
            added: albums(home.added),
            most_played: albums(home.most_played),
        })
    }

    pub fn albums(&self) -> Result<Vec<Album>> {
        Ok(self
            .library
            .albums("")?
            .into_iter()
            .map(Album::from)
            .collect())
    }

    pub fn album_songs(&self, key: String) -> Result<Vec<Song>> {
        Ok(self
            .library
            .album_tracks(&key)?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect())
    }

    pub fn artists(&self) -> Result<Vec<Artist>> {
        Ok(self
            .library
            .artists("")?
            .into_iter()
            .map(|a| Artist {
                name: a.name,
                albums: a.albums as u32,
                songs: a.tracks as u32,
                artwork: a.artwork,
                letter: a.letter,
                plays: a.play_count,
            })
            .collect())
    }

    pub fn artist_albums(&self, name: String) -> Result<Vec<Album>> {
        Ok(self
            .library
            .artist_albums(&name)?
            .into_iter()
            .map(Album::from)
            .collect())
    }

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut out = vec![];
        for playlist in self.library.playlists()? {
            // As its page shows it: without songs whose files are gone.
            let mut tracks = self.library.playlist_tracks(&playlist)?;
            tracks.retain(|t| !t.missing);
            let mut mosaic: Vec<String> = vec![];
            if playlist.cover.is_none() {
                for a in tracks.iter().filter_map(|t| t.artwork.clone()) {
                    if !mosaic.contains(&a) {
                        mosaic.push(a);
                    }
                    if mosaic.len() == 4 {
                        break;
                    }
                }
            }
            let can = playlist_can(&playlist);
            out.push(Playlist {
                source: playlist_source(&playlist),
                can_rename: can.rename,
                can_reorder: can.reorder,
                can_remove_songs: can.remove_songs,
                can_delete: can.delete,
                can_add_songs: can.add_songs,
                songs_waiting: playlist.server.as_ref().is_some_and(|s| s.songs_waiting),
                listed_count: playlist
                    .server
                    .as_ref()
                    .map_or(0, |s| s.listed_count as u32),
                server: playlist.server.is_some(),
                read_only: read_only(&playlist),
                mosaic,
                picture: playlist.cover.clone(),
                artwork: playlist
                    .cover
                    .clone()
                    .or_else(|| tracks.iter().find_map(|t| t.artwork.clone())),
                songs: tracks.len() as u32,
                smart: playlist.query.is_some(),
                id: playlist.id,
                name: playlist.name,
                description: playlist.description,
            });
        }
        Ok(out)
    }

    pub fn playlist_songs(&self, id: String) -> Result<Vec<Song>> {
        let Some(playlist) = self.library.playlists()?.into_iter().find(|p| p.id == id) else {
            return Ok(vec![]);
        };
        Ok(self
            .library
            .playlist_tracks(&playlist)?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect())
    }

    /// The album a song is on.
    pub fn album_of(&self, song_id: String) -> Result<Option<Album>> {
        let Some(track) = self.library.track(&song_id)? else {
            return Ok(None);
        };
        let quoted = format!(
            "\"{}\"",
            track.album.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let albums = self.library.albums(&format!("album = {quoted}"))?;
        // Several artists can have an album of the same name: the one this song is on.
        let found = albums
            .iter()
            .find(|a| {
                self.library
                    .album_tracks(&a.key)
                    .is_ok_and(|tracks| tracks.iter().any(|t| t.id == song_id))
            })
            .or(albums.first())
            .cloned();
        Ok(found.map(Album::from))
    }

    /// The library's genres, by name, with how many songs each has.
    pub fn genres(&self) -> Result<Vec<Genre>> {
        Ok(self
            .library
            .genres()?
            .into_iter()
            .map(|(name, songs)| {
                let quoted = needle_core::query::quote(&name);
                let artwork = self
                    .library
                    .search(&format!(
                        "genre = {quoted} order by play_count desc limit 30"
                    ))
                    .ok()
                    .and_then(|tracks| tracks.into_iter().find_map(|t| t.artwork));
                Genre {
                    name,
                    songs: songs as u32,
                    artwork,
                }
            })
            .collect())
    }

    /// The decades that have songs, the newest first, each with a cover of its most played
    /// songs (see [`Decade`]). For Search's Browse, beside the genres.
    pub fn decades(&self) -> Result<Vec<Decade>> {
        Ok(self
            .library
            .decades()?
            .into_iter()
            .map(|(year, songs)| {
                let rule = format!("year >= {year} and year < {}", year + 10);
                let artwork = self
                    .library
                    .search(&format!("{rule} order by play_count desc limit 30"))
                    .ok()
                    .and_then(|tracks| tracks.into_iter().find_map(|t| t.artwork));
                Decade {
                    year,
                    label: format!("{year}s"),
                    songs: songs as u32,
                    artwork,
                    rule,
                }
            })
            .collect())
    }

    pub fn genre_songs(&self, name: String) -> Result<Vec<Song>> {
        // As the desktop quotes a value in a search.
        let quoted = format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""));
        let mut songs: Vec<Song> = self
            .library
            .search(&format!("genre = {quoted}"))?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect();
        songs.sort_by_key(|s| s.title.to_lowercase());
        Ok(songs)
    }

    /// Every song, by title.
    pub fn songs(&self) -> Result<Vec<Song>> {
        let mut songs: Vec<Song> = self
            .library
            .search("")?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect();
        songs.sort_by_key(|s| s.title.to_lowercase());
        Ok(songs)
    }

    /// An artist's most played songs.
    /// All of an artist's songs, the most played first: what Play on their page plays.
    pub fn artist_all_songs(&self, name: String) -> Result<Vec<Song>> {
        Ok(self
            .library
            .top_tracks(&name, 100_000)?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect())
    }

    pub fn artist_songs(&self, name: String) -> Result<Vec<Song>> {
        Ok(self
            .library
            .top_tracks(&name, 10)?
            .iter()
            .filter(|t| !t.missing)
            .map(Song::from)
            .collect())
    }

    /// Takes a song out of the songs up next.
    pub fn remove_up_next(&self, index: u32) {
        self.player.send(Command::Remove(index as usize));
    }

    /// Moves a song up next from one place to another.
    pub fn move_up_next(&self, from: u32, to: u32) {
        self.player.send(Command::Move(from as usize, to as usize));
    }

    /// Songs matching a search, as on desktop (words, or rules like "rating is at least 4").
    pub fn search(&self, query: String) -> Result<Vec<Song>> {
        Ok(self
            .library
            .available_page(&query, 0, 300)?
            .iter()
            .filter(|t| !t.missing)
            .take(300)
            .map(Song::from)
            .collect())
    }
    pub fn search_songs_page(&self, query: String, offset: u32, size: u32) -> Result<Vec<Song>> {
        Ok(self
            .library
            .available_page(&query, offset as usize, size.min(1000) as usize)?
            .iter()
            .map(Song::from)
            .collect())
    }
    /// Every song a search finds (all, with an empty one), for Play and Shuffle.
    pub fn search_song_ids(&self, query: String) -> Result<Vec<String>> {
        Ok(self
            .library
            .available_page(&query, 0, 500_000)?
            .into_iter()
            .map(|t| t.id)
            .collect())
    }

    pub fn search_songs_count(&self, query: String) -> Result<u32> {
        Ok(self.library.available_count(&query)? as u32)
    }
    pub fn album_songs_page(&self, key: String, offset: u32, size: u32) -> Result<Vec<Song>> {
        let [artist, album]: [String; 2] =
            serde_json::from_str(&key).map_err(anyhow::Error::from)?;
        self.search_songs_page(
            format!(
                "album_artist = {} and album = {} order by disc, track_number, title",
                needle_core::query::quote(&artist),
                needle_core::query::quote(&album)
            ),
            offset,
            size,
        )
    }
    pub fn albums_page(&self, offset: u32, size: u32) -> Result<Vec<Album>> {
        Ok(self
            .library
            .albums_page(offset as usize, size.min(1000) as usize)?
            .into_iter()
            .map(Album::from)
            .collect())
    }
    pub fn playlists_page(&self, offset: u32, size: u32) -> Result<Vec<Playlist>> {
        self.library
            .playlists_page(offset as usize, size.min(1000) as usize)?
            .into_iter()
            .map(|p| {
                let art = p.cover.clone().or_else(|| {
                    self.library
                        .playlist_available_page(&p, 0, 1)
                        .ok()?
                        .first()?
                        .artwork
                        .clone()
                });
                let can = playlist_can(&p);
                Ok(Playlist {
                    source: playlist_source(&p),
                    can_rename: can.rename,
                    can_reorder: can.reorder,
                    can_remove_songs: can.remove_songs,
                    can_delete: can.delete,
                    can_add_songs: can.add_songs,
                    songs_waiting: p.server.as_ref().is_some_and(|s| s.songs_waiting),
                    listed_count: p.server.as_ref().map_or(0, |s| s.listed_count as u32),
                    server: p.server.is_some(),
                    read_only: read_only(&p),
                    id: p.id,
                    name: p.name,
                    description: p.description,
                    songs: p.track_ids.len() as u32,
                    smart: p.query.is_some(),
                    picture: p.cover.clone(),
                    artwork: art,
                    mosaic: vec![],
                })
            })
            .collect()
    }
    pub fn playlist_songs_page(&self, id: String, offset: u32, size: u32) -> Result<Vec<Song>> {
        let p = self.playlist(&id)?;
        Ok(self
            .library
            .playlist_available_page(&p, offset as usize, size.min(1000) as usize)?
            .iter()
            .map(Song::from)
            .collect())
    }

    /// Plays `ids` in order, starting at `start`.
    pub fn play(&self, ids: Vec<String>, start: u32) -> Result<()> {
        let items = self.items(&ids)?;
        log(
            false,
            &format!("play {} of {} songs from {start}", items.len(), ids.len()),
        );
        let start = (start as usize).min(items.len().saturating_sub(1));
        self.player.send(Command::PlayAt(items, start));
        Ok(())
    }

    /// Play a playlist from `start` (`shuffle`: in a random order). An account playlist whose
    /// songs wait (`Playlist.songs_waiting`) is read first, as opening it does: so a Home tile,
    /// the side bar, a menu's Play and Shuffle need nothing more. Returns how many songs play;
    /// `Err` with a plain line when they cannot be read now. Waits up to a minute for a waiting
    /// one: call it off the main thread.
    pub fn play_playlist(&self, id: String, start: u32, shuffle: bool) -> Result<u32> {
        let mut items = self.playlist_items(&id, "From a playlist")?;
        if items.is_empty() {
            return Ok(0);
        }
        if shuffle {
            use rand::seq::SliceRandom;
            items.shuffle(&mut rand::thread_rng());
        }
        let count = items.len() as u32;
        let start = if shuffle {
            0
        } else {
            (start as usize).min(items.len() - 1)
        };
        self.player.send(Command::PlayAt(items, start));
        Ok(count)
    }

    /// "Play next" (`next` true) or "Add to queue" for a whole playlist: an account playlist
    /// whose songs wait is read first. Returns how many were queued. Off the main thread.
    pub fn queue_playlist(&self, id: String, next: bool) -> Result<u32> {
        let reason = if next {
            "Chosen to play next by you"
        } else {
            "Added to the queue by you"
        };
        let items = self.playlist_items(&id, reason)?;
        let count = items.len() as u32;
        if count > 0 {
            self.player.send(if next {
                Command::PlayNext(items)
            } else {
                Command::Enqueue(items)
            });
        }
        Ok(count)
    }

    pub fn play_next(&self, ids: Vec<String>) -> Result<()> {
        let items = self.items(&ids)?;
        self.player.send(Command::PlayNext(items));
        Ok(())
    }

    pub fn enqueue(&self, ids: Vec<String>) -> Result<()> {
        let items = self.items(&ids)?;
        self.player.send(Command::Enqueue(items));
        Ok(())
    }

    pub fn toggle(&self) {
        self.player.send(Command::Toggle);
    }

    /// The system's sound was reset under the app (iOS: AVAudioSession's media services were
    /// reset; Android: the audio server restarted). Playing: the output opens again now and
    /// plays on from the same place. Paused: the old output is let go and the song stays
    /// paused at its place; Play opens the new one. The song, its place, and the queue stay.
    /// Safe at any time, also with nothing played and twice in a row; call it after the app's
    /// audio session is set up again.
    pub fn reopen_output(&self) {
        self.player.send(Command::ReopenOutput);
    }

    pub fn next(&self) {
        self.player.send(Command::Next);
    }

    pub fn previous(&self) {
        self.player.send(Command::Previous);
    }

    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() && seconds >= 0. {
            self.player.send(Command::Seek(seconds));
        }
    }

    /// Go to this time of the lyrics' clock (a tap on a lyric line: give the line's own time).
    /// On a music video it is the line's place in the video (DESIGN part 20); on a song, a
    /// plain `seek`.
    pub fn seek_lyrics(&self, seconds: f64) {
        if seconds.is_finite() && seconds >= 0. {
            self.player.send(Command::SeekLyrics(seconds));
        }
    }

    pub fn shuffle(&self) {
        self.player.send(Command::Shuffle);
    }

    /// Shuffle on or off, and it stays so, as in Spotify (for the `shuffle_stays` setting):
    /// the song playing goes on; lists played while it is on play in a random order, the song
    /// chosen first.
    pub fn set_shuffle(&self, on: bool) {
        self.player.send(Command::SetShuffle(on));
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        self.player.send(Command::Repeat(match mode {
            RepeatMode::Off => Repeat::Off,
            RepeatMode::All => Repeat::All,
            RepeatMode::One => Repeat::One,
        }));
    }

    /// Plays the song at `index` of the songs up next.
    pub fn jump(&self, index: u32) {
        self.player.send(Command::Jump(index as usize));
    }

    /// Plays song `id`, shown at `index` of the songs up next: the same song also when Up next
    /// changed after the list on screen was read (Previous pressed just before the tap). A song
    /// no longer up next says so in the player's error.
    pub fn jump_to(&self, id: String, index: u32) {
        self.player.send(Command::JumpTo(id, index as usize));
    }

    pub fn playback(&self) -> Playback {
        let state = self.player.state();
        Playback {
            current: state.current.as_ref().map(|q| Song {
                abilities: Some(state.abilities.into()),
                // A video of a song shows the song's stars (one heart for both); read from the
                // library off this thread, so this read never waits on it.
                rating: self.playing_rating(&q.track),
                ..Song::from(&q.track)
            }),
            playing: state.playing,
            position: state.position,
            volume: state.volume,
            repeat: match state.repeat {
                Repeat::Off => RepeatMode::Off,
                Repeat::All => RepeatMode::All,
                Repeat::One => RepeatMode::One,
            },
            shuffle: state.shuffle,
            up_next: state.queue.len() as u32,
            queue_version: state.queue_version,
            loading: state.loading,
            error: state.error.clone(),
            loop_start: state.loop_range.map(|r| r.0),
            loop_end: state.loop_range.map(|r| r.1),
            network_output: state.network_output,
            outside: state.outside.clone().map(Into::into),
            error_kind: state.error_kind.name().into(),
            picture: state
                .current
                .as_ref()
                .and_then(|c| needle_core::video::picture_for(&c.track))
                .map(Into::into),
            other_version: state
                .current
                .as_ref()
                .and_then(|c| video::other_of(&c.track)),
            switch_state: state.switch.name().into(),
            switch_picture: state
                .switch_other
                .as_ref()
                .and_then(needle_core::video::picture_for)
                .map(Into::into),
            waiting_for_network: state.waiting_for_network,
            lyrics_shift: state.lyrics_shift,
            lyrics_timed: state.lyrics_timed,
            sound_loading: state.sound_loading,
            still: state
                .current
                .as_ref()
                .and_then(|c| needle_core::video::still_of(&c.track)),
            bitrate_kbps: state.bitrate,
            rate: state.clock.rate,
            output_latency: state.clock.output_latency,
            can_scratch: state.scratch,
        }
    }

    /// Writes a line to Needle's log (`needle.log` in the data folder, which crash reports
    /// and "Send logs" read), for what the app itself finds: a USB DAC's formats, say.
    pub fn log_info(&self, message: String) {
        needle_core::logfile::info(&message);
        log(false, &message);
    }

    /// The songs up next, after the one playing.
    pub fn up_next(&self) -> Vec<Song> {
        self.player
            .state()
            .queue
            .iter()
            .map(|q| with_abilities(&q.track))
            .collect()
    }

    /// The first `count` songs up next: for Android's media session, which shows a few, where
    /// the whole queue (a whole library, played from Songs) would be slow to hand over.
    pub fn up_next_first(&self, count: u32) -> Vec<Song> {
        self.player
            .state()
            .queue
            .iter()
            .take(count as usize)
            .map(|q| with_abilities(&q.track))
            .collect()
    }

    /// Saves the session and stops playback, for when the app closes.
    pub fn shutdown(&self) {
        self.player.shutdown();
    }

    /// Keeps what plays now (the queue, the place, and what was heard of a paused song), for
    /// when the phone ends the app in the background.
    pub fn persist(&self) {
        self.player.send(needle_core::audio::Command::Persist);
    }
}

/// A song up next, with what it can do.
fn with_abilities(track: &Track) -> Song {
    Song {
        abilities: Some(needle_core::outside::abilities(track).into()),
        ..Song::from(track)
    }
}

impl Needle {
    /// A playlist's songs as queue items (an account playlist whose songs wait: read first).
    fn playlist_items(&self, id: &str, reason: &str) -> Result<Vec<QueueItem>> {
        Ok(self
            .plugins
            .playlist_tracks_now(&self.library, id)?
            .into_iter()
            .map(|track| QueueItem {
                track,
                reason: reason.into(),
            })
            .collect())
    }

    fn items(&self, ids: &[String]) -> Result<Vec<QueueItem>> {
        Ok(self
            .library
            .tracks_by_ids(ids)?
            .into_iter()
            .filter(|t| !t.missing)
            .map(|track| QueueItem {
                track,
                reason: "Chosen on the phone".into(),
            })
            .collect())
    }
}
