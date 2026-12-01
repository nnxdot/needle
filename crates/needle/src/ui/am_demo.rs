//! Debug builds only: a made-up Apple Music for pictures and tests of a test copy, with no
//! account, no key and no network. `NEEDLE_DEMO_APPLE_MUSIC` picks the state:
//! - `signed-out`: Apple Music is here, not signed in;
//! - `signed-in`: signed in, with a made-up library, home shelves, catalogue, and a silent
//!   player that only pretends to play;
//! - `not-set-up`: the token service has no key;
//! - `no-network`: the token service cannot be reached;
//! - `linux`: as Linux shows it.
//!
//! Covers come from `NEEDLE_DEMO_COVERS` (a local folder served over http), as `am-<n>.png`.
//!
//! `NEEDLE_DEMO_ROWS=1` also adds made-up library rows from a music server ("subsonic") and from
//! a plugin ("sample-catalogue"), so rows, the queue and the player show marks from three
//! sources.
use super::{am_token::TokenState, apple_music::AmView};
use anyhow::Result;
use needle_core::{
    apple_music::source::{self as am, Status},
    catalogue::{
        self, AlbumPage, ArtistPage, Capabilities, Catalogue, CatalogueAlbum, CatalogueArtist,
        CatalogueInfo, CataloguePlaylist, CatalogueSong, HomePage, Kind, LibraryPage, PlaylistPage,
        SearchResults, Seed, Shelf, SignIn, Stream,
    },
    database::Library,
    outside::{self, Event, LoadRequest, OutsidePlayer, PlayerCan, PlayerState},
};
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

static MODE: OnceLock<Option<String>> = OnceLock::new();
static SONGS: OnceLock<usize> = OnceLock::new();

fn mode() -> Option<&'static str> {
    MODE.get_or_init(|| std::env::var("NEEDLE_DEMO_APPLE_MUSIC").ok())
        .as_deref()
}

/// Set up the made-up Apple Music; true when the demo is on (the real one is not started).
pub fn start(library: &Library) -> bool {
    if std::env::var_os("NEEDLE_DEMO_ROWS").is_some() {
        let _ = catalogue::add_to_library(library, &other_rows());
    }
    let Some(mode) = mode() else {
        return false;
    };
    if matches!(mode, "signed-out" | "signed-in") {
        catalogue::register(Arc::new(Fake));
        outside::set_player_name(am::PLAYER, am::NAME);
        outside::set_source_player(am::ID, am::PLAYER, am::stream_id);
        outside::register(am::PLAYER, Arc::new(SilentPlayer::default()));
    }
    if mode == "signed-in" {
        let songs = library_songs();
        let _ = catalogue::add_to_library(library, &songs);
        let _ = SONGS.set(songs.len());
    }
    true
}

pub fn view() -> Option<AmView> {
    let mode = mode()?;
    let signed_in = mode == "signed-in";
    Some(AmView {
        on_system: mode != "linux",
        token: match mode {
            "not-set-up" => TokenState::NotSetUp,
            "no-network" => TokenState::NoNetwork,
            _ => TokenState::Ready,
        },
        status: matches!(mode, "signed-out" | "signed-in").then(|| Status {
            signed_in,
            storefront: "us".into(),
            songs: if signed_in {
                SONGS.get().copied().unwrap_or(0)
            } else {
                0
            },
            last_sync: signed_in.then(|| chrono::Utc::now().timestamp() - 12 * 60),
            syncing: false,
            error: None,
            has_player: true,
        }),
        signing_in: false,
        problem: None,
    })
}

// ---- Made-up music ------------------------------------------------------------------------

fn source() -> catalogue::ItemSource {
    Fake.info().item_source()
}

fn cover(n: usize) -> String {
    std::env::var("NEEDLE_DEMO_COVERS")
        .map(|base| format!("{}/am-{n}.png", base.trim_end_matches('/')))
        .unwrap_or_default()
}

