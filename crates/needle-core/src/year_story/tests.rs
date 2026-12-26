use super::*;
use crate::model::{Listen, Track};

fn listen(id: &str, track: &str, artist: &str, at: i64, seconds: f64) -> Listen {
    Listen {
        album_artist: Default::default(),
        cover: Default::default(),
        id: id.into(),
        track_id: track.into(),
        title: format!("{track} title"),
        artist: artist.into(),
        album: format!("{artist} album"),
        started_at: at,
        listened_seconds: seconds,
        duration: seconds.max(100.),
        qualified: seconds >= 50.,
    }
}

fn at(y: i32, m: u32, d: u32, h: u32) -> i64 {
    Local
        .with_ymd_and_hms(y, m, d, h, 0, 0)
        .earliest()
        .unwrap()
        .timestamp()
}

/// A small solid cover in `dir`.
fn cover(dir: &Path, name: &str, rgb: [u8; 3]) -> String {
    let path = dir.join(format!("{name}.png"));
    image::RgbImage::from_pixel(40, 40, image::Rgb(rgb))
        .save(&path)
        .unwrap();
    path.to_string_lossy().into_owned()
}

fn song(library: &Library, id: &str, artist: &str, genre: &str, artwork: Option<String>) {
    library
        .upsert(&Track {
            id: id.into(),
            path: format!("{id}.flac"),
            title: format!("{id} title"),
            artist: artist.into(),
            album: format!("{artist} album"),
            album_artist: artist.into(),
            genre: genre.into(),
            artwork,
            ..Default::default()
        })
        .unwrap();
}

#[test]
fn new_year_replays_the_same_completed_story() {
    use crate::wrapped::{default_year, home_year, year_card_big};
    let dec = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
    let jan = dec.succ_opt().unwrap();
    assert_eq!(home_year(dec), Some(2026));
    assert!(year_card_big(dec));
    assert_eq!(home_year(jan), None);
    assert!(!year_card_big(jan));
    assert_eq!(default_year(&[2027, 2026], jan), 2026);
    assert_eq!(default_year(&[2027], jan), 2027);
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    song(&library, "a", "Mara Quinn", "Folk", None);
    let end = at(2026, 12, 1, 0);
    let start = at(2027, 1, 1, 0);
    for (i, time) in [end - 1, end, start - 1, start].into_iter().enumerate() {
        library
            .record_listen(&listen(&i.to_string(), "a", "Mara Quinn", time, 100.))
            .unwrap();
    }
    for year in [2026, 2027] {
        let story = library.year_story(year).unwrap();
        assert_eq!(story.plays, 1);
        assert_eq!(story.days.len(), 334);
        assert_eq!(story.days[if year == 2026 { 333 } else { 0 }], 1.);
    }
}

