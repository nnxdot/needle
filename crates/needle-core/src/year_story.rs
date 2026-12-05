//! "Your year in music", the story: the numbers, the sentences and the colours every app shows,
//! and the share picture (see YEAR-STORY.md). One call, so every app tells the same story.
use crate::database::Library;
use anyhow::Result;
use std::path::Path;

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
    /// One per day of the year (365 or 366), 0..=1, relative to the busiest day.
    pub days: Vec<f32>,
    pub days_with_music: u32,
    /// January to December (always 12), seconds.
    pub months: Vec<f64>,
    /// 0 = January.
    pub top_month: u32,
    pub top_artist: Option<StoryArtist>,
    /// Up to 5, most played first.
    pub top_songs: Vec<StorySong>,
    /// Up to 6, share of listening time, most first.
    pub genres: Vec<StoryGenre>,
    /// The hour (0 to 23, local) with the most listening.
    pub peak_hour: Option<u8>,
    /// Share of listening time from 23:00 to 04:00 local.
    pub late_share: f32,
    /// Page 6 title, for example "Mostly hardcore, mostly after 11 pm."
    pub sound_line: String,
    /// The word in `sound_line` to colour amber, for example "hardcore" (empty for none).
    pub sound_accent: String,
    /// For example "Your busiest hour was 1 am."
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
    /// An artist picture, or their top album's cover.
    pub image: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorySong {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub plays: u32,
    pub artwork: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryGenre {
    pub name: String,
    /// 0..=1 of the year's listening time.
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

impl Library {
    /// The year story for `year` (local calendar year).
    pub fn year_story(&self, year: i32) -> Result<YearStory> {
        let w = self.wrapped(year)?;
        let total = w.stats.seconds.max(1e-9);
        let top_month = w
            .months
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.seconds.total_cmp(&b.1.seconds))
            .map_or(0, |(i, _)| i as u32);
        Ok(YearStory {
            year,
            seconds: w.stats.seconds,
            plays: w.stats.plays as u32,
            new_songs: w.new_songs as u32,
            artists: 0,
            days: vec![],
            days_with_music: w.stats.days.iter().filter(|d| d.listens > 0).count() as u32,
            months: w.months.iter().map(|m| m.seconds).collect(),
            top_month,
            top_artist: w.stats.top_artists.first().map(|a| StoryArtist {
                name: a.artist.clone(),
                seconds: a.seconds,
                plays: a.plays as u32,
                months_at_top: 0,
                image: None,
            }),
            top_songs: w
                .top_track_ids
                .iter()
                .zip(&w.top_track_plays)
                .filter_map(|(id, plays)| {
                    let t = w.tracks.get(id)?;
                    Some(StorySong {
                        id: id.clone(),
                        title: t.title.clone(),
                        artist: t.artist.clone(),
                        plays: *plays as u32,
                        artwork: None,
                    })
                })
                .take(5)
                .collect(),
            genres: w
                .genres
                .iter()
                .map(|(name, s)| StoryGenre {
                    name: name.clone(),
                    share: (s / total) as f32,
                })
                .collect(),
            peak_hour: w.peak_hour,
            late_share: 0.,
            sound_line: String::new(),
            sound_accent: String::new(),
            sound_foot: String::new(),
            covers: vec![],
            palettes: FALLBACK_PALETTES.to_vec(),
        })
    }

    /// Writes the 1080 x 1920 share picture as PNG to `out`.
    pub fn year_story_picture(&self, story: &YearStory, out: &Path) -> Result<()> {
        let _ = (story, out);
        anyhow::bail!("the year story picture is not ready yet")
    }
}