const ALBUMS: [(&str, &str, i64); 6] = [
    ("Salt and Satellites", "Juniper Hale", 2024),
    ("Night Ferry", "Velvet Lantern Club", 2023),
    ("Low Orchard", "Ostra Wilde", 2022),
    ("Glasshouse Weather", "Kestrel & Moth", 2025),
    ("Paper Comets", "Juniper Hale", 2021),
    ("Tidewater Hymns", "Ostra Wilde", 2020),
];

const TITLES: [&str; 18] = [
    "Harbour Signal",
    "Slow Lighthouse",
    "Cinder Avenue",
    "Ferry Lights",
    "Under the Pier",
    "Midnight Timetable",
    "Orchard Gate",
    "Pale Fields",
    "Wren Song",
    "Greenhouse Rain",
    "Static Bloom",
    "Fold the Map",
    "Comet Tail",
    "Paper Moon Club",
    "Sparrow Code",
    "Low Tide Choir",
    "Saltmarsh",
    "Evening Bell",
];

fn song(n: usize) -> CatalogueSong {
    let (album, artist, year) = ALBUMS[n % ALBUMS.len()];
    CatalogueSong {
        artists: vec![],
        video_checked: None,
        playable: true,
        sound_of_video: false,
        web_url: String::new(),
        video_id: String::new(),
        video_duration: 0.,
        video_cover: String::new(),
        source: source(),
        id: format!("demo{}", 1000 + n),
        title: TITLES[n % TITLES.len()].into(),
        artist: artist.into(),
        artist_id: format!("artist-{}", artist.len()),
        album: album.into(),
        album_id: format!("album-{}", n % ALBUMS.len()),
        duration: 170. + (n * 23 % 90) as f64,
        cover: cover(n % ALBUMS.len()),
        year,
        track: (n / ALBUMS.len() + 1) as i64,
        disc: 1,
        format: "AAC".into(),
        explicit: false,
    }
}

/// The made-up Apple Music source, for tests.
#[cfg(test)]
pub fn register_for_tests() {
    catalogue::register(Arc::new(Fake));
}

/// Made-up rows from a music server and from a plugin.
fn other_rows() -> Vec<CatalogueSong> {
    let row =
        |source: &str, kind, n: usize, title: &str, artist: &str, album: &str| CatalogueSong {
            source: catalogue::ItemSource {
                id: source.into(),
                name: source.into(),
                mark: None,
                kind,
            },
            id: format!("row{n}"),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration: 200. + n as f64 * 7.,
            cover: std::env::var("NEEDLE_DEMO_COVERS")
                .map(|base| format!("{}/pl-{}.png", base.trim_end_matches('/'), n % 6))
                .unwrap_or_default(),
            year: 2022,
            track: n as i64 + 1,
            disc: 1,
            format: "FLAC".into(),
            ..Default::default()
        };
    use catalogue::SourceKind::{Catalogue as Plugin, Server};
    vec![
        row(
            "subsonic",
            Server,
            0,
            "Basement Tapes",
            "Room Tone",
            "Home Server",
        ),
        row(
            "subsonic",
            Server,
            1,
            "Quiet Rack",
            "Room Tone",
            "Home Server",
        ),
        row(
            "sample-catalogue",
            Plugin,
            2,
            "Morning Static",
            "Field Choir",
            "Sample Sessions",
        ),
        row(
            "sample-catalogue",
            Plugin,
            3,
            "Open Window",
            "Field Choir",
            "Sample Sessions",
        ),
    ]
}

fn library_songs() -> Vec<CatalogueSong> {
    (0..12).map(song).collect()
}

fn album(n: usize) -> CatalogueAlbum {
    let (title, artist, year) = ALBUMS[n % ALBUMS.len()];
    CatalogueAlbum {
        artists: vec![],
        release: String::new(),
        web_url: String::new(),
        source: source(),
        id: format!("album-{n}"),
        title: title.into(),
        artist: artist.into(),
        artist_id: format!("artist-{}", artist.len()),
        cover: cover(n),
        year,
        count: 3,
    }
}