#[test]
fn a_normal_year() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let red = cover(dir.path(), "red", [220, 40, 30]);
    let blue = cover(dir.path(), "blue", [30, 60, 220]);
    song(&library, "a", "Mara Quinn", "Hardcore", Some(red.clone()));
    song(
        &library,
        "b",
        "Oda Lind",
        "Jazz; Hardcore",
        Some(blue.clone()),
    );
    song(
        &library,
        "c",
        "Vela Park",
        "Folk",
        Some("missing.png".into()),
    );
    let hour = 3600.;
    for l in [
        // Last year: not counted, but makes "a" an old song.
        listen("0", "a", "Mara Quinn", at(2023, 12, 30, 20), hour),
        // Mara Quinn leads January and March; Oda Lind leads February.
        listen("1", "a", "Mara Quinn", at(2025, 1, 5, 23), hour),
        listen("2", "a", "Mara Quinn", at(2025, 1, 6, 1), hour),
        listen("3", "b", "Oda Lind", at(2025, 2, 1, 14), hour),
        listen("4", "a", "Mara Quinn", at(2025, 3, 1, 0), hour),
        listen("5", "a", "Mara Quinn", at(2025, 3, 1, 2), hour),
        listen("6", "c", "Vela Park", at(2025, 3, 2, 10), hour / 2.),
        // Next year: not counted.
        listen("7", "b", "Oda Lind", at(2026, 1, 1, 1), hour),
    ] {
        library.record_listen(&l).unwrap();
    }
    let s = library.year_story(2025).unwrap();
    assert_eq!(s.year, 2025);
    assert!((s.seconds - 5.5 * hour).abs() < 1e-6);
    assert_eq!(s.plays, 6);
    assert_eq!(s.new_songs, 2);
    assert_eq!(s.artists, 3);
    assert_eq!(s.days.len(), 334);
    // 1 March is the busiest day (two hours).
    assert_eq!(s.days[59], 1.0);
    assert_eq!(s.days[4], 0.5);
    assert_eq!(s.days[1], 0.0);
    assert_eq!(s.days_with_music, 5);
    assert_eq!(s.months.len(), 11);
    assert_eq!(s.top_month, 2);
    let top = s.top_artist.as_ref().unwrap();
    assert_eq!(top.name, "Mara Quinn");
    assert_eq!(top.plays, 4);
    assert_eq!(top.months_at_top, 2);
    // No artist photo: their top album's cover.
    assert_eq!(top.image.as_deref(), Some(red.as_str()));
    assert_eq!(s.top_songs[0].id, "a");
    assert_eq!(s.top_songs[0].plays, 4);
    assert_eq!(s.top_songs[0].artwork.as_deref(), Some(red.as_str()));
    // A missing cover file is left out.
    assert_eq!(
        s.top_songs.iter().find(|t| t.id == "c").unwrap().artwork,
        None
    );
    // Hardcore: 4 h of "a" and half of "b"; jazz the other half; folk half an hour.
    assert_eq!(s.genres[0].name, "Hardcore");
    assert!((s.genres[0].share - 4.5 / 5.5).abs() < 1e-4);
    let sum: f32 = s.genres.iter().map(|g| g.share).sum();
    assert!((sum - 1.).abs() < 1e-4);
    // 4 of 5.5 hours from 23:00 to 04:00.
    assert!((s.late_share - 4. / 5.5).abs() < 1e-4);
    assert_eq!(s.sound_line, "Mostly hardcore, mostly after 11 pm.");
    assert_eq!(s.sound_accent, "hardcore");
    assert!(s.sound_foot.starts_with("Your busiest hour was "));
    assert_eq!(s.covers, vec![red.clone(), blue.clone()]);
    assert_eq!(s.palettes.len(), 7);
    // Pages 1 and 7 from the red cover: reddish and dark; page 3 has no picture.
    let red_page = s.palettes[0];
    assert_eq!(red_page, s.palettes[6]);
    assert!(red_page.iter().all(|c| colors::luminance(*c) <= 0.205));
    assert!(((red_page[0] >> 16) & 255) > (red_page[0] & 255));
    assert_eq!(s.palettes[2], FALLBACK_PALETTES[2]);
    // Page 6: the top genre's top album, red too.
    assert_eq!(s.palettes[5], red_page);
}

#[test]
fn an_empty_year() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let s = library.year_story(2025).unwrap();
    assert_eq!(s.seconds, 0.);
    assert_eq!(s.plays, 0);
    assert_eq!(s.days.len(), 334);
    assert!(s.days.iter().all(|d| *d == 0.));
    assert_eq!(s.days_with_music, 0);
    assert_eq!(s.months, vec![0.; 11]);
    assert_eq!(s.top_month, 0);
    assert!(s.top_artist.is_none());
    assert!(s.top_songs.is_empty() && s.genres.is_empty() && s.covers.is_empty());
    assert_eq!(s.peak_hour, None);
    assert_eq!(s.late_share, 0.);
    assert_eq!(s.sound_line, "No music yet.");
    assert_eq!(s.sound_accent, "");
    assert_eq!(s.sound_foot, "");
    assert_eq!(s.palettes, FALLBACK_PALETTES.to_vec());
    // The picture still draws.
    let out = dir.path().join("empty.png");
    library.year_story_picture(&s, &out).unwrap();
    assert!(out.is_file());
}

