//! "Your year in music", the story: the numbers, the sentences and the colours every app shows,
//! and the share picture (see YEAR-STORY.md). One call, so every app tells the same story.
use crate::database::Library;
use anyhow::Result;
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use rusqlite::params;
use std::{collections::HashMap, path::Path};

mod colors;
mod picture;

pub use picture::{HEIGHT as PICTURE_HEIGHT, WIDTH as PICTURE_WIDTH, picture_png};

/// A year of listening, ready for the seven story pages.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YearStory {
    pub year: i32,
    /// Listening time in seconds.
    pub seconds: f64,
    pub plays: u32,
    /// Songs first heard that year.
    pub new_songs: u32,
    /// Artists heard that year.
    pub artists: u32,
    /// One per day from 1 January to 30 November (334, or 335 in a leap year), 0..=1, relative
    /// to the busiest day. The story does not count December.
    pub days: Vec<f32>,
    pub days_with_music: u32,
    /// January to November (always 11), seconds. The story does not count December.
    pub months: Vec<f64>,
    /// 0 = January.
    pub top_month: u32,
    pub top_artist: Option<StoryArtist>,
    /// Up to 5, most played first.
    pub top_songs: Vec<StorySong>,
    /// The year's most played song ids, most first, up to 50 (Play top 50, Make a playlist).
    pub top_song_ids: Vec<String>,
    /// Up to 6, most first. The share is of the listening time with a genre tag; a song with
    /// two genres gives each half of its time, so all genres together make 1.
    pub genres: Vec<StoryGenre>,
    /// The hour (0 to 23, local) with the most listening.
    pub peak_hour: Option<u8>,
    /// Share of listening time from 23:00 to 04:00 local.
    pub late_share: f32,
    /// Page 6 title, for example "Mostly hardcore, mostly after 11 pm."
    pub sound_line: String,
    /// The word in `sound_line` to colour amber, for example "hardcore" (empty for none).
    pub sound_accent: String,
    /// For example "Your busiest hour was 1 am." (empty for a year with no music).
    pub sound_foot: String,
    /// Up to 12 artwork paths of the year's most played albums (existing files only).
    pub covers: Vec<String>,
    /// 7 entries, one per page, three colours 0xRRGGBB each, from that page's image.
    pub palettes: Vec<[u32; 3]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryArtist {
    pub name: String,
    pub seconds: f64,
    pub plays: u32,
    /// Months where they were the most played artist.
    pub months_at_top: u32,
    /// An artist picture, or their top album's cover (existing files only).
    pub image: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorySong {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub plays: u32,
    /// The song's cover (existing files only).
    pub artwork: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryGenre {
    pub name: String,
    /// 0..=1 of the year's listening time with a genre tag.
    pub share: f32,
}

/// The drawing's own page colours, for pages with no picture.
pub const FALLBACK_PALETTES: [[u32; 3]; 7] = [
    [0xc4512f, 0x1f6f6a, 0xe2b46c],
    [0xe2b46c, 0xc4512f, 0x3a1f14],
    [0x2a8c88, 0x1d3b5a, 0xe2b46c],
    [0x4f7d6b, 0x22313a, 0xc9a27a],
    [0xc43d4b, 0x2a1420, 0xe08a3a],
    [0x3d5a9e, 0xb0466a, 0x141018],
    [0xe2b46c, 0x1f6f6a, 0xc4512f],
];

/// The genre with at least this share is what the year "mostly" was.
const MOSTLY: f32 = 0.2;
/// The genre with at least this share is "all" the year was.
const ALL: f32 = 0.9;
/// Listening late at least this share of the time is "mostly after 11 pm".
const MOSTLY_LATE: f32 = 0.5;

/// Unix seconds at the start of 1 January of `year`, local time.
fn new_year(year: i32) -> i64 {
    NaiveDate::from_ymd_opt(year, 1, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map_or(0, |t| t.timestamp())
}

/// Unix seconds at the start of 1 December of `year`, local time.
fn first_of_december(year: i32) -> i64 {
    NaiveDate::from_ymd_opt(year, 12, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map_or(0, |t| t.timestamp())
}

/// The listens a year story counts: 1 January to 30 November (the owner's choice,
/// 2026-12-04), so the story stays the same all December, while people share it.
pub fn story_range(year: i32) -> (i64, i64) {
    (new_year(year), first_of_december(year))
}

/// The days the story counts: 1 January to 30 November (334, or 335 in a leap year).
fn story_days(year: i32) -> usize {
    match (
        NaiveDate::from_ymd_opt(year, 1, 1),
        NaiveDate::from_ymd_opt(year, 12, 1),
    ) {
        (Some(a), Some(b)) => (b - a).num_days() as usize,
        _ => 334,
    }
}

/// Months the story counts: January to November.
const STORY_MONTHS: usize = 11;

/// "Pop; K-Pop / Dance" → ["Pop", "K-Pop", "Dance"].
fn split_genres(genre: &str) -> impl Iterator<Item = &str> {
    genre
        .split([';', '/', ',', '\0'])
        .map(str::trim)
        .filter(|g| !g.is_empty())
}

/// The path when it is an existing file.
fn existing(path: Option<String>) -> Option<String> {
    path.filter(|p| !p.is_empty() && Path::new(p).is_file())
}

/// 0 → "12 am", 1 → "1 am", 12 → "12 pm", 23 → "11 pm".
pub fn hour_name(hour: u8) -> String {
    let h = hour % 24;
    let twelve = if h.is_multiple_of(12) { 12 } else { h % 12 };
    format!("{twelve} {}", if h < 12 { "am" } else { "pm" })
}

/// A genre as it reads inside a sentence: "Hardcore" → "hardcore", "Dream Pop" → "dream pop",
/// but "EDM", "R&B", "UK garage" and "K-Pop" keep their capitals.
pub fn genre_in_sentence(name: &str) -> String {
    name.split(' ')
        .map(|word| {
            let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
            let acronym = letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase());
            let prefixed = word
                .split_once('-')
                .is_some_and(|(head, _)| head.chars().count() == 1 && head != head.to_lowercase());
            if acronym || prefixed {
                word.to_string()
            } else {
                word.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Page 6's sentence, the word in it to colour, and the line under it.
pub fn sound_lines(
    seconds: f64,
    genres: &[StoryGenre],
    late_share: f32,
    peak_hour: Option<u8>,
    days_with_music: u32,
) -> (String, String, String) {
    if seconds <= 0. {
        return ("No music yet.".into(), String::new(), String::new());
    }
    let (mut line, accent) = match genres.first() {
        Some(top) if top.share >= ALL => {
            let g = genre_in_sentence(&top.name);
            (format!("All {g}"), g)
        }
        Some(top) if top.share >= MOSTLY => {
            let g = genre_in_sentence(&top.name);
            (format!("Mostly {g}"), g)
        }
        _ => ("A bit of everything".to_string(), String::new()),
    };
    if late_share >= MOSTLY_LATE {
        line.push_str(", mostly after 11 pm");
    }
    line.push('.');
    let foot = if days_with_music == 1 {
        "You listened on one day.".to_string()
    } else if let Some(hour) = peak_hour {
        format!("Your busiest hour was {}.", hour_name(hour))
    } else {
        String::new()
    };
    (line, accent, foot)
}

/// One album's listening in the year.
struct AlbumPlays {
    album: String,
    plays: i64,
    seconds: f64,
    genre: String,
    artwork: Option<String>,
}

impl Library {
    /// The year story for `year` (local calendar year). Call it off the main thread: it reads
    /// the year's listens and a few covers.
    pub fn year_story(&self, year: i32) -> Result<YearStory> {
        let (from, to) = story_range(year);
        let w = self.wrapped_between(year, from, to)?;
        let stats = &w.stats;
        let db = self.connection()?;

        // Every day of the year, relative to the busiest one.
        let mut days = vec![0f32; story_days(year)];
        let mut days_with_music = 0;
        let busiest = stats.days.iter().map(|d| d.seconds).fold(0., f64::max);
        for day in &stats.days {
            let Ok(date) = NaiveDate::parse_from_str(&day.date, "%Y-%m-%d") else {
                continue;
            };
            if date.year() != year {
                continue;
            }
            if day.listens > 0 {
                days_with_music += 1;
            }
            if let Some(slot) = days.get_mut(date.ordinal0() as usize)
                && busiest > 0.
            {
                *slot = (day.seconds / busiest).clamp(0., 1.) as f32;
            }
        }

        let months: Vec<f64> = w
            .months
            .iter()
            .take(STORY_MONTHS)
            .map(|m| m.seconds)
            .collect();
        let top_month = months
            .iter()
            .enumerate()
            .rev()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .filter(|(_, s)| **s > 0.)
            .map_or(0, |(i, _)| i as u32);

        let late: f64 = stats
            .hours
            .iter()
            .filter(|h| h.hour >= 23 || h.hour < 4)
            .map(|h| h.seconds)
            .sum();
        let late_share = if stats.seconds > 0. {
            (late / stats.seconds).clamp(0., 1.) as f32
        } else {
            0.
        };

        // Genres: each song's time split over its genres.
        let mut genre_time: HashMap<String, (String, f64)> = HashMap::new();
        let mut tagged = 0.;
        let mut stmt = db.prepare(
            "SELECT t.genre, sum(l.seconds) FROM listens l JOIN tracks t ON t.id = l.track_id
             WHERE l.started_at >= ? AND l.started_at < ? GROUP BY t.genre",
        )?;
        let mut rows = stmt.query(params![from, to])?;
        while let Some(row) = rows.next()? {
            let (genre, seconds): (String, f64) = (row.get(0)?, row.get(1)?);
            let names: Vec<&str> = split_genres(&genre).collect();
            if names.is_empty() || seconds <= 0. {
                continue;
            }
            tagged += seconds;
            for name in &names {
                genre_time
                    .entry(name.to_lowercase())
                    .or_insert_with(|| (name.to_string(), 0.))
                    .1 += seconds / names.len() as f64;
            }
        }
        drop(rows);
        drop(stmt);
        let mut genres: Vec<(String, f64)> = genre_time.into_values().collect();
        genres.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let genres: Vec<StoryGenre> = genres
            .into_iter()
            .take(6)
            .map(|(name, seconds)| StoryGenre {
                name,
                share: if tagged > 0. {
                    (seconds / tagged).clamp(0., 1.) as f32
                } else {
                    0.
                },
            })
            .collect();

        // Albums, most played first, with their covers.
        let mut by_album: HashMap<(String, String), AlbumPlays> = HashMap::new();
        let mut stmt = db.prepare(
            "SELECT t.album, coalesce(nullif(t.album_artist, ''), t.artist), t.genre,
                    sum(l.qualified), sum(l.seconds), max(json_extract(t.data, '$.artwork'))
             FROM listens l JOIN tracks t ON t.id = l.track_id
             WHERE l.started_at >= ? AND l.started_at < ? AND t.album != ''
             GROUP BY lower(t.album), lower(coalesce(nullif(t.album_artist, ''), t.artist)), t.genre",
        )?;
        let mut genre_albums: Vec<AlbumPlays> = vec![];
        let mut rows = stmt.query(params![from, to])?;
        while let Some(row) = rows.next()? {
            let (album, artist): (String, String) = (row.get(0)?, row.get(1)?);
            let part = AlbumPlays {
                album: album.clone(),
                genre: row.get(2)?,
                plays: row.get(3)?,
                seconds: row.get(4)?,
                artwork: existing(row.get(5)?),
            };
            let entry = by_album
                .entry((album.to_lowercase(), artist.to_lowercase()))
                .or_insert_with(|| AlbumPlays {
                    album,
                    plays: 0,
                    seconds: 0.,
                    genre: String::new(),
                    artwork: None,
                });
            entry.plays += part.plays;
            entry.seconds += part.seconds;
            if entry.artwork.is_none() {
                entry.artwork = part.artwork.clone();
            }
            genre_albums.push(part);
        }
        drop(rows);
        drop(stmt);
        let order = |a: &AlbumPlays, b: &AlbumPlays| {
            b.plays
                .cmp(&a.plays)
                .then(b.seconds.total_cmp(&a.seconds))
                .then_with(|| a.album.cmp(&b.album))
        };
        let mut albums: Vec<AlbumPlays> = by_album.into_values().collect();
        albums.sort_by(order);
        let mut covers: Vec<String> = vec![];
        for art in albums.iter().filter_map(|a| a.artwork.clone()) {
            if covers.len() == 12 {
                break;
            }
            if !covers.contains(&art) {
                covers.push(art);
            }
        }
        genre_albums.sort_by(order);
        let genre_cover = genres.first().and_then(|top| {
            let top = top.name.to_lowercase();
            genre_albums
                .iter()
                .filter(|a| split_genres(&a.genre).any(|g| g.to_lowercase() == top))
                .find_map(|a| a.artwork.clone())
        });

        // The top artist: the months they led, and a picture.
        let top_artist = match stats.top_artists.first() {
            Some(top) => {
                let name = top.artist.to_lowercase();
                let mut leaders: HashMap<u32, (String, i64, f64)> = HashMap::new();
                let mut stmt = db.prepare(
                    "SELECT CAST(strftime('%m', started_at, 'unixepoch', 'localtime') AS INTEGER),
                            lower(artist), sum(qualified), sum(seconds)
                     FROM listens WHERE started_at >= ? AND started_at < ? AND artist != ''
                     GROUP BY 1, 2",
                )?;
                let mut rows = stmt.query(params![from, to])?;
                while let Some(row) = rows.next()? {
                    let (month, artist, plays, seconds): (u32, String, i64, f64) =
                        (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
                    let best = leaders.entry(month).or_insert((String::new(), -1, 0.));
                    let better = (plays, seconds) > (best.1, best.2)
                        || ((plays, seconds) == (best.1, best.2) && artist < best.0);
                    if better {
                        *best = (artist, plays, seconds);
                    }
                }
                drop(rows);
                drop(stmt);
                let months_at_top = leaders.values().filter(|l| l.0 == name).count() as u32;
                let image = match crate::media::artist_image(self, &top.artist, false) {
                    Ok(Some(path)) => existing(Some(path.to_string_lossy().into_owned())),
                    _ => None,
                }
                .or_else(|| self.artist_cover(&top.artist, from, to).ok().flatten());
                Some(StoryArtist {
                    name: top.artist.clone(),
                    seconds: top.seconds,
                    plays: top.plays as u32,
                    months_at_top,
                    image,
                })
            }
            None => None,
        };

        // The top songs, with their covers from the library.
        let picked: Vec<_> = stats.top_tracks.iter().take(5).collect();
        let ids: Vec<String> = picked.iter().filter_map(|t| t.track_id.clone()).collect();
        let tracks: HashMap<String, crate::model::Track> = self
            .tracks_by_ids(&ids)?
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        let top_songs: Vec<StorySong> = picked
            .iter()
            .filter_map(|t| {
                let id = t.track_id.clone()?;
                let track = tracks.get(&id);
                let title = if t.title.is_empty() {
                    track.map(|t| t.title.clone()).unwrap_or_default()
                } else {
                    t.title.clone()
                };
                let artist = if t.artist.is_empty() {
                    track.map(|t| t.artist.clone()).unwrap_or_default()
                } else {
                    t.artist.clone()
                };
                Some(StorySong {
                    id,
                    title,
                    artist,
                    plays: t.plays as u32,
                    artwork: existing(track.and_then(|t| t.artwork.clone())),
                })
            })
            .collect();

        let (sound_line, sound_accent, sound_foot) = sound_lines(
            stats.seconds,
            &genres,
            late_share,
            w.peak_hour,
            days_with_music,
        );

        // Each page's colours from the picture it shows.
        let images: [Option<&String>; 7] = [
            covers.first(),
            covers.get(1),
            covers.get(2),
            top_artist.as_ref().and_then(|a| a.image.as_ref()),
            top_songs.first().and_then(|s| s.artwork.as_ref()),
            genre_cover.as_ref(),
            covers.first(),
        ];
        let mut known: HashMap<&str, Option<[u32; 3]>> = HashMap::new();
        let palettes = images
            .iter()
            .enumerate()
            .map(|(page, image)| {
                image
                    .and_then(|path| {
                        *known
                            .entry(path.as_str())
                            .or_insert_with(|| colors::palette_from_file(Path::new(path)))
                    })
                    .unwrap_or(FALLBACK_PALETTES[page])
            })
            .collect();

        Ok(YearStory {
            year,
            seconds: stats.seconds,
            plays: stats.plays as u32,
            new_songs: w.new_songs as u32,
            artists: stats.distinct_artists as u32,
            days,
            days_with_music,
            months,
            top_month,
            top_artist,
            top_songs,
            top_song_ids: w.top_track_ids.clone(),
            genres,
            peak_hour: w.peak_hour,
            late_share,
            sound_line,
            sound_accent,
            sound_foot,
            covers,
            palettes,
        })
    }

    /// The cover of the artist's most played album that year.
    fn artist_cover(&self, artist: &str, from: i64, to: i64) -> Result<Option<String>> {
        let db = self.connection()?;
        let mut stmt = db.prepare(
            "SELECT max(json_extract(t.data, '$.artwork')) FROM listens l
             JOIN tracks t ON t.id = l.track_id
             WHERE l.started_at >= ? AND l.started_at < ? AND lower(l.artist) = lower(?)
             GROUP BY lower(t.album) ORDER BY sum(l.qualified) DESC, sum(l.seconds) DESC LIMIT 20",
        )?;
        let found = stmt
            .query_map(params![from, to, artist], |r| r.get::<_, Option<String>>(0))?
            .filter_map(|r| r.ok())
            .find_map(existing);
        Ok(found)
    }

    /// Writes the 1080 x 1920 share picture as PNG to `out`.
    pub fn year_story_picture(&self, story: &YearStory, out: &Path) -> Result<()> {
        let png = picture_png(story)?;
        if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(out, png)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