fn playlist(n: usize) -> CataloguePlaylist {
    let names = [
        "Morning Commute",
        "Rainy Afternoon",
        "Long Drive Home",
        "Quiet Hours",
    ];
    CataloguePlaylist {
        web_url: String::new(),
        source: source(),
        id: format!("p.demo{n}"),
        title: names[n % names.len()].into(),
        owner: "You".into(),
        cover: cover((n + 2) % ALBUMS.len()),
        count: 12 + n as i64 * 5,
    }
}

fn artist(name: &str, n: usize) -> CatalogueArtist {
    CatalogueArtist {
        web_url: String::new(),
        source: source(),
        id: format!("artist-{}", name.len()),
        name: name.into(),
        cover: cover(n),
    }
}

/// A made-up Apple Music catalogue: the same shapes as the real source.
struct Fake;

impl Catalogue for Fake {
    fn info(&self) -> CatalogueInfo {
        CatalogueInfo {
            id: am::ID.into(),
            name: am::NAME.into(),
            capabilities: Capabilities {
                video: false,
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
            sign_in: SignIn::WebPage,
            built_in: true,
            mark: None,
        }
    }
    fn search(&self, query: &str, _kinds: &[Kind], _page: u32) -> Result<SearchResults> {
        let q = query.to_lowercase();
        let hit = |s: &str| s.to_lowercase().contains(&q) || q.len() < 2;
        let mut songs: Vec<_> = (0..18)
            .map(song)
            .filter(|s| hit(&s.title) || hit(&s.artist) || hit(&s.album))
            .collect();
        if songs.is_empty() {
            songs = (0..5).map(song).collect();
        }
        Ok(SearchResults {
            videos: vec![],
            songs,
            albums: (0..4).map(album).collect(),
            artists: vec![artist("Juniper Hale", 0), artist("Ostra Wilde", 2)],
            playlists: (0..2).map(playlist).collect(),
            more: false,
        })
    }
    fn album(&self, id: &str) -> Result<AlbumPage> {
        let n: usize = id.trim_start_matches("album-").parse().unwrap_or(0) % ALBUMS.len();
        let songs = (0..18)
            .map(song)
            .filter(|s| s.album == ALBUMS[n].0)
            .collect();
        Ok(AlbumPage {
            videos: vec![],
            album: album(n),
            songs,
        })
    }
    fn artist(&self, id: &str) -> Result<ArtistPage> {
        let name = ALBUMS
            .iter()
            .map(|a| a.1)
            .find(|a| format!("artist-{}", a.len()) == id)
            .unwrap_or("Juniper Hale");
        Ok(ArtistPage {
            description: String::new(),
            banner: String::new(),
            songs_playlist: None,
            appears_on: vec![],
            subscribers: String::new(),
            audience: String::new(),
            playlists: vec![],
            featured_on: vec![],
            videos: vec![],
            artist: artist(name, 0),
            songs: (0..18).map(song).filter(|s| s.artist == name).collect(),
            albums: (0..6).map(album).filter(|a| a.artist == name).collect(),
            // A single of theirs (made up), and the other made-up artists as related.
            singles: (0..6)
                .map(album)
                .filter(|a| a.artist == name)
                .take(1)
                .map(|mut a| {
                    a.id = format!("{}-single", a.id);
                    a.title = format!("{} (Single)", a.title);
                    a.year += 1;
                    a
                })
                .collect(),
            related: ["Velvet Lantern Club", "Ostra Wilde"]
                .iter()
                .filter(|n| **n != name)
                .map(|n| artist(n, 1))
                .collect(),
        })
    }
    fn playlist(&self, id: &str, _page: u32) -> Result<PlaylistPage> {
        let n: usize = id.trim_start_matches("p.demo").parse().unwrap_or(0);
        Ok(PlaylistPage {
            videos: vec![],
            playlist: playlist(n),
            songs: (0..12).map(|i| song(i * 5 + n)).collect(),
            more: false,
            ..Default::default()
        })
    }
    fn home(&self) -> Result<HomePage> {
        Ok(HomePage {
            shelves: vec![
                Shelf {
                    title: "Recently played".into(),
                    songs: (3..11).map(song).collect(),
                    ..Default::default()
                },
                Shelf {
                    title: "Made for you".into(),
                    albums: (0..6).map(album).collect(),
                    playlists: (0..2).map(playlist).collect(),
                    ..Default::default()
                },
            ],
        })
    }
    fn radio(&self, _seed: &Seed) -> Result<Vec<CatalogueSong>> {
        anyhow::bail!("Apple Music radio is not in Needle")
    }
    fn song(&self, id: &str) -> Result<CatalogueSong> {
        let n: usize = id
            .trim_start_matches("demo")
            .parse::<usize>()
            .unwrap_or(1000)
            - 1000;
        Ok(song(n))
    }
    fn stream(&self, id: &str, _failed: Option<u16>) -> Result<Stream> {
        Ok(Stream::Outside {
            player: am::PLAYER.into(),
            id: am::stream_id(id).unwrap_or_default(),
        })
    }
    fn library(&self, _page: u32) -> Result<LibraryPage> {
        Ok(LibraryPage {
            songs: library_songs(),
            albums: (0..6).map(album).collect(),
            playlists: (0..4).map(playlist).collect(),
            more: false,
            artists: vec![],
        })
    }
    fn refuses(&self, change: catalogue::Change) -> Option<String> {
        am::current().and_then(|s| s.refuses(change)).or_else(|| {
            Some("Apple Music does not let other apps do that. Do this in Apple Music.".into())
        })
    }
}

/// The loaded song's id, where it was started or paused, and since when it plays.
type Now = Option<(String, f64, Option<Instant>)>;

/// A player that plays nothing: it says it plays, and counts the time.
#[derive(Default)]
struct SilentPlayer {
    now: Arc<Mutex<Now>>,
    ticking: AtomicBool,
}

impl SilentPlayer {
    fn tick(&self) {
        if self.ticking.swap(true, Ordering::SeqCst) {
            return;
        }
        let now = self.now.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(250));
                let at = now.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some((_, from, Some(since))) = at {
                    outside::event(
                        am::PLAYER,
                        Event::Time {
                            position: from + since.elapsed().as_secs_f64(),
                            duration: 240.,
                        },
                    );
                }
            }
        });
    }
}