#[test]
fn a_leap_year_counts_335_days_and_never_december() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    song(&library, "a", "Mara Quinn", "Jazz", None);
    library
        .record_listen(&listen("1", "a", "Mara Quinn", at(2024, 11, 30, 12), 200.))
        .unwrap();
    // December is not counted, so the story stays the same while people share it.
    library
        .record_listen(&listen("3", "a", "Mara Quinn", at(2024, 12, 2, 12), 900.))
        .unwrap();
    library
        .record_listen(&listen("2", "a", "Mara Quinn", at(2024, 2, 29, 12), 100.))
        .unwrap();
    let s = library.year_story(2024).unwrap();
    assert_eq!(s.days.len(), 335);
    assert_eq!(s.days[334], 1.0);
    assert!((s.seconds - 300.).abs() < 1e-6);
    assert_eq!(s.months.len(), 11);
    assert_eq!(s.days[59], 0.5);
    assert_eq!(s.days_with_music, 2);
    assert_eq!(library.year_story(2023).unwrap().days.len(), 334);
}

#[test]
fn the_worst_case_holds() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let artist = "Orquesta Sinfónica Nacional de Radio y Televisión Española 60";
    assert!(artist.chars().count() >= 60);
    let title = "Piano Concerto No. 2 in C minor, Op. 18: II. Adagio sostenuto, live in Madrid";
    let art = cover(dir.path(), "grey", [90, 90, 90]);
    library
        .upsert(&Track {
            id: "a".into(),
            path: "a.flac".into(),
            title: title.into(),
            artist: artist.into(),
            album: "Concertos".into(),
            genre: "Classical".into(),
            artwork: Some(art),
            ..Default::default()
        })
        .unwrap();
    let mut l = listen("1", "a", artist, at(2026, 1, 31, 15), 3600.);
    l.title = title.into();
    library.record_listen(&l).unwrap();
    let s = library.year_story(2026).unwrap();
    assert_eq!(s.plays, 1);
    assert_eq!(s.days_with_music, 1);
    assert_eq!(s.days[30], 1.0);
    assert_eq!(s.top_month, 0);
    assert_eq!(s.top_artist.as_ref().unwrap().months_at_top, 1);
    assert_eq!(s.top_songs.len(), 1);
    assert_eq!(s.top_songs[0].title, title);
    assert_eq!(s.genres.len(), 1);
    assert_eq!(s.genres[0].share, 1.);
    assert_eq!(s.peak_hour, Some(15));
    assert_eq!(s.sound_line, "All classical.");
    assert_eq!(s.sound_accent, "classical");
    assert_eq!(s.sound_foot, "You listened on one day.");
    assert_eq!(s.covers.len(), 1);
    // The names are cut with an ellipsis in the picture.
    let svg = picture::svg(&s);
    assert!(svg.contains('…'));
    assert!(!svg.contains(artist));
    let out = dir.path().join("worst.png");
    library.year_story_picture(&s, &out).unwrap();
    if let Some(path) = std::env::var_os("NEEDLE_YEAR_WORST_PICTURE") {
        std::fs::copy(&out, path).unwrap();
    }
    let picture = image::open(&out).unwrap();
    assert_eq!(
        (picture.width(), picture.height()),
        (PICTURE_WIDTH, PICTURE_HEIGHT)
    );
}

