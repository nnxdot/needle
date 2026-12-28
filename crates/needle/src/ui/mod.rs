#[cfg(any(debug_assertions, test))]
mod am_demo;
mod am_token;
mod ambient;
mod appearance;
mod apple_music;
mod apple_music_ui;
mod art_fade;
mod artist;
mod artist_photos;
mod artists_ui;
mod assets;
mod badge;
mod bench;
mod big_card;
mod big_looks;
mod catalogue_ui;
mod chrome;
mod columns;
mod cover_light;
mod crate_view;
mod discord;
mod doctor;
#[cfg(debug_assertions)]
mod e2e;
mod files;
mod float;
mod flow;
mod folders;
mod glass;
mod history;
mod home;
mod hotkeys;
mod immersive;
mod importer;
mod insights;
mod library;
mod lists;
mod lyric_card;
mod lyrics;
mod marks;
mod media_keys;
mod menus;
mod mini;
mod motion;
mod moving;
mod music_folders;
mod now_playing;
mod pages;
mod preferences;
mod palette;
mod panel;
mod pickers;
mod player2;
mod player_tools;
mod playlist_art;
mod playlist_editor;
mod playlist_saves;
mod plugin_ask;
mod plugin_link_ui;
mod plugin_ui;
mod queue_drag;
mod radio;
mod radio_page;
mod record_deck;
mod remote_ui;
mod resting;
mod search_page;
mod server_search;
mod shape_wave;
mod shortcuts_ui;
mod sound;
mod sources_ui;
mod speakers;
mod stems_ui;
mod studio;
mod suggest;
mod tags;
#[cfg(windows)]
mod taskbar;
mod theme;
mod themes;
mod themes_ui;
mod thumbs;
mod timing;
mod tray;
mod updates;
#[cfg(windows)]
mod video_engine;
mod video_ui;
mod visualizer;
mod web_sign_in;
mod welcome;
mod whats_new;
mod widgets;
// The old year picture: kept until every app has the year story (the coordinator removes it).
#[allow(dead_code)]
mod year_card;
mod year_story;
mod year_story_art;
mod year_story_card;

use anyhow::Result;
use gpui::{prelude::*, *};
use gpui_component::{
    Root, TitleBar,
    input::{InputEvent, InputState},
    slider::{SliderEvent, SliderState},
};
use needle_core::{
    audio::{self, Command, PlaybackState, Player, QueueItem},
    database::Library,
    integrations::{self, RecordingMatch},
    model::{Listen, Playlist, Settings, SharedTrack, Track},
    query,
    scan::{self, ScanProgress},
};
use rand::seq::SliceRandom;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tags::{TagFields, TagSession};
pub use theme::{pal, set_theme};

actions!(
    needle,
    [
        TogglePlayback,
        NextTrack,
        PreviousTrack,
        FocusSearch,
        ImportFolder,
        EscapePanel,
        SelectPrevious,
        SelectNext,
        ExtendPrevious,
        ExtendNext,
        SelectAllTracks,
        PlaySelection,
        EditTags,
        ToggleFavorite,
        SeekForward,
        SeekBackward,
        VolumeUp,
        VolumeDown,
        ToggleQueue,
        ToggleLyrics,
        ToggleSidebar,
        GoBack,
        GoForward,
        FocusNext,
        FocusPrevious,
        ToggleBigPlayer,
        OpenPalette,
        PlayNextSelection,
        EnqueueSelection,
        OpenMiniPlayer,
        ToggleImmersive,
        QuitNeedle,
    ]
);

/// Jump to a sidebar destination: Ctrl+1 … Ctrl+6, Ctrl+, for settings.
#[derive(Clone, PartialEq, serde::Deserialize, schemars::JsonSchema, Action)]
#[action(namespace = needle)]
pub struct GoTo(pub usize);

/// An error's causes are joined with ": "; libraries that wrap an error often repeat it word
/// for word ("X.: X."), so a part that says the same as the one before it is left out.
fn without_repeats(text: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split(": ") {
        let same =
            |a: &str, b: &str| a.trim().trim_end_matches('.') == b.trim().trim_end_matches('.');
        if parts.last().is_none_or(|last| !same(last, part)) {
            parts.push(part);
        }
    }
    parts.join(": ")
}

/// Needle's id on Linux: the window's app id and the launcher's name
/// (packaging/linux/fyi.nnx.Needle.desktop).
pub const APP_ID: &str = "fyi.nnx.Needle";

/// The main window's smallest size.
const MIN_WINDOW: (f32, f32) = (900., 620.);
/// The room Settings needs beside the side panel: its tab list (189) and a column of 480,
/// where every card's rows fit.
const SETTINGS_LEAST: f32 = 189. + 480.;

/// The most tracks one play action queues. Larger libraries play their first 50,000 matches.
const PLAY_LIMIT: usize = 50_000;
/// A song list shows its first 1,000 songs at once; the rest come in blocks of 5,000 in the
/// background, into the same list (its scroll bar covers the whole list from the start).
const FIRST_ROWS: usize = 1000;
const MORE_ROWS: usize = 5000;
/// How long a load runs before its grey placeholder rows show.
const SKELETON_AFTER: Duration = Duration::from_millis(300);

/// How long the big player takes to grow; shrinking is quicker.
const BIG_MS: u64 = 260;
const BIG_OUT_MS: u64 = 200;

/// Windows and Linux glass: how far the floating sidebar and the page sheet keep from the
/// window's edges and from each other.
pub(crate) const SIDEBAR_INSET: f32 = 8.;
pub(crate) const PAGE_INSET: f32 = 8.;

/// Collections that can be added to the sidebar (the + beside Collections): key, name, icon,
/// and the rule for their songs.
pub const MORE_COLLECTIONS: &[(&str, &str, &str, &str)] = &[
    (
        "rated",
        "Rated",
        "star",
        "rating >= 1 order by rating desc, title asc",
    ),
    (
        "most-played",
        "Most played",
        "history",
        "play_count >= 1 order by play_count desc",
    ),
    (
        "recently-played",
        "Recently played",
        "recent",
        "played(30d) order by last_played desc",
    ),
    (
        "never-played",
        "Never played",
        "songs",
        "play_count = 0 order by added_at desc",
    ),
];

fn more_collection(
    key: &str,
) -> Option<&'static (&'static str, &'static str, &'static str, &'static str)> {
    MORE_COLLECTIONS.iter().find(|c| c.0 == key)
}

#[derive(Clone, PartialEq, Debug)]
pub enum Page {
    Home,
    Songs,
    Albums,
    Album {
        album: String,
        artist: String,
        query: String,
    },
    Artists,
    Artist(String),
    /// The music folders.
    Folders,
    Sources,
    /// One folder on disk: its subfolders, and every song in it and below it.
    Folder(String),
    Favorites,
    Recent,
    History,
    /// A collection added to the sidebar (see [`MORE_COLLECTIONS`]), by its key.
    Collection(String),
    Playlist(String),
    Settings,
    Sound,
    Import,
    /// The lyric timing editor for the playing song.
    Timing,
    /// Fix my library: duplicates, covers, tags, and tidy files.
    Doctor,
    /// Your library: what it is made of.
    Numbers,
    /// Every measured song by how it sounds.
    MoodMap,
    /// Stations and quick mixes (`radio_page`).
    Radio,
    /// What a search finds across the library (see `search_page`).
    Search,
    /// The songs of a music source (a server a plugin connects to).
    Source {
        plugin: String,
        name: String,
    },
    /// An album, playlist, or artist of a catalogue source (Apple Music, or a plugin), in
    /// Needle's own pages, filled from the source.
    Catalogue {
        source: String,
        kind: catalogue_ui::CatKind,
        id: String,
        title: String,
    },
}
impl Page {
    fn artist(name: &str) -> Option<Self> {
        (!artist::placeholder(name)).then(|| Self::Artist(name.to_owned()))
    }

    fn title(&self) -> String {
        match self {
            Self::Home => "Home".into(),
            Self::Songs => "Songs".into(),
            Self::Albums => "Albums".into(),
            Self::Album { album, .. } => {
                if album.is_empty() {
                    "Unknown album".into()
                } else {
                    album.clone()
                }
            }
            Self::Artists => "Artists".into(),
            Self::Folders => "Folders".into(),
            Self::Sources => "Sources".into(),
            Self::Folder(path) => folders::name_of(path),
            Self::Artist(name) => name.clone(),
            Self::Favorites => "Favorites".into(),
            Self::Collection(key) => more_collection(key).map_or("Collection", |c| c.1).into(),
            Self::Recent => "Recently added".into(),
            Self::History => "Listening history".into(),
            Self::Playlist(_) => "Playlist".into(),
            Self::Settings => "Settings".into(),
            Self::Sound => "Sound".into(),
            Self::Import => "Import".into(),
            Self::Timing => "Time the lyrics".into(),
            Self::Doctor => "Fix my library".into(),
            Self::Numbers => "Your library".into(),
            Self::MoodMap => "Genre map".into(),
            Self::Radio => "Radio".into(),
            Self::Search => "Search".into(),
            Self::Source { name, .. } => name.clone(),
            Self::Catalogue { title, .. } => title.clone(),
        }
    }
    /// The rule behind the page, before any search text is applied.
    fn base(&self) -> String {
        match self {
            Self::Favorites => "rating >= 4".into(),
            Self::Collection(key) => more_collection(key).map_or("", |c| c.3).into(),
            Self::Recent => "recent(30d) order by added_at desc".into(),
            // An album's own order (as `browse::album_tracks`): disc, track number, title.
            Self::Album { query, .. } => with_album_order(query),
            Self::Artist(name) => format!("artist = {0} or album_artist = {0}", quote(name)),
            // Everything in the folder and its subfolders, so a whole folder can be played.
            Self::Folder(path) => format!(
                "path starts with {} order by path",
                quote(&needle_core::folder_playlist::with_separator(path))
            ),
            Self::Source { plugin, .. } => needle_core::sources::rule(plugin),
            _ => String::new(),
        }
    }
    fn is_tracks(&self) -> bool {
        !matches!(
            self,
            Self::Home
                | Self::Folders
                | Self::Sources
                | Self::History
                | Self::Settings
                | Self::Sound
                | Self::Import
                | Self::Timing
                | Self::Doctor
                | Self::Numbers
                | Self::MoodMap
                | Self::Radio
                | Self::Search
                | Self::Catalogue {
                    kind: catalogue_ui::CatKind::Artist,
                    ..
                }
        )
    }
    pub fn is_grid(&self) -> bool {
        matches!(self, Self::Albums | Self::Artists | Self::Artist(_))
    }
}

/// The album page for a track, matching how the library groups albums.
pub fn album_page(track: &Track) -> Page {
    let (artist, query) = if track.album_artist.is_empty() {
        (
            track.artist.clone(),
            format!(
                "album_artist = \"\" and artist = {} and album = {}",
                quote(&track.artist),
                quote(&track.album)
            ),
        )
    } else {
        (
            track.album_artist.clone(),
            format!(
                "album_artist = {} and album = {}",
                quote(&track.album_artist),
                quote(&track.album)
            ),
        )
    };
    Page::Album {
        album: track.album.clone(),
        artist,
        query,
    }
}

/// An album's own order, as everywhere an album lists or plays (the phones' and the Mac's
/// `browse::album_tracks`): not the track artist first, as a rule with no order has it.
const ALBUM_ORDER: &str = "disc, track_number, title";

/// An album page's rule with the album's own order, unless it says one.
fn with_album_order(query: &str) -> String {
    if query.contains(" order by ") || query.starts_with("order by ") {
        query.to_string()
    } else {
        format!("{query} order by {ALBUM_ORDER}")
    }
}

/// What a rule with no order of its own lists by (the core's default: artist, album, disc,
/// track), for the ties of a column sort.
const DEFAULT_ORDER: &str = "artist, album, disc, track_number";

/// A rule and its order (`None`: the rule has none).
fn split_order(expression: &str) -> (String, Option<String>) {
    match expression.split_once(" order by ") {
        Some((rule, order)) => (rule.to_string(), Some(order.to_string())),
        None => match expression.strip_prefix("order by ") {
            Some(order) => (String::new(), Some(order.to_string())),
            None => (expression.to_string(), None),
        },
    }
}

/// `expression` sorted by the column `field` (`descending` or not): the column first, then
/// the page's own order for the ties (an album's disc and track; a folder's path), so equal
/// values never come in a random order.
fn column_sorted(expression: &str, field: &str, descending: bool) -> String {
    let (rule, own) = split_order(expression);
    let ties = own.unwrap_or_else(|| DEFAULT_ORDER.to_string());
    let direction = if descending { "desc" } else { "asc" };
    let order = format!("order by {field} {direction}, {ties}");
    if rule.trim().is_empty() {
        order
    } else if query::compile(&rule, 0).is_ok_and(|q| q.explanation.starts_with("Title, artist")) {
        let text = quote(&rule);
        format!(
            "(title contains {text} or artist contains {text} or album contains {text} or genre contains {text}) {order}"
        )
    } else {
        format!("{rule} {order}")
    }
}

pub fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Details,
    Queue,
    Lyrics,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    Default,
    Asc(&'static str),
    Desc(&'static str),
}

pub struct Toast {
    text: String,
    error: bool,
    /// When its life started (a new message in its place starts it again).
    shown: Instant,
    /// When it came in: its entrance plays once, and a new message only changes the text.
    entered: Instant,
    /// The pointer rests on it since then: its life waits meanwhile.
    hovered: Option<Instant>,
    /// It is fading out, since then; it goes once the fade is over.
    leaving: Option<Instant>,
}

/// How long the side panel takes to slide out.
const PANEL_OUT_MS: u64 = 180;

/// How long a message takes to fade out.
const TOAST_OUT_MS: u64 = 180;

#[derive(Default)]
pub struct Selection {
    ids: HashSet<String>,
    anchor: Option<usize>,
    cursor: Option<usize>,
}

/// The item Details shows: the one picked in a list while it is still picked there (or its tags
/// are open), else the playing item. A pick left on a page that is gone, or cleared, gives way:
/// a press that plays (Search, a shelf, a source's songs) picks nothing, and Details follows it.
fn details_item<'a>(
    focused: Option<&'a Track>,
    picked: &HashSet<String>,
    editing: bool,
    playing: Option<&'a Track>,
) -> Option<&'a Track> {
    focused
        .filter(|f| editing || picked.contains(&f.id))
        .or(playing)
}

/// Keep the earlier rows for Repeat all, and the exact selected occurrence if an ID repeats.
fn view_queue(
    mut rows: Vec<SharedTrack>,
    start: usize,
    shuffle: bool,
    reason: &str,
) -> (Vec<QueueItem>, usize) {
    if shuffle {
        let pinned = start > 0 && start < rows.len();
        if pinned {
            rows.swap(0, start);
        }
        rows[usize::from(pinned)..].shuffle(&mut rand::thread_rng());
    }
    let unreleased = catalogue_ui::unreleased_ids();
    let mut items = Vec::with_capacity(rows.len());
    let mut first = None;
    for (index, track) in rows.into_iter().enumerate() {
        if track.missing || unreleased.contains(&track.id) {
            continue;
        }
        if index == start {
            first = Some(items.len());
        }
        items.push(QueueItem {
            track,
            reason: reason.to_owned(),
        });
    }
    let start = if shuffle {
        0
    } else {
        first.unwrap_or(items.len())
    };
    (items, start)
}

#[cfg(test)]
mod queue_tests {
    use super::{SharedTrack, Track, view_queue};

    #[test]
    fn view_queue_shares_rows_and_keeps_repeated_tracks() {
        let row = |id: &str, missing| {
            SharedTrack::from(Track {
                id: id.into(),
                missing,
                ..Default::default()
            })
        };
        let rows = vec![row("a", false), row("b", true), row("a", false)];
        let (items, start) = view_queue(rows.clone(), 2, false, "playlist");
        assert_eq!((items.len(), start), (2, 1));
        assert!(std::ptr::eq(&*items[start].track, &*rows[2]));
        let (items, start) = view_queue(rows.clone(), 2, true, "playlist");
        assert_eq!((items.len(), start), (2, 0));
        assert!(std::ptr::eq(&*items[start].track, &*rows[2]));
    }
}

