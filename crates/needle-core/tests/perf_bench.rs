//! Reproducible synthetic large-library performance benchmark for `needle-core`.
//! Uses isolated temporary directories and synthetic data only (no real libraries, audio, or windows).
//! Run with: `cargo test -p needle-core --test perf_bench -- --ignored --nocapture`
use needle_core::{
    artists::{ArtistChoice, ArtistOrder},
    database::Library,
    media::{LyricLine, Lyrics, LyricsSource},
    model::{Listen, Playlist, Track},
};
use std::time::{Duration, Instant};

/// A song's id, in no order as in the app: ordered ones make some queries look far quicker.
fn track_id(index: usize) -> String {
    let mixed = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("trk-{mixed:016x}")
}

fn build_synthetic_library(dir: &std::path::Path, track_count: usize) -> Library {
    let lib = Library::open(dir).unwrap();
    let genres = [
        "Rock",
        "Jazz",
        "Electronic",
        "Classical",
        "Pop",
        "Folk",
        "Hip-Hop",
        "Ambient",
        "Metal",
        "Soul",
        "Indie",
        "Blues",
        "Funk",
        "R&B",
        "Country",
        "Reggae",
        "Punk",
        "House",
        "Techno",
        "Soundtrack",
    ];
    let formats = ["FLAC", "MP3", "ALAC", "OPUS", "WAV"];
    let mut db = lib.connection().unwrap();
    let tx = db.transaction().unwrap();
    let mut playlist_ids: Vec<Vec<String>> = vec![Vec::new(); 16];
    let base_time = 1_700_000_000i64;
    for i in 0..track_count {
        let artist_idx = i % 350;
        let album_idx = i % 900;
        let genre = genres[i % genres.len()];
        let format = formats[i % formats.len()];
        let artist = if i % 11 == 0 {
            format!(
                "Artist {:03} feat. Artist {:03}",
                artist_idx,
                (artist_idx + 7) % 350
            )
        } else if i % 17 == 0 {
            format!(
                "Artist {:03} & Artist {:03}",
                artist_idx,
                (artist_idx + 3) % 350
            )
        } else {
            format!("Artist {:03}", artist_idx)
        };
        let album_artist = format!("Artist {:03}", album_idx % 350);
        let album = format!("Album {:04}", album_idx);
        let id = track_id(i);
        let play_count = if i % 3 == 0 {
            ((i * 17) % 45) as i64 + 1
        } else {
            0
        };
        let rating = if i % 10 == 0 {
            5
        } else if i % 7 == 0 {
            4
        } else {
            0
        };
        let artwork = if i % 20 < 18 {
            Some(format!("/art/cover-{album_idx:04}.jpg"))
        } else {
            None
        };
        let track = Track {
            id: id.clone(),
            path: format!(
                "/music/Artist {:03}/Album {:04}/{:02}-{id}.{}",
                album_idx % 350,
                album_idx,
                (i % 14) + 1,
                format.to_lowercase()
            ),
            title: if i % 25 == 0 {
                format!("Midnight Love Song {i}")
            } else {
                format!("Track Title {i:06}")
            },
            artist,
            album,
            album_artist,
            genre: genre.into(),
            year: 1970 + (album_idx % 56) as i64,
            track_number: (i % 14) as i64 + 1,
            disc: 1,
            duration: 180.0 + (i % 180) as f64,
            sample_rate: if format == "FLAC" { 96_000 } else { 44_100 },
            bit_depth: if format == "FLAC" { 24 } else { 16 },
            channels: 2,
            format: format.into(),
            bitrate: 320,
            rating,
            added_at: base_time + (i as i64) * 60,
            last_played: (play_count > 0).then_some(base_time + (i as i64) * 120),
            play_count,
            content_hash: format!("q1:hash-{i:06}"),
            artwork,
            metadata_version: needle_core::scan::METADATA_VERSION,
            ..Default::default()
        };
        Library::upsert_on(&tx, &track).unwrap();
        if i % 10 == 0 {
            let p = (i / 10) % playlist_ids.len();
            if playlist_ids[p].len() < 250 {
                playlist_ids[p].push(id);
            }
        }
    }
    tx.commit().unwrap();
    drop(db);

    let mut db = lib.connection().unwrap();
    let tx = db.transaction().unwrap();
    for i in 0..3_000usize {
        let trk_i = (i * 13) % track_count;
        let listen = Listen {
            id: format!("lsn-{i:06}"),
            track_id: track_id(trk_i),
            title: format!("Track Title {trk_i:06}"),
            artist: format!("Artist {:03}", trk_i % 350),
            album: format!("Album {:04}", trk_i % 900),
            album_artist: format!("Artist {:03}", (trk_i % 900) % 350),
            started_at: base_time + (i as i64) * 300,
            listened_seconds: 190.0,
            duration: 210.0,
            qualified: true,
            ..Default::default()
        };
        tx.execute(
            "INSERT OR IGNORE INTO listens VALUES (?,?,?,?,?)",
            rusqlite::params![
                listen.id,
                listen.track_id,
                listen.started_at,
                listen.qualified,
                serde_json::to_string(&listen).unwrap()
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    drop(db);

    for (idx, ids) in playlist_ids.into_iter().enumerate() {
        lib.save_playlist(&Playlist {
            id: format!("pl-manual-{idx:02}"),
            name: format!("Manual Mix {idx:02}"),
            track_ids: ids,
            updated_at: base_time,
            ..Default::default()
        })
        .unwrap();
    }
    for (idx, rule) in [
        "rating >= 4",
        "genre = \"Rock\" order by play_count desc",
        "year >= 2010 and bit_depth >= 24",
        "play_count > 10",
    ]
    .into_iter()
    .enumerate()
    {
        lib.save_playlist(&Playlist {
            id: format!("pl-smart-{idx:02}"),
            name: format!("Smart Mix {idx:02}"),
            query: Some(rule.into()),
            updated_at: base_time,
            ..Default::default()
        })
        .unwrap();
    }

    for i in (0..120).map(|k| k * 25) {
        if let Some(track) = lib.track(&track_id(i)).unwrap() {
            let lyrics = Lyrics {
                lines: vec![
                    LyricLine {
                        time: 1.0,
                        text: "Walking through the midnight rain".into(),
                        words: vec![],
                    },
                    LyricLine {
                        time: 5.0,
                        text: "Searching for a love song again".into(),
                        words: vec![],
                    },
                ],
                plain: String::new(),
                instrumental: false,
                source: LyricsSource::Embedded,
                provider: String::new(),
            };
            lib.keep_lyrics(&track, Some(&lyrics)).unwrap();
        }
    }
    lib
}

fn bench<T>(name: &str, iters: usize, mut f: impl FnMut() -> T) -> Duration {
    let _ = f();
    let start = Instant::now();
    for _ in 0..iters {
        let _ = std::hint::black_box(f());
    }
    let avg = start.elapsed() / iters as u32;
    println!(
        "BENCH core::{name:<36} avg={:>8.2} ms (iters={iters})",
        avg.as_secs_f64() * 1000.0
    );
    avg
}

#[test]
#[ignore]
fn core_large_library_benchmark() {
    run_library_benchmark(10_000);
}

#[test]
#[ignore = "builds two large synthetic music libraries"]
fn stress_50k_and_100k() {
    for size in [50_000, 100_000] {
        run_library_benchmark(size);
    }
}

fn run_library_benchmark(size: usize) {
    let dir = tempfile::tempdir().unwrap();
    let setup = Instant::now();
    let lib = build_synthetic_library(dir.path(), size);
    println!(
        "Setup {size} tracks + 3,000 listens + 20 playlists: {:.2} ms",
        setup.elapsed().as_secs_f64() * 1000.0
    );

    assert_eq!(lib.count().unwrap() as usize, size);
    let pls = lib.playlists().unwrap();
    assert_eq!(pls.len(), 20);
    assert!(
        pls.iter()
            .filter(|p| p.query.is_none())
            .all(|p| !p.track_ids.is_empty())
    );

    let home = lib.home(20).unwrap();
    assert!(!home.recent.is_empty() && !home.added.is_empty() && !home.most_played.is_empty());
    let albums = lib.albums("").unwrap();
    assert_eq!(albums.len(), 900);
    let found_love = lib.find("love", 10).unwrap();
    assert!(found_love.song_count > 0 && found_love.lyric_count > 0);

    bench("home(20)", 5, || lib.home(20).unwrap());
    bench("albums(\"\")", 5, || lib.albums("").unwrap());
    bench("albums_page(0, 50)", 5, || lib.albums_page(0, 50).unwrap());
    bench("artists(\"\")", 5, || {
        lib.artists_by(
            "",
            ArtistChoice {
                order: ArtistOrder::Name,
                ..Default::default()
            },
        )
        .unwrap()
    });
    bench("search_page(\"\", 0, 1000)", 5, || {
        lib.search_page("", 0, 1000).unwrap()
    });
    bench("search_page_all_chunks", 3, || {
        let first = lib.search_page("", 0, 1000).unwrap();
        let mut from = first.tracks.len();
        let total = first.total;
        let mut count = first.tracks.len();
        while from < total {
            let p = lib.search_page("", from, 5000).unwrap();
            if p.tracks.is_empty() {
                break;
            }
            count += p.tracks.len();
            from += p.tracks.len();
        }
        assert_eq!(count, size, "pagination ended early");
        count
    });
    bench("find(\"love\", 10)", 5, || lib.find("love", 10).unwrap());
    bench("find(\"Artist 010\", 10)", 5, || {
        lib.find("Artist 010", 10).unwrap()
    });
    bench("artist_albums(\"Artist 010\")", 5, || {
        lib.artist_albums("Artist 010").unwrap()
    });
    bench("top_tracks(\"Artist 010\", 10)", 5, || {
        lib.top_tracks("Artist 010", 10).unwrap()
    });
    let ids500: Vec<String> = (0..500).map(|i| track_id(i * 19)).collect();
    bench("tracks_by_ids(500)", 5, || {
        lib.tracks_by_ids(&ids500).unwrap()
    });
    bench("subfolders(\"/music\")", 5, || {
        lib.subfolders("/music").unwrap()
    });
    bench("available_page(\"\", 0, 500_000)", 3, || {
        lib.available_page("", 0, 500_000).unwrap()
    });
    bench("track(id) x 200", 3, || {
        for i in 0..200 {
            let _ = lib.track(&track_id(i)).unwrap();
        }
    });
}