impl OutsidePlayer for SilentPlayer {
    fn load(&self, request: LoadRequest) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((request.id.clone(), request.start_at, None));
        let id = Some(request.id);
        outside::event(
            am::PLAYER,
            Event::State {
                id: id.clone(),
                state: PlayerState::Loading,
            },
        );
        outside::event(
            am::PLAYER,
            Event::State {
                id,
                state: PlayerState::Paused,
            },
        );
        self.tick();
    }
    fn play(&self) {
        let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((id, _, since)) = now.as_mut() {
            *since = Some(Instant::now());
            outside::event(
                am::PLAYER,
                Event::State {
                    id: Some(id.clone()),
                    state: PlayerState::Playing,
                },
            );
        }
    }
    fn pause(&self) {
        let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((id, from, since)) = now.as_mut() {
            if let Some(at) = since.take() {
                *from += at.elapsed().as_secs_f64();
            }
            outside::event(
                am::PLAYER,
                Event::State {
                    id: Some(id.clone()),
                    state: PlayerState::Paused,
                },
            );
        }
    }
    fn seek(&self, seconds: f64) {
        let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, from, since)) = now.as_mut() {
            *from = seconds;
            if since.is_some() {
                *since = Some(Instant::now());
            }
        }
    }
    fn set_volume(&self, _volume: f32) {}
    fn stop(&self) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    fn can(&self) -> PlayerCan {
        PlayerCan {
            seek: true,
            exact_time: true,
            rate: false,
            pitch: false,
            // The demo sets no volume.
            volume: false,
        }
    }
}