enum Event {
    Imported(ScanProgress),
    /// A music folder was stopped (`music_folders`): its path, and how many songs left.
    FolderRemoved(String, Result<usize, String>),
    Error(String),
    /// A whole folder went into a playlist (or a new one): the folder, and the line to show
    /// (`Ok`), or the core's sentence (`Err`). With the new playlist's id, it opens.
    FolderPlaylist(String, Result<(String, Option<String>), String>),
    Loaded(u64, Vec<SharedTrack>, usize),
    /// More of the same list: its generation, where the block starts, and the songs.
    LoadedMore(u64, usize, Vec<SharedTrack>),
    /// A concurrent insert or deletion changed the page while its remainder was loading.
    LoadChanged(u64),
    Groups(u64, Vec<library::Group>),
    History(Box<needle_core::history::HistoryStats>, Vec<Listen>, usize),
    DayListens(chrono::NaiveDate, Result<Vec<Listen>, String>),
    /// The numbers of another range (the listens stay as they are): the range it is for.
    HistoryStats(Box<needle_core::history::HistoryStats>, usize),
    /// The period before a history range (its index): listens, plays, seconds.
    HistoryBefore(usize, history::Before),
    MoreHistory(usize, Vec<Listen>),
    Look(String, Option<ambient::Look>),
    Home(Box<needle_core::browse::Home>),
    FolderCards(u64, Result<Vec<folders::FolderCard>, String>),
    Subfolders(String, Vec<needle_core::browse::Subfolder>),
    /// The year story's numbers, and the years with listening.
    YearStory(Box<needle_core::year_story::YearStory>, Vec<i32>),
    /// The year's share picture, made to copy (PNG).
    YearPicture(Vec<u8>),
    Doctor(doctor::Msg),
    Measured((usize, usize)),
    BlendChoices(String, Vec<String>),
    Speakers(Vec<needle_core::cast::Speaker>),
    /// Files opened with Needle (none: just come to the front).
    OpenFiles(Vec<std::path::PathBuf>),
    Update(Result<Option<needle_core::update::Release>, String>, bool),
    UpdateStarted(Result<(), String>),
    /// The sound outputs, listed on another thread (`list_output_devices`).
    OutputDevices(Vec<String>),
    /// The online services' state (`refresh_services`).
    /// Whether the fanart.tv key in use is the person's own, read with the services' state.
    FanartOwn(bool),
    Services(
        Box<integrations::ServiceStatus>,
        Option<integrations::ScrobbleSummary>,
    ),
    /// Covers for the sidebar's playlists (`playlist_art`).
    PlaylistArt(std::collections::HashMap<String, Vec<String>>),
    /// The playing item's lyrics: its id, the lyrics, and whose they are (`belongs_to`: the
    /// item's own id, or for a video showing its song's lyrics, the song's).
    Lyrics(String, Option<needle_core::media::Lyrics>, String),
    ArtistImage(String, Option<String>),
    ArtistImages(Vec<(String, Option<String>)>),
    /// An artist page's top songs, wide picture, and logo (white, and in dark ink).
    ArtistTop(String, Vec<Track>),
    ArtistBanner(String, Option<String>),
    ArtistLogo(String, Option<artist::Logo>),
    /// fanart.tv's pictures of one kind for an artist, as (picture, small copy) to choose from.
    ArtistChoices(
        String,
        needle_core::media::pictures::ArtistPicture,
        Vec<(String, String)>,
    ),
    /// An artist's chosen pictures changed: show them again.
    ArtistPicturesChanged(String),
    /// What played on this day in earlier years, for Home.
    OnThisDay(Vec<needle_core::numbers::OnThisDay>),
    /// The year Home shows "Your year in music" for (December, with listening).
    HomeYear(Option<i32>),
    /// What a search found (its generation, the chip it was asked for, then the finds or the
    /// problem).
    Found(
        u64,
        search_page::SearchTab,
        Result<Box<needle_core::find::Found>, String>,
    ),
    /// Search before typing: the recent searches, and the genres and decades to browse (once).
    SearchHome(
        Vec<needle_core::find::Recent>,
        Option<search_page::BrowseTiles>,
    ),
    /// A song's shape for the waveform seek bar: its id, 120 heights (0 to 1), and how much of
    /// the song it covers (0 to 1; less while a stream downloads).
    Waveform(String, Vec<f32>, f32),
    /// A like sent to a source's account came back: the song, and the plain line when it was
    /// not taken (the heart goes back).
    Liked(String, Option<String>),
    /// An account playlist's songs that waited were read now (its id), or why not.
    PlaylistRead(String, Result<(), String>),
    /// A song's lyrics translated, one line for each line: its id and the lines.
    Translated(String, Vec<String>),
    Numbers(Box<needle_core::numbers::LibraryNumbers>),
    GenreMap(Vec<needle_core::radio::GenreSpot>),
    /// What the Radio page shows, or why it could not be read.
    Radio(Result<Box<radio_page::RadioData>, String>),
    GenreArt(usize, bool, Box<needle_core::genre_art::GenreArt>),
    ArtFetched,
    MediaKey(media_keys::Key),
    /// A key everywhere (or a taskbar button) was pressed: its action.
    Hotkey(String),
    /// Windows made Needle's taskbar button again: its buttons go back on.
    #[cfg(windows)]
    TaskbarCreated,
    ImportSources(Vec<needle_core::import::Detected>),
    ImportProgress(String),
    Plugin(needle_core::plugins::HostAction),
    Tray(tray::TrayAction),
    /// Theme files changed on disk: the new reading.
    Themes(u64, Box<themes::Themes>),
    /// Songs kept on this computer for each source: how many, and bytes.
    KeptUsage(std::collections::HashMap<String, (usize, u64)>),
    PaletteFound(
        u64,
        Vec<Track>,
        Vec<needle_core::browse::AlbumSummary>,
        Vec<String>,
    ),
    StemUsage(bool, u64),
    StemRemoval(&'static str),
    StemsProgress(String, String, f32),
    StemsDone(String, std::result::Result<(), String>),
    ImportPicked(needle_core::import::SourceKind, PathBuf),
    ImportDone(std::result::Result<needle_core::import::ImportReport, String>),
    BatchProgress(scan::BatchProgress),
    BatchDone(scan::BatchReport),
    SearchFailed(u64, String),
    Matches(String, Vec<RecordingMatch>),
    LibraryChanged,
    Layout(needle_core::model::Layout),
    SavedTags,
    Notice(String),
    /// A lyric card was saved here: copy it too, and say where it went.
    LyricCard(std::path::PathBuf),
    Play(Vec<QueueItem>, Option<String>),
    PlayAt(Vec<QueueItem>, usize, Option<String>),
    Enqueue(Vec<QueueItem>, String),
    ServicesChanged,
    LastfmPending(integrations::LastfmPending),
    LastfmSignedIn(String),
    /// Catalogue sources: search, pages, covers, home, Add to library.
    Catalogue(catalogue_ui::Msg),
    /// Settings › Plugins: a plugin from a link.
    PluginLink(plugin_link_ui::LinkMsg),
}

/// Cached totals for `AppView::tracks` (total duration and distinct artist count),
/// invalidated whenever `tracks_rev` is bumped via `tracks_changed()`.
#[derive(Default)]
struct TracksSummary {
    rev: u64,
    duration: Option<f64>,
    artists: Option<usize>,
    artwork_rows: Option<(bool, Vec<usize>)>,
    playing_row: Option<(String, Option<usize>)>,
}

pub struct AppView {
    library: Library,
    /// Playlist saves, made off this thread one at a time in order (see `playlist_saves`).
    playlist_saves: playlist_saves::PlaylistSaves,
    player: Player,
    playback: PlaybackState,
    settings: Settings,
    /// Finds every artist's pictures slowly in the background (Settings › Artwork and lyrics).
    picture_sweep: needle_core::media::pictures::PictureSweep,
    /// Home's On this day shelves.
    on_this_day: Vec<needle_core::numbers::OnThisDay>,
    home_year: Option<i32>,
    /// The Search page: what it shows, its newest answer, and that answer's number.
    search_tab: search_page::SearchTab,
    found: Option<Box<needle_core::find::Found>>,
    /// The chip the answer in `found` was asked for, and the answer's number (for its fade).
    found_for: search_page::SearchTab,
    found_shown: u64,
    found_error: Option<String>,
    find_generation: u64,
    /// The search wanted now (its number), so an older one stops early.
    find_wanted: std::sync::Arc<std::sync::atomic::AtomicU64>,
    find_text:String,
    select_when_found:bool,
    /// Search before typing: what was looked for before, and the genres and decades to browse
    /// (`None` until read).
    search_recent: Vec<needle_core::find::Recent>,
    search_browse: Option<std::rc::Rc<search_page::BrowseTiles>>,
    /// Catalogue sources: what Search found in each, the open source page, home shelves.
    cat: catalogue_ui::CatState,
    /// Settings › Plugins › Add a plugin from a link.
    links: plugin_link_ui::LinkState,
    /// An arrow key moved to another song found: its row scrolls into view at the next draw.
    search_reveal: std::rc::Rc<std::cell::Cell<bool>>,
    /// Browse shows decades in place of genres (kept in the library, see
    /// `search_page::saved_browse_decades`), and when the switch last changed (for its fade).
    browse_decades: bool,
    browse_switched: (usize, Option<Instant>),
    /// The playing song's shape, for the waveform seek bar: its id and heights.
    waveform: Option<(String, Vec<f32>)>,
    /// The web sign-ins of catalogue plugins (`web_sign_in`).
    web_sign_ins: web_sign_in::WebSignIns,
    /// The seek bar's loading wave and rising bars (DESIGN part 22), and this frame's of them
    /// (the bar at the foot and the wave over it draw the same).
    shape_motion: shape_wave::ShapeMotion,
    shape_frame: std::cell::Cell<shape_wave::ShapeFrame>,
    /// Where the bar at the foot was last drawn, and the entity the wave over it notifies for
    /// its frames: a frame asked by it alone reuses the page under it (`page_under_view`).
    foot_bar: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    wave_tick: Option<Entity<WaveTick>>,
    /// Lyrics translated by a plugin, shown under each line while Translate is on.
    translate_lyrics: bool,
    translation: Option<(String, Vec<String>)>,
    /// The visualizer shows in the big player and full screen.
    visualizer: bool,
    /// Albums show as a record crate, not a grid; the record in front, and the wheel's part
    /// turn.
    albums_crate: bool,
    grid_density: usize,
    featured_home: bool,
    player_vinyl: bool,
    library_sleeves: bool,
    fixed_amber: bool,
    home_pins: Vec<String>,
    sidebar_collapsed: [bool; 3],
    home_slot: usize,
    crate_index: usize,
    crate_scroll: f32,
    /// Your library's numbers, and the mood map's songs, the spot clicked on it, and where it
    /// was drawn.
    numbers: Option<Box<needle_core::numbers::LibraryNumbers>>,
    /// The genre map's genres, the most songs first.
    genre_spots: std::rc::Rc<Vec<needle_core::radio::GenreSpot>>,
    /// The genre map's view: 0 the map (where the songs sound), 1 the cloud, 2 the bubbles.
    genre_view: usize,
    /// The cloud and bubbles by plays, not songs.
    genre_by_plays: bool,
    /// The cloud or bubbles laid out by the core, for the view and order they were asked for.
    genre_art: Option<(usize, bool, std::rc::Rc<needle_core::genre_art::GenreArt>)>,
    page: Page,
    page_arrival: Option<Instant>,
    back: Vec<Page>,
    /// Pages left by going back, for going forward again (a new page clears it).
    forward: Vec<Page>,
    tracks: Vec<SharedTrack>,
    /// Bumped whenever `tracks` changes; lets `header()` cache total duration & distinct artist
    /// count in O(1) instead of scanning all 10,000+ tracks and allocating a HashSet every frame.
    tracks_rev: u64,
    tracks_summary: std::cell::RefCell<TracksSummary>,
    playlists: Vec<Playlist>,
    history: Vec<Listen>,
    /// Runs of the same song played back to back in `history`: (first index, plays).
    history_runs: Vec<(usize, usize)>,
    /// The listening history as shown: a day's heading, then its runs.
    history_rows: Vec<history::HistoryRow>,
    /// The period before the chosen range, for the change on the number tiles (range index).
    history_before: Option<(usize, history::Before)>,
    /// Tracks behind `history`, for covers.
    history_tracks: std::collections::HashMap<String, Track>,
    history_total: usize,
    history_stats: Option<needle_core::history::HistoryStats>,
    history_range: usize,
    history_day: Option<chrono::NaiveDate>,
    history_loading: bool,
    selection: Selection,
    /// The track the details panel describes: the last one clicked.
    focused: Option<Track>,
    panel: Panel,
    /// The side panel as last drawn (`None` when hidden).
    panel_shown: Option<Panel>,
    /// Details was picked in the panel on a page that is not a song list, so it stays open
    /// there until the page changes.
    details_here: bool,
    /// The side panel's tab changed: a count, and when (the new tab fades in once).
    panel_tab: (u64, Instant),
    /// The side panel's openings so far, and when the last one was.
    panel_opened: (u64, Instant),
    /// The side panel is sliding out (the opening it closes).
    panel_closing: Option<u64>,
    /// The last song moved up in the queue, for its rows' slide.
    queue_move: Option<panel::QueueMove>,
    /// A song of Up next being dragged, and a drop the player has not answered yet.
    queue_drag: Option<panel::QueueDrag>,
    queue_drop: Option<panel::QueueDrop>,
    queue_scroll: UniformListScrollHandle,
    /// The width of Up next's rows, for the row lifted while it is dragged.
    queue_width: std::rc::Rc<std::cell::Cell<f32>>,
    menu: Option<menus::TrackMenu>,
    playlist_menu: Option<menus::PlaylistMenu>,
    group_menu: Option<menus::GroupMenu>,
    /// Folders going into a playlist now (their rows show a small sign meanwhile).
    folders_busy: std::collections::HashSet<String>,
    collections_menu: Option<(Point<Pixels>, usize, bool)>,
    /// The player's ••• menu: where, its serial, and whether the bar was narrow.
    player_menu: Option<(Point<Pixels>, usize, bool)>,
    header_menu: Option<columns::HeaderMenu>,
    /// A menu field's choices (Needle's own menu), over dialogs.
    pick_menu: Option<lists::PickMenu>,
    blend_menu: Option<radio::BlendMenu>,
    speaker_menu: Option<speakers::SpeakerMenu>,
    /// The sleep timer's or speed and pitch's pane, while open.
    tool_pane: Option<player_tools::ToolPane>,
    /// The sleep timer endings already acted on (Then sleep the PC).
    sleep_ended_seen: u64,
    update: Option<updates::UpdateState>,
    measuring: std::sync::Arc<std::sync::atomic::AtomicBool>,
    measured: Option<(usize, usize)>,
    sound_cache:
        std::cell::RefCell<std::collections::HashMap<String, Option<needle_core::radio::Features>>>,
    doctor: doctor::Doctor,
    /// Your year in music: its card and its story.
    year: year_story_card::YearState,
    timing: Option<timing::Timing>,
    timing_focus: FocusHandle,
    timing_scroll: ScrollHandle,
    /// A column resize in progress: drag serial, column, start x, start width.
    column_resize: Option<(u64, String, f32, f32)>,
    column_serial: u64,
    menu_serial: usize,
    /// The song whose heart was just filled, and a counter that replays the pop.
    heart_pop: Option<(String, usize)>,
    /// Likes on their way to a source's account: the song and what the heart shows meanwhile.
    likes_waiting: std::collections::HashMap<String, bool>,
    /// Account playlists whose waiting songs are being read now, and the last one that could
    /// not be (its id and the plain line).
    playlists_reading: std::collections::HashSet<String>,
    playlist_read_failed: Option<(String, String)>,
    settings_tab: usize,
    setting_target: Option<(preferences::Destination, ScrollAnchor)>,
    settings_scroll_request: Option<ScrollAnchor>,
    /// Settings cards opened with their arrow (by id).
    settings_open: std::collections::HashSet<&'static str>,
    palette: palette::PaletteState,
    sort: Sort,
    total: usize,
    matched_total: usize,
    /// The list load running now (its generation), so an older one stops early.
    load_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    loop_start: Option<f64>,
    search: Entity<InputState>,
    /// The names of fonts on this computer, for the title and the text font (Settings ›
    /// Appearance).
    own_font: Entity<InputState>,
    own_text_font: Entity<InputState>,
    autoplay: Entity<InputState>,
    sync_phrase: Entity<InputState>,
    tags: TagFields,
    volume: Entity<SliderState>,
    glass_slider: Entity<SliderState>,
    grain_slider: Entity<SliderState>,
    /// Settings' page scroll: back to the top when another section opens.
    settings_scroll: ScrollHandle,
    seek: Entity<SliderState>,
    focus: FocusHandle,
    list_scroll: UniformListScrollHandle,
    /// How far the header above the list was folded when last drawn, from 0 to 1.
    header_fold: std::cell::Cell<f32>,
    /// The height of the grid beside the A–Z bar, as last drawn (0 before), so the bar holds
    /// as many letters as fit on the sheet.
    letter_room: std::rc::Rc<std::cell::Cell<f32>>,
    /// The big title of the page is cut short ("…"): it then has a tooltip.
    title_cut: std::rc::Rc<std::cell::Cell<bool>>,
    /// The list pages' choice capsules: their slides and where their parts were drawn.
    capsules: lists::Capsules,
    /// What the list pages measured when last drawn.
    list_measure: lists::Measure,
    /// The sidebar's folds (Ctrl+B) so far, and the width the last one moves from, since when.
    sidebar_fold: (u64, f32, Instant),
    /// The sidebar's width as last drawn.
    sidebar_drawn: std::cell::Cell<f32>,
    /// The window's content height at the last frame, for parts that must fit it.
    window_height: f32,
    grid_scroll: UniformListScrollHandle,
    scroll_memory: std::collections::HashMap<String, Point<Pixels>>,
    pending_scroll: Option<Point<Pixels>>,
    scroll_on_load: bool,
    _subscriptions: Vec<Subscription>,
    events: crossbeam_channel::Receiver<Event>,
    sender: crossbeam_channel::Sender<Event>,
    scan: Option<ScanProgress>,
    cancel: Arc<AtomicBool>,
    /// Settings › Library: the music folder asked about (Stop reading), the one being
    /// stopped, and whether that waits for a scan to stop first (`music_folders`).
    folder_asked: Option<String>,
    folder_removing: Option<String>,
    folder_after_scan: bool,
    toast: Option<Toast>,
    query_error: Option<String>,
    explanation: Option<String>,
    generation: u64,
    loading: bool,
    /// When the load running now started: the grey placeholder rows show only once it has
    /// taken 300 ms (a quick load shows nothing in between).
    loading_since: Instant,
    /// The playlist window, while it is open.
    editor: Option<playlist_editor::PlaylistEditor>,
    /// When the seek bar was last moved by hand.
    seek_moved: Option<Instant>,
    /// When `poll` last asked for a redraw (see `poll`).
    polled_redraw: Instant,
    /// When a playing server song's shape was last asked for.
    waveform_asked: Instant,
    /// The wave seek bar's height: whether it is on its way to moving (or flat), from what
    /// height, and since when. It grows and flattens over 250 ms.
    wave_amp: std::cell::Cell<(bool, f32, Instant)>,
    /// The window's title as last set (the song playing, or "Needle").
    window_title: String,
    /// Up to four covers per playlist, for the sidebar (`playlist_art`), and what they were
    /// gathered for.
    playlist_art: std::collections::HashMap<String, Vec<String>>,
    playlist_art_key: u64,
    /// Songs the music servers found for the search, not in the library (`server_search`).
    server_songs: Vec<needle_core::model::Track>,
    /// Counts searches sent to the servers, so a late answer is dropped.
    server_search: u64,
    /// Cover copies made so far (see `thumbs`), to draw again when new ones are in.
    thumbs_seen: u64,
    /// The seek bar is held: silent, and where to jump when it is let go.
    seek_held: bool,
    /// Where a held seek bar was left, and for which song.
    seek_to: Option<(String, f64)>,
    /// The "Add songs" window of a playlist, while it is open.
    add_songs: Option<playlist_editor::AddSongs>,
    confirm_delete: bool,
    editing: bool,
    matches: Vec<RecordingMatch>,
    lookup_busy: bool,
    pending_mbid: Option<String>,
    _scrobbler: integrations::ScrobbleWorker,
    output_devices: Vec<String>,
    _watcher: Option<Box<dyn std::any::Any>>,
    last_history_id: Option<String>,
    muted_volume: Option<f32>,
    big: bool,
    big_side: now_playing::Side,
    /// The big player's own choices (Buttons, Song format) and its More pane.
    big_opts: big_card::Options,
    /// Test builds: draw every frame until then (the frame log's steady run).
    #[cfg(debug_assertions)]
    frames_until: Option<Instant>,
    /// The page under the big player, as its own view (made at the first frame).
    page_under: Option<Entity<PageUnder>>,
    /// This frame's sidebar width, side panel width, whether the side panel shows, and the
    /// page's width (for `page_under`).
    page_layout: (f32, f32, bool, f32),
    /// What the last frame showed, to notice the big player opening or closing.
    big_was: bool,
    /// The big player is growing or shrinking; both layers are drawn meanwhile.
    big_moving: bool,
    /// Immersive mode: the playing song across the whole screen.
    immersive: bool,
    /// When the pointer last moved there; the controls rest a while after.
    immersive_moved: Instant,
    /// Whether its controls show, and a count of changes so each fades once.
    immersive_shown: bool,
    /// The song whose moving cover was looked up, and the picture found (Settings ›
    /// Appearance › Moving covers).
    moving_cover: Option<(String, Option<String>)>,
    /// The big player's record (the Record look): its angle when it last stopped, and since
    /// when it turns.
    record_spin: (f32, Option<std::time::Instant>),
    /// The Record look's hand on the record, and its arm (DJ mode).
    deck_ui: record_deck::DeckUi,
    /// The speed buttons' editor is open, and the button picked in it.
    speed_edit: Option<Option<f32>>,
    /// The album page's moving cover: its first song, and the picture found.
    album_moving: Option<(String, Option<String>)>,
    /// Music server songs whose moving cover was asked for this time Needle runs.
    moving_cover_asked: std::collections::HashSet<String>,
    /// The controls' fade: their strength when it started, when, and how long it takes (ms).
    /// A change mid-way goes on from where they are.
    immersive_fade: (f32, Instant, f32),
    /// A wait for the controls to rest is running.
    immersive_waiting: bool,
    /// Immersive mode took the window to full screen, so leaving it takes it back.
    immersive_toggled: bool,
    /// The window's size before immersive mode, given back when it ends.
    immersive_restore: Option<Size<Pixels>>,
    big_serial: usize,
    /// The big player's move: how far open it was when it started (0 to 1), when, and how
    /// long it takes (ms). A second press goes on from where it is.
    big_from: (f32, Instant, f32),
    /// Where the cover that opens the big player was drawn, and the body under the title
    /// bar, so the player grows out of that cover in every layout.
    big_art: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    body_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// Big player background: the colour it is fading from, to, and a counter for the fade.
    big_tint: (Hsla, Hsla, usize),
    looks: ambient::Looks,
    fade: ambient::Fade,
    /// The whole-window cover glow, fading from one cover to the next.
    glow_fade: ambient::GlowFade,
    page_light: art_fade::ArtFade,
    player_light: art_fade::ArtFade,
    player_cover: art_fade::ArtFade,
    cover_light: art_fade::ArtFade,
    cover_style: cover_light::Style,
    /// The film-grain tile, once written (`Some(None)` if it could not be).
    grain_file: Option<Option<PathBuf>>,
    media_keys: Option<media_keys::MediaKeys>,
    /// Keys that work everywhere (Settings › Keyboard).
    hotkeys: Option<hotkeys::Hotkeys>,
    /// The action whose keys are being pressed in Settings.
    recording_keys: Option<String>,
    shortcut_conflict: Option<&'static str>,
    _key_interceptor: Subscription,
    /// Previous, Play/Pause, Next, and Favorite under the taskbar preview.
    #[cfg(windows)]
    taskbar: Option<taskbar::Taskbar>,
    /// Whether Windows allows transparency, and whether it is Windows 11 (read at start and
    /// when Appearance settings open).
    glass_system: (bool, bool),
    glass_applied: Option<(glass::Material, bool)>,
    home: Option<Box<needle_core::browse::Home>>,
    folder_load: u64,
    folder_cards: Option<Vec<folders::FolderCard>>,
    subfolders: Option<(String, Vec<needle_core::browse::Subfolder>)>,
    lyrics: Option<(String, Option<needle_core::media::Lyrics>)>,
    /// Whose the shown lyrics are (an edit saves there).
    lyrics_owner: String,
    lyric_line: Option<usize>,
    lyrics_scroll: ScrollHandle,
    /// The lyrics in the side panel, which scroll on their own.
    panel_lyrics_scroll: ScrollHandle,
    /// The mini player's lyrics scroll on their own (a scroll handle shown in two windows
    /// would mix up their sizes).
    mini_lyrics_scroll: ScrollHandle,
    mini_lyric_glide: bool,
    /// The lyrics are easing toward the sung line.
    lyric_glide: bool,
    /// Frames waited for newly opened lyrics to be laid out before gliding.
    lyric_glide_waits: u8,
    /// When the lyrics were last scrolled by hand: they then stay put for 3 seconds.
    lyrics_hand: Option<Instant>,
    /// The sung line before the last change, and when it changed (the lines' strength fades).
    lyric_fade: Option<(Option<usize>, Instant)>,
    /// Whether the big (or full screen) lyrics and the side panel's were on screen.
    lyrics_shown: (bool, bool),
    artist_images: std::collections::HashMap<String, Option<String>>,
    /// The Artists page's photos, read from the disk in the background (artist_photos.rs).
    photo_loader: artist_photos::PhotoLoader,
    /// Artists asked of `photo_loader` and not answered yet: `true` when asked as on screen.
    photo_asked: std::collections::HashMap<String, bool>,
    artist_view: artist::ArtistView,
    artist_scroll: ScrollHandle,
    /// The scroll of the pages that keep no handle of their own (Home, Search, Sound, and
    /// others), so the page's soft top edge knows when it is scrolled. Back to the top on
    /// each new page.
    page_scroll: ScrollHandle,
    /// The Radio page's songs and covers; `None` while they are first read.
    radio: Option<Result<Box<radio_page::RadioData>, String>>,
    radio_index: usize,
    /// The open playlist was seen in the library, and whether it is a server's: if it then
    /// goes, its page is left (`leave_gone_playlist`).
    playlist_seen: Option<bool>,
    /// Where each Home row is scrolled to, for its arrows.
    /// Each shelf's sideways scroll, by the shelf's name (Home's, Search's, a source's).
    shelf_handles: std::cell::RefCell<std::collections::HashMap<String, ScrollHandle>>,
    recent: Vec<Listen>,
    /// The tracks behind `recent`, for covers.
    recent_tracks: std::collections::HashMap<String, Track>,
    /// The last song that was playing, and when; see `shown_item`.
    last_item: Option<(QueueItem, Instant)>,
    mini: Option<AnyWindowHandle>,
    /// The small floating player.
    float: Option<AnyWindowHandle>,
    sound: sound::SoundControls,
    /// When playback last stopped or paused, for clearing the Discord status after a while.
    discord_idle_since: Option<i64>,
    /// The tray icon, while hide to tray is on.
    tray: Option<tray::Tray>,
    /// The window is hidden in the tray.
    hidden: bool,
    /// The welcome guide's step, while it is open.
    welcome_step: Option<usize>,
    /// The "What's new" card, while it is open.
    whats_new: Option<whats_new::Notes>,
    /// The phone remote, while it is on.
    remote: Option<needle_core::remote::Server>,
    /// Needle for AI assistants (MCP), while it is on.
    mcp: Option<needle_core::mcp::Server>,
    /// Timing sliders for the members of a speaker group, by address.
    speaker_timing: std::collections::HashMap<String, (Entity<SliderState>, Subscription)>,
    import: importer::ImportState,
    plugins: needle_core::plugins::PluginHost,
    stems: stems_ui::StemsState,
    last_listen: Option<String>,
    /// Artwork found online after a track was queued, by track id.
    art_override: std::collections::HashMap<String, String>,
    /// The playing music video's picture and look.
    video: video_ui::VideoState,
    tag_session: TagSession,
    suggestions: Vec<query::Suggestion>,
    suggestion_active: Option<usize>,
    search_focused: bool,
    short_search_hint: bool,
    groups: Vec<library::Group>,
    service_status: Option<integrations::ServiceStatus>,
    /// The fanart.tv key in use is the person's own (Settings › Artwork and lyrics).
    fanart_own: bool,
    fanart_key: Entity<InputState>,
    scrobble_summary: Option<integrations::ScrobbleSummary>,
    /// Settings › Scrobbling › Details: why listens did not reach that service.
    scrobble_problems: Option<(&'static str, integrations::ScrobbleProblems)>,
    service_busy: bool,
    lastfm_pending: Option<integrations::LastfmPending>,
    lastfm_key: Entity<InputState>,
    lastfm_secret: Entity<InputState>,
    listenbrainz_token: Entity<InputState>,
    acoustid_key: Entity<InputState>,
    discord: Option<needle_core::discord::Presence>,
    /// What Discord was last told: song, paused, and start second.
    discord_sent: Option<(String, bool, i64)>,
    /// A Discord setting changed: tell Discord again even if nothing else did (including
    /// clearing the status).
    discord_refresh: bool,
    /// When Last.fm and ListenBrainz are told what plays now (the core's rule).
    now_playing_turn: needle_core::integrations::NowPlayingTurn,
    /// When the theme files were last looked at.
    themes_checked: Instant,
    /// Counts readings of the theme files Needle made itself, so an older background look
    /// is not used over a newer one.
    themes_generation: u64,
    /// A look at the theme files is under way on another thread.
    themes_checking: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The custom theme open in Settings › Appearance.
    theme_editor: Option<themes_ui::Editor>,
    /// The theme whose Delete button was clicked once.
    theme_delete_armed: Option<String>,
    /// A plugin's question on screen (a box to type in).
    asking: Option<plugin_ask::Asking>,
    /// Part of a volume step from touchpad scrolling, kept until it makes a whole step.
    volume_scroll: f32,
    /// Songs kept on this computer for each source (counted on another thread).
    kept_usage: std::collections::HashMap<String, (usize, u64)>,
    kept_checked: Instant,
    kept_checking: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Text boxes of music sources' sign-in forms, by `plugin/field`.
    source_inputs: std::collections::HashMap<String, Entity<InputState>>,
}

pub fn run(library: Library, files: Vec<std::path::PathBuf>) -> Result<()> {
    Application::new()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            cx.text_system()
                // Needle's own fonts (assets/fonts): the title and text choices.
                .add_fonts(vec![
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/AtkinsonHyperlegible-400.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/AtkinsonHyperlegible-700.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/BricolageGrotesque-600.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/BricolageGrotesque-800.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/DMSerifDisplay-400.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Fraunces72ptSoft-Bold.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Fraunces72ptSoft-SemiBold.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/IBMPlexMono-400.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/IBMPlexMono-700.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/InstrumentSerif-400.ttf")
                            .as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Inter-400.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Inter-500.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Inter-600.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Inter-700.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Lexend-400.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Lexend-500.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Lexend-600.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Lexend-700.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Outfit-600.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Outfit-700.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Poster-800.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/Poster-900.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/SpaceGrotesk-600.ttf").as_slice(),
                    ),
                    std::borrow::Cow::Borrowed(
                        include_bytes!("../../../../assets/fonts/SpaceGrotesk-700.ttf").as_slice(),
                    ),
                ])
                .ok();
            let settings = library.settings().unwrap_or_default();
            cx.set_global(themes::load(&themes::sources(&library)));
            set_theme(&settings.theme, None, cx);
            theme::set_display_font(&settings.display_font);
            theme::set_text_font(&settings.text_font, cx);
            motion::refresh_system();
            glass::refresh_transparency();
            motion::set_reduce(settings.reduce_motion);
            timing::bind_keys(cx);
            year_story::bind_keys(cx);
            // macOS: an app menu with Quit (Cmd+Q), and Control-Command-F for full screen.
            #[cfg(target_os = "macos")]
            {
                cx.on_action(|_: &QuitNeedle, cx| cx.quit());
                cx.bind_keys([
                    KeyBinding::new("cmd-q", QuitNeedle, None),
                    KeyBinding::new("ctrl-cmd-f", ToggleImmersive, Some("Needle")),
                ]);
                cx.set_menus(vec![Menu {
                    name: "Needle".into(),
                    items: vec![MenuItem::action("Quit Needle", QuitNeedle)],
                }]);
            }
            let tracks = Some("Needle && !Input");
            cx.bind_keys([
                KeyBinding::new("space", TogglePlayback, tracks),
                KeyBinding::new("secondary-right", NextTrack, tracks),
                KeyBinding::new("secondary-left", PreviousTrack, tracks),
                KeyBinding::new("right", SeekForward, tracks),
                KeyBinding::new("left", SeekBackward, tracks),
                KeyBinding::new("secondary-up", VolumeUp, tracks),
                KeyBinding::new("secondary-down", VolumeDown, tracks),
                KeyBinding::new("up", SelectPrevious, tracks),
                KeyBinding::new("down", SelectNext, tracks),
                KeyBinding::new("shift-up", ExtendPrevious, tracks),
                KeyBinding::new("shift-down", ExtendNext, tracks),
                KeyBinding::new("secondary-a", SelectAllTracks, tracks),
                KeyBinding::new("enter", PlaySelection, tracks),
                KeyBinding::new("shift-enter", PlayNextSelection, tracks),
                KeyBinding::new("secondary-enter", EnqueueSelection, tracks),
                KeyBinding::new("secondary-e", EditTags, tracks),
                KeyBinding::new("secondary-d", ToggleFavorite, tracks),
                KeyBinding::new("alt-left", GoBack, tracks),
                KeyBinding::new("alt-right", GoForward, tracks),
                KeyBinding::new("backspace", GoBack, tracks),
                KeyBinding::new("secondary-f", FocusSearch, Some("Needle")),
                KeyBinding::new("secondary-k", OpenPalette, Some("Needle")),
                KeyBinding::new("secondary-o", ImportFolder, Some("Needle")),
                KeyBinding::new("secondary-j", ToggleQueue, Some("Needle")),
                KeyBinding::new("secondary-l", ToggleLyrics, Some("Needle")),
                KeyBinding::new("secondary-b", ToggleSidebar, Some("Needle")),
                KeyBinding::new("escape", EscapePanel, Some("Needle")),
                KeyBinding::new("tab", FocusNext, tracks),
                KeyBinding::new("secondary-p", ToggleBigPlayer, Some("Needle")),
                KeyBinding::new("secondary-m", OpenMiniPlayer, Some("Needle")),
                KeyBinding::new("f11", ToggleImmersive, Some("Needle")),
                KeyBinding::new("shift-tab", FocusPrevious, Some("Needle")),
                KeyBinding::new("secondary-1", GoTo(0), Some("Needle")),
                KeyBinding::new("secondary-2", GoTo(1), Some("Needle")),
                KeyBinding::new("secondary-3", GoTo(2), Some("Needle")),
                KeyBinding::new("secondary-4", GoTo(3), Some("Needle")),
                KeyBinding::new("secondary-5", GoTo(4), Some("Needle")),
                KeyBinding::new("secondary-6", GoTo(5), Some("Needle")),
                KeyBinding::new("secondary-7", GoTo(6), Some("Needle")),
                KeyBinding::new("secondary-,", GoTo(7), Some("Needle")),
            ]);
            let bounds = Bounds::centered(None, size(px(1380.), px(880.)), cx);
            // Debug builds, for test copies: NEEDLE_TEST_QUIET puts the window off the screens
            // and never takes the focus, so a test run stays out of the person's way.
            #[cfg(debug_assertions)]
            let quiet = std::env::var_os("NEEDLE_TEST_QUIET").is_some();
            #[cfg(not(debug_assertions))]
            let quiet = false;
            let bounds = if quiet {
                Bounds::new(point(px(-6000.), px(-6000.)), size(px(1380.), px(880.)))
            } else {
                bounds
            };
            let options = WindowOptions {
                focus: !quiet,
                // Quiet: no taskbar button either, so nobody opens the test copy by chance.
                kind: if quiet {
                    WindowKind::PopUp
                } else {
                    WindowKind::Normal
                },
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(MIN_WINDOW.0), px(MIN_WINDOW.1))),
                titlebar: Some(TitlebarOptions {
                    // macOS: the window buttons in the middle of Needle's title bar.
                    traffic_light_position: Some(point(px(16.), px(17.))),
                    ..TitleBar::title_bar_options()
                }),
                // Linux: Needle draws its own title bar, so ask the desktop not to add one.
                window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
                // Linux desktops find the name and icon through the launcher of this id.
                app_id: Some(APP_ID.into()),
                ..Default::default()
            };
            match cx.open_window(options, move |window, cx| {
                window.set_window_title(if cfg!(feature = "glass-preview") {
                    "Needle Glass Preview"
                } else {
                    "Needle"
                });
                let view = cx.new(|cx| AppView::new(library, window, cx));
                if !files.is_empty() {
                    let _ = view.read(cx).sender.send(Event::OpenFiles(files));
                }
                cx.new(|cx| Root::new(view, window, cx))
            }) {
                Ok(_) if quiet => {}
                Ok(_) => cx.activate(true),
                Err(e) => eprintln!("Unable to open Needle: {e:#}"),
            }
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
    Ok(())
}

