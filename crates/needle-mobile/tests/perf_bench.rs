//! Reproducible synthetic large-library performance benchmark for `needle-mobile` bridge.
//! Uses isolated temporary directories and synthetic data only (no real libraries, audio, or windows).
//! Run with: `cargo test -p needle-mobile --test perf_bench -- --ignored --nocapture`
use needle_core::{
    database::Library,
    model::{Listen, Playlist, Track},
};
use needle_mobile::Needle;
use std::time::{Duration, Instant};

/// A song's id, in no order as in the app: ordered ones make some queries look far quicker.
fn track_id(index: usize) -> String {
    let mixed = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    format!("trk-{mixed:016x}")
}

fn seed_library(dir: &std::path::Path, track_count: usize) {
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
        let rating = if i % 10 == 0 { 5 } else { 0 };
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
            title: format!("Track Title {i:06}"),
            artist,
            album,
            album_artist,
            genre: genre.into(),
            year: 1970 + (album_idx % 56) as i64,
            track_number: (i % 14) as i64 + 1,
            disc: 1,
            duration: 210.0,
            sample_rate: 48_000,
            bit_depth: 24,
            channels: 2,
            format: format.into(),
            bitrate: 320,
            rating,
            added_at: base_time + (i as i64) * 60,
            last_played: (play_count > 0).then_some(base_time + (i as i64) * 120),
            play_count,
            content_hash: format!("q1:hash-{i:06}"),
            artwork,
            ..Default::default()
        };
        Library::upsert_on(&tx, &track).unwrap();
        if i % 8 == 0 {
            let p = (i / 8) % playlist_ids.len();
            if playlist_ids[p].len() < 300 {
                playlist_ids[p].push(id);
            }
        }
    }
    tx.commit().unwrap();
    drop(db);

    let mut db = lib.connection().unwrap();
    let tx = db.transaction().unwrap();
    for i in 0..2_000usize {
        let trk_i = (i * 13) % track_count;
        let listen = Listen {
            id: format!("lsn-{i:06}"),
            track_id: track_id(trk_i),
            started_at: base_time + (i as i64) * 300,
            qualified: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&listen).unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO listens VALUES (?,?,?,?,?)",
            (
                &listen.id,
                &listen.track_id,
                listen.started_at,
                listen.qualified,
                &json,
            ),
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
        "genre = \"Rock\"",
        "year >= 2010",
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
}

fn bench<T>(name: &str, iters: usize, mut f: impl FnMut() -> T) -> Duration {
    let _ = f();
    let start = Instant::now();
    for _ in 0..iters {
        let _ = std::hint::black_box(f());
    }
    let avg = start.elapsed() / iters as u32;
    println!(
        "BENCH mobile::{name:<34} avg={:>8.2} ms (iters={iters})",
        avg.as_secs_f64() * 1000.0
    );
    avg
}

#[test]
#[ignore]
fn mobile_bridge_large_library_benchmark() {
    let dir = tempfile::tempdir().unwrap();
    seed_library(dir.path(), 10_000);
    let needle = Needle::new_quiet(dir.path().to_string_lossy().into_owned()).unwrap();

    assert_eq!(needle.song_count().unwrap(), 10_000);
    let pls = needle.playlists().unwrap();
    assert_eq!(pls.len(), 20);
    assert!(pls.iter().all(|p| p.songs > 0));
    assert_eq!(needle.albums().unwrap().len(), 900);
    assert_eq!(needle.genres().unwrap().len(), 20);

    bench("playlists() [20 playlists]", 5, || {
        needle.playlists().unwrap()
    });
    bench("playlist_songs(pl-manual-00)", 5, || {
        needle.playlist_songs("pl-manual-00".into()).unwrap()
    });
    bench("genres() [20 genres]", 5, || needle.genres().unwrap());
    bench("decades()", 5, || needle.decades().unwrap());
    bench("songs() [10,000 tracks]", 3, || needle.songs().unwrap());
    bench("search_song_ids(\"\") [10k]", 5, || {
        needle.search_song_ids("".into()).unwrap()
    });
    bench("album_of(one song)", 5, || {
        needle.album_of(track_id(500)).unwrap()
    });
    bench("home()", 5, || needle.home().unwrap());
    bench("albums() [900 albums]", 5, || needle.albums().unwrap());
    bench("artists() [350 artists]", 5, || needle.artists().unwrap());
    bench("playback() x 1000", 3, || {
        for _ in 0..1000 {
            let _ = std::hint::black_box(needle.playback());
        }
    });
    needle.shutdown();
}

/// Optional deterministic snapshot to compare two worktrees without timing the export.
#[test]
#[ignore]
fn compare_views() {
    let Some(path) = std::env::var_os("NEEDLE_QA_VIEW") else {
        return;
    };
    use std::fmt::Write;
    let dir = tempfile::tempdir().unwrap();
    seed_library(dir.path(), 10_000);
    let n = Needle::new_quiet(dir.path().to_string_lossy().into_owned()).unwrap();
    let mut out = String::new();
    for a in n.artists().unwrap() {
        writeln!(
            out,
            "artist {} {} {} {} {} {:?}",
            a.name, a.albums, a.songs, a.letter, a.plays, a.artwork
        )
        .unwrap();
    }
    let home = n.home().unwrap();
    for (name, albums) in [
        ("added", home.added),
        ("most", home.most_played),
        ("recent", home.recent),
        ("albums", n.albums().unwrap()),
    ] {
        for a in albums {
            writeln!(
                out,
                "{name} {} {} {} {} {} {} {:?}",
                a.key, a.artist, a.year, a.songs, a.duration, a.added_at, a.artwork
            )
            .unwrap();
        }
    }
    for p in n.playlists().unwrap() {
        writeln!(
            out,
            "list {} {} {:?} {:?}",
            p.id, p.songs, p.artwork, p.mosaic
        )
        .unwrap();
    }
    for g in n.genres().unwrap() {
        writeln!(out, "genre {} {} {:?}", g.name, g.songs, g.artwork).unwrap();
    }
    for d in n.decades().unwrap() {
        writeln!(out, "decade {} {} {:?}", d.year, d.songs, d.artwork).unwrap();
    }
    for t in n.songs().unwrap() {
        writeln!(out, "song {} {:?}", t.id, t.artwork).unwrap();
    }
    for query in [
        "",
        "rating >= 4 order by rating desc limit 50",
        "Artist 010",
    ] {
        for id in n.search_song_ids(query.into()).unwrap() {
            writeln!(out, "search {query} {id}").unwrap();
        }
    }
    n.shutdown();
    std::fs::write(path, out).unwrap();
}