#[test]
fn the_picture_is_a_1080_by_1920_png() {
    let dir = tempfile::tempdir().unwrap();
    let covers: Vec<String> = [
        [196, 81, 47],
        [31, 111, 106],
        [226, 180, 108],
        [61, 90, 158],
        [176, 70, 106],
    ]
    .iter()
    .enumerate()
    .map(|(i, rgb)| cover(dir.path(), &format!("c{i}"), *rgb))
    .collect();
    let story = YearStory {
        year: 2026,
        seconds: 412. * 3600.,
        top_artist: Some(StoryArtist {
            name: "Mara Quinn".into(),
            ..Default::default()
        }),
        top_songs: vec![StorySong {
            title: "Lights & <us>".into(),
            ..Default::default()
        }],
        genres: ["Hardcore", "Dream pop", "Jazz", "Ambient"]
            .iter()
            .zip([0.4, 0.3, 0.2, 0.1])
            .map(|(name, share)| StoryGenre {
                name: name.to_string(),
                share,
            })
            .collect(),
        covers,
        palettes: FALLBACK_PALETTES.to_vec(),
        ..Default::default()
    };
    let svg = picture::svg(&story);
    assert!(svg.contains("Lights &amp; &lt;us&gt;"));
    assert!(svg.contains("<polygon"));
    assert_eq!(svg.matches("<image").count(), 5);
    let png = picture_png(&story).unwrap();
    // To look at it: NEEDLE_YEAR_PICTURE=path cargo test.
    if let Some(path) = std::env::var_os("NEEDLE_YEAR_PICTURE") {
        std::fs::write(path, &png).unwrap();
    }
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let picture = image::load_from_memory(&png).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (1080, 1920));
    // The big cover shows at the top left; the foot is near the ink colour.
    let top = picture.get_pixel(100, 100);
    assert!(top[0] > 150 && top[2] < 120, "{top:?}");
    let foot = picture.get_pixel(1040, 1900);
    assert!(foot.0.iter().all(|c| *c < 90), "{foot:?}");
}

#[test]
fn sound_lines_follow_the_rules() {
    let genre = |name: &str, share: f32| StoryGenre {
        name: name.into(),
        share,
    };
    let lines = |genres: &[StoryGenre], late: f32, hour: Option<u8>, days: u32| {
        sound_lines(3600., genres, late, hour, days)
    };
    assert_eq!(
        lines(&[genre("Hardcore", 0.31)], 0.6, Some(1), 300),
        (
            "Mostly hardcore, mostly after 11 pm.".into(),
            "hardcore".into(),
            "Your busiest hour was 1 am.".into()
        )
    );
    assert_eq!(
        lines(&[genre("Classical", 1.)], 0., Some(15), 1).0,
        "All classical."
    );
    assert_eq!(
        lines(&[genre("Classical", 1.)], 0., Some(15), 1).2,
        "You listened on one day."
    );
    assert_eq!(
        lines(&[genre("Jazz", 0.5)], 0.1, Some(12), 9).0,
        "Mostly jazz."
    );
    assert_eq!(
        lines(&[genre("Jazz", 0.5)], 0.1, Some(12), 9).2,
        "Your busiest hour was 12 pm."
    );
    let spread = [genre("Jazz", 0.19), genre("Folk", 0.18)];
    let (line, accent, _) = lines(&spread, 0., Some(0), 9);
    assert_eq!(line, "A bit of everything.");
    assert_eq!(accent, "");
    assert_eq!(
        lines(&spread, 0., Some(0), 9).2,
        "Your busiest hour was 12 am."
    );
    assert_eq!(
        lines(&[], 0.7, Some(23), 9).0,
        "A bit of everything, mostly after 11 pm."
    );
    assert_eq!(
        lines(&[], 0.7, Some(23), 9).2,
        "Your busiest hour was 11 pm."
    );
    assert_eq!(
        lines(&[genre("Dream Pop", 0.4)], 0., None, 9).0,
        "Mostly dream pop."
    );
    assert_eq!(
        lines(&[genre("K-Pop", 0.4)], 0., None, 9).0,
        "Mostly K-Pop."
    );
    assert_eq!(lines(&[genre("EDM", 0.4)], 0., None, 9).1, "EDM");
    assert_eq!(
        lines(&[genre("UK Garage", 0.4)], 0., None, 9).0,
        "Mostly UK garage."
    );
    // Every line: no em dashes, ends with a full stop, sentence case.
    for (line, _, foot) in [
        lines(&[genre("Hardcore", 0.31)], 0.6, Some(1), 300),
        lines(&spread, 0., Some(0), 9),
    ] {
        for text in [line, foot] {
            assert!(!text.contains('—') && text.ends_with('.'));
            assert!(text.chars().next().unwrap().is_uppercase());
        }
    }
    assert_eq!(hour_name(0), "12 am");
    assert_eq!(hour_name(1), "1 am");
    assert_eq!(hour_name(12), "12 pm");
    assert_eq!(hour_name(13), "1 pm");
    assert_eq!(hour_name(23), "11 pm");
}