fn watch(
    library: &Library,
    sender: &crossbeam_channel::Sender<Event>,
) -> Option<Box<dyn std::any::Any>> {
    let sender = sender.clone();
    scan::watch(library.clone(), move || {
        let _ = sender.send(Event::LibraryChanged);
    })
    .ok()
    .map(|w| Box::new(w) as Box<dyn std::any::Any>)
}

impl AppView {
    fn new(library: Library, window: &mut Window, cx: &mut Context<Self>) -> Self {
        thumbs::start(library.directory.join("artwork").join("thumbs"));
        // The songs' own lyrics, read slowly for Search › In the lyrics.
        needle_core::find::start_reading_lyrics(library.clone());
        let mut settings = library.settings().unwrap_or_default();
        let measure_sound = settings.sound_analysis;
        // Ambient used to be a look of its own; it is now a setting for any look.
        if settings.theme == "ambient" {
            settings.theme = "dark".into();
            settings.ambient = true;
        }
        let featured_home = library
            .get_json::<bool>("desktop.featured_home")
            .ok()
            .flatten()
            .unwrap_or(true);
        let fixed_amber = library
            .get_json::<bool>("desktop.fixed_amber")
            .ok()
            .flatten()
            .unwrap_or(false);
        let (player_vinyl, library_sleeves) =
            big_looks::sleeve_preferences(&library, settings.immersive_cover);
        let home_pins = library
            .get_json::<Vec<String>>("desktop.home_pins")
            .ok()
            .flatten()
            .unwrap_or_default();
        let player = Player::new(library.clone());
        player.set_queue_undo_enabled(true);
        // Music videos: what this app can do with a picture, and the clock it follows.
        video_ui::start(&player);
        // The player's state holds the saved volume, which saving settings keeps.
        let playback = player.state();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search music, artists, albums or lyrics"));
        let own_font =
            cx.new(|cx| InputState::new(window, cx).placeholder("A font's name, such as Georgia"));
        let own_text_font =
            cx.new(|cx| InputState::new(window, cx).placeholder("A font's name, such as Verdana"));
        let autoplay = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("rating >= 4 and not played(7d) shuffle limit 20")
        });
        autoplay.update(cx, |s, cx| {
            s.set_value(settings.autoplay_query.clone(), window, cx)
        });
        let sync_phrase = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Passphrase, at least 12 characters")
                .masked(true)
        });
        let field = |name: &str, window: &mut Window, cx: &mut Context<Self>| {
            let name = name.to_string();
            cx.new(|cx| InputState::new(window, cx).placeholder(name))
        };
        let secret = |name: &str, window: &mut Window, cx: &mut Context<Self>| {
            let name = name.to_string();
            cx.new(|cx| InputState::new(window, cx).placeholder(name).masked(true))
        };
        let lastfm_key = field("Last.fm API key", window, cx);
        let lastfm_secret = secret("Shared secret", window, cx);
        let listenbrainz_token = secret("ListenBrainz user token", window, cx);
        let acoustid_key = secret("AcoustID application key", window, cx);
        let tags = TagFields::new(window, cx);
        let doctor = doctor::Doctor::new(window, cx);
        let sound = sound::SoundControls::new(&settings.dsp, window, cx);
        let import = importer::ImportState::new(window, cx);
        let palette = palette::PaletteState::new(window, cx);
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.01)
                .default_value(widgets::volume_place(settings.volume))
        });
        let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.));
        let grain_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.01)
                .default_value(settings.grain)
        });
        let glass_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.01)
                .default_value(settings.glass_amount)
        });
        let focus = cx.focus_handle();
        window.focus(&focus);
        let (sender, events) = crossbeam_channel::unbounded();
        // The Artists page's photos (artist_photos.rs).
        let photo_loader = {
            let (fast, slow) = (library.clone(), library.clone());
            let sender = sender.clone();
            artist_photos::PhotoLoader::start(
                move |name| artist_photos::tile_photo(&fast, name),
                artist_photos::folder_reader(slow),
                move |answers| {
                    let _ = sender.send(Event::ArtistImages(answers));
                },
            )
        };
        let media_keys = media_keys::MediaKeys::new(window, sender.clone(), &library.directory);
        let hotkeys = {
            let sender = sender.clone();
            let keys = hotkeys::Hotkeys::start(move |action| {
                let _ = sender.send(Event::Hotkey(action));
            });
            keys.set(&settings.global_shortcuts);
            keys
        };
        #[cfg(windows)]
        let taskbar = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(win32)) => {
                    Some(taskbar::Taskbar::new(win32.hwnd.get(), sender.clone()))
                }
                _ => None,
            }
        };
        // While Settings waits for keys, they go to it, not to Needle's own shortcuts.
        let key_interceptor = {
            let view = cx.weak_entity();
            cx.intercept_keystrokes(move |event, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    if this.recording_keys.is_some() {
                        if this.page != Page::Settings || this.settings_tab != 9 || this.palette.open || this.big || this.immersive {
                            this.recording_keys = None;
                            return;
                        }
                        this.record_hotkey(&event.keystroke, cx);
                        cx.stop_propagation();
                    }
                });
            })
        };
        let plugins = {
            let sender = sender.clone();
            needle_core::plugins::PluginHost::start(
                library.clone(),
                player.effects().clone(),
                move |action| {
                    let _ = sender.send(Event::Plugin(action));
                },
            )
        };
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
                InputEvent::Change => {
                    let typing = !this.search.read(cx).value().is_empty();
                    if typing
                        && !matches!(
                            this.page,
                            Page::Songs
                                | Page::Favorites
                                | Page::Collection(_)
                                | Page::Recent
                                | Page::Playlist(_)
                                | Page::Album { .. }
                                | Page::Folder(_)
                                | Page::Albums
                                | Page::Artists
                                | Page::Search
                        )
                    {
                        this.back.push(this.page.clone());
                        this.forward.clear();
                        this.page = Page::Search;
                        this.search_tab = Default::default();
                        // The library may have changed since Search was last open.
                        this.load_search_home(true);
                    }
                    if this.page == Page::Search {
                        this.run_find(cx);
                    }
                    this.refresh(cx);
                    this.update_suggestions(cx);
                    this.search_servers(cx);
                }
                InputEvent::Focus => {
                    this.search_focused = true;
                    this.update_suggestions(cx);
                }
                InputEvent::Blur => {
                    this.search_focused = false;
                    this.suggestions.clear();
                }
                InputEvent::PressEnter { .. } => {
                    this.suggestions.clear();
                    let text = this.search_text(cx);
                    if this.page == Page::Search && !text.is_empty() {
                        this.remember_search("words", &text);
                    }
                    window.focus(&this.focus);
                    if this.page==Page::Search && this.found_shown!=this.find_generation {
                        this.select_when_found=true;
                    } else if this.selection.cursor.is_none() && !this.tracks.is_empty() {
                        this.select_single(0, cx);
                    }
                }
            }),
            cx.subscribe(&volume, |this, _, event, _| {
                let SliderEvent::Change(value) = event;
                this.player
                    .send(Command::Volume(widgets::volume_gain(value.start())));
            }),
            cx.subscribe(&grain_slider, |this, _, event, cx| {
                let SliderEvent::Change(value) = event;
                this.settings.grain = value.start();
                this.persist_settings();
                cx.notify();
            }),
            cx.subscribe(&glass_slider, |this, _, event, cx| {
                let SliderEvent::Change(value) = event;
                this.settings.glass_amount = value.start();
                this.persist_settings();
                cx.notify();
            }),
            cx.subscribe(&seek, |this, _, event, _| {
                let SliderEvent::Change(value) = event;
                this.seek_moved = Some(Instant::now());
                if let Some(item) = &this.playback.current {
                    let to = value.start() as f64 / 1000.0 * item.track.duration;
                    // Held: the jump waits for the bar to be let go (see seek_bar).
                    if this.seek_held {
                        this.seek_to = Some((item.track.id.clone(), to));
                    } else {
                        this.player.send(Command::Seek(to));
                    }
                }
            }),
        ];
        let library_for_scrobbles = library.clone();
        let watcher = watch(&library, &sender);
        let mut view = Self {
            total: library.count().unwrap_or(0),
            playlists: library.playlists().unwrap_or_default(),
            history: vec![],
            history_runs: vec![],
            history_rows: vec![],
            history_before: None,
            history_tracks: Default::default(),
            history_total: 0,
            history_stats: None,
            history_range: 1,
            history_day: None,
            history_loading: false,
            picture_sweep: {
                // Whether the network is metered, asked of the system now and then; each change
                // of network is told to the core at once (DESIGN part 18).
                needle_core::network::watch();
                #[cfg(windows)]
                video_engine::watch_network();
                needle_core::media::pictures::PictureSweep::start(library.clone())
            },
            on_this_day: vec![],
            home_year: None,
            search_tab: Default::default(),
            found: None,
            found_for: Default::default(),
            found_shown: 0,
            found_error: None,
            find_generation: 0,
            find_wanted: Default::default(),
            find_text:String::new(),
            select_when_found:false,
            search_recent: vec![],
            search_browse: None,
            cat: Default::default(),
            links: Default::default(),
            search_reveal: Default::default(),
            browse_decades: search_page::saved_browse_decades(&library),
            browse_switched: (0, None),
            waveform: None,
            web_sign_ins: Default::default(),
            shape_motion: Default::default(),
            shape_frame: Default::default(),
            foot_bar: Default::default(),
            wave_tick: None,
            translate_lyrics: false,
            translation: None,
            visualizer: false,
            albums_crate: false,
            grid_density: library
                .get_json::<usize>("desktop.grid_density")
                .ok()
                .flatten()
                .filter(|i| *i < 3)
                .unwrap_or(1),
            featured_home,
            player_vinyl,
            library_sleeves,
            fixed_amber,
            home_pins,
            sidebar_collapsed: library
                .get_json(chrome::SIDEBAR_GROUPS)
                .ok()
                .flatten()
                .unwrap_or_default(),
            cover_style: library
                .get_json(cover_light::KEY)
                .ok()
                .flatten()
                .unwrap_or_default(),
            home_slot: 0,
            crate_index: 0,
            crate_scroll: 0.,
            numbers: None,
            genre_spots: Default::default(),
            genre_view: 0,
            genre_by_plays: false,
            genre_art: None,
            playlist_saves: playlist_saves::PlaylistSaves::new(library.clone()),
            library,
            player,
            playback,
            settings,
            page: Page::Home,
            page_arrival: None,
            back: vec![],
            forward: vec![],
            tracks: vec![],
            tracks_rev: 0,
            tracks_summary: std::cell::RefCell::default(),
            selection: Selection::default(),
            focused: None,
            panel: Panel::Details,
            panel_shown: None,
            details_here: false,
            panel_tab: (0, Instant::now()),
            panel_opened: (0, Instant::now()),
            panel_closing: None,
            queue_move: None,
            queue_drag: None,
            queue_drop: None,
            queue_scroll: UniformListScrollHandle::new(),
            queue_width: std::rc::Rc::new(std::cell::Cell::new(260.)),
            menu: None,
            playlist_menu: None,
            folders_busy: Default::default(),
            group_menu: None,
            collections_menu: None,
            player_menu: None,
            header_menu: None,
            pick_menu: None,
            blend_menu: None,
            speaker_menu: None,
            tool_pane: None,
            sleep_ended_seen: 0,
            update: None,
            measuring: radio::switch(measure_sound),
            measured: None,
            sound_cache: Default::default(),
            doctor,
            year: Default::default(),
            timing: None,
            timing_focus: cx.focus_handle(),
            timing_scroll: ScrollHandle::new(),
            column_resize: None,
            column_serial: 0,
            menu_serial: 0,
            heart_pop: None,
            likes_waiting: Default::default(),
            playlists_reading: Default::default(),
            playlist_read_failed: None,
            settings_tab: 0,
            setting_target: None,
            settings_scroll_request: None,
            settings_open: Default::default(),
            speaker_timing: Default::default(),
            remote: None,
            mcp: None,
            welcome_step: None,
            whats_new: None,
            tray: None,
            hidden: false,
            discord_idle_since: None,
            palette,
            sort: Sort::Default,
            matched_total: 0,
            load_generation: Default::default(),
            loop_start: None,
            search,
            own_font,
            own_text_font,
            autoplay,
            sync_phrase,
            tags,
            volume,
            glass_slider,
            grain_slider,
            settings_scroll: ScrollHandle::new(),
            seek,
            focus,
            list_scroll: UniformListScrollHandle::new(),
            header_fold: std::cell::Cell::new(0.),
            letter_room: Default::default(),
            title_cut: Default::default(),
            capsules: Default::default(),
            list_measure: Default::default(),
            sidebar_fold: (0, 0., Instant::now()),
            sidebar_drawn: std::cell::Cell::new(0.),
            window_height: 800.,
            grid_scroll: UniformListScrollHandle::new(),
            scroll_memory: Default::default(),
            pending_scroll: None,
            scroll_on_load: false,
            _subscriptions: subscriptions,
            events,
            sender,
            scan: None,
            cancel: Arc::new(AtomicBool::new(false)),
            folder_asked: None,
            folder_removing: None,
            folder_after_scan: false,
            toast: None,
            query_error: None,
            explanation: None,
            generation: 0,
            loading: true,
            loading_since: Instant::now(),
            editor: None,
            add_songs: None,
            seek_moved: None,
            polled_redraw: Instant::now(),
            waveform_asked: Instant::now(),
            wave_amp: std::cell::Cell::new((false, 0., Instant::now())),
            window_title: "Needle".into(),
            thumbs_seen: 0,
            server_songs: vec![],
            playlist_art: Default::default(),
            playlist_art_key: 0,
            server_search: 0,
            seek_held: false,
            seek_to: None,
            confirm_delete: false,
            editing: false,
            matches: vec![],
            lookup_busy: false,
            pending_mbid: None,
            _scrobbler: integrations::ScrobbleWorker::start(library_for_scrobbles),
            output_devices: vec![],
            _watcher: watcher,
            last_history_id: None,
            muted_volume: None,
            big: false,
            big_side: now_playing::Side::Lyrics,
            big_opts: Default::default(),
            #[cfg(debug_assertions)]
            frames_until: None,
            page_under: None,
            page_layout: (0., 0., false, 0.),
            big_was: false,
            big_moving: false,
            immersive: false,
            immersive_moved: Instant::now(),
            immersive_shown: true,
            moving_cover: None,
            record_spin: (30., None),
            deck_ui: Default::default(),
            speed_edit: None,
            album_moving: None,
            moving_cover_asked: Default::default(),
            immersive_fade: (1., Instant::now(), 0.),
            immersive_waiting: false,
            immersive_restore: None,
            immersive_toggled: false,
            big_serial: 0,
            big_from: (0., Instant::now(), 0.),
            big_art: Default::default(),
            body_bounds: Default::default(),
            big_tint: (gpui::transparent_black(), gpui::transparent_black(), 0),
            looks: Default::default(),
            fade: ambient::Fade::new(pal(cx)),
            glow_fade: ambient::GlowFade::default(),
            page_light: art_fade::ArtFade::default(),
            player_light: art_fade::ArtFade::default(),
            player_cover: art_fade::ArtFade::default(),
            cover_light: art_fade::ArtFade::default(),
            grain_file: None,
            media_keys,
            hotkeys: Some(hotkeys),
            recording_keys: None,
            shortcut_conflict: None,
            _key_interceptor: key_interceptor,
            #[cfg(windows)]
            taskbar,
            glass_system: (glass::system_allows_transparency(), glass::windows_11()),
            glass_applied: None,
            home: None,
            folder_load: 0,
            folder_cards: None,
            subfolders: None,
            lyrics: None,
            lyrics_owner: String::new(),
            lyric_line: None,
            lyrics_scroll: ScrollHandle::new(),
            panel_lyrics_scroll: ScrollHandle::new(),
            mini_lyrics_scroll: ScrollHandle::new(),
            mini_lyric_glide: false,
            lyric_glide: false,
            lyric_glide_waits: 0,
            lyrics_hand: None,
            lyric_fade: None,
            lyrics_shown: (false, false),
            artist_images: Default::default(),
            photo_loader,
            photo_asked: Default::default(),
            artist_view: Default::default(),
            artist_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            radio: None,
            radio_index: 0,
            playlist_seen: None,
            // One for each of Home's rows (it has five at most).
            shelf_handles: Default::default(),
            recent: vec![],
            recent_tracks: Default::default(),
            last_item: None,
            mini: None,
            float: None,
            sound,
            import,
            plugins,
            stems: stems_ui::StemsState::new(cx),
            last_listen: None,
            art_override: Default::default(),
            video: Default::default(),
            tag_session: TagSession::default(),
            suggestions: vec![],
            suggestion_active: None,
            search_focused: false,
            short_search_hint:false,
            groups: vec![],
            service_status: None,
            fanart_own: false,
            fanart_key: secret("fanart.tv key", window, cx),
            scrobble_summary: None,
            scrobble_problems: None,
            service_busy: false,
            lastfm_pending: None,
            lastfm_key,
            lastfm_secret,
            listenbrainz_token,
            acoustid_key,
            discord: None,
            discord_sent: None,
            discord_refresh: false,
            now_playing_turn: Default::default(),
            themes_checked: Instant::now(),
            themes_checking: Default::default(),
            themes_generation: 0,
            theme_editor: None,
            theme_delete_armed: None,
            source_inputs: std::collections::HashMap::new(),
            kept_usage: std::collections::HashMap::new(),
            volume_scroll: 0.,
            asking: None,
            kept_checked: Instant::now(),
            kept_checking: Default::default(),
        };
        catalogue_ui::start_covers(&view.library.directory, view.sender.clone());
        apple_music::start(&view.library);
        cx.on_app_quit(|_, _| {
            apple_music::shutdown();
            async {}
        })
        .detach();
        view.refresh(cx);
        view.start_theme_extras(window, cx);
        view.load_home();
        view.refresh_recent();
        view.start_measuring();
        view.check_for_update(false);
        view.apply_remote();
        view.apply_mcp();
        view.apply_tray();
        view.maybe_whats_new();
        view.maybe_welcome();
        {
            // Crash reports from earlier runs: send them (unless turned off), in the background.
            let (data, send) = (view.library.directory.clone(), view.settings.crash_reports);
            std::thread::spawn(move || needle_core::logfile::send_pending(&data, send));
        }
        {
            let sender = view.sender.clone();
            if let Err(e) = needle_core::instance::listen(&view.library.directory, move |files| {
                let _ = sender.send(Event::OpenFiles(files));
            }) {
                needle_core::logfile::warn(format!(
                    "Other launches cannot reach this Needle: {e:#}"
                ));
            }
        }
        cx.on_release(|_, cx| cx.quit()).detach();
        // The system's animation setting may change while Needle runs: read it again each
        // time the window comes to the front.
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                motion::refresh_system();
                glass::refresh_transparency();
                cx.notify();
            }
        })
        .detach();
        {
            // With hide to tray on, closing hides the window instead; the music plays on.
            let weak = cx.entity().downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |this, _| {
                    if this.tray.is_some() {
                        this.hide_to_tray(window);
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
            });
        }
        cx.spawn_in(window, async move |view, cx| {
            // Poll often while playing so the seek bar glides; rarely while paused.
            let mut every = 120;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(every))
                    .await;
                match view.update_in(cx, |view, window, cx| {
                    view.poll(window, cx);
                    // Quick while playing (the seek bar glides) and while playlist saves wait.
                    view.playback.playing && motion::enabled(cx) || view.playlist_saves.pending()
                }) {
                    Ok(fast) => every = if fast { 40 } else { 150 },
                    Err(_) => break,
                }
            }
        })
        .detach();
        view.list_output_devices();
        view.maybe_bench(window, cx);
        #[cfg(debug_assertions)]
        view.maybe_e2e(window, cx);
        view
    }

    /// Lists the sound outputs on another thread: asking the system can take a while (50 ms
    /// and more on Linux, where every sound layer is tried), which would stall the window.
    fn list_output_devices(&self) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(Event::OutputDevices(audio::devices().unwrap_or_default()));
        });
    }

    fn tracks_changed(&mut self) {
        self.tracks_rev = self.tracks_rev.wrapping_add(1);
    }

    fn current_summary(&self) -> std::cell::RefMut<'_, TracksSummary> {
        let mut summary = self.tracks_summary.borrow_mut();
        if summary.rev != self.tracks_rev {
            *summary = TracksSummary {
                rev: self.tracks_rev,
                ..Default::default()
            };
        }
        summary
    }

    pub(super) fn tracks_duration(&self) -> f64 {
        let mut summary = self.current_summary();
        *summary
            .duration
            .get_or_insert_with(|| self.tracks.iter().map(|t| t.duration).sum())
    }

    pub(super) fn tracks_artist_count(&self) -> usize {
        let mut summary = self.current_summary();
        *summary.artists.get_or_insert_with(|| {
            let artists: std::collections::HashSet<String> = self
                .tracks
                .iter()
                .map(|t| t.display_artist().trim().to_lowercase())
                .collect();
            artists.len()
        })
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.show_toast(text.into(), false);
    }
    /// Show a message. One already showing takes the new text where it is, without coming in
    /// again (quick actions in a row no longer make it blink).
    fn show_toast(&mut self, text: String, error: bool) {
        let now = Instant::now();
        match &mut self.toast {
            Some(toast) if toast.leaving.is_none() => {
                toast.text = text;
                toast.error = error;
                toast.shown = now;
                toast.hovered = toast.hovered.map(|_| now);
            }
            _ => {
                self.toast = Some(Toast {
                    text,
                    error,
                    shown: now,
                    entered: now,
                    hovered: None,
                    leaving: None,
                })
            }
        }
    }
    /// Let the message go: it fades out (a short fade with Reduce motion).
    fn dismiss_toast(&mut self, _cx: &App) {
        if let Some(toast) = &mut self.toast {
            toast.leaving.get_or_insert_with(Instant::now);
        }
    }
    fn fail(&mut self, text: impl Into<String>) {
        self.show_toast(without_repeats(&text.into()), true);
    }

    /// Reads the online services' state on another thread: it asks the keyring, which on
    /// Linux goes over D-Bus and can take a while, most of all with no keyring running.
    fn refresh_services(&mut self) {
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let status = integrations::secret_status();
            let summary = integrations::scrobble_summary(&library).ok();
            let _ = sender.send(Event::Services(Box::new(status), summary));
            let _ = sender.send(Event::FanartOwn(integrations::fanart_key_is_own()));
        });
    }

    /// Show `panel` in the side panel, or hide the side panel if it already shows it.
    fn toggle_panel(&mut self, panel: Panel) {
        // In the big player (and full screen): its own pane, Lyrics or Up next.
        if (self.big || self.immersive) && matches!(panel, Panel::Lyrics | Panel::Queue) {
            let side = if panel == Panel::Lyrics {
                now_playing::Side::Lyrics
            } else {
                now_playing::Side::Queue
            };
            self.big_side = if self.big_side == side {
                now_playing::Side::None
            } else {
                side
            };
            return;
        }
        if self.settings.show_inspector && self.panel == panel {
            self.settings.show_inspector = false;
        } else {
            self.settings.show_inspector = true;
            self.panel = panel;
            // Bring the sung line into view as the lyrics appear.
            self.lyric_glide = panel == Panel::Lyrics && self.lyric_line.is_some();
        }
        self.persist_settings();
    }
    fn toggle_sidebar(&mut self) {
        self.settings.layout.sidebar_hidden = !self.settings.layout.sidebar_hidden;
        // From Ctrl+B the new width shows at once; from a click it moves there.
        let now = Instant::now();
        let since = if motion::by_key() {
            // Long enough ago that the sidebar does not move.
            now.checked_sub(Duration::from_secs(1)).unwrap_or(now)
        } else {
            now
        };
        self.sidebar_fold = (self.sidebar_fold.0 + 1, self.sidebar_drawn.get(), since);
        self.persist_settings();
    }
    fn persist_settings(&mut self) {
        self.settings.volume = self.playback.volume;
        if let Err(e) = self.library.save_settings(&self.settings) {
            self.fail(e.to_string());
        }
    }
    fn configure(&mut self) {
        self.settings.volume = self.playback.volume;
        self.player
            .send(Command::Configure(Box::new(self.settings.clone())));
        self.persist_settings();
    }

    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bench::Slow::new("poll");
        self.check_stem_storage();
        #[cfg(debug_assertions)]
        let _part = e2e::Part::new("poll (between frames)");
        // A redraw costs the whole window, so poll asks for one only when something shown
        // changed (and once a second, for anything that follows the clock).
        let shown_before = shown_playback(&self.playback);
        let (line_before, toast_before) = (self.lyric_line, self.toast.is_some());
        let mut events = false;
        let playback = self.player.state();
        if playback.error != self.playback.error
            && let Some(error) = &playback.error
            // Waiting for the network is one quiet line in the player, not an error.
            && !playback.waiting_for_network
            && error.as_str() != video_ui::NO_NETWORK
        {
            // A source's error is its own sentence alone (`error_kind`), shown as it comes.
            self.fail(error.clone());
        }
        if playback.output_notice != self.playback.output_notice
            && let Some(notice) = &playback.output_notice
        {
            self.notify(notice.clone());
        }
        let changed = playback.playing != self.playback.playing
            || playback.current.as_ref().map(|i| &i.track.id)
                != self.playback.current.as_ref().map(|i| &i.track.id);
        self.playback = playback;
        self.poll_web_sign_in(cx);
        #[cfg(debug_assertions)]
        if bench::fake_sound_loading(self) {
            events = true;
        }
        self.shape_motion.set_loading(self.playback.sound_loading);
        // While the sound downloads, its shape is asked for twice a second (cheap: the core
        // measures again only when more has come), so the new bars rise as they come.
        if self.playback.sound_loading
            && self.waveform_asked.elapsed() >= Duration::from_millis(500)
            && let Some(item) = self.playback.current.clone()
        {
            self.waveform_asked = Instant::now();
            self.load_waveform(&item.track);
        }
        self.settle_queue_drag(cx);
        self.watch_sleep_timer();
        #[cfg(windows)]
        self.update_taskbar();
        {
            #[cfg(debug_assertions)]
            let _part = e2e::Part::new("follow video (poll)");
            self.follow_video();
        }
        if let Some(item) = self.playback.current.as_mut()
            && item.track.artwork.is_none()
            && let Some(path) = self.art_override.get(&item.track.id)
        {
            item.track.artwork = Some(path.clone());
        }
        let id = self.playback.current.as_ref().map(|i| i.track.id.clone());
        if changed || id != self.last_history_id {
            if id != self.last_history_id
                && let Some(item) = self.playback.current.clone()
            {
                self.track_started(&item.track);
            }
            if changed && self.last_history_id == id {
                self.plugins.send(if self.playback.playing {
                    needle_core::plugins::PluginEvent::Resumed
                } else {
                    needle_core::plugins::PluginEvent::Paused
                });
            }
            self.last_history_id = id;
            self.refresh_recent();
            if let Some(latest) = self.recent.first()
                && self.last_listen.as_ref() != Some(&latest.id)
            {
                if self.last_listen.is_some() {
                    self.plugins
                        .send(needle_core::plugins::PluginEvent::Listen(latest.clone()));
                }
                self.last_listen = Some(latest.id.clone());
            }
            if self.page == Page::History {
                self.load_history();
            }
        }
        self.update_discord();
        self.update_now_playing();
        self.check_themes(cx);
        self.ensure_source_inputs(window, cx);
        self.ensure_link_input(window, cx);
        self.refresh_kept_usage();
        self.update_media_keys();
        self.follow_output();
        self.follow_lyrics();
        // With nothing playing the seek bar rests at the start.
        let value = match &self.playback.current {
            Some(item) if item.track.duration > 0.0 => {
                (self.playback.position / item.track.duration * 1000.0) as f32
            }
            _ => 0.,
        };
        // While the bar is held (and a moment after, while the jump lands), it stays where the
        // pointer put it instead of being pulled back to the old position.
        // The bar moves in steps of a thousandth, well under a pixel on most windows; a
        // smaller change is not visible and would only cost a redraw.
        if !self.seek_held
            && self
                .seek_moved
                .is_none_or(|at| at.elapsed() > Duration::from_millis(600))
            && (self.seek.read(cx).value().start() - value).abs() >= 1.
        {
            self.seek
                .update(cx, |state, cx| state.set_value(value, window, cx));
        }
        if let Some(toast) = &self.toast {
            let life = if toast.error { 14 } else { 6 };
            match toast.leaving {
                Some(at) if at.elapsed() > Duration::from_millis(TOAST_OUT_MS + 20) => {
                    self.toast = None;
                    events = true;
                }
                Some(_) => {}
                None if toast.hovered.is_none()
                    && toast.shown.elapsed() > Duration::from_secs(life) =>
                {
                    self.dismiss_toast(cx);
                    events = true;
                }
                None => {}
            }
        }
        while let Ok(event) = self.events.try_recv() {
            events = true;
            match event {
                Event::Imported(progress) => {
                    if progress.done {
                        let unreadable = if progress.errors.is_empty() {
                            String::new()
                        } else {
                            format!(" · {} files could not be read", progress.errors.len())
                        };
                        let unreadable = if progress.forgotten > 0 {
                            format!(
                                "{unreadable} · {} gone from your folders, forgotten",
                                progress.forgotten
                            )
                        } else {
                            unreadable
                        };
                        if progress.scanned > 0 || !unreadable.is_empty() {
                            self.notify(format!(
                                "{} tracks added or updated · {} already in your library{unreadable}",
                                progress.imported, progress.unchanged
                            ));
                        }
                        self.scan = None;
                        self.total = self.library.count().unwrap_or(0);
                        self.refresh(cx);
                        self._watcher = watch(&self.library, &self.sender);
                        self.scan_ended();
                    } else {
                        self.scan = Some(progress);
                    }
                }
                Event::FolderRemoved(root, result) => self.folder_removed(root, result, cx),
                Event::Error(error) => {
                    self.fail(error);
                    if self.scan.take().is_some() {
                        self.scan_ended();
                    }
                    self.lookup_busy = false;
                    self.loading = false;
                }
                Event::LoadChanged(generation) => {
                    if generation == self.generation {
                        self.refresh(cx);
                    }
                }
                Event::Loaded(generation, tracks, total) => {
                    if generation == self.generation {
                        self.tracks = tracks;
                        self.tracks_changed();
                        // The covers of what shows first come before the others that wait.
                        if matches!(self.page, Page::Playlist(_)) {
                            let ids: Vec<String> =
                                self.tracks.iter().take(60).map(|t| t.id.clone()).collect();
                            needle_core::cover_line::want(&ids);
                        }
                        self.matched_total = total;
                        self.loading = false;
                        // A selection further down waits for the rest of the list.
                        if self.tracks.len() >= total {
                            self.reconcile_selection();
                        }
                        if std::mem::take(&mut self.scroll_on_load) {
                            self.restore_scroll();
                        }
                        // Part 10: a source's album only partly in the library is whole.
                        self.complete_album();
                    }
                }
                Event::LoadedMore(generation, from, tracks) => {
                    if generation == self.generation && from == self.tracks.len() {
                        self.tracks.extend(tracks);
                        self.tracks_changed();
                        if self.tracks.len() >= self.matched_total {
                            self.reconcile_selection();
                        }
                    }
                }
                // Only the range it was asked for (a quicker press may have chosen another).
                Event::HistoryStats(stats, range) if range == self.history_range => {
                    self.history_stats = Some(*stats);
                }
                Event::HistoryStats(..) => {}
                Event::HistoryBefore(range, before) => self.history_before = Some((range, before)),
                Event::DayListens(day, result) => {
                    if self.history_day == Some(day) {
                        self.history_loading = false;
                        match result {
                            Ok(listens) => {
                                self.history_total = listens.len();
                                self.history = listens;
                                self.history_changed();
                            }
                            Err(error) => {
                                self.fail(error);
                                self.load_history();
                            }
                        }
                    }
                }
                Event::History(stats, listens, total) => {
                    if self.history_day.is_some() {
                        continue;
                    }
                    self.history_stats = Some(*stats);
                    self.history = listens;
                    self.history_total = total;
                    self.history_loading = false;
                    self.history_changed();
                }
                Event::BatchProgress(progress) => {
                    self.tag_session.progress = Some(progress);
                }
                Event::BatchDone(report) => {
                    self.tag_session.progress = None;
                    self.editing = false;
                    let saved = report.saved.len();
                    if report.failed.is_empty() {
                        self.notify(format!(
                            "Saved tags to {saved} files{}. Originals are backed up in your library folder.",
                            if report.cancelled { " before you stopped" } else { "" }
                        ));
                    } else {
                        let first = &report.failed[0];
                        self.fail(format!(
                            "Saved {saved} files. {} could not be changed, for example {}: {}",
                            report.failed.len(),
                            first.path.trim_start_matches("\\\\?\\"),
                            first.error
                        ));
                    }
                    self.refresh(cx);
                }
                Event::Look(path, look) => self.set_look(path, look),
                Event::Radio(data) => self.radio_read(data),
                Event::Home(home) => self.home = Some(home),
                Event::OnThisDay(days) => self.on_this_day = days,
                Event::HomeYear(year) => {
                    self.home_year = year;
                    if year.is_some() {
                        self.load_year_card();
                    }
                }
                Event::Found(generation, tab, found) => self.found(generation, tab, found,cx),
                Event::SearchHome(recent, browse) => self.search_home(recent, browse),
                Event::FolderPlaylist(folder, result) => {
                    self.folders_busy.remove(&folder);
                    self.playlists = self.library.playlists().unwrap_or_default();
                    match result {
                        Ok((line, made)) => {
                            self.notify(line);
                            if let Some(id) = made {
                                self.navigate(Page::Playlist(id), window, cx);
                            }
                        }
                        Err(line) => self.fail(line),
                    }
                }
                Event::PlaylistRead(id, result) => {
                    self.playlists_reading.remove(&id);
                    self.playlists = self.library.playlists().unwrap_or_default();
                    match result {
                        Ok(()) => {
                            if self
                                .playlist_read_failed
                                .as_ref()
                                .is_some_and(|(f, _)| *f == id)
                            {
                                self.playlist_read_failed = None;
                            }
                            if self.page == Page::Playlist(id) {
                                self.refresh(cx);
                            }
                        }
                        Err(line) => self.playlist_read_failed = Some((id, line)),
                    }
                }
                Event::Liked(id, refused) => {
                    self.likes_waiting.remove(&id);
                    if let Some(line) = refused {
                        self.fail(line);
                    }
                }
                Event::Waveform(id, heights, until) => {
                    self.shape_motion.shape(&id, until);
                    self.waveform = Some((id, heights));
                }
                Event::Translated(id, lines) => self.translation = Some((id, lines)),
                Event::Numbers(numbers) => self.numbers = Some(numbers),
                Event::GenreMap(spots) => self.genre_spots = std::rc::Rc::new(spots),
                // Only for the view and order showing now: a late answer for another (switched
                // away from while it was laid out) would leave this one waiting for good.
                Event::GenreArt(view, plays, art) => {
                    if (view, plays) == (self.genre_view, self.genre_by_plays) {
                        self.genre_art = Some((view, plays, std::rc::Rc::new(*art)));
                    }
                }
                Event::FolderCards(ticket, result) => {
                    if self.folder_load == ticket {
                        match result {
                            Ok(cards) => self.folder_cards = Some(cards),
                            Err(error) => {
                                self.folder_cards.get_or_insert_with(Vec::new);
                                self.fail(error);
                            }
                        }
                    }
                }
                Event::Subfolders(path, list) => self.subfolders = Some((path, list)),
                Event::YearStory(story, years) => self.year_story_loaded(*story, years, window, cx),
                Event::YearPicture(png) => self.year_picture_made(png, cx),
                Event::Doctor(msg) => self.doctor_message(msg),
                Event::Measured(counts) => {
                    self.measured = Some(counts);
                    self.sound_cache.borrow_mut().clear();
                }
                Event::BlendChoices(artist, choices) => self.blend_choices(artist, choices),
                Event::Speakers(found) => self.speakers_found(found),
                Event::OpenFiles(files) => {
                    // Opening Needle again (or a file with it) brings it back from the tray.
                    if self.hidden {
                        self.show_from_tray(window);
                    }
                    window.activate_window();
                    if !files.is_empty() {
                        self.open_files(files);
                    }
                }
                Event::Update(result, asked) => self.update_checked(result, asked),
                Event::UpdateStarted(result) => self.update_started(result, cx),
                Event::OutputDevices(devices) => self.output_devices = devices,
                Event::FanartOwn(own) => self.fanart_own = own,
                Event::Services(status, summary) => {
                    self.service_status = Some(*status);
                    self.scrobble_summary = summary;
                }
                Event::PlaylistArt(art) => {
                    self.playlist_art = art;
                    if self.featured_home && self.settings.music_colors {
                        for id in self.home_pins.clone().into_iter().take(5) {
                            if let Some(cover) =
                                self.playlist_art.get(&id).and_then(|v| v.first()).cloned()
                            {
                                self.look(&cover);
                            }
                        }
                    }
                }
                Event::ImportSources(files) => {
                    self.import.detecting = false;
                    self.import.detected = files;
                }
                Event::ImportProgress(message) => self.import.busy = Some(message),
                Event::Plugin(action) => self.plugin_action(action, window, cx),
                Event::Tray(action) => self.tray_action(action, window, cx),
                Event::PaletteFound(generation, songs, albums, artists) => {
                    self.palette_found(generation, songs, albums, artists)
                }
                Event::StemUsage(model, used) => self.received_stem_usage(model, used),
                Event::StemRemoval(message) => {
                    self.refresh_stem_storage();
                    self.notify(message);
                }
                Event::StemsProgress(id, stage, fraction) => {
                    self.stems.job = Some((id, stage, fraction))
                }
                Event::StemsDone(id, result) => {
                    self.stems.job = None;
                    self.refresh_stem_storage();
                    match result {
                        Ok(()) => {
                            let title = self
                                .library
                                .track(&id)
                                .ok()
                                .flatten()
                                .map(|t| t.title)
                                .unwrap_or_default();
                            self.notify(format!(
                                "“{title}” is split into stems. Turn on Play from stems to mix it."
                            ));
                        }
                        Err(e) if e == "Stopped" || e == "Download stopped" => {}
                        Err(e) => self.fail(e),
                    }
                }
                Event::ImportPicked(kind, path) => self.import_picked(kind, path, cx),
                Event::ImportDone(result) => {
                    self.import.busy = None;
                    match result {
                        Ok(report) => {
                            let summary = report.summary();
                            self.import.results.push(summary.clone());
                            self.notify(summary);
                            self.playlists = self.library.playlists().unwrap_or_default();
                            self.total = self.library.count().unwrap_or(0);
                            self.refresh(cx);
                        }
                        Err(error) => self.fail(error),
                    }
                }
                Event::Lyrics(id, lyrics, owner) => {
                    // A late answer for a song that is no longer playing (a lookup started
                    // again after turning a plugin on, say) must not replace this song's.
                    let current = self.playback.current.as_ref().map(|c| &c.track.id);
                    if current.is_none_or(|current| *current == id) {
                        #[cfg(debug_assertions)]
                        {
                            let n = lyrics.as_ref().map_or(0, |l| l.lines.len());
                            let shown = id.clone();
                            super::ui::e2e::note_lyrics(|| {
                                format!("answer {shown}: {n} timed lines")
                            });
                        }
                        // The same as what is shown (kept on the device, or kept through a
                        // switch): the line and the scroll stay.
                        let same = self
                            .lyrics
                            .as_ref()
                            .is_some_and(|(shown, l)| *shown == id && *l == lyrics);
                        if !same {
                            self.lyric_line = None;
                        }
                        self.lyrics = Some((id, lyrics));
                        self.lyrics_owner = owner;
                    }
                }
                Event::ArtistImage(name, path) => {
                    self.artist_images.insert(name, path);
                }
                Event::ArtistImages(found) => artist_photos::take_answers(
                    &mut self.artist_images,
                    &mut self.photo_asked,
                    found,
                ),
                Event::ArtistTop(name, top) if name == self.artist_view.name => {
                    self.artist_view.top = top
                }
                Event::ArtistBanner(name, path) if name == self.artist_view.name => {
                    self.artist_view.banner = path
                }
                Event::ArtistLogo(name, logo) if name == self.artist_view.name => {
                    self.artist_view.logo = logo
                }
                Event::ArtistChoices(name, kind, choices) if name == self.artist_view.name => {
                    self.artist_view.choices = Some((kind, choices));
                }
                Event::ArtistPicturesChanged(name) => {
                    // A chosen picture is kept at the same path as the one before it: forget
                    // the old one GPUI holds, so the new one shows now, not after a restart.
                    let mut old: Vec<String> = self
                        .artist_images
                        .remove(&name)
                        .flatten()
                        .into_iter()
                        .collect();
                    if name == self.artist_view.name {
                        old.extend(self.artist_view.banner.clone());
                        if let Some(logo) = &self.artist_view.logo {
                            old.extend([logo.white.clone(), logo.ink.clone()]);
                        }
                    }
                    artist::forget_pictures(old, cx);
                    if name == self.artist_view.name {
                        let editing = self.artist_view.editing;
                        self.load_artist_view(&name);
                        self.artist_view.editing = editing;
                    }
                }
                Event::ArtistTop(..)
                | Event::ArtistBanner(..)
                | Event::ArtistLogo(..)
                | Event::ArtistChoices(..) => {}
                Event::MediaKey(key) => self.media_key(key, window, cx),
                Event::Hotkey(action) => self.run_hotkey(&action, window, cx),
                #[cfg(windows)]
                Event::TaskbarCreated => {
                    if let Some(taskbar) = &mut self.taskbar {
                        taskbar.recreated();
                    }
                }
                Event::Themes(generation, themes) => {
                    self.themes_found(generation, *themes, window, cx)
                }
                Event::KeptUsage(usage) => self.kept_usage = usage,
                Event::Catalogue(msg) => self.catalogue_message(msg, window, cx),
                Event::PluginLink(msg) => self.plugin_link_message(msg, cx),
                Event::ArtFetched => {
                    if let Some(item) = self.playback.current.as_ref()
                        && let Ok(Some(track)) = self.library.track(&item.track.id)
                    {
                        self.fetched_art(track);
                    }
                    self.refresh(cx);
                }
                Event::MoreHistory(offset, listens) => {
                    if self.history_day.is_some() {
                        continue;
                    }
                    if offset == self.history.len() {
                        self.history.extend(listens);
                        self.history_changed();
                    }
                    self.history_loading = false;
                }
                Event::Groups(generation, groups) => {
                    if generation == self.generation {
                        if self.page == Page::Artists {
                            self.photos_later(groups.iter().map(|g| g.title.clone()).collect());
                        }
                        self.groups = groups;
                        self.loading = false;
                        if std::mem::take(&mut self.scroll_on_load) {
                            self.restore_scroll();
                        }
                    }
                }
                Event::SearchFailed(generation, error) => {
                    if generation == self.generation {
                        self.query_error = Some(error);
                        self.loading = false;
                    }
                }
                Event::Layout(layout) => {
                    self.settings.layout = layout;
                    self.persist_settings();
                    self.notify("Layout applied.");
                }
                Event::LibraryChanged => {
                    self.total = self.library.count().unwrap_or(0);
                    if self.page == Page::Home {
                        self.load_home();
                    }
                    self.refresh(cx);
                }
                Event::Matches(id, matches) => {
                    self.lookup_busy = false;
                    if self.details_track().is_none_or(|t| t.id != id) {
                        continue;
                    }
                    self.matches = matches;
                    if self.matches.is_empty() {
                        self.notify("No matching recordings found. Try correcting the artist or title first.");
                    }
                }
                Event::SavedTags => {
                    self.editing = false;
                    self.matches.clear();
                    self.notify(
                        "Tags saved. The original file is backed up in your library folder.",
                    );
                    if let Some(track) = &self.focused {
                        self.focused = self.library.track(&track.id).ok().flatten();
                    }
                    self.refresh(cx);
                }
                Event::LyricCard(path) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    match std::fs::read(&path) {
                        Ok(png) => {
                            cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                                ImageFormat::Png,
                                png,
                            )));
                            self.notify(format!(
                                "Saved {name} in Pictures › Needle, and copied it: paste it anywhere."
                            ));
                        }
                        Err(_) => self.notify(format!("Saved {name} in Pictures › Needle.")),
                    }
                }
                Event::Notice(notice) => {
                    if !notice.is_empty() {
                        self.notify(notice);
                    }
                    self.refresh(cx);
                    self.playlists = self.library.playlists().unwrap_or_default();
                    if self.page == Page::History {
                        self.load_history();
                    }
                    if let Some(track) = &self.focused {
                        self.focused = self.library.track(&track.id).ok().flatten();
                    }
                }
                Event::Play(items, notice) => {
                    if items.is_empty() {
                        self.notify("Nothing here can be played. The files may be unavailable.");
                    } else {
                        self.player.send(Command::Play(items));
                    }
                    if let Some(notice) = notice {
                        self.notify(notice);
                    }
                }
                Event::ServicesChanged => {
                    self.service_busy = false;
                    self.refresh_services();
                }
                Event::LastfmPending(pending) => {
                    cx.open_url(&pending.auth_url);
                    self.lastfm_pending = Some(pending);
                }
                Event::LastfmSignedIn(user) => {
                    self.lastfm_pending = None;
                    self.settings.lastfm_enabled = true;
                    self.persist_settings();
                    self.notify(format!("Signed in to Last.fm as {user}. Scrobbling is on."));
                }
                Event::PlayAt(items, start, notice) => {
                    if start < items.len() {
                        self.player.send(Command::PlayAt(items, start));
                    } else {
                        self.notify("Nothing here can be played. The files may be unavailable.");
                    }
                    if let Some(notice) = notice {
                        self.notify(notice);
                    }
                }
                Event::Enqueue(items, notice) => {
                    self.player.send(Command::Enqueue(items));
                    self.notify(notice);
                }
            }
        }
        self.follow_playlist_art();
        self.follow_title(window);
        if self.drain_playlist_saves(window, cx) {
            events = true;
        }
        if self.leave_gone_playlist(window, cx) {
            events = true;
        }
        // Slow loops on screen (bouncing bars, the full screen drift) move on this timer.
        if motion::take_slow_loops() {
            events = true;
        }
        thumbs::set_scale(window.scale_factor());
        if thumbs::made() != self.thumbs_seen {
            self.thumbs_seen = thumbs::made();
            events = true;
        }
        if events
            || shown_playback(&self.playback) != shown_before
            || self.lyric_line != line_before
            || self.toast.is_some() != toast_before
            // Once a second for what follows the clock: only while music plays or a sleep
            // timer runs (a still screen draws nothing).
            || ((self.playback.playing || self.playback.sleep.is_some())
                && self.polled_redraw.elapsed() >= Duration::from_secs(1))
        {
            self.polled_redraw = Instant::now();
            // A stream's shape fills in while it downloads: ask again now and then until it
            // is known whole.
            if let Some(item) = self.playback.current.clone()
                && item.track.source().is_some()
                && (self
                    .waveform
                    .as_ref()
                    .is_none_or(|(id, _)| *id != item.track.id)
                    || !lyrics::shape_whole(&item.track.id))
                && self.waveform_asked.elapsed() >= Duration::from_secs(3)
            {
                self.waveform_asked = Instant::now();
                self.load_waveform(&item.track);
            }
            cx.notify();
        }
    }

    fn search_text(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_string()
    }

    /// The full rule for what the current page shows, including search text and column sort.
    fn expression(&self, cx: &App) -> String {
        let search = self.search_text(cx);
        if matches!(self.page, Page::Albums | Page::Artists) {
            return search;
        }
        let base = self.page.base();
        let mut expression = if base.is_empty() {
            search
        } else if search.is_empty() {
            base
        } else {
            // Searching within a page keeps the page's own order (an album's disc and track).
            let text = quote(&search);
            let (base, own) = split_order(&base);
            let order = own.map(|o| format!(" order by {o}")).unwrap_or_default();
            format!(
                "({base}) and (title contains {text} or artist contains {text} or album contains {text}){order}"
            )
        };
        if let Sort::Asc(field) | Sort::Desc(field) = self.sort
            && !expression.contains("shuffle")
            && !expression.contains(" limit ")
        {
            // The chosen sort comes first; the page's own order keeps the ties in place.
            expression = column_sorted(&expression, field, matches!(self.sort, Sort::Desc(_)));
        }
        expression
    }

    fn manual_playlist(&self) -> Option<Playlist> {
        if let Page::Playlist(id) = &self.page {
            self.playlists
                .iter()
                .find(|p| &p.id == id && p.query.is_none())
                .cloned()
        } else {
            None
        }
    }

    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.load_generation
            .store(self.generation, Ordering::Relaxed);
        self.generation
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let choice = self.artist_choice();
        let _slow = bench::Slow::new("refresh");
        if matches!(self.page, Page::Folders | Page::Folder(_)) || (self.page==Page::Settings && self.settings_tab==2) {
            self.load_folder_cards();
        }
        if matches!(self.page, Page::Catalogue { .. }) {
            self.load_catalogue_page(cx);
            return;
        }
        if self.page.is_grid() || self.page == Page::Search {
            self.refresh_source_index();
        }
        // Cancel the previous load even when the new page has no rows or its filter is invalid.
        let generation = self.next_generation();
        if !self.page.is_tracks() {
            self.loading = false;
            return;
        }
        // An account playlist whose songs wait: they are read now ("Loading songs…").
        if let Page::Playlist(id) = &self.page {
            let id = id.clone();
            self.read_waiting_playlist(&id);
        }
        let mut expression = self.expression(cx);
        if let Page::Playlist(id) = &self.page
            && let Some(rule) = self
                .playlists
                .iter()
                .find(|p| &p.id == id)
                .and_then(|p| p.query.clone())
        {
            let search = self.search_text(cx);
            expression = if search.is_empty() {
                rule
            } else {
                let text = quote(&search);
                format!(
                    "({rule}) and (title contains {text} or artist contains {text} or album contains {text})"
                )
            };
        }
        // A shuffled or spread rule has the same order only within one read.
        let whole = match query::compile(&expression, chrono::Utc::now().timestamp()) {
            Ok(q) => {
                self.query_error = None;
                self.explanation = Some(q.explanation);
                q.order.contains("random") || q.spread.is_some()
            }
            Err(error) => {
                self.query_error = Some(error.to_string());
                self.explanation = None;
                self.loading = false;
                cx.notify();
                return;
            }
        };
        if !self.loading {
            self.loading_since = Instant::now();
        }
        self.loading = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SKELETON_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                if this.loading && this.generation == generation {
                    cx.notify();
                }
            });
        })
        .detach();
        let library = self.library.clone();
        let sender = self.sender.clone();
        let manual = self.manual_playlist();
        let filter = self.search_text(cx);
        let current = self.load_generation.clone();
        let library = library.with_cancel(current.clone(), generation);
        if self.page.is_grid() {
            let page = self.page.clone();
            // Grid pages have no loaded tracks; playing them fetches every match.
            self.tracks.clear();
            self.tracks_changed();
            self.matched_total = usize::MAX;
            std::thread::spawn(move || {
                if current.load(Ordering::Relaxed) != generation {
                    return;
                }
                let result = match &page {
                    Page::Albums => library.albums(&expression).map(library::album_groups),
                    Page::Artists => library
                        .artists_by(&expression, choice)
                        .map(library::artist_groups),
                    Page::Artist(name) => library.artist_albums(name).map(library::album_groups),
                    _ => Ok(vec![]),
                };
                let _ = sender.send(match result {
                    Ok(groups) => Event::Groups(generation, groups),
                    Err(e) => Event::SearchFailed(generation, format!("{e:#}")),
                });
            });
            cx.notify();
            return;
        }
        std::thread::spawn(move || {
            let wanted = || current.load(Ordering::Relaxed) == generation;
            if !wanted() {
                return;
            }
            let result = (|| -> Result<needle_core::database::SearchPage> {
                if let Some(list) = manual {
                    let mut tracks = library.playlist_tracks(&list)?;
                    if !filter.is_empty() && wanted() {
                        let ids = library
                            .search_ids(&filter)?
                            .into_iter()
                            .collect::<HashSet<_>>();
                        tracks.retain(|t| ids.contains(&t.id));
                    }
                    let total = tracks.len();
                    Ok(needle_core::database::SearchPage { tracks, total })
                } else if whole {
                    library.search_page(&expression, 0, usize::MAX)
                } else {
                    library.search_page(&expression, 0, FIRST_ROWS)
                }
            })();
            let page = match result {
                Ok(page) if wanted() => page,
                Ok(_) => return,
                Err(e) => {
                    let _ = sender.send(Event::SearchFailed(generation, format!("{e:#}")));
                    return;
                }
            };
            let (mut from, total) = (page.tracks.len(), page.total);
            let first_ids = if from < total {
                page.tracks.iter().map(|t| t.id.clone()).collect()
            } else {
                Vec::new()
            };
            let rows = page.tracks.into_iter().map(SharedTrack::from).collect();
            if sender.send(Event::Loaded(generation, rows, total)).is_err()
                || from >= total
                || !wanted()
            {
                return;
            }
            // Indexed order can keep reading the rows directly. For other sorts work out the
            // order once, then fetch blocks by ID instead of sorting all matches for every block.
            let offset = from;
            let mut append = |tracks: Vec<Track>| {
                if tracks.is_empty() || !wanted() {
                    return false;
                }
                let start = from;
                from += tracks.len();
                let rows = tracks.into_iter().map(SharedTrack::from).collect();
                sender
                    .send(Event::LoadedMore(generation, start, rows))
                    .is_ok()
            };
            let result = if expression.is_empty() {
                library.stream_default_after(&first_ids, MORE_ROWS, wanted, append)
            } else {
                library.search_ids(&expression).and_then(|ids| {
                    if ids.len() != total || !ids.starts_with(&first_ids) {
                        return Ok(false);
                    }
                    for block in ids[offset..].chunks(MORE_ROWS) {
                        if !wanted() || !append(library.tracks_by_ids(block)?) {
                            break;
                        }
                    }
                    Ok(true)
                })
            };
            if wanted() {
                match result {
                    Ok(stable) if !stable || from != total => {
                        let _ = sender.send(Event::LoadChanged(generation));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = sender.send(Event::SearchFailed(generation, format!("{e:#}")));
                    }
                }
            }
        });
        cx.notify();
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        // Never change the search, player or back stack for a missing local artist.
        if matches!(&page, Page::Artist(name) if artist::placeholder(name)) {
            return;
        }
        let _slow = bench::Slow::new("navigate");
        // Clicking the page you are on keeps it as it is; only a search on it is cleared.
        if page == self.page {
            if !self.search_text(cx).is_empty() {
                self.search.update(cx, |s, cx| s.set_value("", window, cx));
                self.refresh(cx);
            }
            return;
        }
        self.remember_scroll();
        self.details_here = false;
        if page != self.page {
            self.back.push(self.page.clone());
            if self.back.len() > 50 {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.open(page, window, cx);
    }
    /// The open playlist left the library (a sync removed it, or its source signed out):
    /// leave its page, Back (past any other page of it) or Home, with a short notice, rather
    /// than call it empty. Returns whether it left.
    fn leave_gone_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Page::Playlist(id) = &self.page else {
            self.playlist_seen = None;
            return false;
        };
        if let Some(found) = self.playlists.iter().find(|p| &p.id == id) {
            self.playlist_seen = Some(found.server.is_some());
            return false;
        }
        // Not seen on this page yet (it may still be on its way in): nothing to leave.
        let Some(server) = self.playlist_seen.take() else {
            return false;
        };
        let gone = Page::Playlist(id.clone());
        self.back.retain(|page| *page != gone);
        if self.back.is_empty() {
            self.open(Page::Home, window, cx);
        } else {
            self.go_back(window, cx);
        }
        self.forward.retain(|page| *page != gone);
        self.notify(if server {
            "That playlist is no longer on your music server."
        } else {
            "That playlist is no longer in your library."
        });
        true
    }
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.back.pop() {
            self.remember_scroll();
            self.forward.push(self.page.clone());
            self.open(page, window, cx);
            self.scroll_for_back();
        }
    }
    fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.forward.pop() {
            self.remember_scroll();
            self.back.push(self.page.clone());
            self.open(page, window, cx);
        }
    }
    /// The mouse's back button: it leaves full screen or the big player first, as Esc does,
    /// and then goes back a page.
    fn mouse_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.year.story.is_some() {
            self.close_story(window, cx);
        } else if self.immersive {
            self.set_immersive(false, window, cx);
        } else if self.big {
            self.big = false;
        } else {
            self.go_back(window, cx);
        }
        cx.notify();
    }
    fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bench::Slow::new("open");
        self.details_here = false;
        self.recording_keys = None;
        self.setting_target = None;
        self.settings_scroll_request=None;
        if self.page == Page::Search && page!=Page::Search {
            self.reset_search_results();
        }
        self.page_arrival =
            (self.page != page && motion::enabled(cx) && !motion::by_key()).then(Instant::now);
        self.page = page;
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        self.pending_scroll = None;
        self.scroll_on_load = true;
        self.confirm_delete = false;
        self.menu = None;
        self.sort = Sort::Default;
        self.tracks.clear();
        self.tracks_changed();
        self.matched_total = 0;
        self.selection = Selection::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        if self.page == Page::History {
            self.load_history();
            self.load_year_card();
        }
        if self.page == Page::Home {
            self.load_home();
        }
        if let Page::Folder(path) = &self.page {
            let path = path.clone();
            self.load_subfolders(path);
        }
        if let Page::Artist(name) = &self.page {
            let name = name.clone();
            self.artist_images.remove(&name);
            self.request_artist_image(&name, true);
            self.load_artist_view(&name);
        }
        if self.page == Page::Import {
            self.refresh_import_sources();
        }
        if self.page == Page::Doctor {
            self.doctor_load();
        }
        if matches!(self.page, Page::Numbers | Page::MoodMap) {
            self.load_insights();
        }
        if self.page == Page::Radio {
            self.load_radio();
        }
        if self.page == Page::Search {
            self.load_search_home(true);
            self.found_tracks();
        }
        if self.page == Page::Settings {
            self.glass_system = (glass::system_allows_transparency(), glass::windows_11());
            self.load_plugin_history();
            self.list_output_devices();
            self.refresh_services();
        }
        self.groups.clear();
        self.refresh(cx);
        window.focus(&self.focus);
    }

    fn reconcile_selection(&mut self) {
        let ids = &self.selection.ids;
        if ids.is_empty() {
            return;
        }
        let present: HashSet<String> = self
            .tracks
            .iter()
            .filter(|t| ids.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();
        self.selection.cursor = self
            .selection
            .cursor
            .filter(|&c| self.tracks.get(c).is_some_and(|t| present.contains(&t.id)));
        self.selection.ids = present;
    }

    fn select_single(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(track) = self.tracks.get(index) {
            self.selection.ids = HashSet::from([track.id.clone()]);
            self.selection.anchor = Some(index);
            self.selection.cursor = Some(index);
            self.focus_track((**track).clone());
        }
        cx.notify();
    }
    fn extend_to(&mut self, index: usize, cx: &mut Context<Self>) {
        let anchor = self.selection.anchor.unwrap_or(index);
        let (a, b) = (anchor.min(index), anchor.max(index));
        self.selection.ids = self.tracks[a..=b.min(self.tracks.len() - 1)]
            .iter()
            .map(|t| t.id.clone())
            .collect();
        self.selection.anchor = Some(anchor);
        self.selection.cursor = Some(index);
        cx.notify();
    }
    fn click_track(
        &mut self,
        index: usize,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.tracks.get(index).cloned() else {
            return;
        };
        let modifiers = event.modifiers();
        self.menu = None;
        window.focus(&self.focus);
        if modifiers.shift && !self.tracks.is_empty() {
            self.extend_to(index, cx);
        } else if modifiers.secondary() {
            if !self.selection.ids.remove(&track.id) {
                self.selection.ids.insert(track.id.clone());
            }
            self.selection.anchor = Some(index);
            self.selection.cursor = Some(index);
        } else {
            self.select_single(index, cx);
            if event.click_count() == 2 {
                self.play_view(index, false, cx);
            }
        }
        cx.notify();
    }
    /// The item the Details panel shows and acts on (`details_item`), with the file type the
    /// core found for it once it plays (a source's song knows it only from its link).
    pub(super) fn details_track(&self) -> Option<Track> {
        let playing = self.playback.current.as_ref().map(|c| &*c.track);
        let mut track = details_item(
            self.focused.as_ref(),
            &self.selection.ids,
            self.editing,
            playing,
        )?
        .clone();
        if track.format.is_empty()
            && let Some(now) = playing.filter(|p| p.id == track.id)
        {
            track.format = now.format.clone();
        }
        Some(track)
    }
    fn focus_track(&mut self, track: Track) {
        if self.focused.as_ref().is_none_or(|t| t.id != track.id) {
            self.editing = false;
            self.matches.clear();
        }
        self.focused = Some(track);
        if self.panel != Panel::Details && !self.settings.show_inspector {
            self.panel = Panel::Details;
        }
    }
    fn move_cursor(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.tracks.is_empty() {
            return;
        }
        let last = self.tracks.len() as isize - 1;
        let next = match self.selection.cursor {
            Some(c) => (c as isize + delta).clamp(0, last) as usize,
            None => 0,
        };
        if extend {
            self.extend_to(next, cx);
        } else {
            self.select_single(next, cx);
        }
        let strategy = if delta < 0 {
            ScrollStrategy::Top
        } else {
            ScrollStrategy::Bottom
        };
        self.list_scroll.scroll_to_item(next, strategy);
        // Search's rows are in the page, not in the list: see `search_page::song_row`.
        self.search_reveal.set(self.page == Page::Search);
    }
    fn selected_rows(&self) -> impl Iterator<Item = &SharedTrack> {
        self.tracks
            .iter()
            .filter(|t| self.selection.ids.contains(&t.id))
    }
    fn selected_shared(&self) -> Vec<SharedTrack> {
        self.selected_rows().cloned().collect()
    }
    fn selected_tracks(&self) -> Vec<Track> {
        self.selected_rows().map(|t| (**t).clone()).collect()
    }

    fn import_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        if !pickers::available() {
            self.ask_music_folder(window, cx);
            return;
        }
        self.scan_folder(None, cx);
    }
    /// Add `folder` to the library, or the folder the person picks when it is `None`.
    fn scan_folder(&mut self, folder: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        let library = self.library.clone();
        let sender = self.sender.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        self.scan = Some(ScanProgress {
            current: if folder.is_some() {
                "Adding the folder…".into()
            } else {
                "Choose a music folder…".into()
            },
            ..Default::default()
        });
        std::thread::spawn(move || {
            let folder = folder.or_else(|| {
                rfd::FileDialog::new()
                    .set_title("Add a music folder to Needle")
                    .pick_folder()
            });
            if let Some(folder) = folder {
                if let Err(e) = scan::import(&library, &folder, cancel, |p| {
                    let _ = sender.send(Event::Imported(p));
                }) {
                    let _ = sender.send(Event::Error(format!("{e:#}")));
                }
            } else {
                let _ = sender.send(Event::Imported(ScanProgress {
                    done: true,
                    ..Default::default()
                }));
            }
        });
        cx.notify();
    }
    fn demo(&mut self, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        self.scan = Some(ScanProgress {
            current: "Preparing three original demo recordings…".into(),
            ..Default::default()
        });
        let library = self.library.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<()> {
                let path = library.directory.join("demo");
                needle_core::demo::create(&path)?;
                scan::import(&library, &path, Arc::new(AtomicBool::new(false)), |p| {
                    let _ = sender.send(Event::Imported(p));
                })?;
                Ok(())
            })();
            if let Err(e) = result {
                let _ = sender.send(Event::Error(format!("{e:#}")));
            }
        });
        cx.notify();
    }
    fn rescan(&mut self, cx: &mut Context<Self>) {
        if self.scan.is_some() {
            return;
        }
        self.scan = Some(ScanProgress {
            current: "Checking music folders…".into(),
            ..Default::default()
        });
        self.cancel = Arc::new(AtomicBool::new(false));
        let library = self.library.clone();
        let sender = self.sender.clone();
        let cancel = self.cancel.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<()> {
                let mut total = ScanProgress::default();
                for root in library.roots()? {
                    let p =
                        scan::import(&library, &PathBuf::from(root), cancel.clone(), |mut p| {
                            p.done = false;
                            let _ = sender.send(Event::Imported(p));
                        })?;
                    total.scanned += p.scanned;
                    total.imported += p.imported;
                    total.unchanged += p.unchanged;
                    total.forgotten += p.forgotten;
                    total.errors.extend(p.errors);
                }
                total.done = true;
                let _ = sender.send(Event::Imported(total));
                Ok(())
            })();
            if let Err(e) = result {
                let _ = sender.send(Event::Error(format!("{e:#}")));
            }
        });
        cx.notify();
    }

    /// An account playlist listed but not read yet (`songs_waiting`): its songs are read now,
    /// off this thread (it goes first; up to a minute), then the page shows them. Once at a
    /// time for each playlist.
    pub(super) fn read_waiting_playlist(&mut self, id: &str) {
        let waiting = self
            .playlists
            .iter()
            .any(|p| p.id == id && p.server.as_ref().is_some_and(|s| s.songs_waiting));
        if !waiting || !self.playlists_reading.insert(id.to_string()) {
            return;
        }
        let (host, library, sender, id) = (
            self.plugins.clone(),
            self.library.clone(),
            self.sender.clone(),
            id.to_string(),
        );
        std::thread::spawn(move || {
            let result = host
                .read_playlist_now(&library, &id)
                .map_err(|e| sentence_of(&format!("{e:#}")));
            let _ = sender.send(Event::PlaylistRead(id, result));
        });
    }

    /// A waiting account playlist's line for its page: "<count> songs · Loading songs…", or
    /// why its songs could not be read.
    pub(super) fn waiting_playlist_line(&self, playlist: &Playlist) -> Option<String> {
        let server = playlist.server.as_ref().filter(|s| s.songs_waiting)?;
        if let Some((_, line)) = self
            .playlist_read_failed
            .as_ref()
            .filter(|(id, _)| *id == playlist.id)
        {
            return Some(line.clone());
        }
        let count = server.listed_count;
        Some(match count {
            0 => "Loading songs…".to_string(),
            1 => "1 song · Loading songs…".to_string(),
            n => format!("{} songs · Loading songs…", widgets::count(n)),
        })
    }

    fn reason(&self, cx: &App) -> String {
        match &self.page {
            Page::Album { album, .. } => format!("From the album {album}"),
            Page::Artist(name) => format!("From {name}"),
            Page::Playlist(id) => self
                .playlists
                .iter()
                .find(|p| &p.id == id)
                .map(|p| format!("From your playlist {}", p.name))
                .unwrap_or_else(|| "From a playlist".into()),
            _ => {
                let search = self.search_text(cx);
                if search.is_empty() {
                    format!("From {}", self.page.title().to_lowercase())
                } else {
                    format!("Matches “{search}”")
                }
            }
        }
    }

    /// Play everything the current view matches — across pages — starting at `index` of the shown page.
    fn play_view(&mut self, index: usize, shuffle: bool, cx: &mut Context<Self>) {
        // An account playlist whose songs still wait: the core reads them first, then plays.
        if let Page::Playlist(id) = &self.page
            && let Some(playlist) = self
                .playlists
                .iter()
                .find(|p| &p.id == id && p.server.as_ref().is_some_and(|s| s.songs_waiting))
                .cloned()
        {
            self.play_playlist(playlist, shuffle, false);
            return;
        }
        // A source's song not out yet does not start.
        if !shuffle
            && self
                .tracks
                .get(index)
                .is_some_and(|t| catalogue_ui::not_out(&t.id))
        {
            return;
        }
        let reason = if shuffle {
            format!("Shuffled · {}", self.reason(cx))
        } else {
            self.reason(cx)
        };
        // A source playlist's rows (songs and videos, in its order): the core's queue items,
        // from the row pressed.
        if !shuffle && let Some(rows) = self.open_playlist_rows() {
            let items = needle_core::catalogue::row_items(&rows, &reason);
            if !items.is_empty() {
                let start = index.min(items.len() - 1);
                self.player
                    .send(needle_core::audio::Command::PlayAt(items, start));
                return;
            }
        }
        let start = index;
        let complete = self.tracks.len() >= self.matched_total;
        let sender = self.sender.clone();
        let finish = move |tracks: Vec<SharedTrack>, start: usize, truncated: bool| {
            let notice = truncated.then(|| {
                format!(
                    "Playing the first {} matching tracks.",
                    widgets::count(PLAY_LIMIT)
                )
            });
            let (items, start) = view_queue(tracks, start, shuffle, &reason);
            let event = if shuffle {
                Event::Play(items, notice)
            } else {
                Event::PlayAt(items, start, notice)
            };
            let _ = sender.send(event);
        };
        if complete {
            finish(self.tracks.clone(), index, false);
            return;
        }
        let library = self.library.clone();
        let manual = self.manual_playlist();
        let expression = self.expression(cx);
        let error = self.sender.clone();
        std::thread::spawn(move || {
            let result = if let Some(list) = manual {
                library.playlist_tracks(&list)
            } else {
                library
                    .search_page(&expression, 0, PLAY_LIMIT)
                    .map(|page| page.tracks)
            };
            match result {
                Ok(tracks) => {
                    let truncated = tracks.len() >= PLAY_LIMIT;
                    finish(
                        tracks.into_iter().map(SharedTrack::from).collect(),
                        start,
                        truncated,
                    )
                }
                Err(e) => {
                    let _ = error.send(Event::Error(format!("{e:#}")));
                }
            }
        });
    }
    /// The message shown now, if any (for the end-to-end run's log).
    #[cfg(debug_assertions)]
    fn toast_text(&self) -> Option<String> {
        self.toast.as_ref().map(|t| t.text.clone())
    }

    fn queue_items(tracks: Vec<impl Into<SharedTrack>>, reason: &str) -> Vec<QueueItem> {
        tracks
            .into_iter()
            .map(Into::into)
            .filter(|t| !t.missing)
            .map(|track| QueueItem {
                track,
                reason: reason.into(),
            })
            .collect()
    }
    fn play_tracks(&mut self, tracks: Vec<impl Into<SharedTrack>>, reason: &str) {
        let items = Self::queue_items(tracks, reason);
        let _ = self.sender.send(Event::Play(items, None));
    }
    fn enqueue(&mut self, tracks: Vec<impl Into<SharedTrack>>) {
        let count = tracks.len();
        let items = Self::queue_items(tracks, "Added to the queue by you");
        let _ = self.sender.send(Event::Enqueue(
            items,
            if count == 1 {
                "Added to the queue.".into()
            } else {
                format!("Added {count} tracks to the queue.")
            },
        ));
    }
    fn play_next(&mut self, tracks: Vec<impl Into<SharedTrack>>) {
        let count = tracks.len();
        let items = Self::queue_items(tracks, "Chosen to play next by you");
        self.player.send(Command::PlayNext(items));
        self.notify(if count == 1 {
            "Playing next.".into()
        } else {
            format!("{count} tracks play next.")
        });
    }
    fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.playback.current.is_some() {
            self.player.send(Command::Toggle)
        } else if !self.tracks.is_empty() {
            self.play_view(self.selection.cursor.unwrap_or(0), false, cx);
        }
    }

    fn set_rating(&mut self, ids: &[String], rating: i64) {
        // The heart pops for a click, not for Ctrl+D.
        if motion::by_key() {
            self.heart_pop = None;
        }
        if let [id] = ids
            && rating >= 4
            && !motion::by_key()
        {
            let serial = self.heart_pop.as_ref().map_or(0, |(_, n)| n + 1);
            self.heart_pop = Some((id.clone(), serial));
        }
        // A music video of a song: the heart and stars are the song's (one heart for both).
        // The playing copy shows the new stars at once.
        if let Some(item) = self
            .playback
            .current
            .as_mut()
            .filter(|c| ids.contains(&c.track.id))
        {
            item.track.rating = rating;
        }
        let known = self.library.known_ids(ids).unwrap_or_default();
        let ids: Vec<String> = ids
            .iter()
            .map(|id| match known.contains(id) {
                true => id.clone(),
                false => self.heart_target(id),
            })
            .collect();
        if let Err(e) = self.library.rate_many(&ids, rating) {
            self.fail(e.to_string());
            return;
        }
        let rated: HashSet<&str> = ids.iter().map(String::as_str).collect();
        for track in self
            .tracks
            .iter_mut()
            .filter(|track| rated.contains(track.id.as_str()))
            .map(|track| &mut **track)
            .chain(self.focused.as_mut().filter(|t| rated.contains(t.id.as_str())))
        {
            track.rating = rating;
        }
        // A song from a music server is rated on the server too.
        for id in ids.iter().filter(|id| id.starts_with("src-")) {
            self.plugins.send(needle_core::plugins::PluginEvent::Rated {
                track_id: id.clone(),
                stars: rating,
            });
        }
        // The player's copies too: the Details panel shows the playing song from them.
        self.player.send(Command::Rated(ids, rating));
    }

    /// What a heart or stars on `id` act on: its own row; for a music video of a song in the
    /// queue, the song (`video::heart_id`), as the phones do.
    fn heart_target(&self, id: &str) -> String {
        if self.library.track(id).ok().flatten().is_some() {
            return id.to_string();
        }
        self.playback
            .current
            .iter()
            .chain(self.playback.queue.iter())
            .find(|i| i.track.id == id)
            .and_then(|i| needle_core::video::heart_id(&self.library, &i.track))
            .unwrap_or_else(|| id.to_string())
    }

    fn add_to_playlist(&mut self, playlist_id: &str, tracks: Vec<Track>) {
        let Some(mut playlist) = self.playlists.iter().find(|p| p.id == playlist_id).cloned()
        else {
            return;
        };
        // A service's playlist (Apple Music) holds only that service's songs.
        if playlist_saves::locked(&playlist) {
            let ids: Vec<String> = tracks.iter().map(|t| t.id.clone()).collect();
            if let Err(error) =
                needle_core::catalogue::may_add_to_playlist(&self.library, &playlist, &ids)
            {
                self.fail(format!("{error:#}"));
                return;
            }
        }
        // Never offered; kept out here too.
        if playlist_saves::read_only(&playlist) {
            self.fail(format!(
                "“{}” is read-only on your music server.",
                playlist.name
            ));
            return;
        }
        // A music video (a source's video tile, the playing video): kept for playlists first
        // (never a library row), so the playlist can hold it.
        for track in tracks.iter().filter(|t| needle_core::video::is_video(t)) {
            if let Err(error) = self.library.keep_playlist_video(track) {
                self.fail(format!("{error:#}"));
                return;
            }
        }
        // As shown when the change was made: only the change is saved (see
        // `Library::save_playlist_changes`).
        let opened = playlist.clone();
        // A song is in a playlist once.
        let mut held: HashSet<String> = playlist.track_ids.iter().cloned().collect();
        let new: Vec<String> = tracks
            .into_iter()
            .map(|track| track.id)
            .filter(|id| held.insert(id.clone()))
            .collect();
        if new.is_empty() {
            self.notify(format!("Already in “{}”.", playlist.name));
            return;
        }
        let count = new.len();
        playlist.track_ids.extend(new);
        playlist.updated_at = chrono::Utc::now().timestamp();
        let (old, name) = (playlist.id.clone(), playlist.name.clone());
        self.save_playlist_later(
            Some(opened),
            playlist,
            move |this, saved, window, cx| match saved {
                Ok(saved) => {
                    // Where the songs went: a copy when the server's playlist changed
                    // meanwhile or is read-only there.
                    let landed = playlist_saves::landed_name(&saved, &name);
                    this.notify(playlist_saves::with_note(
                        format!(
                            "Added {} to “{landed}”.",
                            if count == 1 {
                                "1 track".to_string()
                            } else {
                                format!("{count} tracks")
                            },
                        ),
                        &saved,
                    ));
                    this.follow_saved_playlist(&old, &saved, window, cx);
                    this.refresh(cx);
                }
                Err(e) => {
                    this.fail(e);
                    this.refresh(cx);
                }
            },
        );
    }

    /// The playlist of picked songs this page shows, when its own order is shown (no search,
    /// no sorting): the one songs can be moved about in and removed from.
    fn arrangeable_playlist(&self, cx: &App) -> Option<Playlist> {
        let Page::Playlist(id) = &self.page else {
            return None;
        };
        self.playlists
            .iter()
            .find(|p| &p.id == id && playlist_saves::takes_songs(p) && !playlist_saves::locked(p))
            .filter(|_| self.sort == Sort::Default && self.search_text(cx).is_empty())
            .cloned()
    }

    /// Move the songs `ids` to just before the song shown at `target` (the end when past it).
    fn move_in_playlist(&mut self, ids: &[String], target: usize, cx: &mut Context<Self>) {
        let Some(mut playlist) = self.arrangeable_playlist(cx) else {
            return;
        };
        // As shown when the change was made: only the change is saved (see
        // `Library::save_playlist_changes`).
        let opened = playlist.clone();
        let before = self.tracks.get(target).map(|t| t.id.clone());
        if before.as_ref().is_some_and(|b| ids.contains(b)) {
            return;
        }
        let chosen: HashSet<&String> = ids.iter().collect();
        let moving: Vec<String> = playlist
            .track_ids
            .iter()
            .filter(|id| chosen.contains(id))
            .cloned()
            .collect();
        if moving.is_empty() {
            // Songs from elsewhere dropped here: add them at that spot.
            return self.insert_into_playlist(&opened, playlist, ids.to_vec(), before, cx);
        }
        playlist.track_ids.retain(|id| !chosen.contains(id));
        self.insert_into_playlist(&opened, playlist, moving, before, cx);
    }

    /// Put `ids` into `playlist` before the song `before`; `opened` is the playlist as it was
    /// shown, so only this change is saved.
    fn insert_into_playlist(
        &mut self,
        opened: &Playlist,
        mut playlist: Playlist,
        ids: Vec<String>,
        before: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // Songs already in it (dropped again from elsewhere) are not added twice.
        let mut ids = ids;
        let held: HashSet<&String> = playlist.track_ids.iter().collect();
        ids.retain(|id| !held.contains(id));
        ids.dedup();
        let at = before
            .and_then(|b| playlist.track_ids.iter().position(|id| *id == b))
            .unwrap_or(playlist.track_ids.len());
        playlist.track_ids.splice(at..at, ids);
        playlist.updated_at = chrono::Utc::now().timestamp();
        let old = playlist.id.clone();
        self.save_playlist_later(
            Some(opened.clone()),
            playlist,
            move |this, saved, window, cx| {
                match saved {
                    Ok(saved) => {
                        if let Some(note) = playlist_saves::saved_note(&saved) {
                            this.notify(note);
                        }
                        this.follow_saved_playlist(&old, &saved, window, cx);
                    }
                    Err(e) => this.fail(e),
                }
                this.refresh(cx);
            },
        );
        cx.notify();
    }

    /// Take the selected songs out of this page's playlist. The files stay.
    fn remove_from_playlist(&mut self, cx: &mut Context<Self>) {
        let Some(mut playlist) = self.arrangeable_playlist(cx) else {
            return;
        };
        // As shown when the change was made: only the change is saved (see
        // `Library::save_playlist_changes`).
        let opened = playlist.clone();
        let ids: HashSet<String> = self.selected_rows().map(|track| track.id.clone()).collect();
        let before = playlist.track_ids.len();
        playlist.track_ids.retain(|id| !ids.contains(id));
        let removed = before - playlist.track_ids.len();
        playlist.updated_at = chrono::Utc::now().timestamp();
        let (old, name) = (playlist.id.clone(), playlist.name.clone());
        self.selection = Selection::default();
        self.save_playlist_later(Some(opened), playlist, move |this, saved, window, cx| {
            match saved {
                Ok(saved) => {
                    let landed = playlist_saves::landed_name(&saved, &name);
                    this.notify(playlist_saves::with_note(
                        format!(
                            "Took {} out of “{landed}”.",
                            if removed == 1 {
                                "1 song".to_string()
                            } else {
                                format!("{removed} songs")
                            },
                        ),
                        &saved,
                    ));
                    this.follow_saved_playlist(&old, &saved, window, cx);
                }
                Err(e) => this.fail(e),
            }
            this.refresh(cx);
        });
        cx.notify();
    }

    /// The seek bar. While it is held the music is silent and the bar only moves; letting go
    /// jumps once to where it was left and plays on.
    /// The playing item's length is not known yet (0): its seek bars draw no knob (a knob at
    /// the start beside a running clock is wrong); the knob and the total come with the length.
    pub(super) fn length_unknown(&self) -> bool {
        self.playback
            .current
            .as_ref()
            .is_some_and(|c| c.track.duration <= 0.)
    }

    /// The seek bar while the length is not known: a plain line, nothing to hold.
    pub(super) fn length_unknown_line(cx: &App) -> AnyElement {
        div()
            .flex_1()
            .h(px(3.))
            .rounded_full()
            .bg(pal(cx).ink.opacity(0.12))
            .into_any_element()
    }

    pub(super) fn seek_bar(
        &self,
        id: &'static str,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.length_unknown() {
            return Self::length_unknown_line(cx);
        }
        // The mini player draws the chosen seek style with its own slider over it.
        if mini::seek_paint_only() {
            return div().flex_1().into_any_element();
        }
        div()
            .id(id)
            .flex_1()
            // Heard before the slider, whose handle keeps its mouse events to itself.
            .when(!disabled, |el| {
                el.capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                    if event.button == MouseButton::Left && !this.seek_held {
                        this.seek_held = true;
                        this.seek_to = None;
                        this.player.send(Command::Scrub(true));
                    }
                }))
            })
            .child(gpui_component::slider::Slider::new(&self.seek).disabled(disabled))
            .into_any_element()
    }

    /// The seek bar over the song's shape: its loud and quiet parts as bars, the part played in
    /// the accent; the bar itself is see-through on top, for clicking and dragging. Until the
    /// shape is measured (a stream's comes once it has downloaded), the same bars low and even,
    /// the shape's own quiet waiting form; the shape then fades in over them. Never another
    /// style in its place.
    pub(super) fn wave_seek_bar(
        &self,
        id: &'static str,
        disabled: bool,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.length_unknown() {
            return Self::length_unknown_line(cx);
        }
        let current = self.playback.current.as_ref().map(|c| c.track.id.clone());
        let style = self.settings.seek_style.as_str();
        if style != "shape" {
            return self.styled_seek_bar(id, disabled, height, cx);
        }
        let heights = self
            .waveform
            .as_ref()
            .filter(|(id, _)| Some(id) == current.as_ref())
            .map(|(_, h)| h.clone());
        let p = pal(cx);
        let duration = self
            .playback
            .current
            .as_ref()
            .map_or(0., |c| c.track.duration);
        let played = if duration > 0. {
            (self.playback.position / duration).clamp(0., 1.) as f32
        } else {
            0.
        };
        let look = shape_wave::ShapeLook {
            accent: p.accent,
            rest: p.ink.opacity(0.22),
            played,
        };
        // The loading wave and the rising bars (DESIGN part 22). The bar at the foot sits in the
        // page under (a view of its own): while they move, the wave over it (`foot_wave`) draws
        // it, so a frame for the wave alone reuses the page. The other bars draw it themselves.
        let foot = id == FOOT_SEEK;
        let frame = if foot {
            self.shape_frame.get()
        } else {
            self.shape_motion
                .frame(current.as_deref(), !motion::enabled(cx))
        };
        let foot_bar = self.foot_bar.clone();
        let bars = move |heights: Vec<f32>| {
            let foot_bar = foot_bar.clone();
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    if foot {
                        foot_bar.set(Some(b));
                        if frame.moving() {
                            return;
                        }
                    }
                    shape_wave::paint(b, &heights, &frame, &look, window);
                    if frame.moving() {
                        window.request_animation_frame();
                    }
                },
            )
            .absolute()
            .inset_0()
        };
        let known = heights.is_some();
        let shape = heights.map(|heights| {
            motion::animate(
                div().absolute().inset_0().child(bars(heights)),
                SharedString::from(format!(
                    "{id}-shape-{}",
                    current.clone().unwrap_or_default()
                )),
                400,
                cx,
                |el, t| el.opacity(t),
            )
        });
        div()
            .flex_1()
            .h(px(height))
            .relative()
            // Waiting for the shape: the same bars, low and even (the wave runs over them while
            // the sound loads).
            .when(!known, |el| el.child(bars(vec![0.; 120])))
            .children(shape)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .opacity(0.)
                    .child(self.seek_bar(id, disabled, cx)),
            )
            .into_any_element()
    }

    /// The foot bar's shape while its wave or a rise moves, drawn over the page under (which a
    /// frame for the wave alone reuses), where the bar was last drawn: a small view of its own,
    /// whose frames notify only it. Nothing is drawn, and no frame asked, when nothing moves.
    fn foot_wave(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let frame = self.shape_frame.get();
        let tick = self
            .wave_tick
            .get_or_insert_with(|| {
                cx.new(|_| WaveTick {
                    shown: Default::default(),
                })
            })
            .clone();
        let shown = (frame.moving()
            && self.settings.seek_style == "shape"
            && !self.length_unknown())
        .then(|| {
            let current = self.playback.current.as_ref().map(|c| c.track.id.clone());
            let heights = self
                .waveform
                .as_ref()
                .filter(|(id, _)| Some(id) == current.as_ref())
                .map_or_else(|| vec![0.; 120], |(_, h)| h.clone());
            let duration = self
                .playback
                .current
                .as_ref()
                .map_or(0., |c| c.track.duration);
            let p = pal(cx);
            let look = shape_wave::ShapeLook {
                accent: p.accent,
                rest: p.ink.opacity(0.22),
                played: if duration > 0. {
                    (self.playback.position / duration).clamp(0., 1.) as f32
                } else {
                    0.
                },
            };
            (heights, frame, look, self.foot_bar.clone())
        });
        *tick.read(cx).shown.borrow_mut() = shown;
        div()
            .absolute()
            .inset_0()
            .child(AnyView::from(tick))
            .into_any_element()
    }

    /// The big player's seek bar as a wave, a line, or a thick bar (Settings › Appearance ›
    /// Seek bar), with the plain seek bar unseen over it to take the pointer.
    fn styled_seek_bar(
        &self,
        id: &'static str,
        disabled: bool,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let duration = self
            .playback
            .current
            .as_ref()
            .map_or(0., |c| c.track.duration);
        let played = if duration > 0. {
            (self.playback.position / duration).clamp(0., 1.) as f32
        } else {
            0.
        };
        let style = self.settings.seek_style.clone();
        // The wave moves only while the music plays, and not with Reduce motion.
        let moving = style == "wave" && self.playback.playing && self.motion_allowed();
        // On pause the wave flattens (and on play grows) over 250 ms, from where it is.
        let wave_height = |(on, from, since): (bool, f32, Instant)| {
            let target = if on { 2.5 } else { 0. };
            let t = (since.elapsed().as_secs_f32() / 0.25).min(1.);
            (from + (target - from) * motion::ease_out(t), t < 1.)
        };
        if self.wave_amp.get().0 != moving {
            let (now, _) = wave_height(self.wave_amp.get());
            self.wave_amp.set((moving, now, Instant::now()));
        }
        let (amplitude, settling) = if self.motion_allowed() {
            wave_height(self.wave_amp.get())
        } else {
            (0., false)
        };
        let (accent, rest) = (p.accent, p.ink.opacity(0.22));
        div()
            .flex_1()
            .h(px(height))
            .relative()
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let middle = b.top() + b.size.height / 2.;
                        let split = b.left() + b.size.width * played;
                        let thick = px(match style.as_str() {
                            "thick" => 10.,
                            "wave" => 3.,
                            _ => 4.,
                        });
                        // What is still to play: a straight bar (after a small gap from
                        // the wave, as Android's).
                        let gap = if style == "wave" && played > 0. {
                            px(6.)
                        } else {
                            px(0.)
                        };
                        let from = (split + gap).min(b.right());
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(from, middle - thick / 2.),
                                    size(b.right() - from, thick),
                                ),
                                rest,
                            )
                            .corner_radii(thick / 2.),
                        );
                        if style == "wave" && split > b.left() {
                            // What has played: one smooth wave, flat while the music rests.
                            let phase = if amplitude > 0. {
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    // In whole turns first: seconds since 1970 are too
                                    // large a number for the sine to move.
                                    .map_or(0., |d| {
                                        ((d.as_secs_f64() * 5.) % std::f64::consts::TAU) as f32
                                    })
                            } else {
                                0.
                            };
                            let at = |x: Pixels| {
                                let t = f32::from(x - b.left()) / 40. * std::f32::consts::TAU;
                                point(x, middle + px(amplitude * (t - phase).sin()))
                            };
                            let mut line = PathBuilder::stroke(thick);
                            line.move_to(at(b.left()));
                            let mut x = b.left();
                            while x < split {
                                x = (x + px(1.)).min(split);
                                line.line_to(at(x));
                            }
                            if let Ok(path) = line.build() {
                                window.paint_path(path, accent);
                            }
                            // Round ends.
                            for end in [at(b.left()), at(split)] {
                                window.paint_quad(
                                    fill(Bounds::centered_at(end, size(thick, thick)), accent)
                                        .corner_radii(thick / 2.),
                                );
                            }
                            // It moves on Needle's 25-a-second clock, not at the screen's rate;
                            // only the short grow or flatten asks for every frame.
                            if settling {
                                window.request_animation_frame();
                            } else if moving {
                                motion::mark_slow_loop();
                            }
                        } else if split > b.left() {
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(b.left(), middle - thick / 2.),
                                        size(split - b.left(), thick),
                                    ),
                                    accent,
                                )
                                .corner_radii(thick / 2.),
                            );
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .opacity(0.)
                    .child(self.seek_bar(id, disabled, cx)),
            )
            .into_any_element()
    }

    /// Lets go of a held seek bar: one jump, if the same song still plays, then the sound
    /// comes back. The whole window listens for the button, so this works even when the bar
    /// itself is gone, for example after F11 while it was held.
    fn release_seek(&mut self) {
        if std::mem::take(&mut self.seek_held) {
            if let Some((id, to)) = self.seek_to.take()
                && self
                    .playback
                    .current
                    .as_ref()
                    .is_some_and(|c| c.track.id == id)
            {
                self.player.send(Command::Seek(to));
            }
            self.player.send(Command::Scrub(false));
            self.seek_moved = Some(Instant::now());
        }
    }

    fn lookup(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = &self.details_track() {
            let library = self.library.clone();
            let sender = self.sender.clone();
            let id = track.id.clone();
            let artist = track.artist.clone();
            let title = track.title.clone();
            self.lookup_busy = true;
            std::thread::spawn(move || {
                let _ = sender.send(
                    match integrations::musicbrainz_search(&library, &artist, &title) {
                        Ok(m) => Event::Matches(id, m),
                        Err(e) => Event::Error(format!("MusicBrainz: {e:#}")),
                    },
                );
            });
            cx.notify();
        }
    }
    fn measure_loudness(&mut self, id: String) {
        let library = self.library.clone();
        let sender = self.sender.clone();
        self.notify("Measuring loudness in the background…");
        std::thread::spawn(move || {
            let _ = sender.send(match needle_core::analysis::scan_loudness(&library, &id) {
                Ok(result) => Event::Notice(format!(
                    "Measured {:.1} LUFS · ReplayGain {:+.2} dB. Turn on ReplayGain in Settings to use it.",
                    result.integrated_lufs, result.replay_gain_db
                )),
                Err(error) => Event::Error(format!("{error:#}")),
            });
        });
    }
    fn background(&self, job: impl FnOnce() -> Result<String> + Send + 'static) {
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let _ = sender.send(match job() {
                Ok(message) => Event::Notice(message),
                Err(e) => Event::Error(format!("{e:#}")),
            });
        });
    }
    fn nudge_volume(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        // Steps of the slider's place, so each one sounds about as big at any volume.
        let place = (widgets::volume_place(self.playback.volume) + delta).clamp(0., 1.);
        let volume = widgets::volume_gain(place);
        // Shown straight away, so quick steps add up before the player reports back.
        self.playback.volume = volume;
        self.player.send(Command::Volume(volume));
        self.volume
            .update(cx, |s, cx| s.set_value(place, window, cx));
    }
}

