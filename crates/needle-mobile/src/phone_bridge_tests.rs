//! The phone and Mac bridge calls the streaming screens need: Play next / Add to queue for
//! source songs, one source's search on its own, one song of a source, the source's ids on the
//! playing song and the songs up next, and a song's phone-timed lyrics on its video moved by the
//! shift found by sound. Fake sources only (no network); nothing is played (no sound).
use crate::{Needle, catalogue::queue_command};
use needle_core::{
    audio::{Command, QueueItem},
    catalogue::{
        self as core, AlbumPage, ArtistPage, Capabilities, Catalogue, CatalogueInfo, CatalogueSong,
        CatalogueVideo, HomePage, ItemSource, Kind, LibraryPage, PlaylistPage, SearchResults, Seed,
        SourceKind, Stream,
    },
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn tag(id: &str) -> ItemSource {
    ItemSource {
        id: id.into(),
        name: format!("Pretend {id}"),
        mark: None,
        kind: SourceKind::BuiltIn,
    }
}

/// A source that answers after `wait`, or fails with its own sentence.
struct Fake {
    id: &'static str,
    wait: Duration,
    fails: bool,
}

impl Fake {
    fn song(&self, id: &str) -> CatalogueSong {
        CatalogueSong {
            source: tag(self.id),
            id: id.into(),
            title: format!("Song {id}"),
            artist: "Band".into(),
            artist_id: "ar1".into(),
            album: "Record".into(),
            album_id: "al1".into(),
            duration: 200.,
            ..Default::default()
        }
    }
}

impl Catalogue for Fake {
    fn info(&self) -> CatalogueInfo {
        CatalogueInfo {
            id: self.id.into(),
            name: format!("Pretend {}", self.id),
            built_in: true,
            capabilities: Capabilities {
                search: true,
                song: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }
    fn search(&self, query: &str, _: &[Kind], _: u32) -> anyhow::Result<SearchResults> {
        std::thread::sleep(self.wait);
        if self.fails {
            anyhow::bail!("The service said no.");
        }
        Ok(SearchResults {
            songs: vec![self.song(query)],
            ..Default::default()
        })
    }
    fn album(&self, _: &str) -> anyhow::Result<AlbumPage> {
        anyhow::bail!("no")
    }
    fn artist(&self, _: &str) -> anyhow::Result<ArtistPage> {
        anyhow::bail!("no")
    }
    fn playlist(&self, _: &str, _: u32) -> anyhow::Result<PlaylistPage> {
        anyhow::bail!("no")
    }
    fn home(&self) -> anyhow::Result<HomePage> {
        anyhow::bail!("no")
    }
    fn radio(&self, _: &Seed) -> anyhow::Result<Vec<CatalogueSong>> {
        anyhow::bail!("no")
    }
    fn song(&self, id: &str) -> anyhow::Result<CatalogueSong> {
        Ok(Fake::song(self, id))
    }
    fn stream(&self, _: &str, _: Option<u16>) -> anyhow::Result<Stream> {
        anyhow::bail!("no")
    }
    fn library(&self, _: u32) -> anyhow::Result<LibraryPage> {
        anyhow::bail!("no")
    }
}

fn needle(dir: &tempfile::TempDir) -> Arc<Needle> {
    Needle::new(dir.path().to_string_lossy().into()).unwrap()
}

#[test]
fn compact_mobile_lists_keep_membership_and_order() {
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    for (id, title, artist) in [
        ("a", "Élan", "Two"),
        ("b", "élan", "One"),
        ("c", "Alpha", "Two"),
        ("d", "Gone", "One"),
        ("e", "First", ""),
    ] {
        needle
            .library
            .upsert(&needle_core::model::Track {
                id: id.into(),
                path: format!("{id}.flac"),
                title: title.into(),
                artist: artist.into(),
                album: "Album".into(),
                album_artist: "Group".into(),
                missing: id == "d",
                ..Default::default()
            })
            .unwrap();
    }

    let mut songs = needle.songs().unwrap();
    for by_artist in [false, true] {
        if by_artist {
            songs.sort_by_cached_key(|s| s.artist.to_lowercase());
        }
        let index = needle.song_index(by_artist).unwrap();
        let ids = index.into_iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids, songs.iter().map(|s| s.id.clone()).collect::<Vec<_>>());
        let page = needle.songs_by_ids(ids[1..3].to_vec()).unwrap();
        assert_eq!(
            page.iter().map(|s| s.id.clone()).collect::<Vec<_>>(),
            ids[1..3]
        );
    }
    let key = needle.albums().unwrap().remove(0).key;
    assert_eq!(
        needle.album_song_ids(key.clone()).unwrap(),
        needle
            .album_songs(key)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>()
    );
    let video = core::video_track(&CatalogueVideo {
        source: tag("bridge-index"),
        id: "clip".into(),
        title: "Video".into(),
        ..Default::default()
    });
    needle.library.keep_playlist_video(&video).unwrap();
    let playlist = needle
        .create_playlist(
            "Mix".into(),
            String::new(),
            vec![
                "a".into(),
                video.id.clone(),
                "d".into(),
                "c".into(),
                "a".into(),
            ],
            None,
        )
        .unwrap();
    assert_eq!(
        needle.playlist_song_ids(playlist.clone()).unwrap(),
        needle
            .playlist_songs(playlist)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>()
    );
    needle
        .rate_batch(vec!["a".into(), "b".into(), "a".into()], 9)
        .unwrap();
    assert_eq!(needle.rating("a".into()), 5);
    assert_eq!(needle.rating("b".into()), 5);
    needle.rate_batch(vec!["a".into()], 0).unwrap();
    assert_eq!(needle.rating("a".into()), 0);
    assert_eq!(needle.rating("b".into()), 5);
    let now = chrono::Utc::now().timestamp();
    for id in ["a", "d", "c"] {
        needle
            .library
            .record_listen(&needle_core::model::Listen {
                id: format!("listen-{id}"),
                track_id: id.into(),
                title: format!("Track {id}"),
                artist: "Artist".into(),
                album: "Album".into(),
                album_artist: "Group".into(),
                started_at: now - 60,
                listened_seconds: 45.0,
                duration: 60.0,
                qualified: true,
                cover: String::new(),
            })
            .unwrap();
    }
    let seeds = needle.station_seeds().unwrap();
    assert_eq!(seeds.len(), 2);
    assert_eq!(
        seeds
            .into_iter()
            .map(|s| (s.id, s.title))
            .collect::<Vec<_>>(),
        needle
            .stats(Some(30))
            .unwrap()
            .top_songs
            .into_iter()
            .filter_map(|s| Some((s.song_id?, s.title)))
            .collect::<Vec<_>>()
    );
    needle.shutdown();
}

/// Play next and Add to queue: each source song as its track, with the Windows app's reasons
/// for the same rows; nothing for an empty list.
#[test]
fn source_songs_queue_as_on_windows() {
    let fake = Fake {
        id: "bridge-queue-test",
        wait: Duration::ZERO,
        fails: false,
    };
    let songs = [fake.song("q1"), fake.song("q2")];
    let ids = |items: &[QueueItem]| items.iter().map(|i| i.track.id.clone()).collect::<Vec<_>>();
    let expected: Vec<String> = songs.iter().map(|s| core::song_track(s).id).collect();
    match queue_command(&songs, true) {
        Some(Command::PlayNext(items)) => {
            assert_eq!(ids(&items), expected);
            assert!(
                items
                    .iter()
                    .all(|i| i.reason == "Chosen to play next by you")
            );
            // The same track the Windows app queues (its ids, its link, its length).
            assert_eq!(
                items[0].track.catalogue,
                core::song_track(&songs[0]).catalogue
            );
        }
        _ => panic!("Play next"),
    }
    match queue_command(&songs, false) {
        Some(Command::Enqueue(items)) => {
            assert_eq!(ids(&items), expected);
            assert!(
                items
                    .iter()
                    .all(|i| i.reason == "Added to the queue by you")
            );
        }
        _ => panic!("Add to queue"),
    }
    assert!(queue_command(&[], true).is_none());
    // The calls themselves: nothing given, nothing queued (no song is sent to the player here,
    // so the test makes no sound).
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    assert_eq!(needle.queue_catalogue_songs(vec![], true), 0);
    // Rows (songs and videos): nothing given, nothing queued; a playlist that is not there is
    // a plain error.
    assert_eq!(needle.queue_catalogue_rows(vec![], false), 0);
    needle.play_catalogue_rows(vec![], 0);
    assert!(needle.play_playlist("gone".into(), 0, false).is_err());
    assert!(needle.queue_playlist("gone".into(), true).is_err());
    #[cfg(feature = "desktop")]
    {
        assert_eq!(needle.queue_catalogue_json("[]".into(), false).unwrap(), 0);
        assert_eq!(
            needle.queue_catalogue_rows_json("[]".into(), true).unwrap(),
            0
        );
        assert!(
            needle
                .queue_catalogue_rows_json("[{\"kind\": \"nothing\"}]".into(), true)
                .is_err()
        );
        assert!(needle.play_catalogue_rows_json("[]".into(), 0).is_ok());
        assert!(
            needle
                .queue_catalogue_json("not json".into(), true)
                .is_err()
        );
    }
    needle.shutdown();
}

/// One source's search answers on its own: two sources asked at once from two threads, the
/// fast one is back before the slow one, a failing one gives its own sentence, and a source that
/// is not on is an error (no group). The Mac's JSON twin gives the same.
#[test]
fn one_source_answers_on_its_own() {
    core::register(Arc::new(Fake {
        id: "bridge-search-slow",
        wait: Duration::from_millis(600),
        fails: false,
    }));
    core::register(Arc::new(Fake {
        id: "bridge-search-broken",
        wait: Duration::from_millis(50),
        fails: true,
    }));
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    let start = Instant::now();
    let (slow, broken) = std::thread::scope(|scope| {
        let slow = scope.spawn(|| {
            let group = needle
                .catalogue_search_source("bridge-search-slow".into(), "s9".into(), 0)
                .unwrap();
            (group, start.elapsed())
        });
        let broken = scope.spawn(|| {
            let group = needle
                .catalogue_search_source("bridge-search-broken".into(), "x".into(), 0)
                .unwrap();
            (group, start.elapsed())
        });
        (slow.join().unwrap(), broken.join().unwrap())
    });
    assert!(
        broken.1 < slow.1,
        "the fast one does not wait for the slow one"
    );
    assert!(
        slow.1 < Duration::from_millis(1100),
        "both at once: {:?}",
        slow.1
    );
    assert_eq!(slow.0.source.id, "bridge-search-slow");
    assert_eq!(slow.0.songs.len(), 1);
    assert_eq!(slow.0.songs[0].artist_id, "ar1");
    assert!(slow.0.error.is_none());
    assert_eq!(broken.0.error.as_deref(), Some("The service said no."));
    assert!(broken.0.songs.is_empty());
    assert!(
        needle
            .catalogue_search_source("bridge-search-none".into(), "x".into(), 0)
            .is_err()
    );
    #[cfg(feature = "desktop")]
    {
        // The Mac's twin.
        let json: serde_json::Value = serde_json::from_str(
            &needle
                .catalogue_search_source_json("bridge-search-slow".into(), "s8".into(), 0)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(json["source"]["id"], "bridge-search-slow");
        assert_eq!(json["results"]["Ok"]["songs"][0]["id"], "s8");
        let json: serde_json::Value = serde_json::from_str(
            &needle
                .catalogue_search_source_json("bridge-search-broken".into(), "x".into(), 0)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(json["results"]["Err"], "The service said no.");
        assert!(
            needle
                .catalogue_search_source_json("bridge-search-none".into(), "x".into(), 0)
                .is_err()
        );
    }
    // One song of a source, with its artist's and album's ids.
    let song = needle
        .catalogue_song("bridge-search-slow".into(), "s7".into())
        .unwrap();
    assert_eq!(
        (
            song.id.as_str(),
            song.artist_id.as_str(),
            song.album_id.as_str()
        ),
        ("s7", "ar1", "al1")
    );
    needle.shutdown();
}

/// The source's ids reach the phones' `Song` (a source song, a library row from a source, a
/// music video) and the Mac's song up next; a file has none.
#[test]
fn songs_carry_their_source_ids() {
    let fake = Fake {
        id: "bridge-ids-test",
        wait: Duration::ZERO,
        fails: false,
    };
    let track = core::song_track(&fake.song("i1"));
    let song = crate::Song::from(&track);
    assert_eq!(
        (
            song.source_item_id.as_str(),
            song.source_artist_id.as_str(),
            song.source_album_id.as_str()
        ),
        ("i1", "ar1", "al1")
    );
    // Added to the library: the row keeps them.
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    let ids = core::add_to_library(&needle.library, &[fake.song("i2")]).unwrap();
    let row = needle.library.track(&ids[0]).unwrap().unwrap();
    let song = crate::Song::from(&row);
    assert_eq!(
        (
            song.source_artist_id.as_str(),
            song.source_album_id.as_str()
        ),
        ("ar1", "al1")
    );
    assert_eq!(song.source_item_id, "i2");
    let projected = needle.source_rows().unwrap().remove(0);
    assert_eq!(projected.id, song.id);
    assert_eq!(projected.source_item_id, song.source_item_id);
    assert_eq!(projected.artist, song.artist);
    assert_eq!(projected.source.id, fake.id);
    // A music video: its own id (as `catalogue_radio` takes it), its artist, no album.
    let video = core::video_track(&CatalogueVideo {
        source: tag("bridge-ids-test"),
        id: "v1".into(),
        title: "Song i1 (Official Video)".into(),
        artist: "Band".into(),
        artist_id: "ar1".into(),
        song_id: "i1".into(),
        duration: 210.,
        ..Default::default()
    });
    let song = crate::Song::from(&video);
    assert_eq!(song.source_item_id, "video:v1");
    assert_eq!(song.source_artist_id, "ar1");
    assert_eq!(song.source_album_id, "");
    #[cfg(feature = "desktop")]
    {
        // The Mac's song up next: the same ids, the video sign, the song's title to show.
        let entry = crate::mac::queue_entry(&QueueItem {
            track: video.clone().into(),
            reason: String::new(),
        });
        assert!(entry.is_video);
        assert_eq!(entry.source_item_id, "video:v1");
        assert_eq!(entry.source_artist_id, "ar1");
        assert_eq!(entry.shown_title, needle_core::video::shown_title(&video));
        assert!(
            !entry.shown_title.contains("Official"),
            "{}",
            entry.shown_title
        );
        let entry = crate::mac::queue_entry(&QueueItem {
            track: track.clone().into(),
            reason: String::new(),
        });
        assert!(!entry.is_video);
        assert_eq!(entry.shown_title, "");
        assert_eq!(entry.source_album_id, "al1");
    }
    // A file: none.
    let file = needle_core::model::Track {
        id: "file".into(),
        path: dir.path().join("a.flac").to_string_lossy().into(),
        ..Default::default()
    };
    let song = crate::Song::from(&file);
    assert!(song.source_item_id.is_empty() && song.source_artist_id.is_empty());
    needle.shutdown();
}

/// A song's lyrics timed on this phone, shown on its music video of another length: the song's
/// lines on the song's times, an edit the song's (DESIGN part 20).
#[test]
fn phone_timed_lyrics_keep_the_songs_times_on_the_video() {
    let fake = Fake {
        id: "bridge-lyrics-test",
        wait: Duration::ZERO,
        fails: false,
    };
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    let ids = core::add_to_library(&needle.library, &[fake.song("l1")]).unwrap();
    let song_id = ids[0].clone();
    let mut video = core::video_track(&CatalogueVideo {
        source: tag("bridge-lyrics-test"),
        id: "lv1".into(),
        title: "Song l1 (Official Video)".into(),
        artist: "Band".into(),
        song_id: "l1".into(),
        song_duration: 200.,
        // 10 s of picture before the song starts.
        duration: 210.,
        ..Default::default()
    });
    needle.library.upsert(&video).unwrap();
    needle
        .save_timed_lyrics(
            song_id.clone(),
            vec![crate::media::LyricLine {
                time: 5.,
                text: "The first line".into(),
                words: vec![],
            }],
        )
        .unwrap();
    // The song's lines on the song's times, shift known or not (DESIGN part 20: the player's
    // `lyrics_shift` and `lyrics_timed` say how to read them on the video).
    for shift in [None, Some(-10.)] {
        let ids = video.catalogue.as_mut().unwrap();
        ids.other_shift = shift;
        ids.shift_lengths = shift.map(|_| (210., 200.));
        needle.library.upsert(&video).unwrap();
        let shown = needle.lyrics(video.id.clone()).unwrap().unwrap();
        assert!(shown.timed);
        assert_eq!(shown.belongs_to, song_id);
        assert!(
            (shown.lines[0].time - 5.).abs() < 1e-9,
            "{}",
            shown.lines[0].time
        );
    }
    needle.shutdown();
}

/// The small cover's link reaches the phones with the song itself (no list needed): a source's
/// song not in the library, an Apple Music song, a music video (its song's cover; none while
/// that is not known), a history row of a song not in the library, and the Mac's song up next.
#[test]
fn songs_carry_their_cover_link() {
    let cover = |id: &str, source: &str| CatalogueSong {
        source: ItemSource {
            id: source.into(),
            name: "Pretend".into(),
            mark: None,
            kind: SourceKind::BuiltIn,
        },
        id: id.into(),
        title: format!("Song {id}"),
        artist: "Band".into(),
        cover: format!("https://covers.example/{id}.jpg"),
        video_id: format!("v-{id}"),
        ..Default::default()
    };
    let song = core::song_track(&cover("c1", "bridge-cover-test"));
    assert_eq!(
        crate::Song::from(&song).cover_url,
        "https://covers.example/c1.jpg"
    );
    let apple = core::song_track(&cover("c2", needle_core::apple_music::source::ID));
    assert_eq!(
        crate::Song::from(&apple).cover_url,
        "https://covers.example/c2.jpg"
    );
    // A video of the song: its song's cover; not known yet: none.
    let mut video = core::video_track(&CatalogueVideo {
        source: tag("bridge-cover-test"),
        id: "v-c1".into(),
        title: "Song c1 (Official Video)".into(),
        cover: "https://pictures.example/wide.jpg".into(),
        song_id: "c9".into(),
        ..Default::default()
    });
    assert_eq!(crate::Song::from(&video).cover_url, "");
    needle_core::video::fill_from_song(&mut video, &song);
    assert_eq!(
        crate::Song::from(&video).cover_url,
        "https://covers.example/c1.jpg"
    );
    // A history row of a song not in the library.
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    needle
        .library
        .record_listen(&needle_core::model::Listen {
            id: "play-1".into(),
            track_id: song.id.clone(),
            title: "Song c1".into(),
            artist: "Band".into(),
            cover: "https://covers.example/c1.jpg".into(),
            started_at: 1_700_000_000,
            listened_seconds: 100.,
            duration: 200.,
            qualified: true,
            ..Default::default()
        })
        .unwrap();
    let rows = needle.history(0, 10).unwrap();
    assert!(rows[0].song.is_none(), "not in the library");
    assert_eq!(rows[0].cover_url, "https://covers.example/c1.jpg");
    #[cfg(feature = "desktop")]
    {
        let entry = crate::mac::queue_entry(&QueueItem {
            track: video.clone().into(),
            reason: String::new(),
        });
        assert_eq!(entry.cover_url, "https://covers.example/c1.jpg");
    }
    needle.shutdown();
}

/// A source whose video gives a new picture link each time it is asked.
struct Pictures {
    asked: std::sync::atomic::AtomicUsize,
    /// The network is away: the source cannot be reached.
    down: std::sync::atomic::AtomicBool,
}

impl Catalogue for Pictures {
    fn info(&self) -> CatalogueInfo {
        Fake {
            id: "bridge-picture-test",
            wait: Duration::ZERO,
            fails: false,
        }
        .info()
    }
    fn search(&self, _: &str, _: &[Kind], _: u32) -> anyhow::Result<SearchResults> {
        anyhow::bail!("no")
    }
    fn album(&self, _: &str) -> anyhow::Result<AlbumPage> {
        anyhow::bail!("no")
    }
    fn artist(&self, _: &str) -> anyhow::Result<ArtistPage> {
        anyhow::bail!("no")
    }
    fn playlist(&self, _: &str, _: u32) -> anyhow::Result<PlaylistPage> {
        anyhow::bail!("no")
    }
    fn home(&self) -> anyhow::Result<HomePage> {
        anyhow::bail!("no")
    }
    fn radio(&self, _: &Seed) -> anyhow::Result<Vec<CatalogueSong>> {
        anyhow::bail!("no")
    }
    fn song(&self, _: &str) -> anyhow::Result<CatalogueSong> {
        anyhow::bail!("no")
    }
    fn stream(&self, _: &str, _: Option<u16>) -> anyhow::Result<Stream> {
        anyhow::bail!("no")
    }
    fn library(&self, _: u32) -> anyhow::Result<LibraryPage> {
        anyhow::bail!("no")
    }
    fn video(&self, id: &str) -> anyhow::Result<needle_core::video::VideoLinks> {
        if self.down.load(std::sync::atomic::Ordering::SeqCst) {
            anyhow::bail!("The connection could not be made");
        }
        let n = self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        Ok(needle_core::video::VideoLinks {
            id: id.into(),
            picture: Some(needle_core::video::PictureLink {
                url: format!("http://127.0.0.1:9/picture-{n}.mp4"),
                ..Default::default()
            }),
            ..Default::default()
        })
    }
}

/// The picture a fresh link is for: the playing video, else the video a switch gets ready
/// (the song still plays); none for a song alone. A refused link of the video getting ready is
/// renewed once; a second refusal is the end, in plain words.
#[test]
fn a_switchs_video_picture_can_be_renewed() {
    use needle_core::audio::PlaybackState;
    let fake = Fake {
        id: "bridge-picture-test",
        wait: Duration::ZERO,
        fails: false,
    };
    let song = core::song_track(&fake.song("p1"));
    let video = core::video_track(&CatalogueVideo {
        source: tag("bridge-picture-test"),
        id: "pv1".into(),
        title: "Song p1 (Official Video)".into(),
        song_id: "p1".into(),
        ..Default::default()
    });
    let state = |current: &needle_core::model::Track, other: Option<&needle_core::model::Track>| {
        PlaybackState {
            current: Some(QueueItem {
                track: current.clone().into(),
                reason: String::new(),
            }),
            switch_other: other.cloned(),
            ..Default::default()
        }
    };
    let id = |t: Option<needle_core::model::Track>| t.map(|t| t.id);
    assert_eq!(id(crate::video::picture_item(&state(&song, None))), None);
    assert_eq!(
        id(crate::video::picture_item(&state(&song, Some(&video)))),
        Some(video.id.clone()),
        "the video getting ready"
    );
    assert_eq!(
        id(crate::video::picture_item(&state(&video, None))),
        Some(video.id.clone())
    );
    assert_eq!(
        id(crate::video::picture_item(&state(&video, Some(&song)))),
        Some(video.id.clone()),
        "from the video to its song: still the video's"
    );
    // Renewed for the video getting ready (what the bridge's call does with it).
    let source = Pictures {
        asked: Default::default(),
        down: Default::default(),
    };
    let getting_ready = crate::video::picture_item(&state(&song, Some(&video))).unwrap();
    needle_core::video::set_picture_gap_for_tests(Duration::from_millis(50));
    let fresh = needle_core::video::fresh_picture(&source, &getting_ready, true).unwrap();
    assert_eq!(fresh.url, "http://127.0.0.1:9/picture-1.mp4");
    // Fresh links refused at once two times in a row: the end.
    assert!(needle_core::video::fresh_picture(&source, &getting_ready, true).is_ok());
    assert!(needle_core::video::fresh_picture(&source, &getting_ready, true).is_err());
}

/// The still for the press is on `other_version` before the press (DESIGN part 17), and a
/// song's `video_cover` comes back to the core as the app hands it back.
#[test]
fn the_still_for_a_press_reaches_the_app() {
    let song = crate::catalogue::CatalogueSong {
        key: "bridge-still-test:st1".into(),
        source: crate::catalogue::SongSource {
            id: "bridge-still-test".into(),
            name: "Pretend".into(),
            mark: None,
            kind: "built_in".into(),
        },
        id: "st1".into(),
        title: "Girls".into(),
        artist: "Band".into(),
        artist_id: String::new(),
        album: String::new(),
        album_id: String::new(),
        duration: 200.,
        cover: "https://covers.example/st1.jpg".into(),
        year: 0,
        track: 0,
        disc: 0,
        format: String::new(),
        explicit: false,
        library_id: None,
        video_id: "vst1".into(),
        video_duration: 200.,
        web_url: String::new(),
        playable: true,
        sound_of_video: false,
        video_cover: "https://pictures.example/vst1.jpg".into(),
        artists: vec![],
        liked: None,
    };
    let core_song = song.to_core();
    assert_eq!(core_song.video_cover, "https://pictures.example/vst1.jpg");
    let track = core::song_track(&core_song);
    let other = crate::video::other_of(&track).unwrap();
    assert!(other.is_video);
    assert_eq!(other.still, "https://pictures.example/vst1.jpg");
}

/// The other version's picture link is in the app's hands once "get ready" kept it (no request
/// more), on `other_version.picture`; before any press `fresh_picture` is for that video.
#[test]
fn the_other_versions_picture_is_there_after_get_ready() {
    use needle_core::audio::PlaybackState;
    let fake = Fake {
        id: "bridge-ready-picture",
        wait: Duration::ZERO,
        fails: false,
    };
    let mut song = fake.song("rp1");
    song.video_id = "vrp1".into();
    let track = core::song_track(&song);
    needle_core::video::set_shape(needle_core::video::Shape::Apart);
    let before = crate::video::other_of(&track).unwrap();
    assert!(before.picture.is_none(), "nothing before get ready");
    // What get ready's one answer keeps.
    needle_core::video::keep(
        "bridge-ready-picture",
        "vrp1",
        &needle_core::video::VideoLinks {
            id: "vrp1".into(),
            picture: Some(needle_core::video::PictureLink {
                url: "http://127.0.0.1:9/picture-vrp1.mp4".into(),
                headers: vec![("Referer".into(), "x".into())],
                expires_at: Some(2_000_000_000),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let after = crate::video::other_of(&track).unwrap();
    needle_core::video::set_shape(needle_core::video::Shape::None);
    let picture = after.picture.expect("its picture link");
    assert_eq!(picture.url, "http://127.0.0.1:9/picture-vrp1.mp4");
    assert_eq!(picture.expires_at, Some(2_000_000_000));
    assert_eq!(picture.headers[0].name, "Referer");
    // Before any press, a fresh link is for the playing song's video.
    let state = PlaybackState {
        current: Some(QueueItem {
            track: track.clone().into(),
            reason: String::new(),
        }),
        ..Default::default()
    };
    let item = crate::video::picture_item(&state).expect("the song's video");
    assert!(needle_core::video::is_video(&item));
    assert_eq!(
        needle_core::video::video_of(&item),
        Some(("bridge-ready-picture".to_string(), "vrp1".to_string()))
    );
}

/// The reads an app calls many times a second never wait on the library (or anything slow)
/// while the library is written and the machine is busy. Prints the worst time of each read,
/// and of the old way of reading the playing item's stars (a library read in each `playback`).
#[test]
fn frequent_reads_do_not_wait() {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Its load would slow the real-time output test: they take turns.
    let _turn = crate::platform_output_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    let row = needle_core::model::Track {
        id: "row-1".into(),
        path: dir.path().join("a.flac").to_string_lossy().into(),
        title: "A".into(),
        rating: 3,
        ..Default::default()
    };
    needle.library.upsert(&row).unwrap();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let mut load = vec![];
    // The library written all the time (a scan, history, a saved session).
    {
        let (stop, library, dir) = (
            stop.clone(),
            needle.library.clone(),
            dir.path().to_path_buf(),
        );
        load.push(std::thread::spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::SeqCst) {
                for _ in 0..50 {
                    n += 1;
                    let _ = library.upsert(&needle_core::model::Track {
                        id: format!("load-{n}"),
                        path: dir.join(format!("{n}.flac")).to_string_lossy().into(),
                        title: format!("Load {n}"),
                        ..Default::default()
                    });
                }
            }
        }));
    }
    // A busy machine (a few threads that only count).
    for _ in 0..6 {
        let stop = stop.clone();
        load.push(std::thread::spawn(move || {
            let mut x = 0u64;
            while !stop.load(Ordering::SeqCst) {
                x = x.wrapping_mul(31).wrapping_add(7);
            }
            std::hint::black_box(x);
        }));
    }
    std::thread::sleep(Duration::from_millis(200));
    let worst = |f: &mut dyn FnMut()| {
        let mut worst = Duration::ZERO;
        for _ in 0..150 {
            let start = Instant::now();
            f();
            worst = worst.max(start.elapsed());
            std::thread::sleep(Duration::from_millis(2));
        }
        worst
    };
    let old = worst(&mut || {
        let _ = needle_core::video::heart_id(&needle.library, &row)
            .and_then(|id| needle.library.track(&id).ok().flatten());
    });
    let new = worst(&mut || {
        let _ = needle.playing_rating(&row);
    });
    let playback = worst(&mut || {
        let _ = needle.playback();
    });
    let clock = worst(&mut || {
        let _ = needle.playback_clock();
    });
    let abilities = worst(&mut || {
        let _ = needle.playing_abilities();
    });
    let other = worst(&mut || {
        let _ = needle.other_version();
    });
    let next = worst(&mut || {
        let _ = needle.up_next_first(3);
    });
    stop.store(true, Ordering::SeqCst);
    for thread in load {
        thread.join().unwrap();
    }
    eprintln!(
        "WORST stars the old way {old:?}, the stars now {new:?}, playback {playback:?}, playback_clock {clock:?}, playing_abilities {abilities:?}, other_version {other:?}, up_next_first {next:?}"
    );
    // The stars were read for the item by now, and agree with the library.
    assert_eq!(needle.playing_rating(&row), 3);
    for (name, time) in [
        ("the stars", new),
        ("playback", playback),
        ("playback_clock", clock),
        ("playing_abilities", abilities),
        ("other_version", other),
        ("up_next_first", next),
    ] {
        assert!(time < Duration::from_millis(50), "{name} waited {time:?}");
    }
    needle.shutdown();
}

/// A source's artists one by one (`[{ id, name }]`, id "" for a name with no link) reach the
/// song in the queue and the phones' `Song`, ids kept; one artist gives an empty list.
#[test]
fn a_sources_artist_list_reaches_the_song() {
    let artists = needle_core::model::artist_credits(&serde_json::json!([
        { "id": "a1", "name": "LE SSERAFIM" },
        { "id": "", "name": "ILLIT" },
        { "id": "a3", "name": "KATSEYE" },
    ]));
    let song = core::CatalogueSong {
        source: core::ItemSource::plain("bridge-artists-test"),
        id: "s1".into(),
        title: "Together".into(),
        artist: "LE SSERAFIM, ILLIT, KATSEYE".into(),
        artist_id: "a1".into(),
        duration: 200.,
        artists,
        ..Default::default()
    };
    let shown = crate::Song::from(&core::song_track(&song));
    assert_eq!(
        shown.artists,
        [("a1", "LE SSERAFIM"), ("", "ILLIT"), ("a3", "KATSEYE")].map(|(id, name)| {
            crate::SongArtist {
                id: id.into(),
                name: name.into(),
            }
        })
    );
    let alone = core::CatalogueSong {
        id: "s2".into(),
        artist: "LE SSERAFIM".into(),
        artists: vec![],
        ..song
    };
    assert!(
        crate::Song::from(&core::song_track(&alone))
            .artists
            .is_empty()
    );
}

/// "Verified" reaches the phones' and the Mac's records: a bundled plugin is, a plugin from a
/// file is not; the offer carries it (and the Mac's offer JSON); the words are the core's.
#[test]
fn the_verified_flag_reaches_the_apps() {
    let dir = tempfile::tempdir().unwrap();
    let library = needle_core::database::Library::open(dir.path()).unwrap();
    let bundled = needle_core::plugins::EXAMPLES[0].0;
    needle_core::plugins::install_example(&library, bundled).unwrap();
    let own = library.directory.join("plugins").join("my-own");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(
        own.join("plugin.toml"),
        "id = \"my-own\"\nname = \"Mine\"\n",
    )
    .unwrap();
    std::fs::write(own.join("main.js"), "function a() {}").unwrap();
    drop(library);
    let needle = needle(&dir);
    let started = Instant::now();
    let items = loop {
        let items = needle.plugins();
        if items.iter().any(|p| p.id == "my-own") && items.iter().any(|p| p.id == bundled) {
            break items;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "plugins never loaded"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let verified = |id: &str| items.iter().find(|p| p.id == id).unwrap().verified;
    assert!(verified(bundled) && !verified("my-own"));

    let offer = needle_core::plugin_link::Offer {
        token: "t".into(),
        link: "https://needle.nnx.fyi/plugins/x/list.json".into(),
        from: "needle.nnx.fyi".into(),
        secure: true,
        verified: true,
        id: "x".into(),
        name: "X".into(),
        version: "1.0.0".into(),
        description: String::new(),
        release_notes: String::new(),
        author: String::new(),
        permissions: vec![],
        permission_texts: vec![],
        heavy: false,
        installed_version: None,
        new_permissions: vec![],
        needs_yes: true,
        mark: None,
        web_sign_in: None,
    };
    assert_eq!(
        serde_json::to_value(&offer).unwrap()["verified"],
        true,
        "the Mac's JSON"
    );
    assert!(crate::catalogue::PluginOffer::from(offer).verified);
    let words = crate::catalogue::plugin_warning();
    assert_eq!(
        (words.label.as_str(), words.title.as_str()),
        ("Unverified", "Unverified plugin")
    );
    assert_eq!(words.text, needle_core::plugins::UNVERIFIED_TEXT);
    needle.shutdown();
}

/// The video quality calls (DESIGN part 19): the choice and Low data mode are kept in the
/// library (read again when the app starts), and read back wait-free; with no video playing
/// there is nothing to choose.
#[test]
fn the_video_quality_is_kept_for_the_device() {
    let (here, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let needle = needle(&here);
    needle.set_video_quality(720).unwrap();
    needle.set_low_data_mode(true).unwrap();
    needle.picture_view(1080, false, 2_000_000);
    needle.picture_stalled();
    let now = needle.video_quality();
    assert_eq!((now.choice, now.low_data), (720, true));
    assert!(
        now.heights.is_empty() && now.playing_height == 0,
        "nothing plays"
    );
    // Each reopened player must stop before the next one starts. Otherwise a
    // leftover worker can consume the next test's platform-output change.
    needle.shutdown();
    drop(needle);
    let read_quality = |dir: &tempfile::TempDir| {
        let player = self::needle(dir);
        let quality = player.video_quality();
        player.shutdown();
        quality
    };
    // Another library starts at Auto, Low data mode off; this one keeps its choice.
    let fresh = read_quality(&other);
    assert_eq!((fresh.choice, fresh.low_data), (0, false));
    // Written to the library beside the change (a busy library never holds it back): reopened
    // once it is there.
    let began = Instant::now();
    let again = loop {
        let again = read_quality(&here);
        if (again.choice, again.low_data) == (720, true) || began.elapsed() > Duration::from_secs(5)
        {
            break again;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((again.choice, again.low_data), (720, true));
    let reset = self::needle(&here);
    reset.set_video_quality(0).unwrap();
    reset.set_low_data_mode(false).unwrap();
    reset.shutdown();
}

/// A video's picture after network changes (DESIGN part 18): a request that cannot reach the
/// source (the network is not back yet) counts nothing; each refusal after a change gets a
/// fresh link, more than once for one video; two fresh links refused at once in a row, on the
/// same network, are the end.
#[test]
fn a_picture_comes_back_after_each_network_change() {
    needle_core::video::set_picture_gap_for_tests(Duration::from_millis(50));
    // Each told change counts here (the core's own gap between counted changes is 10 s).
    needle_core::network::set_told_gap_for_tests(Duration::ZERO);
    let source = Pictures {
        asked: Default::default(),
        down: std::sync::atomic::AtomicBool::new(true),
    };
    let video = core::video_track(&CatalogueVideo {
        source: tag("bridge-picture-test"),
        id: "changes".into(),
        title: "Video".into(),
        ..Default::default()
    });
    let fresh = |refused| needle_core::video::fresh_picture(&source, &video, refused);
    // Wi-Fi -> 5G, not back yet: failed requests, not refusals.
    for _ in 0..3 {
        assert!(fresh(true).is_err());
    }
    source
        .down
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(fresh(true).unwrap().url, "http://127.0.0.1:9/picture-1.mp4");
    // 5G -> Wi-Fi -> 5G: the app says each change; each refusal gets a fresh link.
    needle_core::network::set_metered(false);
    assert_eq!(fresh(true).unwrap().url, "http://127.0.0.1:9/picture-2.mp4");
    needle_core::network::set_metered(false);
    assert_eq!(fresh(true).unwrap().url, "http://127.0.0.1:9/picture-3.mp4");
    // Refused at once, two times in a row on the same network: the end, in plain words.
    assert!(fresh(true).is_ok());
    let end = fresh(true).unwrap_err();
    assert!(end.to_string().contains("sound plays on"), "{end}");
}

/// An app that tells of a network change before every refusal (too often: each would be a new
/// refusal): a video still gets at most 4 fresh picture links in 2 minutes, then the plain end.
#[test]
fn told_changes_do_not_defeat_the_picture_guard() {
    needle_core::video::set_picture_gap_for_tests(Duration::from_millis(20));
    needle_core::network::set_told_gap_for_tests(Duration::ZERO);
    let source = Pictures {
        asked: Default::default(),
        down: Default::default(),
    };
    let video = core::video_track(&CatalogueVideo {
        source: tag("bridge-picture-test"),
        id: "told-often".into(),
        title: "Video".into(),
        ..Default::default()
    });
    for _ in 0..4 {
        needle_core::network::set_metered(false);
        assert!(needle_core::video::fresh_picture(&source, &video, true).is_ok());
    }
    needle_core::network::set_metered(false);
    let end = needle_core::video::fresh_picture(&source, &video, true).unwrap_err();
    assert!(end.to_string().contains("sound plays on"), "{end}");
    assert_eq!(source.asked.load(std::sync::atomic::Ordering::SeqCst), 4);
}

/// `song_files` (for Android's question before a tag write): each song's file in the same
/// order; "" for a source's song, a song whose file is gone, and an id not in the library.
#[test]
fn song_files_give_each_songs_file() {
    let fake = Fake {
        id: "bridge-files-test",
        wait: Duration::ZERO,
        fails: false,
    };
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    let music = dir.path().join("music");
    needle_core::demo::create(&music).unwrap();
    needle_core::scan::import(
        &needle.library,
        &music,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    let mut files = needle.library.search("").unwrap();
    files.sort_by_key(|t| t.track_number);
    let source = core::add_to_library(&needle.library, &[fake.song("f1")]).unwrap();
    std::fs::remove_file(&files[1].path).unwrap();
    let ids = vec![
        files[0].id.clone(),
        source[0].clone(),
        files[1].id.clone(),
        "no-such-song".to_string(),
        files[2].id.clone(),
    ];
    let found = needle.song_files(ids).unwrap();
    assert_eq!(
        found,
        vec![
            files[0].path.clone(),
            String::new(),
            String::new(),
            String::new(),
            files[2].path.clone()
        ]
    );
    needle.shutdown();
}

/// Time the lyrics on a streamed song (FIXES-2.1.2 item 9): the song's tags come from the item
/// playing or queued when it has no library row, so the timer no longer says the song is gone.
/// A song in neither place still says so. Nothing is played (no sound).
#[test]
fn a_streamed_songs_tags_come_from_the_queue() {
    use needle_core::audio::PlaybackState;
    let fake = Fake {
        id: "bridge-tags-test",
        wait: Duration::ZERO,
        fails: false,
    };
    let song = core::song_track(&fake.song("t1"));
    let later = core::song_track(&fake.song("t2"));
    let item = |t: &needle_core::model::Track| QueueItem {
        track: t.clone().into(),
        reason: String::new(),
    };
    let state = PlaybackState {
        current: Some(item(&song)),
        queue: Arc::new(vec![item(&later)]),
        ..Default::default()
    };
    let found = |id: &str| crate::media::queued_track(&state, id).map(|t| t.title);
    assert_eq!(found(&song.id).as_deref(), Some("Song t1"));
    assert_eq!(
        found(&later.id).as_deref(),
        Some("Song t2"),
        "a queued one too"
    );
    assert_eq!(found("nowhere"), None);
    // With nothing playing, an id outside the library is still "no longer in the library".
    let dir = tempfile::tempdir().unwrap();
    let needle = needle(&dir);
    let gone = needle
        .song_tags(song.id.clone())
        .err()
        .map(|e| e.to_string());
    assert!(
        gone.as_deref()
            .is_some_and(|e| e.contains("no longer in the library")),
        "{gone:?}"
    );
    needle.shutdown();
}
