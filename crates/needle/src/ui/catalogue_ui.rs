//! Catalogue sources in the app (Apple Music, and plugins that are catalogues): what each finds
//! in Search, one group per source; their albums and playlists in Needle's own album and
//! playlist pages, their artists in an artist page; "Add to library"; a source's home shelves;
//! radio from a song where the source has one. Covers come as links and are kept in
//! `artwork/catalogue`.
use super::{
    AppView, Event, Page, QueueItem, pal,
    widgets::{cover, display, faint, glyph, heading, meta},
};
use gpui::{prelude::*, *};
use gpui_component::button::ButtonVariants;
use needle_core::{
    catalogue::{
        self, AlbumPage, ArtistPage, CatalogueAlbum, CatalogueArtist, CataloguePlaylist,
        CatalogueSong, CatalogueVideo, HomePage, Kind, PlaylistPage, Seed, SourceResults,
    },
    model::{SharedTrack, Track},
};
use std::sync::Arc;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Mutex, OnceLock, mpsc},
    time::Duration,
};

/// The longest a library album's rows wait for its other songs before they show.
const HOLD: Duration = Duration::from_millis(1500);

/// How long typing pauses before the sources are asked.
const WAIT: Duration = Duration::from_millis(450);
/// What Search shows of each source.
const SONGS: usize = 4;
const TILES: usize = 12;
/// Search's tile (as the library's own in Search), and Home's.
const TILE: f32 = 150.;
const HOME_TILE: f32 = 164.;
/// A video's tile: as wide as it is, 16 by 9.
pub const VIDEO_TILE: f32 = 240.;
/// A source's shelves on Home: its recently played and its first picks.
const HOME_SHELVES: usize = 3;

/// Which page of a source.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum CatKind {
    Album,
    Playlist,
    Artist,
}

/// A source's page, as it came.
#[derive(Clone, Debug)]
pub enum Opened {
    Album(AlbumPage),
    Playlist(PlaylistPage),
    Artist(ArtistPage),
}

impl Opened {
    pub fn songs(&self) -> &[CatalogueSong] {
        match self {
            Opened::Album(a) => &a.songs,
            Opened::Playlist(p) => &p.songs,
            Opened::Artist(a) => &a.songs,
        }
    }

    /// The page's rows: a playlist's songs and music videos in one list, in its own order (a
    /// video is a row like a song and plays as a video item); else its songs.
    pub fn tracks(&self) -> Vec<Track> {
        match self {
            Opened::Playlist(p) if !p.rows.is_empty() => playlist_tracks(p),
            _ => self.songs().iter().map(track_of).collect(),
        }
    }
}

/// A playlist page's rows as tracks, in the playlist's order (its videos as video items).
pub fn playlist_tracks(page: &catalogue::PlaylistPage) -> Vec<Track> {
    if page.rows.is_empty() {
        return page.songs.iter().map(track_of).collect();
    }
    page.rows
        .iter()
        .map(|row| match row {
            catalogue::PlaylistRow::Song(song) => track_of(song),
            catalogue::PlaylistRow::Video(video) => catalogue::video_track(video),
        })
        .collect()
}

/// The most pages of a source playlist read when it opens (each is one request).
const PLAYLIST_PAGES: u32 = 10;

/// A source playlist, all of it (up to [`PLAYLIST_PAGES`]): its pages' rows, songs and videos
/// one after another; a later page that does not come leaves the ones before.
fn whole_playlist(
    s: &dyn catalogue::Catalogue,
    id: &str,
) -> anyhow::Result<catalogue::PlaylistPage> {
    let mut page = s.playlist(id, 0)?;
    let mut next = 1;
    while page.more && next < PLAYLIST_PAGES {
        let Ok(more) = s.playlist(id, next) else {
            break;
        };
        page.rows.extend(more.rows);
        page.songs.extend(more.songs);
        page.videos.extend(more.videos);
        page.unavailable = more.unavailable;
        page.more = more.more;
        next += 1;
    }
    Ok(page)
}

/// What a source's tile shows and does.
struct Tile {
    title: String,
    subtitle: String,
    cover: String,
    round: bool,
    /// A video's tile: its picture 16 by 9, `size` wide.
    wide: bool,
    size: f32,
    /// Where a press goes (none: the press plays, as a song's tile does).
    open: Option<Page>,
    play: TilePlay,
}

/// What a tile's play button plays.
#[derive(Clone)]
enum TilePlay {
    /// A source's album, playlist, or artist: asked for its songs, then played.
    Page(Page),
    /// These songs, from this one.
    Songs(Vec<CatalogueSong>, usize, String),
    /// These videos, from this one.
    Videos(Vec<CatalogueVideo>, usize, String),
}

pub enum Msg {
    /// A search began (its number): the sources asked, in the core's order.
    Searching(u64, Vec<catalogue::CatalogueInfo>),
    /// One source's answer to a search (its number).
    SearchOne(u64, SourceResults),
    Opened(Page, Result<Box<Opened>, String>),
    /// A cover came: draw again.
    Art,
    Home(Vec<(catalogue::CatalogueInfo, HomeAnswer)>),
    Added(Result<usize, String>),
    Radio(Result<Vec<CatalogueSong>, String>, String),
    /// The rest of a library artist from each source (its name, the sources' pages, cut to
    /// what is not in the library).
    More(String, Vec<catalogue::ArtistPage>),
    /// The songs of a library album that are not in the library yet.
    /// The album's songs not in the library, and the album's own places (track, disc) of
    /// the library's rows (by their lower-case title).
    AlbumRest(Page, Vec<CatalogueSong>, Vec<(String, i64, i64)>),
    /// The source index was read again.
    Sources(Box<super::marks::SourceIndex>, u64),
    /// A tile's play button: its songs, and why they play.
    Play(Result<Vec<CatalogueSong>, String>, String),
    /// A source playlist to play from its tile: all its rows (songs and videos), in order.
    PlayList(Result<Box<catalogue::PlaylistPage>, String>, String),
    /// Draw again after this long (a wait that ends by time).
    Redraw(Duration),
}

/// The app's catalogue state.
#[derive(Default)]
pub struct CatState {
    pub search: Vec<SourceResults>,
    pub search_gen: u64,
    pub searched: String,
    /// The open source page and what it holds.
    pub opened: Option<(Page, Opened)>,
    pub opened_error: Option<String>,
    /// Each source's home shelves (for Home): the last good ones (a failed or resting reload
    /// keeps them).
    pub home: Vec<(catalogue::CatalogueInfo, HomePage)>,
    /// Each source's line above its shelves when its last reload did not come: it rests (until
    /// when), or it failed (its sentence; a press tries again).
    pub home_lines: std::collections::HashMap<String, HomeLine>,
    pub home_asked: Option<std::time::Instant>,
    /// Whether a source's song is in the library (asked once per song; forgotten when the
    /// library changes).
    pub in_library: std::cell::RefCell<std::collections::HashMap<String, bool>>,
    /// Search's source groups opened with "All N": (source, "songs" | "albums" | ...).
    pub expanded: HashSet<(String, &'static str)>,
    /// The Search page's width when last drawn, for how many tiles fit in one row.
    pub search_width: std::cell::Cell<f32>,
    /// Where each library album and artist is from (for their tiles' marks).
    pub sources: std::rc::Rc<super::marks::SourceIndex>,
    pub sources_read: Option<std::time::Instant>,
    pub sources_revision: Option<u64>,
    /// The rest of the open library artist from each source (part 10).
    pub more: Option<(String, Vec<catalogue::ArtistPage>)>,
    /// The songs of the open library album that are not in the library yet.
    pub album_rest: Option<(Page, Vec<CatalogueSong>)>,
    /// A library album that is asking a source for its other songs: its rows wait (the list
    /// is drawn once, whole), at most 1.5 s, then show with a quiet line until the answer.
    pub album_hold: Option<(Page, std::time::Instant)>,
    /// When the open source page's answer came: its rows fade in once.
    pub arrived: Option<(Page, std::time::Instant)>,
    /// Search: the sources whose answer to the newest search is still out, and when they
    /// were asked (their placeholders show after `PLACE_AFTER`).
    pub waiting: Vec<catalogue::CatalogueInfo>,
    pub search_started: Option<std::time::Instant>,
    /// The sources that answered the newest search (a late list does not wait for them).
    pub answered: HashSet<String>,
    /// What each source's last answer had (its placeholder has that size).
    pub shapes: std::collections::HashMap<String, Shape>,
}

/// What a source's group in Search had: how many song rows, and which parts after them.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub songs: usize,
    pub parts: Vec<&'static str>,
}

impl Default for Shape {
    /// Before a source's first answer: its rows and one row of albums.
    fn default() -> Self {
        Self {
            songs: SONGS,
            parts: vec!["albums"],
        }
    }
}

impl Shape {
    fn of(results: &catalogue::SearchResults) -> Self {
        let videos = super::video_ui::offered() && !results.videos.is_empty();
        let parts = [
            ("videos", videos),
            ("albums", !results.albums.is_empty()),
            ("artists", !results.artists.is_empty()),
            ("playlists", !results.playlists.is_empty()),
        ]
        .into_iter()
        .filter_map(|(kind, has)| has.then_some(kind))
        .collect();
        Self {
            songs: results.songs.len().min(SONGS),
            parts,
        }
    }
}

/// A source's answer slower than this shows placeholders in its group's place until it comes.
const PLACE_AFTER: Duration = Duration::from_millis(300);

/// Search's arrivals: what is new comes in once, together (a short fade with a small rise;
/// with Reduce motion the plain fade). What stays from the answer before stays still: its
/// fade is keyed by what it is, and it is already done.
pub(super) fn arrive<E: IntoElement + Styled + 'static>(
    element: E,
    key: impl std::hash::Hash,
    cx: &App,
) -> AnyElement {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    super::motion::fade(
        element,
        ElementId::Integer(h.finish()),
        150,
        cx,
        |el, f, m| el.opacity(f).relative().top(px(5. * (1. - m))),
    )
}

/// The order of a search's groups: the answers already shown keep their places, a new one
/// comes after them (never above or between rows shown).
fn place_answer(groups: &mut Vec<SourceResults>, answer: SourceResults) {
    match groups.iter().position(|g| g.source.id == answer.source.id) {
        Some(at) => groups[at] = answer,
        None => groups.push(answer),
    }
}

/// What a tile already said of a source's album or playlist, for its page's header while the
/// source's answer comes: its title, artist or owner, cover link, year, and source.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub title: String,
    pub by: String,
    pub cover: String,
    pub year: i64,
    pub source: catalogue::ItemSource,
    pub playlist: bool,
}

/// Previews by (source, kind, id).
type Previews = std::collections::HashMap<(String, CatKind, String), Preview>;
static PREVIEWS: Mutex<Option<Previews>> = Mutex::new(None);

/// Keep what lists said of albums and playlists, for their pages' headers while they load.
pub fn remember_previews(albums: &[CatalogueAlbum], playlists: &[CataloguePlaylist]) {
    let mut all = PREVIEWS.lock().unwrap_or_else(|e| e.into_inner());
    let map = all.get_or_insert_with(Default::default);
    if map.len() > 4000 {
        map.clear();
    }
    for a in albums {
        map.insert(
            (a.source.id.clone(), CatKind::Album, a.id.clone()),
            Preview {
                title: a.title.clone(),
                by: a.artist.clone(),
                cover: a.cover.clone(),
                year: a.year,
                source: a.source.clone(),
                playlist: false,
            },
        );
    }
    for l in playlists {
        map.insert(
            (l.source.id.clone(), CatKind::Playlist, l.id.clone()),
            Preview {
                title: l.title.clone(),
                by: l.owner.clone(),
                cover: l.cover.clone(),
                year: 0,
                source: l.source.clone(),
                playlist: true,
            },
        );
    }
}

/// An album's cover link, by what the source's lists said of it.
pub fn album_cover_link(source: &str, album_id: &str) -> Option<String> {
    if album_id.is_empty() {
        return None;
    }
    PREVIEWS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&(source.to_string(), CatKind::Album, album_id.to_string()))
        .map(|p| p.cover.clone())
        .filter(|c| !c.is_empty())
}

fn preview_of(page: &Page) -> Option<Preview> {
    let Page::Catalogue {
        source, kind, id, ..
    } = page
    else {
        return None;
    };
    PREVIEWS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&(source.clone(), *kind, id.clone()))
        .cloned()
}

// ---- Covers ---------------------------------------------------------------------------

struct Covers {
    folder: PathBuf,
    asked: Mutex<HashSet<String>>,
    queue: Mutex<mpsc::Sender<String>>,
}

static COVERS: OnceLock<Covers> = OnceLock::new();

fn cover_file(folder: &std::path::Path, url: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    folder.join(format!("{:016x}.img", h.finish()))
}