impl Drop for AppView {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.next_generation();
        self.persist_settings();
        self.player.shutdown();
    }
}

/// What of the playback state the window shows, apart from the exact position (only its whole
/// seconds, as the time reads): when this changes, the window needs a redraw.
fn shown_playback(p: &needle_core::audio::PlaybackState) -> impl PartialEq + use<> {
    (
        (
            p.current.as_ref().map(|c| c.track.id.clone()),
            p.queue_version,
            p.playing,
            p.position.floor() as i64,
            p.volume.to_bits(),
            p.loading,
            p.sound_loading,
        ),
        (
            p.output.clone(),
            p.output_device.clone(),
            p.output_rate,
            p.output_channels,
            p.error.clone(),
            p.output_notice.clone(),
        ),
        (
            p.repeat,
            p.exclusive,
            p.replay_gain,
            p.album_gain,
            p.loop_range.map(|(a, b)| (a.to_bits(), b.to_bits())),
            p.stems.clone(),
        ),
    )
}

/// The page under the big player, as its own view (see `AppView::page_under_view`).
pub struct PageUnder(WeakEntity<AppView>);

/// The foot bar's loading wave, drawn over the page under (`AppView::foot_wave`): what it
/// draws this frame. Its frames notify only it, so a frame asked by it alone reuses the page.
pub struct WaveTick {
    #[allow(clippy::type_complexity)]
    shown: std::rc::Rc<
        std::cell::RefCell<
            Option<(
                Vec<f32>,
                shape_wave::ShapeFrame,
                shape_wave::ShapeLook,
                std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
            )>,
        >,
    >,
}

