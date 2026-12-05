//! "Your year in music", the story, for the phones and the Mac: needle-core's `year_story`
//! (see YEAR-STORY.md), and the share picture.
use crate::{Needle, Result};
use needle_core::year_story as core;

/// The year story, every page's numbers, sentences and colours.
#[derive(Clone, uniffi::Record)]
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
    /// Up to 6, share of listening time, most first.
    pub genres: Vec<StoryGenre>,
    /// The hour (0 to 23, local) with the most listening.
    pub peak_hour: Option<u8>,
    /// Share of listening time from 23:00 to 04:00 local.
    pub late_share: f32,
    /// Page 6 title, for example "Mostly hardcore, mostly after 11 pm."
    pub sound_line: String,
    /// The word in `sound_line` to colour amber (empty for none).
    pub sound_accent: String,
    /// For example "Your busiest hour was 1 am."
    pub sound_foot: String,
    /// Up to 12 artwork paths of the year's most played albums.
    pub covers: Vec<String>,
    /// 7 entries, one per page.
    pub palettes: Vec<StoryPalette>,
}

/// Three colours, 0xRRGGBB.
#[derive(Clone, uniffi::Record)]
pub struct StoryPalette {
    pub colors: Vec<u32>,
}

#[derive(Clone, uniffi::Record)]
pub struct StoryArtist {
    pub name: String,
    pub seconds: f64,
    pub plays: u32,
    /// Months where they were the most played artist.
    pub months_at_top: u32,
    /// An artist picture, or their top album's cover.
    pub image: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct StorySong {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub plays: u32,
    pub artwork: Option<String>,
}

#[derive(Clone, uniffi::Record)]
pub struct StoryGenre {
    pub name: String,
    /// 0..=1 of the year's listening time.
    pub share: f32,
}

impl From<core::YearStory> for YearStory {
    fn from(s: core::YearStory) -> Self {
        YearStory {
            year: s.year,
            seconds: s.seconds,
            plays: s.plays,
            new_songs: s.new_songs,
            artists: s.artists,
            days: s.days,
            days_with_music: s.days_with_music,
            months: s.months,
            top_month: s.top_month,
            top_artist: s.top_artist.map(|a| StoryArtist {
                name: a.name,
                seconds: a.seconds,
                plays: a.plays,
                months_at_top: a.months_at_top,
                image: a.image,
            }),
            top_songs: s
                .top_songs
                .into_iter()
                .map(|t| StorySong {
                    id: t.id,
                    title: t.title,
                    artist: t.artist,
                    plays: t.plays,
                    artwork: t.artwork,
                })
                .collect(),
            top_song_ids: s.top_song_ids,
            genres: s
                .genres
                .into_iter()
                .map(|g| StoryGenre {
                    name: g.name,
                    share: g.share,
                })
                .collect(),
            peak_hour: s.peak_hour,
            late_share: s.late_share,
            sound_line: s.sound_line,
            sound_accent: s.sound_accent,
            sound_foot: s.sound_foot,
            covers: s.covers,
            palettes: s
                .palettes
                .into_iter()
                .map(|p| StoryPalette { colors: p.to_vec() })
                .collect(),
        }
    }
}

#[uniffi::export]
impl Needle {
    /// The year story for `year` (call it off the main thread).
    pub fn year_story(&self, year: i32) -> Result<YearStory> {
        Ok(self.library.year_story(year)?.into())
    }

    /// Writes the year's 1080 x 1920 share picture as PNG to `path`; returns the written path.
    pub fn year_story_picture(&self, year: i32, path: String) -> Result<String> {
        let story = self.library.year_story(year)?;
        self.library
            .year_story_picture(&story, std::path::Path::new(&path))?;
        Ok(path)
    }

    /// True in December: History shows the big year card (and Home shows it too). The rest of
    /// the year History shows a small card to replay last year's story (`review_year`).
    pub fn year_card_big(&self) -> bool {
        needle_core::wrapped::year_card_big(chrono::Local::now().date_naive())
    }
}