/// The web client of the covers: ONE for the run (each cover from a host it asked before reuses
/// that connection and its TLS).
fn covers_client() -> Option<reqwest::blocking::Client> {
    static CLIENT: std::sync::LazyLock<Option<reqwest::blocking::Client>> =
        std::sync::LazyLock::new(|| {
            needle_core::tls::client_builder()
                .timeout(Duration::from_secs(20))
                .build()
                .ok()
        });
    CLIENT.clone()
}

/// Start the cover fetcher (once): covers are fetched one at a time, and each that comes
/// redraws the window.
pub fn start_covers(directory: &std::path::Path, sender: crossbeam_channel::Sender<Event>) {
    let folder = directory.join("artwork").join("catalogue");
    let _ = std::fs::create_dir_all(&folder);
    let (tx, rx) = mpsc::channel::<String>();
    let into = folder.clone();
    std::thread::Builder::new()
        .name("catalogue-covers".into())
        .spawn(move || {
            let Some(client) = covers_client() else {
                return;
            };
            for url in rx {
                let file = cover_file(&into, &url);
                if file.is_file() {
                    continue;
                }
                // Debug test runs: the hard stop for requests to a real service.
                let Ok(number) = needle_core::request_cap::ask("cover", &url) else {
                    continue;
                };
                let asked_at = std::time::Instant::now();
                let Ok(response) = client.get(&url).send() else {
                    needle_core::request_cap::answered(
                        number, "cover", &url, "", None, 0, asked_at,
                    );
                    continue;
                };
                needle_core::request_cap::answered(
                    number,
                    "cover",
                    &url,
                    "",
                    Some(response.status().as_u16()),
                    response.content_length().unwrap_or(0),
                    asked_at,
                );
                if !response.status().is_success() {
                    continue;
                }
                let Ok(bytes) = response.bytes() else {
                    continue;
                };
                if bytes.len() > 16 * 1024 * 1024 || image::guess_format(&bytes).is_err() {
                    continue;
                }
                let part = file.with_extension("part");
                if std::fs::write(&part, &bytes).is_ok() && std::fs::rename(&part, &file).is_ok() {
                    let _ = sender.send(Event::Catalogue(Msg::Art));
                }
            }
        })
        .ok();
    let _ = COVERS.set(Covers {
        folder,
        asked: Mutex::new(HashSet::new()),
        queue: Mutex::new(tx),
    });
}

/// The cover on this computer for a link, or `None` while it is fetched (it is asked once).
pub fn cover_path(url: &str) -> Option<String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let covers = COVERS.get()?;
    let file = cover_file(&covers.folder, url);
    if file.is_file() {
        return Some(file.to_string_lossy().into_owned());
    }
    let first = covers
        .asked
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(url.to_string());
    if first {
        let _ = covers
            .queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(url.to_string());
    }
    None
}

/// A library track for a source's song (not stored), with its cover when it is here.
/// A partly added album's rows made even (one rule for every row): each library row takes
/// the album's own track number and disc from the source's listing (`places`); a row with no
/// year takes the album's year (the one most of its rows give); a source row with no format
/// takes the format another row of the same source gives. Only the page's rows change, not
/// the library.
fn even_album_rows(tracks: &mut [SharedTrack], places: &[(String, i64, i64)]) {
    for track in tracks.iter_mut() {
        let title = track.title.trim().to_lowercase();
        if let Some((_, number, disc)) = places.iter().find(|(t, _, _)| *t == title) {
            track.track_number = *number;
            if *disc > 0 {
                track.disc = *disc;
            }
        }
    }
    let mut years: std::collections::HashMap<i64, usize> = Default::default();
    for track in tracks.iter().filter(|t| t.year > 0) {
        *years.entry(track.year).or_default() += 1;
    }
    let year = years
        .into_iter()
        .max_by_key(|(y, n)| (*n, *y))
        .map(|(y, _)| y);
    let formats: Vec<(String, SharedTrack)> = tracks
        .iter()
        .filter(|t| !t.format.is_empty())
        .filter_map(|t| Some((t.source()?.0.to_string(), t.clone())))
        .collect();
    for track in tracks.iter_mut() {
        if track.year <= 0
            && let Some(year) = year
        {
            track.year = year;
        }
        if track.format.is_empty()
            && let Some((_, from)) = track
                .source()
                .and_then(|(id, _)| formats.iter().find(|(s, _)| s == id))
        {
            track.format = from.format.clone();
            if track.bitrate <= 0 {
                track.bitrate = from.bitrate;
            }
            if track.sample_rate <= 0 {
                track.sample_rate = from.sample_rate;
            }
            if track.bit_depth <= 0 {
                track.bit_depth = from.bit_depth;
            }
        }
    }
}

pub fn track_of(song: &CatalogueSong) -> Track {
    let mut track = catalogue::song_track(song);
    track.artwork = cover_path(&song.cover);
    remember_ids(&track.id, song);
    remember_playable(&track.id, song.playable);
    track
}

/// What a source answered for Home.
#[derive(Clone, Debug)]
pub enum HomeAnswer {
    Shelves(HomePage),
    /// No shelves from it.
    Empty,
    /// It asked Needle to wait this many seconds (not asked now).
    Resting(u64),
    /// It did not answer (its sentence).
    Failed(String),
}

/// A source's line on Home when its last reload did not come.
#[derive(Clone, Debug)]
pub enum HomeLine {
    /// "<name> asked Needle to wait. Try again in N s." until then.
    Resting(String, std::time::Instant),
    Failed(String),
}

/// A source's songs that are not out yet (`playable` false), by their track id: greyed, a
/// press does not start them, Play and Shuffle leave them out.
static NOT_OUT: std::sync::LazyLock<Mutex<Arc<HashSet<String>>>> =
    std::sync::LazyLock::new(Default::default);

fn remember_playable(track_id: &str, playable: bool) {
    let mut all = NOT_OUT.lock().unwrap_or_else(|e| e.into_inner());
    let set = Arc::make_mut(&mut all);
    if playable {
        set.remove(track_id);
    } else {
        set.insert(track_id.to_string());
    }
}

/// Whether a source's song is not out yet (it cannot play).
pub fn not_out(track_id: &str) -> bool {
    NOT_OUT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(track_id)
}

/// One view of release status for an entire queue, without locking for every song.
pub(super) fn unreleased_ids() -> Arc<HashSet<String>> {
    NOT_OUT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// A source's songs that can play, in their order; a press on one not out yet starts none.
fn playable_from(songs: &[CatalogueSong], start: usize) -> Option<(Vec<CatalogueSong>, usize)> {
    if songs.get(start).is_some_and(|s| !s.playable) {
        return None;
    }
    let before = songs[..start.min(songs.len())]
        .iter()
        .filter(|s| s.playable)
        .count();
    let list: Vec<CatalogueSong> = songs.iter().filter(|s| s.playable).cloned().collect();
    (!list.is_empty()).then(|| {
        let at = before.min(list.len() - 1);
        (list, at)
    })
}

/// What an album is, for its tile's line: "Single", "EP", "Compilation" (an album says none).
fn release_label(release: &str) -> Option<&'static str> {
    match release {
        "single" => Some("Single"),
        "ep" => Some("EP"),
        "compilation" => Some("Compilation"),
        _ => None,
    }
}

/// A source's song's artist and album ids on its source, by its track id, for the links to its
/// artist and album pages (the library's track has no place for them).
static SONG_IDS: Mutex<Option<std::collections::HashMap<String, (String, String)>>> =
    Mutex::new(None);

fn remember_ids(track_id: &str, song: &CatalogueSong) {
    SONG_IDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(Default::default)
        .insert(
            track_id.to_string(),
            (song.artist_id.clone(), song.album_id.clone()),
        );
}

fn song_ids(track_id: &str) -> Option<(String, String)> {
    SONG_IDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(track_id)
        .cloned()
}

/// "Open in <source>": the words and an item's own page on its source's service, when the
/// source gave one (https only: the core checked it, and it is checked again here).
pub fn open_in(source_name: &str, url: &str) -> Option<(String, String)> {
    let url = catalogue::web_url(url);
    (!url.is_empty()).then(|| (format!("Open in {source_name}"), url))
}

/// "Open in <source>" for a song or video row (its source and its own page).
pub fn track_page(track: &Track) -> Option<(String, String)> {
    let url = track.catalogue.as_ref()?.web_url.clone();
    let source = catalogue::source_of(track)?;
    open_in(&source.name, &url)
}

/// The menu row for it: the system's browser opens the page.
pub fn open_in_entry(page: Option<(String, String)>) -> Option<super::menus::Entry> {
    let (label, url) = page?;
    Some(super::menus::Entry::item(
        "external",
        label,
        None,
        move |_, _, cx| cx.open_url(&url),
    ))
}

/// What a source's album or playlist page shows in its header.
pub struct SourceHeader {
    /// A track that stands for the cover, the artist line, and the year.
    pub cover: Track,
    pub songs: Vec<CatalogueSong>,
    pub source: catalogue::ItemSource,
    /// Where the artist line goes (none for a playlist's owner).
    pub artist_page: Option<Page>,
    /// A playlist (it shows as the library's playlists do).
    pub playlist: bool,
    /// "Open in <source>" for the album or playlist itself.
    pub page: Option<(String, String)>,
    /// The source's answer has not come yet: the header is what its tile said.
    pub loading: bool,
}