impl Render for WaveTick {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown.borrow().clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let Some((heights, frame, look, bounds)) = &shown else {
                    return;
                };
                if let Some(b) = bounds.get() {
                    shape_wave::paint(b, heights, frame, look, window);
                    window.request_animation_frame();
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

/// The seek bar at the page's foot (the floating player's), in the page under.
const FOOT_SEEK: &str = "floating-seek";

impl Render for PageUnder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        bench::PAGE_UNDER_RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0
            .update(cx, |app, cx| app.page_under(window, cx))
            .unwrap_or_else(|_| div())
    }
}

impl AppView {
    /// The page under the big player (the sidebar, the page, the player at the foot), as its
    /// own view. While the big player moves over it (DESIGN part 17) GPUI reuses its layout and
    /// paint from the frame before the motion (the page does not change under it) instead of
    /// building them again in every frame. At rest it is drawn each time, as the rest of the
    /// window is.
    fn page_under_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // Test builds: `NEEDLE_E2E_OLD_PAGE` draws it in the window's own view, as before (for
        // the numbers and pictures before).
        #[cfg(debug_assertions)]
        if std::env::var_os("NEEDLE_E2E_OLD_PAGE").is_some() {
            return div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_col()
                .child(self.page_under(window, cx))
                .into_any_element();
        }
        #[cfg(not(debug_assertions))]
        let _ = window;
        let view = self
            .page_under
            .get_or_insert_with(|| {
                let app = cx.entity().downgrade();
                cx.new(|_| PageUnder(app))
            })
            .clone();
        // At rest it is drawn afresh each frame, its layout and paint kept, so the motion's
        // first frame reuses them too.
        let moving = self.big_moving;
        // A frame the foot bar's wave alone asked for (nothing else changed): the page is
        // reused too, and only the wave over the bar is drawn anew.
        let wave_only = self.shape_frame.get().moving()
            && self
                .wave_tick
                .as_ref()
                .is_some_and(|tick| window.notified_only(tick.entity_id()));
        let view = AnyView::from(view)
            .cached(StyleRefinement::default().size_full())
            .fresh(!moving && !wave_only);
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(view)
            .into_any_element()
    }

    /// What `PageUnder` draws.
    fn page_under(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        #[cfg(debug_assertions)]
        let _part = e2e::Part::new("page under");
        let el = div().size_full().flex().flex_col();
        let p = pal(cx);
        let width = widgets::content_size(window).width;
        let (sidebar, panel_width, show_panel, content_width) = self.page_layout;
        // With Liquid Glass the system draws the cover behind the whole window instead.
        let backdrop = if self.liquid() {
            div().into_any_element()
        } else {
            self.page_backdrop(window, cx)
        };
        // macOS Liquid Glass: one surface (the system draws it, under Needle's
        // layer), with the sidebar, the player, and the side panel floating on it;
        // the player sits beside the sidebar, which runs the window's height.
        let floating = self.floating();
        let on_glass = self.on_glass();
        // Windows and Linux glass: the page floats as a sheet, inset on every
        // side, with the panes' corners.
        let glass_sheet = self.floating_glass();
        let sheet = div()
            .id("sheet")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .flex()
            .overflow_hidden()
            // Elsewhere, the content surface: flush with the window's right edge
            // and the player, one hairline and a rounded corner where it meets
            // the sidebar and title bar, like Windows 11's own apps.
            .when(!on_glass && !glass_sheet, |el| {
                el.rounded_tl(px(if floating { 12. } else { 10. }))
                    .bg(p.canvas)
                    .border_t_1()
                    .border_l_1()
                    .border_color(if p.dark { p.line_soft } else { p.line })
            })
            .when(glass_sheet, |el| {
                // A see-through page (Ambient, or Glass behind the page) has
                // no shadow: GPUI would draw it under the page too.
                let lift = if p.canvas.a > 0.95 {
                    glass::Lift::Low
                } else {
                    glass::Lift::Flat
                };
                glass::edge(el.rounded(px(glass::LARGE)).bg(p.canvas), lift, cx)
            })
            .when(floating && !on_glass && !glass_sheet, |el| el.size_full())
            // macOS Liquid Glass: the page is drawn under the glass, so the
            // floating player shows the songs passing beneath it.
            .when(on_glass, |el| el.size_full().under_glass())
            .child(backdrop)
            .children(self.collection_tint(cx))
            // With the side panel floating over the sheet, the page stops beside it
            // (wide shelves would run on under it).
            .map(|el| {
                if floating && !on_glass && show_panel {
                    el.child(
                        div()
                            .w(px(content_width))
                            .h_full()
                            .flex_shrink_0()
                            .overflow_hidden()
                            .child(self.main(content_width, window, cx)),
                    )
                } else {
                    el.child(self.main(content_width, window, cx))
                }
            })
            .when(show_panel && !floating, |el| {
                el.child(self.panel(panel_width, window, cx))
            })
            // Windows and Linux: the page fades out under the title bar and
            // under the floating player, not a hard cut.
            .when(floating && !on_glass && !cfg!(target_os = "macos"), |el| {
                el.children(self.scroll_edges(cx))
            });
        // The player at the bottom; or, with it in the title bar and the
        // sidebar folded away, the search field there (unless hidden too).
        let player_foot = !self.settings.layout.player_on_top;
        let foot = if player_foot && floating && !on_glass {
            // Needle 2.0: the Mac's floating bar, centred over the page's foot
            // and clear of the side panel.
            let room = f32::from(width) - sidebar - if show_panel { panel_width } else { 0. } - 40.;
            Some(self.floating_player(room, cx).into_any_element())
        } else if player_foot {
            Some(
                self.player_bar(if floating { width - px(sidebar) } else { width }, cx)
                    .into_any_element(),
            )
        } else if !self.settings.layout.search_hidden
            && !self.big
            && self.settings.layout.sidebar_hidden
        {
            // Only with the sidebar folded away: the sidebar has the search
            // field at its top. (Over the big player, the title bar has it.)
            Some(self.search_strip(window, cx).into_any_element())
        } else {
            None
        };
        let row = div()
            .flex_1()
            .min_h_0()
            .flex()
            .bg(p.back)
            .when(sidebar > 0., |el| {
                el.child(self.sidebar(sidebar, window, cx))
            });
        if floating && !on_glass {
            // Needle 2.0 on Windows and Linux: the page is a sheet with one
            // round corner; the side panel floats over its right side and the
            // player over its foot, both frosted.
            let (over, below) = if player_foot {
                (foot, None)
            } else {
                (None, foot)
            };
            // With the player in the title bar, the line being sung sits right
            // under it (at the foot, it is in the floating player): across the
            // window, above the sidebar and the page, so both start at the same
            // height, and on the title bar's own back layer, drawn once (in the
            // page's column it was drawn over the row's: a darker band with
            // glass and Ambient, whose back layer is see-through). Its line
            // stays centred over the page.
            let sung_top = if player_foot {
                None
            } else {
                self.player_lyrics(sidebar, cx)
            };
            // On glass the sheet is inset, and the panel and the player keep
            // to it.
            let inset = if glass_sheet { PAGE_INSET } else { 0. };
            el.children(sung_top).child(
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .relative()
                                .when(glass_sheet, |el| {
                                    el.flex()
                                        .pl(px(PAGE_INSET))
                                        .pr(px(PAGE_INSET))
                                        .pb(px(PAGE_INSET))
                                })
                                .child(sheet)
                                .when(show_panel || self.panel_closing.is_some(), |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .top(px(6. + inset))
                                            .right(px(10. + inset))
                                            .bottom(px(10. + inset))
                                            .child(self.panel_pane(
                                                panel_width,
                                                show_panel,
                                                window,
                                                cx,
                                            )),
                                    )
                                })
                                .children(over.map(|player| {
                                    div()
                                        .absolute()
                                        .left(px(inset))
                                        .right(px(if show_panel {
                                            panel_width + inset
                                        } else {
                                            inset
                                        }))
                                        .bottom(px(14. + inset))
                                        .flex()
                                        .justify_center()
                                        .child(player)
                                })),
                        )
                        .children(below),
                ),
            )
        } else if floating {
            // The page fills the column; the player floats over its foot (the
            // page leaves room to scroll its end out from under it), and the side
            // panel floats beside it.
            let (over, below) = if player_foot {
                (foot, None)
            } else {
                (None, foot)
            };
            el.child(
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .child(div().flex_1().min_w_0().relative().child(sheet).children(
                                    over.map(|player| {
                                        div().absolute().left_0().right_0().bottom_0().child(player)
                                    }),
                                ))
                                .when(show_panel, |el| {
                                    el.child(self.panel_pane(panel_width, true, window, cx))
                                }),
                        )
                        .children(below),
                ),
            )
        } else {
            // Lyrics under the player: at the foot, under it; with the player in
            // the title bar, right under that.
            let lyrics = self.player_lyrics(0., cx);
            let (above, under) = if player_foot {
                (None, lyrics)
            } else {
                (lyrics, None)
            };
            el.children(above)
                .child(row.child(sheet))
                .children(foot)
                .children(under)
        }
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        motion::begin_frame();
        // This frame's wave and rise, the same for the foot bar and the wave drawn over it.
        let current = self.playback.current.as_ref().map(|c| c.track.id.as_str());
        self.shape_frame
            .set(self.shape_motion.frame(current, !motion::enabled(cx)));
        // Test builds: the frame log (when a run asks for it).
        #[cfg(debug_assertions)]
        let _frame = e2e::FrameMark::new();
        #[cfg(debug_assertions)]
        let _part = e2e::Part::new("render");
        #[cfg(debug_assertions)]
        if self.frames_until.is_some_and(|t| Instant::now() < t) {
            window.request_animation_frame();
        }
        self.window_height = f32::from(widgets::content_size(window).height);
        let _slow = bench::Slow::new("render");
        // The artist pictures sweep looks only with online lookups and its setting on, and not
        // while a library scan runs.
        self.picture_sweep.set_allowed(
            self.settings.online_media && self.settings.artist_pictures && self.scan.is_none(),
        );
        self.update_palette(window, cx);
        self.update_glass(window, cx);
        self.update_album_moving();
        if self.page == Page::Settings && let Some(anchor)=self.settings_scroll_request.take(){
            anchor.scroll_to(window,cx);
            let scroll=self.settings_scroll.clone();
            window.on_next_frame(move |w,_|{
                // This scroller lives in a floating sheet below the title bar. GPUI's
                // anchor origin is local to that sheet, while its viewport is absolute.
                scroll.set_offset(point(px(0.),scroll.offset().y-scroll.bounds().origin.y));
                w.refresh();
            });
        }
        if self.page == Page::Settings && self.settings_tab == 0 {
            self.sync_timing_sliders(cx);
        }
        if self.page == Page::Sound || (self.page == Page::Settings && self.settings_tab == 1) {
            self.sync_effect_sliders(cx);
        }
        // A column resize ends when the drag does, wherever the pointer was let go.
        if self.column_resize.is_some() && !cx.has_active_drag() {
            self.finish_column_resize();
        }
        // macOS: menus opened since the last frame show as the system's own.
        self.show_native_menus(window, cx);
        let p = pal(cx);
        let width = widgets::content_size(window).width;
        // A full prompt fits in the title bar. The sidebar has less room.
        let short_hint = !self.settings.layout.sidebar_hidden && (width < px(920.) || self.settings.layout.player_on_top);
        if short_hint!=self.short_search_hint {
            self.short_search_hint=short_hint;
            self.search.update(cx,|s,cx|s.set_placeholder(if short_hint{"Search music"}else{"Search music, artists, albums or lyrics"},window,cx));
        }
        // Folded, the sidebar is a strip of page icons (see `chrome::RAIL`).
        let sidebar = if self.settings.layout.sidebar_hidden {
            // Or gone altogether, with the compact sidebar turned off in Settings.
            if self.settings.layout.compact_sidebar {
                chrome::RAIL
            } else {
                0.
            }
        } else {
            self.settings.layout.sidebar_width.clamp(200., 260.)
        };
        let panel_width = self.settings.layout.inspector_width.clamp(280., 340.) + 16.;
        // The side panel shows when the page keeps at least 360 px beside it, so a narrow
        // window with the sidebar folded away still has room for the queue. Settings keeps
        // more: its tab list and a column its cards fit in (else they run past its edge).
        let least = if self.page == Page::Settings {
            SETTINGS_LEAST
        } else {
            360.
        };
        let show_panel = self.settings.show_inspector
            && f32::from(width) - sidebar - panel_width >= least
            && self.total > 0
            && (self.page.is_tracks() || self.panel != Panel::Details || self.details_here);
        let shown = show_panel.then_some(self.panel);
        if shown != self.panel_shown {
            // Opening, the pane slides in; closing, it slides out over the page, then goes.
            match (self.panel_shown, shown) {
                (None, Some(_)) => {
                    self.panel_opened = (self.panel_opened.0 + 1, Instant::now());
                    self.panel_closing = None;
                }
                (Some(_), None) if !motion::by_key() => {
                    let serial = self.panel_opened.0;
                    self.panel_closing = Some(serial);
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(PANEL_OUT_MS + 20))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            if this.panel_closing == Some(serial) {
                                this.panel_closing = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                }
                _ => {}
            }
            // A change of tab (not the panel opening) fades the new tab in.
            if shown.is_some() && self.panel_shown.is_some() {
                self.panel_tab = (self.panel_tab.0 + 1, Instant::now());
            }
            self.panel_shown = shown;
        }
        // The page and the side panel share one content surface to the right of the sidebar.
        // Windows and Linux glass: the sheet keeps clear of the sidebar and the window's edge.
        let sheet_insets = if self.floating_glass() {
            PAGE_INSET * 2. + 1.
        } else {
            0.
        };
        let content_width = f32::from(width)
            - sidebar
            - if show_panel { panel_width } else { 0. }
            - 1.
            - sheet_insets;
        self.page_layout = (sidebar, panel_width, show_panel, content_width);
        let grain = self.grain(window, cx);
        let ambient_layer = self.ambient_layer(window, cx);
        self.glide_lyrics(window, cx);
        if self.big != self.big_was {
            // Turned around mid-way, it goes on from where it is; from a key (or with Reduce
            // motion) it is there at once.
            let from = self.big_shown_toward(self.big_was);
            self.big_was = self.big;
            self.big_serial += 1;
            let (target, ms) = if self.big {
                (1., BIG_MS)
            } else {
                (0., BIG_OUT_MS)
            };
            let ms = ms as f32 * (target - from).abs();
            self.big_moving = motion::enabled(cx) && !motion::by_key() && ms > 1.;
            self.big_from = (from, Instant::now(), ms);
        }
        if self.big_moving {
            let (_, since, ms) = self.big_from;
            if ms > 0. && since.elapsed().as_secs_f32() * 1000. >= ms {
                self.big_moving = false;
            } else {
                window.request_animation_frame();
            }
        }
        if !self.big && !self.big_moving && !self.immersive {
            self.player_cover.clear(window, cx);
            self.cover_light.clear(window, cx);
            self.player_light.clear(window, cx);
        }
        // The big player grows over the page, under the usual title bar; once open, it fills the
        // window under the title bar, which then carries its buttons. Its contents stay where
        // they are as it moves from one to the other.
        let big_layer = (!self.immersive && (self.big || self.big_moving)).then(|| {
            let body = widgets::content_size(window);
            let bar = if self.big_moving {
                self.title_height(window)
            } else {
                0.
            };
            let (w, h) = (f32::from(body.width), f32::from(body.height) - bar);
            let player = self.big_player(window, cx);
            self.big_reveal(player, w, h, bar, cx)
        });
        let year_story = self.year_story_view(window, cx);
        let (big_over_page, big_under_bar) = if self.big_moving {
            (big_layer, None)
        } else {
            (None, big_layer)
        };
        div()
            .id("needle-app")
            .key_context("Needle")
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, _| {
                if event.button == MouseButton::Left {
                    this.release_seek()
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.release_seek()),
            )
            // A theme file dropped on the window is added and chosen; other files go to the
            // plugin that opens their type.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let mut others = vec![];
                for path in paths.paths() {
                    if path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
                    {
                        this.import_theme(path, window, cx);
                    } else {
                        others.push(path.clone());
                    }
                }
                this.drop_to_plugins(&others);
                cx.notify();
            }))
            .size_full()
            .when(p.back.a >= 1., |el| el.bg(p.canvas))
            .text_color(p.ink)
            .font_family(
                gpui_component::ActiveTheme::theme(&**cx)
                    .font_family
                    .clone(),
            )
            .text_size(px(13.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| this.toggle_playback(cx)))
            .on_action(cx.listener(|this, _: &NextTrack, _, _| this.player.send(Command::Next)))
            .on_action(
                cx.listener(|this, _: &PreviousTrack, _, _| this.player.send(Command::Previous)),
            )
            .on_action(cx.listener(|this, _: &SeekForward, window, cx| {
                if this.menu_key("right", window, cx) || this.crate_key("right", window, cx) {
                    return;
                }
                if this.playback.current.is_some() {
                    this.player
                        .send(Command::Seek(this.playback.position + 10.))
                }
            }))
            .on_action(cx.listener(|this, _: &SeekBackward, window, cx| {
                if this.menu_key("left", window, cx) || this.crate_key("left", window, cx) {
                    return;
                }
                if this.playback.current.is_some() {
                    this.player
                        .send(Command::Seek((this.playback.position - 10.).max(0.)))
                }
            }))
            .on_action(
                cx.listener(|this, _: &VolumeUp, window, cx| this.nudge_volume(0.05, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &VolumeDown, window, cx| {
                    this.nudge_volume(-0.05, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SelectPrevious, window, cx| {
                if !this.menu_key("up", window, cx) {
                    this.move_cursor(-1, false, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &SelectNext, window, cx| {
                if !this.menu_key("down", window, cx) {
                    this.move_cursor(1, false, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &PlayNextSelection, _, _| {
                let selected = this.selected_shared();
                if !selected.is_empty() {
                    this.play_next(selected);
                }
            }))
            .on_action(cx.listener(|this, _: &EnqueueSelection, _, _| {
                let selected = this.selected_shared();
                if !selected.is_empty() {
                    this.enqueue(selected);
                }
            }))
            .on_action(
                cx.listener(|this, _: &ExtendPrevious, _, cx| this.move_cursor(-1, true, cx)),
            )
            .on_action(cx.listener(|this, _: &ExtendNext, _, cx| this.move_cursor(1, true, cx)))
            .on_action(cx.listener(|this, _: &SelectAllTracks, _, cx| {
                this.selection.ids = this.tracks.iter().map(|t| t.id.clone()).collect();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &PlaySelection, window, cx| {
                if this.menu_key("enter", window, cx) || this.crate_key("enter", window, cx) {
                    return;
                }
                let selected = this.selected_shared();
                if selected.len() > 1 {
                    let reason = this.reason(cx);
                    this.play_tracks(selected, &reason);
                } else if this.page == Page::Search {
                    // A song found: the same as a press on its row.
                    let at = this.selection.cursor.unwrap_or(0);
                    if let Some(id) = this.tracks.get(at).map(|t| t.id.clone()) {
                        this.play_found(&id);
                    }
                } else {
                    this.play_view(this.selection.cursor.unwrap_or(0), false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &EditTags, window, cx| this.edit_tags(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleFavorite, _, cx| {
                motion::key_started();
                let mut rating = 0;
                let ids: Vec<String> = this
                    .selected_rows()
                    .map(|t| {
                        if t.rating < 4 {
                            rating = 5;
                        }
                        t.id.clone()
                    })
                    .collect();
                this.set_rating(&ids, rating);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                motion::key_started();
                this.toggle_sidebar();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleQueue, _, cx| {
                motion::key_started();
                this.toggle_panel(Panel::Queue);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleLyrics, _, cx| {
                motion::key_started();
                this.toggle_panel(Panel::Lyrics);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| {
                motion::key_started();
                this.go_back(window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| {
                motion::key_started();
                this.go_forward(window, cx)
            }))
            // The mouse's side buttons, heard before anything under the pointer can keep them.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                // What a click starts may move (a key's change shows at once).
                motion::mouse_started();
                match event.button {
                    MouseButton::Navigate(NavigationDirection::Back) => this.mouse_back(window, cx),
                    MouseButton::Navigate(NavigationDirection::Forward) => {
                        this.go_forward(window, cx);
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                motion::key_started();
                if this.palette.open {
                    this.close_palette(window, cx)
                } else {
                    this.open_palette(window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleBigPlayer, _, cx| {
                motion::key_started();
                this.big = !this.big;
                cx.notify();
            }))
            .on_action(
                cx.listener(|this, _: &OpenMiniPlayer, window, cx| this.open_mini(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleImmersive, window, cx| {
                motion::key_started();
                let on = !this.immersive;
                this.set_immersive(on, window, cx);
            }))
            .on_action(|_: &FocusNext, window, _| window.focus_next())
            .on_action(|_: &FocusPrevious, window, _| window.focus_prev())
            .on_action(cx.listener(|this, GoTo(index): &GoTo, window, cx| {
                motion::key_started();
                let page = match index {
                    0 => Page::Home,
                    1 => Page::Songs,
                    2 => Page::Albums,
                    3 => Page::Artists,
                    4 => Page::Favorites,
                    5 => Page::Recent,
                    6 => Page::History,
                    _ => Page::Settings,
                };
                this.navigate(page, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                motion::key_started();
                // With the search field hidden, the command palette searches instead.
                if this.settings.layout.search_hidden {
                    this.open_palette(window, cx);
                } else {
                    this.search.update(cx, |s, cx| s.focus(window, cx))
                }
            }))
            .on_action(
                cx.listener(|this, _: &ImportFolder, window, cx| this.import_folder(window, cx)),
            )
            .on_action(cx.listener(|this, _: &EscapePanel, window, cx| {
                motion::key_started();
                // A song of Up next held: it goes back to its place.
                if this.cancel_queue_drag(window, cx) {
                    return;
                }
                if this.immersive {
                    this.set_immersive(false, window, cx);
                    return;
                }
                // The big player's More closes first, then the player.
                if this.big && this.big_opts.more.is_some() {
                    this.close_big_more();
                } else if this.big {
                    this.big = false;
                } else if this.editor.take().is_some() || this.add_songs.take().is_some() {
                    // Esc closes the playlist window.
                } else if this.menu.take().is_none() && !this.editing {
                    if !this.search_text(cx).is_empty() {
                        this.search.update(cx, |s, cx| s.set_value("", window, cx));
                        this.refresh(cx);
                    } else {
                        this.selection = Selection::default();
                    }
                }
                this.editing = false;
                window.focus(&this.focus);
                cx.notify();
            }))
            // macOS glass goes when its part does (the parts set it while they paint).
            .map(|el| {
                let floating = self.floating();
                // Behind the glass and the page: the music's colours, or the page's colour.
                window.set_glass_backdrop(self.liquid().then(|| self.glass_backdrop(cx)));
                if !floating || sidebar <= 0. {
                    window.set_glass_region("sidebar", None);
                }
                if !floating || self.settings.layout.player_on_top {
                    window.set_glass_region("player", None);
                }
                if !floating || !show_panel {
                    window.set_glass_region("panel", None);
                }
                el
            })
            // The title bar must stay outside the focusable body: a focusable element under the
            // pointer consumes the mouse-down, and Windows then never starts a drag, resize, or
            // maximize from the title bar.
            .children(ambient_layer)
            .children(big_under_bar)
            .when(!self.immersive, |el| {
                el.child(self.title_bar(sidebar, window, cx))
            })
            .child(
                div()
                    .id("needle-body")
                    .track_focus(&self.focus)
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .relative()
                    .child({
                        let cell = self.body_bounds.clone();
                        canvas(move |bounds, _, _| cell.set(Some(bounds)), |_, _, _, _| {})
                            .absolute()
                            .size_full()
                    })
                    .when(self.immersive, |el| {
                        el.child(self.immersive_view(window, cx))
                    })
                    .when(!self.immersive && (!self.big || self.big_moving), |el| {
                        el.child(self.page_under_view(window, cx))
                            .child(self.foot_wave(cx))
                    })
                    .children(big_over_page),
            )
            .children(grain)
            .children(self.toast(cx))
            .children(self.menu_scroll_listener(cx))
            .children(self.track_menu(window, cx))
            .children(self.playlist_menu_view(cx))
            .children(self.group_menu_view(window, cx))
            .children(self.collections_menu_view(cx))
            .children(self.player_menu_view(cx))
            .children(self.big.then(|| self.big_more_view(window, cx)).flatten())
            .children(self.header_menu_view(cx))
            .children(self.pick_menu_view(cx))
            .children(self.blend_menu_view(cx))
            .children(self.speaker_menu_view(cx))
            .children(self.tool_pane_view(cx))
            .children(self.palette_view(cx))
            .children(self.welcome_view(window, cx))
            .children(self.whats_new_view(window, cx))
            .children(self.playlist_editor_view(window, cx))
            .children(self.add_songs_view(window, cx))
            .children(self.asking_view(cx))
            .children(self.year_menu_view(cx))
            .children(year_story)
    }
}

/// A plain line that ends as a sentence.
fn sentence_of(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
mod collection_tests {
    #[test]
    fn added_collections_have_working_rules() {
        for (key, _, _, rule) in super::MORE_COLLECTIONS {
            assert!(
                needle_core::query::compile(rule, 0).is_ok(),
                "{key}: {rule}"
            );
        }
    }
}

#[cfg(test)]
mod details_tests {
    use super::details_item;
    use needle_core::catalogue::{CatalogueSong, ItemSource, SourceKind, song_track};
    use std::collections::HashSet;

    fn source_song(id: &str, title: &str) -> needle_core::model::Track {
        song_track(&CatalogueSong {
            source: ItemSource {
                id: "sample".into(),
                name: "Sample".into(),
                mark: None,
                kind: SourceKind::Catalogue,
            },
            id: id.into(),
            title: title.into(),
            ..Default::default()
        })
    }

    /// The owner's case: a source song picked on an album page, then another page, another
    /// song played from it: Details shows the second, not the first pick.
    #[test]
    fn details_follow_the_next_source_item() {
        let (first, second) = (
            source_song("s1", "Celebration"),
            source_song("s2", "Made My Night"),
        );
        assert_ne!(first.id, second.id);
        // Picked in a list: that one.
        let picked = HashSet::from([first.id.clone()]);
        let shown = details_item(Some(&first), &picked, false, None);
        assert_eq!(shown.map(|t| &t.title), Some(&first.title));
        // Another page (the selection cleared), the second plays from a press there.
        let shown = details_item(Some(&first), &HashSet::new(), false, Some(&second));
        assert_eq!(shown.map(|t| &t.title), Some(&second.title));
        // Picked one after the other in a list: the second.
        let picked = HashSet::from([second.id.clone()]);
        let shown = details_item(Some(&second), &picked, false, Some(&first));
        assert_eq!(shown.map(|t| &t.title), Some(&second.title));
        // Still picked while the next song plays on its own: the pick stays.
        let picked = HashSet::from([first.id.clone()]);
        let shown = details_item(Some(&first), &picked, false, Some(&second));
        assert_eq!(shown.map(|t| &t.title), Some(&first.title));
        // Its tags open: it stays, whatever is picked or plays.
        let shown = details_item(Some(&first), &HashSet::new(), true, Some(&second));
        assert_eq!(shown.map(|t| &t.title), Some(&first.title));
    }
}

#[cfg(test)]
mod album_order_tests {
    use super::{Page, column_sorted};
    use needle_core::{database::Library, model::Track};

    /// A compilation over two discs: three track artists, the artists not in track order.
    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let rows = [
            ("a", 1, 1, "Zed", "One"),
            ("b", 1, 2, "Alma", "Two"),
            ("c", 1, 3, "Moss", "Three"),
            ("d", 2, 1, "Moss", "Four"),
            ("e", 2, 2, "Alma", "Five"),
            ("f", 2, 3, "Zed", "Six"),
        ];
        for (id, disc, number, artist, title) in rows {
            library
                .upsert(&Track {
                    id: id.into(),
                    path: format!("C:/music/{id}.flac"),
                    title: title.into(),
                    artist: artist.into(),
                    album: "Since We Met".into(),
                    album_artist: "Various Artists".into(),
                    disc,
                    track_number: number,
                    duration: 200.,
                    format: "FLAC".into(),
                    ..Default::default()
                })
                .unwrap();
        }
        (dir, library)
    }

    fn titles(library: &Library, rule: &str) -> Vec<String> {
        library
            .search(rule)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect()
    }

    fn album() -> Page {
        Page::Album {
            album: "Since We Met".into(),
            artist: "Various Artists".into(),
            query: "album_artist = \"Various Artists\" and album = \"Since We Met\"".into(),
        }
    }

    const IN_ORDER: [&str; 6] = ["One", "Two", "Three", "Four", "Five", "Six"];

    /// An album lists (and plays: the same rule) by disc and track, not by track artist.
    #[test]
    fn an_album_lists_by_disc_and_track() {
        let (_dir, library) = library();
        assert_eq!(titles(&library, &album().base()), IN_ORDER);
    }

    /// A column sort whose values are all equal (one format, one length) keeps disc and track
    /// order under it; one that differs puts the column first.
    #[test]
    fn a_column_sort_keeps_disc_and_track_for_ties() {
        let (_dir, library) = library();
        let base = album().base();
        for field in ["format", "duration"] {
            for descending in [false, true] {
                assert_eq!(
                    titles(&library, &column_sorted(&base, field, descending)),
                    IN_ORDER,
                    "{field} desc={descending}"
                );
            }
        }
        // By artist: Alma's, Moss's, Zed's songs, each in disc and track order.
        assert_eq!(
            titles(&library, &column_sorted(&base, "artist", false)),
            ["Two", "Five", "Three", "Four", "One", "Six"]
        );
    }
}