/// A video's wide picture, `width` wide and 16 by 9: the cover's own parts (its plain tile while
/// it comes, its corners), cut to fill.
fn wide_cover(path: Option<&str>, seed: &str, width: f32, cx: &App) -> AnyElement {
    let p = pal(cx);
    let (w, h) = (px(width), px(width * 9. / 16.));
    let radius = px(8.);
    match path.and_then(|path| super::thumbs::for_size(path, width)) {
        Some(file) => div()
            .w(w)
            .h(h)
            .flex_shrink_0()
            .rounded(radius)
            .overflow_hidden()
            .bg(p.raised)
            .child(
                img(file)
                    .size_full()
                    .rounded(radius)
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element(),
        None if path.is_some() => div()
            .w(w)
            .h(h)
            .flex_shrink_0()
            .rounded(radius)
            .bg(p.raised)
            .into_any_element(),
        None => super::widgets::generated_cover(seed, width, false, &p)
            .h(h)
            .rounded(radius)
            .overflow_hidden()
            .into_any_element(),
    }
}

/// A music video's row in a list (a playlist holds videos): its wide picture, `height` tall.
pub(super) fn video_row_cover(track: &Track, height: f32, cx: &App) -> AnyElement {
    let path = track.artwork.as_deref().and_then(|art| {
        if art.starts_with("https://") || art.starts_with("http://") {
            cover_path(art)
        } else {
            Some(art.to_string())
        }
    });
    wide_cover(
        path.as_deref(),
        &seed(&track.title, &track.artist),
        height * 16. / 9.,
        cx,
    )
}

fn seed(title: &str, by: &str) -> String {
    format!("{title}{by}")
}

impl CatState {
    /// Record the requested text before the debounce. Typing A → AB → A must
    /// invalidate AB even when the last completed request also read A.
    pub(super) fn request_search(&mut self, query: &str) -> bool {
        if query == self.searched {
            return false;
        }
        query.clone_into(&mut self.searched);
        self.search_gen += 1;
        self.search.clear();
        self.waiting.clear();
        self.expanded.clear();
        self.answered.clear();
        self.search_started = None;
        !query.is_empty()
    }
}

impl AppView {
    // ---- Search ----

    /// After the search text changed: ask every catalogue source once typing pauses.
    pub(super) fn search_catalogues(&mut self, cx: &mut Context<Self>) {
        let query = self.search_text(cx);
        if !self.cat.request_search(&query) {
            return;
        }
        let generation = self.cat.search_gen;
        let (host, sender) = (self.plugins.clone(), self.sender.clone());
        // The placeholders' clock starts when the sources are asked (once typing pauses,
        // `WAIT`): a source out for `PLACE_AFTER` shows its placeholders, a faster one none.
        {
            let (host, sender) = (host.clone(), sender.clone());
            std::thread::spawn(move || {
                let infos = searching(&host).iter().map(|s| s.info()).collect();
                let _ = sender.send(Event::Catalogue(Msg::Searching(generation, infos)));
            });
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            let still = this
                .update(cx, |this, _| {
                    let still = this.page == Page::Search && this.cat.search_gen == generation;
                    if still {
                        this.cat.search_started = Some(std::time::Instant::now());
                    }
                    still
                })
                .unwrap_or(false);
            if !still {
                return;
            }
            std::thread::spawn(move || {
                // Each source answers on its own: a slow one does not hold back the others.
                for source in searching(&host) {
                    let (sender, query) = (sender.clone(), query.clone());
                    std::thread::spawn(move || {
                        let answer = SourceResults {
                            source: source.info(),
                            results: source
                                .search(&query, &Kind::ALL, 0)
                                .map_err(|e| format!("{e:#}")),
                        };
                        let _ = sender.send(Event::Catalogue(Msg::SearchOne(generation, answer)));
                    });
                }
            });
            // The placeholders of the sources still out.
            cx.background_executor().timer(PLACE_AFTER).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    pub(super) fn catalogue_message(
        &mut self,
        msg: Msg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(msg, Msg::Added(_)) {
            // Songs came into the library: their links go to the library's pages now.
            self.cat.in_library.borrow_mut().clear();
        }
        match msg {
            Msg::Searching(generation, infos) => {
                if generation == self.cat.search_gen {
                    // A source turned off since: its group goes.
                    self.cat
                        .search
                        .retain(|g| infos.iter().any(|i| i.id == g.source.id));
                    let answered = &self.cat.answered;
                    self.cat.waiting = infos
                        .into_iter()
                        .filter(|i| !answered.contains(&i.id))
                        .collect();
                }
            }
            Msg::SearchOne(generation, answer) => {
                if let Ok(results) = &answer.results {
                    super::video_ui::remember_song_covers(&results.songs);
                    remember_previews(&results.albums, &results.playlists);
                    super::video_ui::remember_pictures(&results.videos);
                }
                // An answer for an older text is never shown.
                if generation == self.cat.search_gen {
                    self.cat.waiting.retain(|i| i.id != answer.source.id);
                    self.cat.answered.insert(answer.source.id.clone());
                    if let Ok(results) = &answer.results {
                        self.cat
                            .shapes
                            .insert(answer.source.id.clone(), Shape::of(results));
                    }
                    place_answer(&mut self.cat.search, answer);
                }
            }
            Msg::Opened(page, result) => {
                if page != self.page {
                    return;
                }
                self.cat.arrived = Some((page.clone(), std::time::Instant::now()));
                match result {
                    Ok(opened) => {
                        super::video_ui::remember_song_covers(opened.songs());
                        if let Opened::Playlist(p) = &*opened {
                            super::video_ui::remember_pictures(&p.videos);
                        }
                        self.cat.opened_error = None;
                        self.tracks = opened.tracks().into_iter().map(SharedTrack::from).collect();
                        self.tracks_changed();
                        self.matched_total = self.tracks.len();
                        if let Opened::Artist(artist) = &*opened {
                            super::video_ui::remember_pictures(&artist.videos);
                            remember_previews(&artist.albums, &[]);
                            remember_previews(&artist.singles, &[]);
                            self.fill_artist_page(artist);
                        }
                        self.cat.opened = Some((page, *opened));
                    }
                    Err(error) => {
                        // The source's (or the core's) sentence, in the page's own place (not
                        // as a search rule's problem).
                        self.cat.opened = None;
                        self.cat.opened_error = Some(error);
                    }
                }
                self.loading = false;
            }
            Msg::Art => {
                // Covers that came: on the open artist page, its songs, and the playing song.
                if let Some((_, Opened::Artist(artist))) = &self.cat.opened {
                    let artist = artist.clone();
                    self.fill_artist_page(&artist);
                }
                if let Some((_, opened)) = &self.cat.opened {
                    // By the song's own id: a playlist's rows hold videos between its songs.
                    let covers: std::collections::HashMap<String, Option<String>> = opened
                        .songs()
                        .iter()
                        .map(|song| (catalogue::song_track(song).id, cover_path(&song.cover)))
                        .collect();
                    for track in self.tracks.iter_mut().filter(|t| t.artwork.is_none()) {
                        if let Some(Some(cover)) = covers.get(&track.id) {
                            track.artwork = Some(cover.clone());
                        }
                    }
                }
            }
            Msg::Home(answers) => {
                // None yet (the plugins may still be starting): ask again next time.
                if answers.is_empty() {
                    self.cat.home_asked = None;
                }
                let mut rest_ends: Option<std::time::Instant> = None;
                for (info, answer) in answers {
                    match answer {
                        HomeAnswer::Shelves(page) => {
                            for shelf in &page.shelves {
                                remember_previews(&shelf.albums, &shelf.playlists);
                                super::video_ui::remember_song_covers(&shelf.songs);
                            }
                            self.cat.home_lines.remove(&info.id);
                            match self.cat.home.iter_mut().find(|(i, _)| i.id == info.id) {
                                Some(slot) => *slot = (info, page),
                                None => self.cat.home.push((info, page)),
                            }
                        }
                        // Nothing to show from it: its old shelves (if any) go.
                        HomeAnswer::Empty => {
                            self.cat.home_lines.remove(&info.id);
                            self.cat.home.retain(|(i, _)| i.id != info.id);
                        }
                        // The last good shelves stay, with the line above them.
                        HomeAnswer::Resting(seconds) => {
                            let until =
                                std::time::Instant::now() + Duration::from_secs(seconds.max(1));
                            rest_ends = Some(rest_ends.map_or(until, |r| r.min(until)));
                            self.cat.home_lines.insert(
                                info.id.clone(),
                                HomeLine::Resting(info.name.clone(), until),
                            );
                            self.keep_home_place(info);
                        }
                        HomeAnswer::Failed(line) => {
                            self.cat
                                .home_lines
                                .insert(info.id.clone(), HomeLine::Failed(line));
                            self.keep_home_place(info);
                        }
                    }
                }
                // A rest: its line counts down, and Home asks again by itself when it ends.
                if let Some(until) = rest_ends {
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor().timer(Duration::from_secs(1)).await;
                            let done = std::time::Instant::now() >= until;
                            let alive = this
                                .update(cx, |this, cx| {
                                    if done {
                                        this.cat.home_asked = None;
                                        this.load_catalogue_home();
                                    }
                                    cx.notify();
                                })
                                .is_ok();
                            if done || !alive {
                                break;
                            }
                        }
                    })
                    .detach();
                }
            }
            Msg::Added(result) => match result {
                Ok(1) => self.notify("Added 1 song to your library."),
                Ok(n) => self.notify(format!("Added {n} songs to your library.")),
                Err(error) => self.fail(error),
            },
            Msg::More(name, pages) => {
                for page in &pages {
                    remember_previews(&page.albums, &[]);
                    remember_previews(&page.singles, &[]);
                    super::video_ui::remember_song_covers(&page.songs);
                }
                if self.artist_view.name == name {
                    self.cat.more = Some((name, pages));
                }
            }
            Msg::AlbumRest(page, rest, places) => {
                if self
                    .cat
                    .album_hold
                    .as_ref()
                    .is_some_and(|(p, _)| *p == page)
                {
                    self.cat.album_hold = None;
                    self.cat.arrived = Some((page.clone(), std::time::Instant::now()));
                }
                if page == self.page && !rest.is_empty() {
                    self.tracks
                        .extend(rest.iter().map(track_of).map(SharedTrack::from));
                    even_album_rows(&mut self.tracks, &places);
                    // In their place in the track order.
                    self.tracks.sort_by_key(|t| (t.disc.max(1), t.track_number));
                    self.tracks_changed();
                    self.matched_total = self.tracks.len();
                    self.cat.album_rest = Some((page, rest));
                }
            }
            Msg::Sources(index, revision) => {
                self.cat.sources = std::rc::Rc::new(*index);
                self.cat.sources_revision = Some(revision);
            }
            Msg::Redraw(after) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(after).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            Msg::PlayList(result, reason) => match result {
                Ok(page) => {
                    super::video_ui::remember_pictures(&page.videos);
                    // Its rows as the core makes them (songs and videos, in order).
                    let items = if page.rows.is_empty() {
                        playlist_tracks(&page)
                            .into_iter()
                            .map(|track| needle_core::audio::QueueItem {
                                track: track.into(),
                                reason: reason.clone(),
                            })
                            .collect()
                    } else {
                        catalogue::row_items(&page.rows, &reason)
                    };
                    if items.is_empty() {
                        self.fail("There is nothing to play there.");
                    } else {
                        let _ = self.sender.send(super::Event::Play(items, None));
                    }
                }
                Err(error) => self.fail(error),
            },
            Msg::Play(result, reason) => match result {
                Ok(songs) if !songs.is_empty() => self.play_catalogue(&songs, 0, &reason),
                Ok(_) => self.fail("There is nothing to play there."),
                Err(error) => self.fail(error),
            },
            Msg::Radio(result, name) => match result {
                Ok(songs) if !songs.is_empty() => {
                    let reason = format!("Radio: {name}");
                    self.play_catalogue(&songs, 0, &reason);
                }
                Ok(_) => self.fail("The source has no radio for this song."),
                Err(error) => self.fail(error),
            },
        }
        let _ = window;
        cx.notify();
    }

    // ---- Playing and adding ----

    /// The play button shows "pause" only while the song really plays: not while a catalogue
    /// source's song still connects (the core shows it as current then, and after a failed
    /// song the next one connects).
    pub(super) fn shows_playing(&self) -> bool {
        let p = &self.playback;
        let connecting = p.loading
            && p.current.as_ref().is_some_and(|c| {
                catalogue::source_of(&c.track).is_some_and(|s| {
                    matches!(
                        s.kind,
                        catalogue::SourceKind::Catalogue | catalogue::SourceKind::BuiltIn
                    )
                })
            });
        p.playing && !connecting
    }

    /// Play a source's songs from `start`.
    pub(super) fn play_catalogue(&mut self, songs: &[CatalogueSong], start: usize, reason: &str) {
        // A song not out yet does not start; Play leaves such songs out.
        let Some((songs, start)) = playable_from(songs, start) else {
            return;
        };
        let items: Vec<QueueItem> = songs
            .iter()
            .map(|song| QueueItem {
                track: track_of(song).into(),
                reason: reason.to_string(),
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let start = start.min(items.len() - 1);
        self.player
            .send(needle_core::audio::Command::PlayAt(items, start));
    }

    /// "Add to library": the songs become library rows, as a server's songs are.
    pub(super) fn add_catalogue(&mut self, songs: Vec<CatalogueSong>) {
        let (library, sender) = (self.library.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let result = catalogue::add_to_library(&library, &songs)
                .map(|ids| ids.len())
                .map_err(|e| format!("{e:#}"));
            let _ = sender.send(Event::Catalogue(Msg::Added(result)));
            let _ = sender.send(Event::LibraryChanged);
        });
    }

    /// The source's songs behind library-style tracks on a source page (for Add to library).
    pub(super) fn catalogue_songs_of(&self, ids: &[String]) -> Vec<CatalogueSong> {
        // A library album's songs not in the library yet.
        let rest = self.album_rest();
        if !rest.is_empty() {
            let found: Vec<CatalogueSong> = rest
                .into_iter()
                .filter(|s| ids.contains(&catalogue::song_track(s).id))
                .collect();
            if !found.is_empty() {
                return found;
            }
        }
        let Some((page, opened)) = &self.cat.opened else {
            return vec![];
        };
        if *page != self.page {
            return vec![];
        }
        self.tracks
            .iter()
            .zip(opened.songs())
            .filter(|(t, _)| ids.contains(&t.id))
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// Radio from a source's song, where the source has one.
    pub(super) fn catalogue_radio(&mut self, source: String, id: String, name: String) {
        let (host, sender) = (self.plugins.clone(), self.sender.clone());
        self.notify("Tuning in…");
        std::thread::spawn(move || {
            let result = match catalogue::source(&host, &source) {
                Some(s) => s.radio(&Seed::Song(id)).map_err(|e| format!("{e:#}")),
                None => Err("That source is turned off.".into()),
            };
            let _ = sender.send(Event::Catalogue(Msg::Radio(result, name)));
        });
    }

    /// Whether a source can make a radio from a song.
    pub(super) fn source_has_radio(&self, source: &str) -> bool {
        catalogue::source(&self.plugins, source).is_some_and(|s| s.info().capabilities.radio)
    }

    /// The menu of a song on a source's album or playlist page: play, queue, Add to library,
    /// and radio where the source has one. Keep and Save are absent for stream-only sources.
    pub(super) fn catalogue_menu(
        &self,
        index: usize,
        selected: &[SharedTrack],
    ) -> Vec<super::menus::Entry> {
        use super::menus::Entry;
        let ids: Vec<String> = selected.iter().map(|t| t.id.clone()).collect();
        let songs = self.catalogue_songs_of(&ids);
        let many = songs.len() > 1;
        let mut entries = vec![
            Entry::item("play", "Play", Some("Enter"), move |this, _, cx| {
                this.play_view(index, false, cx)
            }),
            Entry::item("next", "Play next", Some("Shift+Enter"), |this, _, _| {
                let selected = this.selected_shared();
                this.play_next(selected);
            }),
            Entry::item("queue", "Add to queue", Some("Ctrl+Enter"), |this, _, _| {
                let selected = this.selected_shared();
                this.enqueue(selected);
            }),
            Entry::Separator,
            Entry::item(
                "plus",
                if many {
                    format!("Add {} to library", songs.len())
                } else {
                    "Add to library".into()
                },
                None,
                {
                    let songs = songs.clone();
                    move |this, _, _| this.add_catalogue(songs.clone())
                },
            ),
        ];
        if let [song] = songs.as_slice() {
            entries.extend(open_in_entry(open_in(&song.source.name, &song.web_url)));
        }
        if let [song] = songs.as_slice()
            && self.source_has_radio(&song.source.id)
        {
            let (source, id, name) = (song.source.id.clone(), song.id.clone(), song.title.clone());
            entries.push(Entry::item(
                "radio",
                "Start radio",
                None,
                move |this, _, _| this.catalogue_radio(source.clone(), id.clone(), name.clone()),
            ));
        }
        entries
    }

    // ---- The artist page ----

    /// A source's artist in Needle's own artist page: the same state a library artist fills
    /// (`artist_view`, `groups`, the songs Play plays), from the source.
    fn fill_artist_page(&mut self, page: &catalogue::ArtistPage) {
        let name = page.artist.name.clone();
        let banner = cover_path(&page.artist.cover).or_else(|| {
            self.artist_view
                .banner
                .clone()
                .filter(|_| self.artist_view.name == name)
        });
        let top: Vec<Track> = page.songs.iter().map(track_of).collect();
        if self.artist_view.name != name {
            self.artist_scroll.set_offset(point(px(0.), px(0.)));
        }
        self.artist_view = super::artist::ArtistView {
            name: name.clone(),
            top: top.clone(),
            banner,
            ..Default::default()
        };
        self.artist_view.appears_on = page.appears_on.iter().map(group_of).collect();
        self.groups = page
            .albums
            .iter()
            .chain(&page.singles)
            .map(group_of)
            .collect();
        // The list the keys and Play work on: the songs that can play.
        self.tracks = top
            .into_iter()
            .filter(|t| !not_out(&t.id))
            .map(SharedTrack::from)
            .collect();
        self.tracks_changed();
        self.matched_total = self.tracks.len();
    }

    /// A source artist's Play and Shuffle: all their songs (`artist_songs`, a few requests, in
    /// the background), those that can play, in order or shuffled.
    pub(super) fn play_source_artist(&mut self, shuffle: bool) {
        let Some((_, Opened::Artist(a))) = &self.cat.opened else {
            return;
        };
        let (source, id, name) = (
            a.artist.source.id.clone(),
            a.artist.id.clone(),
            a.artist.name.clone(),
        );
        let (host, sender) = (self.plugins.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let result = (|| -> Result<Vec<CatalogueSong>, String> {
                let s = catalogue::source(&host, &source)
                    .ok_or_else(|| "That source is turned off.".to_string())?;
                let mut songs: Vec<CatalogueSong> = s
                    .artist_songs(&id)
                    .map_err(|e| format!("{e:#}"))?
                    .into_iter()
                    .filter(|s| s.playable)
                    .collect();
                if shuffle {
                    use rand::seq::SliceRandom;
                    songs.shuffle(&mut rand::thread_rng());
                }
                Ok(songs)
            })();
            let reason = if shuffle {
                format!("Shuffled · From {name}")
            } else {
                format!("From {name}")
            };
            let _ = sender.send(Event::Catalogue(Msg::Play(result, reason)));
        });
    }

    /// The source of the artist page open now, when it is a source's artist.
    /// A library album waits for its other songs (at most 1.5 s).
    pub(super) fn album_held(&self) -> bool {
        self.cat
            .album_hold
            .as_ref()
            .is_some_and(|(p, at)| *p == self.page && at.elapsed() < HOLD)
    }

    /// How long the album's rows have waited.
    pub(super) fn loading_since_hold(&self) -> Duration {
        self.cat
            .album_hold
            .as_ref()
            .map_or(Duration::ZERO, |(_, at)| at.elapsed())
    }

    /// The album's rows show (after 1.5 s), and its other songs are still on their way.
    pub(super) fn album_waiting_line(&self) -> bool {
        self.cat
            .album_hold
            .as_ref()
            .is_some_and(|(p, at)| *p == self.page && at.elapsed() >= HOLD)
    }

    /// The page's own line for a source page with no rows: what its source gave (nothing), or
    /// the sentence of a failed request with "Try again"; "Open in <source>" when there is a
    /// link.
    pub(super) fn source_page_line(
        &self,
        state: Result<String, String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let failed = state.is_err();
        let line = match state {
            Ok(line) | Err(line) => line,
        };
        let page = self.catalogue_header().and_then(|h| h.page);
        div()
            .px_6()
            .pt_6()
            .flex()
            .flex_col()
            .gap_3()
            .child(meta(line, cx))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(failed, |el| {
                        el.child(
                            super::widgets::small_button("source-retry", "Try again").on_click(
                                cx.listener(|this, _, _, cx| this.retry_catalogue_page(cx)),
                            ),
                        )
                    })
                    // The header has "Open in <source>" when the source gave a link; the line
                    // has it only when the header does not show (a source's artist).
                    .when_some(
                        page.filter(|_| {
                            !matches!(
                                self.page,
                                Page::Catalogue {
                                    kind: CatKind::Album | CatKind::Playlist,
                                    ..
                                }
                            )
                        }),
                        |el, (label, url)| {
                            el.child(
                                super::widgets::small_button("source-open-line", label)
                                    .ghost()
                                    .icon(super::widgets::icon("external"))
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        },
                    ),
            )
            .into_any_element()
    }

    /// The open source album page's cover link.
    pub(super) fn open_album_cover(&self) -> Option<String> {
        match &self.cat.opened {
            Some((page, Opened::Album(a))) if *page == self.page => {
                Some(a.album.cover.clone()).filter(|c| !c.is_empty())
            }
            _ => None,
        }
    }

    /// A source page that failed: ask its source once more.
    pub(super) fn retry_catalogue_page(&mut self, cx: &mut Context<Self>) {
        self.cat.opened = None;
        self.cat.opened_error = None;
        self.query_error = None;
        self.load_catalogue_page(cx);
    }

    /// The open source page's own state when it has no rows: still loading (none: the
    /// placeholder rule), its source gave nothing, or the request failed (the sentence).
    pub(super) fn source_page_state(&self) -> Option<Result<String, String>> {
        let Page::Catalogue { kind, .. } = &self.page else {
            return None;
        };
        if self.loading || !self.tracks.is_empty() {
            return None;
        }
        if let Some(error) = &self.cat.opened_error {
            return Some(Err(error.clone()));
        }
        let (_, opened) = self.cat.opened.as_ref().filter(|(p, _)| *p == self.page)?;
        let name = match opened {
            Opened::Album(a) => a.album.source.name.clone(),
            Opened::Playlist(p) => p.playlist.source.name.clone(),
            Opened::Artist(a) => a.artist.source.name.clone(),
        };
        Some(Ok(format!(
            "{name} gave no songs for this {}.",
            match kind {
                CatKind::Album => "album",
                CatKind::Playlist => "playlist",
                CatKind::Artist => "artist",
            }
        )))
    }

    /// The open source playlist's rows, when the page shows them all as they are (its rows
    /// are its list one for one).
    pub(super) fn open_playlist_rows(&self) -> Option<Vec<catalogue::PlaylistRow>> {
        match &self.cat.opened {
            Some((page, Opened::Playlist(p)))
                if *page == self.page
                    && !p.rows.is_empty()
                    && p.rows.len() == self.tracks.len() =>
            {
                Some(p.rows.clone())
            }
            _ => None,
        }
    }

    /// How many items of the open source playlist its service says cannot play here.
    pub(super) fn open_playlist_unavailable(&self) -> u32 {
        match &self.cat.opened {
            Some((page, Opened::Playlist(p))) if *page == self.page => p.unavailable,
            _ => 0,
        }
    }

    /// "Open in <source>" for the open source artist page.
    pub(super) fn artist_web_page(&self) -> Option<(String, String)> {
        match &self.cat.opened {
            Some((page, Opened::Artist(a))) if *page == self.page => {
                open_in(&a.artist.source.name, &a.artist.web_url)
            }
            _ => None,
        }
    }

    pub(super) fn artist_page_source(&self) -> Option<catalogue::ItemSource> {
        match &self.cat.opened {
            Some((
                page @ Page::Catalogue {
                    kind: CatKind::Artist,
                    ..
                },
                Opened::Artist(a),
            )) if *page == self.page => Some(a.artist.source.clone()),
            _ => None,
        }
    }

    /// Radio from the open source artist, where the source has one.
    pub(super) fn source_artist_radio(&mut self) {
        let Some((_, Opened::Artist(a))) = &self.cat.opened else {
            return;
        };
        let (source, id, name) = (
            a.artist.source.id.clone(),
            a.artist.id.clone(),
            a.artist.name.clone(),
        );
        let (host, sender) = (self.plugins.clone(), self.sender.clone());
        self.notify("Tuning in…");
        std::thread::spawn(move || {
            let result = match catalogue::source(&host, &source) {
                Some(s) => s.radio(&Seed::Artist(id)).map_err(|e| format!("{e:#}")),
                None => Err("That source is turned off.".into()),
            };
            let _ = sender.send(Event::Catalogue(Msg::Radio(result, name)));
        });
    }

    // ---- Whole artists and albums (DESIGN part 10) ----

    /// The library artist page opened: ask each source this artist's library songs came from
    /// for the rest of the artist (once, now). No network: the library's part alone.
    pub(super) fn load_more_from_sources(&mut self, name: &str) {
        self.cat.more = Some((name.to_string(), vec![]));
        let rule = format!(
            "(artist = {0} or album_artist = {0}) and path starts with {1}",
            super::quote(name),
            super::quote(needle_core::sources::SCHEME)
        );
        let (library, host, sender, who) = (
            self.library.clone(),
            self.plugins.clone(),
            self.sender.clone(),
            name.to_string(),
        );
        std::thread::spawn(move || {
            let Ok(rows) = library.search_page(&rule, 0, 5000) else {
                return;
            };
            let own = Own::of(&rows.tracks);
            let mut by_source: Vec<(String, Track)> = vec![];
            for track in rows.tracks.iter().filter(|t| !t.missing) {
                if let Some((source, _)) = track.source()
                    && !by_source.iter().any(|(s, _)| s == source)
                {
                    by_source.push((source.to_string(), track.clone()));
                }
            }
            let mut found = vec![];
            for (id, row) in by_source {
                let Some(source) = catalogue::source(&host, &id).filter(|s| may_ask(&s.info()))
                else {
                    continue;
                };
                let artist_id = ids_of(&*source, &row)
                    .map(|(a, _)| a)
                    .filter(|a| !a.is_empty());
                let artist_id = artist_id.or_else(|| find_by_name(&*source, CatKind::Artist, &who));
                let Some(artist_id) = artist_id else { continue };
                let Ok(mut page) = source.artist(&artist_id) else {
                    continue;
                };
                page.songs.retain(|s| !own.has_song(s));
                page.albums.retain(|a| !own.has_album(&a.title));
                page.singles.retain(|a| !own.has_album(&a.title));
                if !(page.songs.is_empty() && page.albums.is_empty() && page.singles.is_empty()) {
                    found.push(page);
                }
            }
            let _ = sender.send(Event::Catalogue(Msg::More(who, found)));
        });
    }

    /// An album page loaded: when its songs came from a source, ask the source for the whole
    /// album and show the songs not in the library yet in their place.
    pub(super) fn complete_album(&mut self) {
        let Page::Album { album, artist, .. } = self.page.clone() else {
            return;
        };
        let Some(row) = self
            .tracks
            .iter()
            .find(|t| {
                catalogue::source_of(t).is_some_and(|s| {
                    matches!(
                        s.kind,
                        catalogue::SourceKind::Catalogue | catalogue::SourceKind::BuiltIn
                    )
                })
            })
            .cloned()
        else {
            return;
        };
        if self
            .cat
            .album_rest
            .as_ref()
            .is_some_and(|(page, _)| *page == self.page)
        {
            return;
        }
        self.cat.album_rest = Some((self.page.clone(), vec![]));
        // The library's rows wait for the rest (drawn once, whole), at most 1.5 s.
        self.cat.album_hold = Some((self.page.clone(), std::time::Instant::now()));
        let _ = self
            .sender
            .send(Event::Catalogue(Msg::Redraw(super::SKELETON_AFTER)));
        let _ = self.sender.send(Event::Catalogue(Msg::Redraw(HOLD)));
        let own = Own::of(self.tracks.iter().map(|t| &**t));
        let (host, sender, page) = (self.plugins.clone(), self.sender.clone(), self.page.clone());
        std::thread::spawn(move || {
            // Always an answer (empty when the source has none, or failed): the hold ends.
            let mut places = vec![];
            let rest = (|| -> Option<Vec<CatalogueSong>> {
                let (source_id, _) = row.source()?;
                let source = catalogue::source(&host, source_id).filter(|s| may_ask(&s.info()))?;
                // The provider's release id is authoritative. A name search alone can
                // return a tribute album with the same title but a different performer.
                let saved = row
                    .catalogue
                    .as_ref()
                    .map(|c| c.album_id.clone())
                    .filter(|a| !a.is_empty())
                    .or_else(|| {
                        ids_of(&*source, &row)
                            .map(|(_, id)| id)
                            .filter(|id| !id.is_empty())
                    });
                let album_id = if let Some(id) = saved {
                    id
                } else {
                    let query = format!("{album} {artist}");
                    let found = source.search(&query, &[Kind::Album], 0).ok()?;
                    found
                        .albums
                        .into_iter()
                        .find(|a| same_release(&album, &artist, &a.title, &a.artist))?
                        .id
                };
                let whole = source.album(&album_id).ok()?;
                if whole.album.id != album_id
                    || !whole
                        .songs
                        .iter()
                        .any(|s| own.ids.contains(&catalogue::song_track(s).id))
                {
                    return None;
                }
                // The album's own place of each song the library has.
                for (index, song) in whole.songs.iter().enumerate() {
                    if own.has_song(song) {
                        let track = if song.track > 0 {
                            song.track
                        } else {
                            index as i64 + 1
                        };
                        places.push((song.title.trim().to_lowercase(), track, song.disc));
                    }
                }
                Some(
                    whole
                        .songs
                        .into_iter()
                        .filter(|s| !own.has_song(s))
                        .collect(),
                )
            })()
            .unwrap_or_default();
            let _ = sender.send(Event::Catalogue(Msg::AlbumRest(page, rest, places)));
        });
    }

    /// The songs of the open album page that are not in the library yet ("Add the rest").
    pub(super) fn album_rest(&self) -> Vec<CatalogueSong> {
        match &self.cat.album_rest {
            Some((page, rest)) if *page == self.page => rest.clone(),
            _ => vec![],
        }
    }

    /// "More from <source>" under a library artist's own parts: the source's songs and albums
    /// that are not in the library yet, in the page's own rows and tiles.
    pub(super) fn more_from_sources(
        &self,
        name: &str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = pal(cx);
        let Some((who, pages)) = &self.cat.more else {
            return vec![];
        };
        if who != name || !matches!(self.page, Page::Artist(_)) {
            return vec![];
        }
        pages
            .iter()
            .enumerate()
            .map(|(k, page)| {
                let source = page.artist.source.clone();
                let songs = page.songs.clone();
                let reason = format!("From {}", source.name);
                let rows = page.songs.iter().take(10).enumerate().map(|(i, song)| {
                    let (list, reason, add) = (songs.clone(), reason.clone(), song.clone());
                    let track = track_of(song);
                    div()
                        .id(("more-song", k * 100 + i))
                        .group("more-song")
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_2()
                        .py(px(5.))
                        .rounded(px(6.))
                        .hover(|s| s.bg(p.raised_hover))
                        .cursor_pointer()
                        .child(cover(
                            track.artwork.as_deref(),
                            &super::widgets::track_seed(&track),
                            40.,
                            cx,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .child(song.title.clone()),
                                )
                                .child(meta(song.album.clone(), cx).truncate()),
                        )
                        .child(
                            div()
                                .id(("more-add", k * 100 + i))
                                .opacity(0.)
                                .group_hover("more-song", |s| s.opacity(1.))
                                .p_1()
                                .rounded(px(5.))
                                .hover(|s| s.bg(p.raised))
                                .child(glyph("plus").size(px(15.)).text_color(p.ink_2))
                                .tooltip(|window, cx| {
                                    gpui_component::tooltip::Tooltip::new("Add to library")
                                        .build(window, cx)
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.add_catalogue(vec![add.clone()]);
                                })),
                        )
                        .child(
                            meta(super::widgets::length(song.duration), cx)
                                .text_color(p.ink_3)
                                .flex_shrink_0(),
                        )
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            if event.click_count() == 2 {
                                this.play_catalogue(&list, i, &reason);
                                cx.notify();
                            }
                        }))
                        .into_any_element()
                });
                let rows: Vec<AnyElement> = rows.collect();
                let half = rows.len().div_ceil(2);
                let mut rows = rows.into_iter();
                let first: Vec<AnyElement> = rows.by_ref().take(half).collect();
                let second: Vec<AnyElement> = rows.collect();
                let groups: Vec<super::library::Group> = page
                    .albums
                    .iter()
                    .chain(&page.singles)
                    .map(group_of)
                    .collect();
                let grid = self.albums_grid(&groups, 50_000 + k * 1000, width, cx);
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .children(super::marks::mark(Some(&source), 16., cx))
                            .child(heading(format!("More from {}", source.name)))
                            .child(div().flex_1())
                            .when(!songs.is_empty(), |el| {
                                let all = songs.clone();
                                el.child(
                                    super::widgets::small_button(
                                        ("more-add-all", k),
                                        "Add these songs to library",
                                    )
                                    .ghost()
                                    .on_click(cx.listener(
                                        move |this, _, _, _| this.add_catalogue(all.clone()),
                                    )),
                                )
                            }),
                    )
                    .when(!first.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .gap_5()
                                .child(div().flex_1().min_w_0().flex().flex_col().children(first))
                                .child(div().flex_1().min_w_0().flex().flex_col().children(second)),
                        )
                    })
                    .when(!groups.is_empty(), |el| el.child(grid))
                    .into_any_element()
            })
            .collect()
    }

    // ---- Links from a song ----

    /// The catalogue source of a song that is not in the library: its links go to the source's
    /// pages. A song in the library (or a file, or a server's song) goes to the library's.
    fn outside_library_source(&self, track: &Track) -> Option<catalogue::ItemSource> {
        if !track.is_streamed() {
            return None;
        }
        let source = catalogue::source_of(track).filter(|s| {
            matches!(
                s.kind,
                catalogue::SourceKind::Catalogue | catalogue::SourceKind::BuiltIn
            )
        })?;
        let known = self.cat.in_library.borrow().get(&track.id).copied();
        let in_library = known.unwrap_or_else(|| {
            let found = self
                .library
                .track(&track.id)
                .ok()
                .flatten()
                .is_some_and(|t| !t.missing);
            self.cat
                .in_library
                .borrow_mut()
                .insert(track.id.clone(), found);
            found
        });
        (!in_library).then_some(source)
    }

    /// Where a click on a song's artist goes.
    pub(super) fn artist_target(&self, track: &Track) -> Option<Page> {
        if super::artist::placeholder(&track.artist) {
            return None;
        }
        Some(match self.outside_library_source(track) {
            Some(source) => Page::Catalogue {
                source: source.id,
                kind: CatKind::Artist,
                id: song_ids(&track.id).map(|(a, _)| a).unwrap_or_default(),
                title: track.artist.clone(),
            },
            None => Page::Artist(track.artist.clone()),
        })
    }

    /// Where a click on a song's album goes.
    pub(super) fn album_target(&self, track: &Track) -> Page {
        match self.outside_library_source(track) {
            Some(source) => Page::Catalogue {
                source: source.id,
                kind: CatKind::Album,
                id: song_ids(&track.id).map(|(_, a)| a).unwrap_or_default(),
                title: track.album.clone(),
            },
            None => super::album_page(track),
        }
    }

    // ---- Pages ----

    /// The header of the open source album or playlist page.
    pub(super) fn catalogue_header(&self) -> Option<SourceHeader> {
        let opened = self
            .cat
            .opened
            .as_ref()
            .filter(|(page, _)| *page == self.page);
        let Some((_, opened)) = opened else {
            // While it loads (or when it failed): what its tile said.
            let preview = preview_of(&self.page)?;
            let mut cover = Track {
                album: preview.title.clone(),
                album_artist: preview.by.clone(),
                artist: preview.by.clone(),
                year: preview.year,
                ..Default::default()
            };
            cover.artwork = cover_path(&preview.cover);
            return Some(SourceHeader {
                playlist: preview.playlist,
                cover,
                songs: vec![],
                source: preview.source,
                artist_page: None,
                page: None,
                loading: self.loading,
            });
        };
        let first = opened.songs().first();
        let mut cover = first.map(track_of).unwrap_or_default();
        let (title, by, link, year, source, artist_page) = match opened {
            Opened::Album(a) => (
                &a.album.title,
                a.album.artist.clone(),
                &a.album.cover,
                a.album.year,
                a.album.source.clone(),
                (!a.album.artist_id.is_empty() && !super::artist::placeholder(&a.album.artist))
                    .then(|| Page::Catalogue {
                        source: a.album.source.id.clone(),
                        kind: CatKind::Artist,
                        id: a.album.artist_id.clone(),
                        title: a.album.artist.clone(),
                    }),
            ),
            Opened::Playlist(p) => (
                &p.playlist.title,
                p.playlist.owner.clone(),
                &p.playlist.cover,
                0,
                p.playlist.source.clone(),
                None,
            ),
            Opened::Artist(_) => return None,
        };
        cover.album = title.clone();
        cover.album_artist = by.clone();
        cover.artist = by;
        cover.year = year;
        if let Some(path) = cover_path(link) {
            cover.artwork = Some(path);
        } else if matches!(opened, Opened::Playlist(_)) {
            cover.artwork = None;
        }
        let page = match opened {
            Opened::Album(a) => open_in(&a.album.source.name, &a.album.web_url),
            Opened::Playlist(p) => open_in(&p.playlist.source.name, &p.playlist.web_url),
            Opened::Artist(_) => None,
        };
        Some(SourceHeader {
            playlist: matches!(opened, Opened::Playlist(_)),
            cover,
            songs: opened.songs().to_vec(),
            source,
            artist_page,
            page,
            loading: false,
        })
    }

    /// A source page opened: ask the source, on another thread.
    pub(super) fn load_catalogue_page(&mut self, cx: &mut Context<Self>) {
        let Page::Catalogue {
            source,
            kind,
            id,
            title,
        } = self.page.clone()
        else {
            return;
        };
        // A new load: what an earlier page still sends is not this page's.
        self.next_generation();
        // Its answer is here already (back to it, or opened again): its rows and albums again
        // (opening a page clears them).
        if let Some((_, opened)) = self
            .cat
            .opened
            .clone()
            .filter(|(page, _)| *page == self.page)
        {
            self.tracks = opened.tracks().into_iter().map(SharedTrack::from).collect();
            self.tracks_changed();
            self.matched_total = self.tracks.len();
            if let Opened::Artist(artist) = &opened {
                self.fill_artist_page(artist);
            }
            self.loading = false;
            return;
        }
        self.cat.opened = None;
        self.cat.opened_error = None;
        self.query_error = None;
        self.explanation = None;
        self.tracks.clear();
        self.tracks_changed();
        self.matched_total = 0;
        self.groups.clear();
        self.loading = true;
        self.loading_since = std::time::Instant::now();
        // The placeholder rows show once the load has taken 300 ms (the app's rule).
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(super::SKELETON_AFTER).await;
            let _ = this.update(cx, |this, cx| {
                if this.loading {
                    cx.notify();
                }
            });
        })
        .detach();
        let (host, sender, page) = (self.plugins.clone(), self.sender.clone(), self.page.clone());
        std::thread::spawn(move || {
            let result = (|| -> Result<Opened, String> {
                let s = catalogue::source(&host, &source)
                    .ok_or_else(|| "That source is turned off.".to_string())?;
                let err = |e: anyhow::Error| format!("{e:#}");
                let name = s.info().name;
                // No id (a song that came without one): the best match for that exact name.
                let id = if id.trim().is_empty() {
                    find_by_name(&*s, kind, &title).ok_or_else(|| match kind {
                        CatKind::Artist => format!("{name} has no artist named “{title}”."),
                        _ => format!("{name} has no album named “{title}”."),
                    })?
                } else {
                    id.clone()
                };
                Ok(match kind {
                    CatKind::Album => Opened::Album(s.album(&id).map_err(err)?),
                    CatKind::Playlist => Opened::Playlist(whole_playlist(&*s, &id).map_err(err)?),
                    CatKind::Artist => Opened::Artist(s.artist(&id).map_err(err)?),
                })
            })();
            let _ = sender.send(Event::Catalogue(Msg::Opened(page, result.map(Box::new))));
        });
        cx.notify();
    }

    /// Each source's home shelves, once (Home asks when it opens).
    pub(super) fn load_catalogue_home(&mut self) {
        // At most once a minute: Home opens often.
        if self
            .cat
            .home_asked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        self.cat.home_asked = Some(std::time::Instant::now());
        let (host, sender) = (self.plugins.clone(), self.sender.clone());
        std::thread::spawn(move || {
            let home = catalogue::all(&host)
                .into_iter()
                .filter(|s| s.info().capabilities.home && may_ask(&s.info()))
                .map(|s| {
                    let info = s.info();
                    // A source that asked Needle to wait is not asked now.
                    if let Some(rest) = needle_core::sources::resting(&info.id) {
                        let seconds = rest.retry_after.unwrap_or(30);
                        return (info, HomeAnswer::Resting(seconds));
                    }
                    let answer = match s.home() {
                        Ok(h) if h.shelves.is_empty() => HomeAnswer::Empty,
                        Ok(h) => HomeAnswer::Shelves(h),
                        Err(error) => match needle_core::sources::resting(&info.id) {
                            Some(rest) => HomeAnswer::Resting(rest.retry_after.unwrap_or(30)),
                            None => HomeAnswer::Failed(format!("{error:#}")),
                        },
                    };
                    (info, answer)
                })
                .collect();
            let _ = sender.send(Event::Catalogue(Msg::Home(home)));
        });
    }

    // ---- Drawing ----

    /// A part's small title in a source's group, with "All N ›" when it shows fewer than it
    /// found (a press shows them all, here; a second press shows fewer again).
    #[allow(clippy::too_many_arguments)]
    fn source_part_head(
        &self,
        g: usize,
        source: &str,
        title: &'static str,
        kind: &'static str,
        total: usize,
        shown: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        let key = (source.to_string(), kind);
        let open = self.cat.expanded.contains(&key);
        div()
            .pb_2()
            .flex()
            .items_end()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(total > shown || open, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("cat-all-{g}-{kind}")))
                        .text_size(px(12.5))
                        .text_color(p.ink_2)
                        .cursor_pointer()
                        .hover(|s| s.text_color(p.ink))
                        .child(if open {
                            "Fewer ›".to_string()
                        } else {
                            format!("All {} ›", super::widgets::count(total))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.cat.expanded.remove(&key) {
                                this.cat.expanded.insert(key.clone());
                            }
                            cx.notify();
                        })),
                )
            })
    }

    /// The source line under a source page's title: its mark and name.
    pub(super) fn source_line(
        &self,
        source: &catalogue::ItemSource,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pal(cx);
        div()
            .flex()
            .items_center()
            .gap_1()
            .text_size(px(12.))
            .text_color(p.ink_2)
            .children(super::marks::mark(Some(source), 12., cx))
            .child(source.name.clone())
    }

    /// Search: one group for each source that searches, after the library's own finds.
    pub(super) fn catalogue_groups(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut groups: Vec<AnyElement> = self
            .cat
            .search
            .iter()
            .enumerate()
            .filter_map(|(g, found)| self.catalogue_group(g, found, cx))
            .collect();
        // A source still out after `PLACE_AFTER`, with no answer shown: its placeholders, in
        // its group's size, under the answers.
        let late = self
            .cat
            .search_started
            .is_some_and(|at| at.elapsed() >= PLACE_AFTER);
        if late {
            for info in &self.cat.waiting {
                if self.cat.search.iter().any(|g| g.source.id == info.id) || blocked(info) {
                    continue;
                }
                let shape = self.cat.shapes.get(&info.id).cloned().unwrap_or_default();
                groups.push(self.placeholder_group(info, &shape, cx));
            }
        }
        (!groups.is_empty()).then(|| div().flex().flex_col().children(groups).into_any_element())
    }

    fn catalogue_group(
        &self,
        g: usize,
        found: &SourceResults,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = pal(cx);
        let info = &found.source;
        // Apple Music with no key in this build: it says so in Library, not in each search.
        if blocked(info) {
            return None;
        }
        let head = self.group_head(info, cx);
        let results = match &found.results {
            Err(error) => {
                return Some(
                    div()
                        .child(head)
                        .child(arrive(
                            div().px_8().child(meta(plain_error(&info.name, error), cx)),
                            ("cat-said", &info.id, error),
                            cx,
                        ))
                        .into_any_element(),
                );
            }
            Ok(r) => r,
        };
        let videos_shown = super::video_ui::offered() && !results.videos.is_empty();
        if results.songs.is_empty()
            && results.albums.is_empty()
            && results.artists.is_empty()
            && results.playlists.is_empty()
            && !videos_shown
        {
            return Some(
                div()
                    .child(head)
                    .child(arrive(
                        div()
                            .px_8()
                            .child(meta(format!("{} found nothing.", info.name), cx)),
                        ("cat-said", &info.id, "nothing"),
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        let songs = results.songs.clone();
        let id = info.id.clone();
        let words = super::search_page::lit_words(&self.cat.searched);
        let all = |kind: &'static str| self.cat.expanded.contains(&(id.clone(), kind));
        let rows = results
            .songs
            .iter()
            .take(if all("songs") { usize::MAX } else { SONGS })
            .enumerate()
            .map(|(i, song)| {
                let (list, add) = (songs.clone(), song.clone());
                let reason = format!("From {}", info.name);
                let track = track_of(song);
                let plus = div()
                    .id(("cat-add", g * 1000 + i))
                    .opacity(0.)
                    .group_hover("found-song", |s| s.opacity(1.))
                    .p_1()
                    .rounded(px(5.))
                    .hover(|s| s.bg(p.raised))
                    .child(glyph("plus").size(px(15.)).text_color(p.ink_2))
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new("Add to library").build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.add_catalogue(vec![add.clone()]);
                    }))
                    .into_any_element();
                let row = self.found_song(
                    ("cat-song", g * 1000 + i).into(),
                    &track,
                    &words,
                    true,
                    Some(plus),
                    move |this, cx| {
                        this.play_catalogue(&list, i, &reason);
                        cx.notify();
                    },
                    cx,
                );
                arrive(row, ("cat-song", &info.id, &song.id), cx)
            });
        let rows: Vec<_> = rows.collect();
        let songs_part = (!results.songs.is_empty()).then(|| {
            div()
                .px_8()
                .flex()
                .flex_col()
                .child(arrive(
                    self.source_part_head(g, &id, "Songs", "songs", results.songs.len(), SONGS, cx),
                    ("cat-part", &id, "songs"),
                    cx,
                ))
                .children(rows)
        });
        // Albums, artists and playlists, each under its own small title as the library's part
        // has them, each one short row (or all of them, wrapped, after "All N").
        let part = |title: &'static str,
                    kind: &'static str,
                    tiles: Vec<AnyElement>,
                    width: f32,
                    tile: f32,
                    this: &Self,
                    cx: &mut Context<Self>| {
            (!tiles.is_empty()).then(|| {
                let total = tiles.len();
                let open = all(kind);
                let body = if open {
                    div()
                        .px_8()
                        .flex()
                        .flex_wrap()
                        .gap(px(20.))
                        .children(tiles)
                        .into_any_element()
                } else {
                    let high = if kind == "videos" {
                        tile * 9. / 16.
                    } else {
                        tile
                    };
                    this.shelf_sized(&format!("source-search-{g}-{kind}"), tile, high, tiles, cx)
                        .into_any_element()
                };
                let fit = (((width - 64.) + 20.) / (tile + 20.)).floor().max(1.) as usize;
                div()
                    .pt_4()
                    .child(arrive(
                        div()
                            .px_8()
                            .child(this.source_part_head(g, &id, title, kind, total, fit, cx)),
                        ("cat-part", &id, kind),
                        cx,
                    ))
                    .child(body)
            })
        };
        let width = self.cat.search_width.get();
        let albums: Vec<AnyElement> = results
            .albums
            .iter()
            .take(TILES)
            .enumerate()
            .map(|(j, a)| {
                arrive(
                    self.album_tile(g * 1000 + j, a, TILE, cx),
                    ("cat-album", &id, &a.id),
                    cx,
                )
            })
            .collect();
        let artists: Vec<AnyElement> = results
            .artists
            .iter()
            .take(TILES)
            .enumerate()
            .map(|(j, a)| {
                arrive(
                    self.artist_tile(g * 1000 + 300 + j, a, TILE, cx),
                    ("cat-artist", &id, &a.id),
                    cx,
                )
            })
            .collect();
        let playlists: Vec<AnyElement> = results
            .playlists
            .iter()
            .take(TILES)
            .enumerate()
            .map(|(j, l)| {
                arrive(
                    self.playlist_tile(g * 1000 + 600 + j, l, TILE, cx),
                    ("cat-list", &id, &l.id),
                    cx,
                )
            })
            .collect();
        // Videos: wide tiles; a press plays the video and the ones after it.
        let videos: Vec<AnyElement> = if videos_shown {
            let reason = format!("From {}", info.name);
            (0..results.videos.len().min(TILES))
                .map(|j| {
                    let tile = self.video_tile(
                        g * 1000 + 900 + j,
                        &results.videos,
                        j,
                        reason.clone(),
                        VIDEO_TILE,
                        cx,
                    );
                    arrive(tile, ("cat-video", &id, &results.videos[j].id), cx)
                })
                .collect()
        } else {
            vec![]
        };
        let videos = part("Videos", "videos", videos, width, VIDEO_TILE, self, cx);
        let albums = part("Albums", "albums", albums, width, TILE, self, cx);
        let artists = part("Artists", "artists", artists, width, TILE, self, cx);
        let playlists = part("Playlists", "playlists", playlists, width, TILE, self, cx);
        Some(
            div()
                .flex()
                .flex_col()
                .child(head)
                .children(songs_part)
                .children(videos)
                .children(albums)
                .children(artists)
                .children(playlists)
                .into_any_element(),
        )
    }

    /// A source's group's head in Search: its mark and name, and where its songs play from.
    /// The same for its placeholder, so it stays still when the answer comes.
    fn group_head(&self, info: &catalogue::CatalogueInfo, cx: &mut Context<Self>) -> AnyElement {
        let source = info.item_source();
        arrive(
            div()
                .px_8()
                .pt_8()
                .pb_2()
                .flex()
                .items_center()
                .gap_2()
                .children(super::marks::mark(Some(&source), 18., cx))
                .child(display(info.name.clone(), 22.))
                .child(div().flex_1())
                .child(faint(
                    if info.stream_only {
                        format!("Plays from {}. Not in your library.", info.name)
                    } else {
                        "Not in your library until you add it.".into()
                    },
                    cx,
                ))
                .relative()
                .children(super::search_page::place_note(&format!("head:{}", info.id))),
            ("cat-head", &info.id),
            cx,
        )
    }

    /// A source still searching: its head, and plain rows and tiles where its answer will be
    /// (the size of its last answer). No spinner, no motion.
    fn placeholder_group(
        &self,
        info: &catalogue::CatalogueInfo,
        shape: &Shape,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let block = |w: f32, h: f32, r: f32| div().w(px(w)).h(px(h)).rounded(px(r)).bg(p.raised);
        let rows = (0..shape.songs).map(|i| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_2()
                .py(px(5.))
                .child(block(38., 38., 3.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(block(140. + (i % 3) as f32 * 40., 11., 4.))
                        .child(block(90. + (i % 2) as f32 * 30., 9., 4.).opacity(0.7)),
                )
        });
        let title = |text: &'static str| {
            div()
                .pb_2()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.ink_3)
                .child(text)
        };
        let width = self.cat.search_width.get();
        let parts = shape.parts.iter().map(|kind| {
            let (name, tile, high, round) = match *kind {
                "videos" => ("Videos", VIDEO_TILE, VIDEO_TILE * 9. / 16., false),
                "artists" => ("Artists", TILE, TILE, true),
                "playlists" => ("Playlists", TILE, TILE, false),
                _ => ("Albums", TILE, TILE, false),
            };
            let fit = (((width - 64.) + 20.) / (tile + 20.)).floor().max(1.) as usize;
            div().pt_4().child(div().px_8().child(title(name))).child(
                div()
                    .px_8()
                    .flex()
                    .gap(px(20.))
                    .overflow_hidden()
                    .children((0..fit).map(|_| {
                        div()
                            .w(px(tile))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(block(tile, high, if round { tile } else { 8. }).mb_2())
                            .child(block(tile * 0.7, 11., 4.))
                            .child(block(tile * 0.45, 9., 4.).opacity(0.7))
                    })),
            )
        });
        div()
            .flex()
            .flex_col()
            .child(self.group_head(info, cx))
            .when(shape.songs > 0, |el| {
                el.child(
                    div()
                        .px_8()
                        .flex()
                        .flex_col()
                        .child(title("Songs"))
                        .children(rows),
                )
            })
            .children(parts)
            .into_any_element()
    }

    /// A source's tile: Needle's own tile (the Home and Search one) at the size asked, its
    /// cover lifting on hover, with the play button on it.
    fn cat_tile(&self, index: usize, tile: Tile, cx: &mut Context<Self>) -> Stateful<Div> {
        let Tile {
            title,
            subtitle,
            cover: link,
            round,
            wide,
            size,
            open,
            play,
        } = tile;
        let path = cover_path(&link);
        let art = if wide {
            wide_cover(path.as_deref(), &seed(&title, &subtitle), size, cx)
        } else {
            // While its picture comes: the plain tile, then the picture fades in on it.
            super::widgets::cover_in(
                path.as_deref(),
                !link.trim().is_empty(),
                &seed(&title, &subtitle),
                size,
                cx,
            )
        };
        let glow = super::motion::enabled(cx).then(|| self.cover_glow(path.as_deref(), cx));
        let line = (!subtitle.is_empty()).then(|| {
            meta(subtitle.clone(), cx)
                .truncate()
                .when(round, |el| el.text_center())
                .into_any_element()
        });
        super::search_page::tile_shell(
            ("cat-tile", index).into(),
            size,
            round,
            art,
            (size >= TILE).then(|| {
                self.source_play_button(index, size, play, cx)
                    .into_any_element()
            }),
            glow,
            title.clone().into_any_element(),
            line,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(page) = &open {
                this.navigate(page.clone(), window, cx)
            }
        }))
    }

    /// The play button on a source's tile, as Needle's own tiles have it.
    fn source_play_button(
        &self,
        index: usize,
        size: f32,
        play: TilePlay,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = pal(cx);
        let button = (size * 0.22).clamp(34., 46.);
        div()
            .id(("cat-tile-play", index))
            .absolute()
            .right(px(10.))
            .bottom(px(10.))
            .size(px(button))
            .rounded_full()
            .bg(p.accent)
            .shadow_lg()
            .flex()
            .items_center()
            .justify_center()
            .opacity(0.)
            .group_hover("tile", |s| s.opacity(1.))
            .hover(|s| s.bg(p.accent.opacity(0.88)))
            .active(|s| s.bg(p.accent.opacity(0.7)))
            .child(
                glyph("play")
                    .size(px(button * 0.42))
                    .text_color(p.accent_ink),
            )
            .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new("Play").build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                match &play {
                    TilePlay::Page(page) => this.play_source_page(page.clone()),
                    TilePlay::Songs(songs, start, reason) => {
                        this.play_catalogue(songs, *start, reason)
                    }
                    TilePlay::Videos(videos, start, reason) => {
                        this.play_videos(videos, *start, reason)
                    }
                }
                cx.notify();
            }))
    }

    /// Play a source's album, playlist or artist (its top songs) from its tile.
    pub(super) fn play_source_page(&mut self, page: Page) {
        let Page::Catalogue {
            source,
            kind,
            id,
            title,
        } = page
        else {
            return;
        };
        let (host, sender) = (self.plugins.clone(), self.sender.clone());
        // A playlist: all its rows, songs and videos, in its order.
        if kind == CatKind::Playlist {
            std::thread::spawn(move || {
                let result = catalogue::source(&host, &source)
                    .ok_or_else(|| "That source is turned off.".to_string())
                    .and_then(|s| whole_playlist(&*s, &id).map_err(|e| format!("{e:#}")));
                let _ = sender.send(Event::Catalogue(Msg::PlayList(
                    result.map(Box::new),
                    format!("From {title}"),
                )));
            });
            return;
        }
        std::thread::spawn(move || {
            let result = (|| -> Result<Vec<CatalogueSong>, String> {
                let s = catalogue::source(&host, &source)
                    .ok_or_else(|| "That source is turned off.".to_string())?;
                let err = |e: anyhow::Error| format!("{e:#}");
                Ok(match kind {
                    CatKind::Album => s.album(&id).map_err(err)?.songs,
                    CatKind::Playlist => s.playlist(&id, 0).map_err(err)?.songs,
                    CatKind::Artist => s.artist_songs(&id).map_err(err)?,
                })
            })();
            let _ = sender.send(Event::Catalogue(Msg::Play(result, format!("From {title}"))));
        });
    }

    pub(super) fn album_tile(
        &self,
        index: usize,
        a: &CatalogueAlbum,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sub = match (a.artist.is_empty(), a.year > 0) {
            (false, true) => format!("{} · {}", a.artist, a.year),
            (false, false) => a.artist.clone(),
            (true, true) => a.year.to_string(),
            (true, false) => String::new(),
        };
        let page = Page::Catalogue {
            source: a.source.id.clone(),
            kind: CatKind::Album,
            id: a.id.clone(),
            title: a.title.clone(),
        };
        self.cat_tile(
            index,
            Tile {
                title: a.title.clone(),
                subtitle: sub,
                cover: a.cover.clone(),
                round: false,
                wide: false,
                size,
                open: Some(page.clone()),
                play: TilePlay::Page(page),
            },
            cx,
        )
    }

    pub(super) fn artist_tile(
        &self,
        index: usize,
        a: &CatalogueArtist,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let page = Page::Catalogue {
            source: a.source.id.clone(),
            kind: CatKind::Artist,
            id: a.id.clone(),
            title: a.name.clone(),
        };
        self.cat_tile(
            index,
            Tile {
                title: a.name.clone(),
                subtitle: String::new(),
                cover: a.cover.clone(),
                round: true,
                wide: false,
                size,
                open: Some(page.clone()),
                play: TilePlay::Page(page),
            },
            cx,
        )
    }

    pub(super) fn playlist_tile(
        &self,
        index: usize,
        l: &CataloguePlaylist,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sub = match (l.owner.is_empty(), l.count > 0) {
            (false, true) => format!("{} · {} songs", l.owner, l.count),
            (false, false) => l.owner.clone(),
            (true, true) => format!("{} songs", l.count),
            (true, false) => String::new(),
        };
        let page = Page::Catalogue {
            source: l.source.id.clone(),
            kind: CatKind::Playlist,
            id: l.id.clone(),
            title: l.title.clone(),
        };
        self.cat_tile(
            index,
            Tile {
                title: l.title.clone(),
                subtitle: sub,
                cover: l.cover.clone(),
                round: false,
                wide: false,
                size,
                open: Some(page.clone()),
                play: TilePlay::Page(page),
            },
            cx,
        )
    }

    /// A source's song as a tile (a Home shelf of songs): a press plays it and the songs after.
    fn song_tile(
        &self,
        index: usize,
        songs: &[CatalogueSong],
        at: usize,
        reason: String,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let song = &songs[at];
        let (list, again) = (songs.to_vec(), reason.clone());
        self.cat_tile(
            index,
            Tile {
                title: song.title.clone(),
                subtitle: song.artist.clone(),
                cover: song.cover.clone(),
                round: false,
                wide: false,
                size,
                open: None,
                play: TilePlay::Songs(songs.to_vec(), at, reason),
            },
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.play_catalogue(&list, at, &again);
            cx.notify();
        }))
    }

    /// A source's music video as a wide tile: a press plays it and the videos after it.
    pub(super) fn video_tile(
        &self,
        index: usize,
        videos: &[CatalogueVideo],
        at: usize,
        reason: String,
        size: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let video = &videos[at];
        let (list, again) = (videos.to_vec(), reason.clone());
        // A right click: "Add to playlist" (a playlist holds music videos too).
        let as_track = catalogue::video_track(video);
        let sub = match (video.artist.is_empty(), video.duration > 0.) {
            (false, true) => format!(
                "{} · {}",
                video.artist,
                super::widgets::length(video.duration)
            ),
            (false, false) => video.artist.clone(),
            (true, true) => super::widgets::length(video.duration),
            (true, false) => String::new(),
        };
        self.cat_tile(
            index,
            Tile {
                title: video.title.clone(),
                subtitle: sub,
                cover: video.cover.clone(),
                round: false,
                wide: true,
                size,
                open: None,
                play: TilePlay::Videos(videos.to_vec(), at, reason),
            },
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.play_videos(&list, at, &again);
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.open_playing_menu(as_track.clone(), event.position, cx);
                if let Some(menu) = this.menu.as_mut() {
                    menu.sub = Some("playlists");
                }
            }),
        )
    }

    /// The artist page's Videos: the source artist's own, or (a library artist) each source's
    /// videos of them, on Needle's shelf of wide tiles.
    pub(super) fn artist_videos(&self, name: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !super::video_ui::offered() {
            return None;
        }
        let videos: Vec<CatalogueVideo> = match (&self.cat.opened, &self.page) {
            (Some((open, Opened::Artist(page))), Page::Catalogue { .. }) if *open == self.page => {
                page.videos.clone()
            }
            _ => match &self.cat.more {
                Some((who, pages)) if who == name && matches!(self.page, Page::Artist(_)) => {
                    pages.iter().flat_map(|p| p.videos.clone()).collect()
                }
                _ => vec![],
            },
        };
        if videos.is_empty() {
            return None;
        }
        let reason = format!("Videos: {name}");
        let tiles: Vec<AnyElement> = (0..videos.len().min(TILES * 2))
            .map(|j| {
                self.video_tile(70_000 + j, &videos, j, reason.clone(), VIDEO_TILE, cx)
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .child(heading("Videos"))
                // The shelf has the side room inside it: it spans the page as the page does.
                .child(div().mx(px(-28.)).child(self.shelf_sized(
                    "artist-videos",
                    VIDEO_TILE,
                    VIDEO_TILE * 9. / 16.,
                    tiles,
                    cx,
                )))
                .into_any_element(),
        )
    }

    /// A source's artist while it loads (or when it could not): their name, the placeholder
    /// rows once the load has taken 300 ms (the app's rule), or the sentence of a failed
    /// request with "Try again". Once it came, Needle's own artist page shows it (see
    /// `fill_artist_page`).
    pub(super) fn catalogue_artist_page(&self, _width: f32, cx: &mut Context<Self>) -> AnyElement {
        let Page::Catalogue { title, .. } = &self.page else {
            return div().into_any_element();
        };
        let body = match &self.cat.opened_error {
            Some(error) => self.source_page_line(Err(error.clone()), cx),
            None if self.loading_since.elapsed() >= super::SKELETON_AFTER => {
                self.skeleton(cx).into_any_element()
            }
            None => div().into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_6()
                    .pt(px(96.))
                    .pb_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(display(title.clone(), 48.))
                    .child(
                        meta("Loading…", cx)
                            .when(self.cat.opened_error.is_some(), |el| el.invisible()),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    /// Home: each source's shelves (its recently played and its first picks), each titled with
    /// the source's mark, at the end of Home.
    /// A source's line above its shelves on Home: it rests (with the seconds left), or its
    /// reload failed (a press tries again).
    fn home_source_line(&self, source: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.cat.home_lines.get(source)?;
        let p = pal(cx);
        let base = div()
            .id(SharedString::from(format!("home-source-line-{source}")))
            .px_8()
            .pt_4()
            .text_size(px(12.5))
            .text_color(p.ink_2);
        Some(match line {
            HomeLine::Resting(name, until) => {
                let left = until.saturating_duration_since(std::time::Instant::now());
                base.child(format!(
                    "{name} asked Needle to wait. Try again in {} s.",
                    left.as_secs().max(1)
                ))
                .into_any_element()
            }
            HomeLine::Failed(text) => base
                .cursor_pointer()
                .hover(|s| s.text_color(p.ink))
                .child(format!("{} Try again.", sentence(text)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cat.home_asked = None;
                    this.load_catalogue_home();
                    cx.notify();
                }))
                .into_any_element(),
        })
    }

    /// A source whose reload did not come and that has no shelves yet: its place on Home (no
    /// shelves), so its line shows.
    fn keep_home_place(&mut self, info: catalogue::CatalogueInfo) {
        if !self.cat.home.iter().any(|(i, _)| i.id == info.id) {
            self.cat.home.push((info, HomePage::default()));
        }
    }

    pub(super) fn catalogue_home_shelves(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        for (s, (info, home)) in self.cat.home.iter().enumerate() {
            let source = info.item_source();
            // A source that may sign in and is not: one quiet line above its shelves.
            out.extend(self.home_sign_in_line(info, cx));
            out.extend(self.home_source_line(&info.id, cx));
            for (k, shelf_data) in home.shelves.iter().take(HOME_SHELVES).enumerate() {
                let base = 20_000 + s * 1000 + k * 100;
                let mut tiles: Vec<AnyElement> = vec![];
                let songs = shelf_data.songs.clone();
                let reason = format!("From {}", info.name);
                for j in 0..songs.len().min(TILES) {
                    tiles.push(
                        self.song_tile(base + j, &songs, j, reason.clone(), HOME_TILE, cx)
                            .into_any_element(),
                    );
                }
                tiles.extend(
                    shelf_data
                        .albums
                        .iter()
                        .take(TILES)
                        .enumerate()
                        .map(|(j, a)| {
                            self.album_tile(base + 20 + j, a, HOME_TILE, cx)
                                .into_any_element()
                        }),
                );
                tiles.extend(
                    shelf_data
                        .playlists
                        .iter()
                        .take(TILES)
                        .enumerate()
                        .map(|(j, l)| {
                            self.playlist_tile(base + 40 + j, l, HOME_TILE, cx)
                                .into_any_element()
                        }),
                );
                tiles.extend(
                    shelf_data
                        .artists
                        .iter()
                        .take(TILES)
                        .enumerate()
                        .map(|(j, a)| {
                            self.artist_tile(base + 60 + j, a, HOME_TILE, cx)
                                .into_any_element()
                        }),
                );
                if tiles.is_empty() {
                    continue;
                }
                out.push(
                    div()
                        .pt_6()
                        .child(
                            div()
                                .px_8()
                                .pb_3()
                                .flex()
                                .items_center()
                                .gap_2()
                                .children(super::marks::mark(Some(&source), 16., cx))
                                .child(display(shelf_data.title.clone(), 22.)),
                        )
                        .child(self.shelf(&format!("source-home-{base}"), HOME_TILE, tiles, cx))
                        .into_any_element(),
                );
            }
        }
        out
    }
}

/// A source's album as the library's album tile shows one.
fn group_of(album: &CatalogueAlbum) -> super::library::Group {
    super::library::Group {
        title: album.title.clone(),
        // "Single · 2024", "EP · 2023": what it is, as the source says (an album: its artist).
        subtitle: match (release_label(&album.release), album.year > 0) {
            (Some(label), true) => format!("{label} · {}", album.year),
            (Some(label), false) => label.to_string(),
            (None, true) => format!("{} · {}", album.artist, album.year),
            (None, false) => album.artist.clone(),
        },
        artwork: cover_path(&album.cover),
        seed: seed(&album.title, &album.artist),
        tracks: album.count.max(0) as usize,
        year: album.year,
        letter: String::new(),
        page: Page::Catalogue {
            source: album.source.id.clone(),
            kind: CatKind::Album,
            id: album.id.clone(),
            title: album.title.clone(),
        },
    }
}

/// What the library already holds of an artist or an album: songs by their id and by their
/// title, albums by their title (all in lower case).
struct Own {
    ids: HashSet<String>,
    titles: HashSet<String>,
    albums: HashSet<String>,
}

impl Own {
    fn of<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> Self {
        let mut own = Self {
            ids: HashSet::new(),
            titles: HashSet::new(),
            albums: HashSet::new(),
        };
        for track in tracks {
            own.ids.insert(track.id.clone());
            own.titles.insert(track.title.trim().to_lowercase());
            own.albums.insert(track.album.trim().to_lowercase());
        }
        own
    }
    fn has_song(&self, song: &CatalogueSong) -> bool {
        self.ids.contains(&catalogue::song_track(song).id)
            || self.titles.contains(&song.title.trim().to_lowercase())
    }
    fn has_album(&self, title: &str) -> bool {
        self.albums.contains(&title.trim().to_lowercase())
    }
}

fn same_release(title: &str, artist: &str, candidate: &str, credit: &str) -> bool {
    !title.trim().is_empty()
        && !artist.trim().is_empty()
        && title.trim().to_lowercase() == candidate.trim().to_lowercase()
        && artist.trim().to_lowercase() == credit.trim().to_lowercase()
}

/// A library row's artist and album ids on its source: remembered from this session, else asked
/// of the source (`song(id)`, one request). The library row itself does not keep them.
fn ids_of(source: &dyn catalogue::Catalogue, row: &Track) -> Option<(String, String)> {
    if let Some(ids) = song_ids(&row.id).filter(|(a, b)| !a.is_empty() || !b.is_empty()) {
        return Some(ids);
    }
    let (_, id) = row.source()?;
    let song = source.song(&id).ok()?;
    Some((song.artist_id, song.album_id))
}

/// The id of the artist or album named `name` on a source: the first whose name is the same
/// (in any case), else the first found.
fn find_by_name(source: &dyn catalogue::Catalogue, kind: CatKind, name: &str) -> Option<String> {
    let wanted = name.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let kinds = match kind {
        CatKind::Artist => [Kind::Artist],
        CatKind::Album => [Kind::Album],
        CatKind::Playlist => [Kind::Playlist],
    };
    let found = source.search(name, &kinds, 0).ok()?;
    let names: Vec<(String, String)> = match kind {
        CatKind::Artist => found.artists.into_iter().map(|a| (a.id, a.name)).collect(),
        CatKind::Album => found.albums.into_iter().map(|a| (a.id, a.title)).collect(),
        CatKind::Playlist => found
            .playlists
            .into_iter()
            .map(|p| (p.id, p.title))
            .collect(),
    };
    names
        .iter()
        .find(|(_, n)| n.trim().to_lowercase() == wanted)
        .or(names.first())
        .map(|(id, _)| id.clone())
        .filter(|id| !id.is_empty())
}

/// Whether a source may be asked anything for Search and Home now: a built-in source with a
/// sign-in (Apple Music) only while the listener is signed in to it. Not signed in, it is not
/// asked at all (no request to the service, no key asked for), and shows no group or shelf.
pub fn may_ask(info: &catalogue::CatalogueInfo) -> bool {
    may_ask_with(info, super::apple_music::signed_in())
}

fn may_ask_with(info: &catalogue::CatalogueInfo, apple_signed_in: bool) -> bool {
    !(info.built_in && info.id == needle_core::apple_music::source::ID) || apple_signed_in
}

/// Apple Music with no key in this build: it says so in Library, not in each search.
fn blocked(info: &catalogue::CatalogueInfo) -> bool {
    info.id == needle_core::apple_music::source::ID
        && super::apple_music::view().blocked().is_some()
}

/// The sources Search asks: those that search and may be asked (see [`may_ask`]).
fn searching(host: &needle_core::plugins::PluginHost) -> Vec<Arc<dyn catalogue::Catalogue>> {
    catalogue::all(host)
        .into_iter()
        .filter(|s| {
            let info = s.info();
            info.capabilities.search && may_ask(&info)
        })
        .collect()
}

/// Search every source that searches and may be asked (see [`may_ask`]), each on its own
/// thread; one group per source, in the core's order.
pub(super) fn search_sources(
    host: &needle_core::plugins::PluginHost,
    query: &str,
) -> Vec<SourceResults> {
    let sources: Vec<_> = catalogue::all(host)
        .into_iter()
        .filter(|s| {
            let info = s.info();
            info.capabilities.search && may_ask(&info)
        })
        .collect();
    std::thread::scope(|scope| {
        let running: Vec<_> = sources
            .iter()
            .map(|source| {
                scope.spawn(move || SourceResults {
                    source: source.info(),
                    results: source
                        .search(query, &Kind::ALL, 0)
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

/// A source's error in the listener's words.
pub fn plain_error(name: &str, error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("could not reach") || lower.contains("network") || lower.contains("connect") {
        format!("{name} cannot be reached. Check the network.")
    } else if lower.contains("not set up") {
        format!("{name} is not set up in this build.")
    } else {
        format!("{name} could not search: {error}")
    }
}

/// A sentence that ends as one.
fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
mod tests {
    use needle_core::catalogue::CatalogueInfo;

    #[test]
    fn returning_to_a_previous_query_invalidates_the_intermediate_request() {
        let mut state = super::CatState::default();
        assert!(state.request_search("a"));
        assert!(!state.request_search("a"));
        assert!(state.request_search("ab"));
        let pending = state.search_gen;
        assert!(state.request_search("a"));
        assert_ne!(pending, state.search_gen);
        assert_eq!(state.searched, "a");
        let pending = state.search_gen;
        assert!(!state.request_search(""));
        assert_ne!(pending, state.search_gen);
        assert!(state.request_search("a"));
    }

    #[test]
    fn album_completion_does_not_take_a_namesake() {
        assert!(!super::same_release(
            "Skyfall",
            "Adele",
            "Skyfall",
            "Movie Voice"
        ));
        assert!(super::same_release(
            "Skyfall",
            "Adele",
            " Skyfall ",
            "ADELE"
        ));
        assert!(!super::same_release("Skyfall", "", "Skyfall", ""));
    }

    /// A song not out yet: a press on it starts nothing; Play from another leaves it out and
    /// keeps the place of the one pressed. Albums say what they are.
    #[test]
    fn songs_not_out_yet_never_play() {
        let song = |id: &str, playable: bool| needle_core::catalogue::CatalogueSong {
            id: id.into(),
            playable,
            ..Default::default()
        };
        let list = [
            song("a", true),
            song("b", false),
            song("c", true),
            song("d", true),
        ];
        assert!(super::playable_from(&list, 1).is_none());
        let (songs, at) = super::playable_from(&list, 2).unwrap();
        let ids: Vec<_> = songs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a", "c", "d"]);
        assert_eq!(songs[at].id, "c");
        assert!(super::playable_from(&[song("x", false)], 0).is_none());
        assert_eq!(super::release_label("single"), Some("Single"));
        assert_eq!(super::release_label("ep"), Some("EP"));
        assert_eq!(super::release_label("album"), None);
    }

    /// Search: an answer already shown keeps its place when the next text's answer comes; a
    /// new source comes after (never above rows shown); an answer for an older search is
    /// dropped by its number before this.
    #[test]
    fn a_new_answer_never_moves_the_groups_shown() {
        use needle_core::catalogue::{SearchResults, SourceResults};
        let answer = |id: &str, songs: usize| SourceResults {
            source: CatalogueInfo {
                id: id.into(),
                name: id.into(),
                ..Default::default()
            },
            results: Ok(SearchResults {
                songs: (0..songs)
                    .map(|i| needle_core::catalogue::CatalogueSong {
                        id: format!("{id}{i}"),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
        };
        let mut groups = vec![];
        super::place_answer(&mut groups, answer("fast", 2));
        super::place_answer(&mut groups, answer("slow", 3));
        // The next letter: the slow one answers first this time; the order stays.
        super::place_answer(&mut groups, answer("slow", 1));
        super::place_answer(&mut groups, answer("fast", 4));
        let order: Vec<_> = groups.iter().map(|g| g.source.id.as_str()).collect();
        assert_eq!(order, ["fast", "slow"]);
        let songs = |g: &SourceResults| g.results.as_ref().map_or(0, |r| r.songs.len());
        assert_eq!((songs(&groups[0]), songs(&groups[1])), (4, 1));
        // Its placeholder has the size of its last answer.
        let shape = super::Shape::of(groups[0].results.as_ref().unwrap());
        assert_eq!(shape.songs, super::SONGS.min(4));
    }

    #[test]
    fn the_rest_of_an_artist_leaves_out_what_the_library_has() {
        use needle_core::catalogue::{CatalogueSong, ItemSource, SourceKind};
        let source = ItemSource {
            id: "sample".into(),
            name: "Sample".into(),
            mark: None,
            kind: SourceKind::Catalogue,
        };
        let song = |id: &str, title: &str| CatalogueSong {
            source: source.clone(),
            id: id.into(),
            title: title.into(),
            album: "Night Bus".into(),
            ..Default::default()
        };
        // In the library: one song added from the source, one file of the same name elsewhere.
        let added = needle_core::catalogue::song_track(&song("s1", "Open Window"));
        let file = needle_core::model::Track {
            id: "file-1".into(),
            title: "Copper Wire".into(),
            album: "Paper Comets".into(),
            ..Default::default()
        };
        let own = super::Own::of(&[added, file]);
        assert!(
            own.has_song(&song("s1", "Something else")),
            "the same source song"
        );
        assert!(own.has_song(&song("s9", "copper wire ")), "the same title");
        assert!(!own.has_song(&song("s2", "Late Ferry")));
        assert!(own.has_album("night bus") && own.has_album("Paper Comets"));
        assert!(!own.has_album("Harbour Static"));
    }

    #[test]
    fn apple_music_is_asked_only_when_signed_in() {
        let apple = CatalogueInfo {
            id: needle_core::apple_music::source::ID.into(),
            name: "Apple Music".into(),
            built_in: true,
            ..Default::default()
        };
        assert!(!super::may_ask_with(&apple, false));
        assert!(super::may_ask_with(&apple, true));
        // A plugin's catalogue is asked as before.
        let plugin = CatalogueInfo {
            id: "sample-catalogue".into(),
            name: "Sample".into(),
            ..Default::default()
        };
        assert!(super::may_ask_with(&plugin, false));
        // Not signed in, here: the app's own check says no.
        assert!(!super::may_ask(&apple));
    }
}
