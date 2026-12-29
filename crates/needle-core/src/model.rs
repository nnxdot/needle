use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album artist the song shows under (see [`crate::grouping`]): its tag, or what
    /// Settings' album rule gives it.
    pub album_artist: String,
    /// The album artist tag as read from the file, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist_tag: Option<String>,
    /// The file is tagged as part of a compilation (iTunes' compilation flag).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub compilation: bool,
    pub genre: String,
    pub year: i64,
    pub track_number: i64,
    pub disc: i64,
    pub duration: f64,
    pub sample_rate: i64,
    pub bit_depth: i64,
    pub channels: i64,
    pub format: String,
    pub bitrate: i64,
    pub bpm: Option<f64>,
    pub rating: i64,
    pub added_at: i64,
    pub modified_at: i64,
    pub file_size: i64,
    pub content_hash: String,
    pub artwork: Option<String>,
    pub replay_gain: Option<f64>,
    pub replay_peak: Option<f64>,
    pub album_replay_gain: Option<f64>,
    pub album_peak: Option<f64>,
    /// Decoded recording identity behind library loudness measurements.
    pub analysis_audio_hash: Option<String>,
    pub musicbrainz_id: Option<String>,
    /// The file's sort names for the artist and album artist ("Bowie, David").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist_sort: Option<String>,
    /// The song's artists one by one, in credit order, when its tags or its source give them
    /// (a multi-value artist tag, a server's or a source's list): nothing is guessed then, and a
    /// comma inside a name is safe. Empty when only the joined `artist` text is known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<ArtistCredit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_artist_sort: Option<String>,
    /// The artist's and album artist's MusicBrainz ids, from the tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub musicbrainz_artist_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub musicbrainz_album_artist_id: Option<String>,
    pub play_count: i64,
    pub last_played: Option<i64>,
    pub missing: bool,
    pub metadata_version: u32,
    /// For a track of a CUE sheet: the stretch of the album file it plays.
    pub cue: Option<CueSpan>,
    /// The sheet can change independently of the recording's modified_at and content_hash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cue_sheet_hash: Option<String>,
    /// For a song (or a music video) from a catalogue source: the source's own ids for its
    /// artist and album, and its other version. `None` for files and for older rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalogue: Option<CatalogueIds>,
}

/// One artist of a song's credit, as its tags or its source name them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ArtistCredit {
    /// The source's id for the artist ("" when not known: a file's tag).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
}

/// An artist list from a source's JSON (`[{ id, name }]`; ones without a name left out).
pub fn artist_credits(value: &serde_json::Value) -> Vec<ArtistCredit> {
    value
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|v| {
                    let name = v["name"].as_str()?.trim();
                    (!name.is_empty()).then(|| ArtistCredit {
                        id: match &v["id"] {
                            serde_json::Value::String(s) => s.trim().to_string(),
                            serde_json::Value::Number(n) => n.to_string(),
                            _ => String::new(),
                        },
                        name: name.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A catalogue source's own ids that go with a song or a music video (see `Track::catalogue`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogueIds {
    /// The artist's and the album's ids on the source (one request opens their pages).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub artist_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album_id: String,
    /// A song's music video, on the source.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub video_id: String,
    /// A music video's song, on the source.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub song_id: String,
    /// The other version's length in seconds, when the source said it (0: not known).
    #[serde(skip_serializing_if = "is_zero")]
    pub other_length: f64,
    /// A link to its cover (a song's) or its wide picture (a music video's), for a song that is
    /// not a library row with a cover of its own yet.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture: String,
    /// Its own page on the source's service (https; see `catalogue::web_url`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub web_url: String,
    /// A music video's song's own title (the names Last.fm, ListenBrainz and Discord get; the
    /// video's own title often says "Official MV").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub song_title: String,
    /// The source was asked for this song's own data (its music video) and answered: it is not
    /// asked again while the answer is fresh (see `looked_up_at`, `looked_up_by`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub looked_up: bool,
    /// When the source answered (Unix seconds; 0: before this was kept).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub looked_up_at: i64,
    /// The version of the plugin that answered ("" when not known).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub looked_up_by: String,
    /// The other version's place is this one's plus this many seconds (found by sound when the
    /// two lengths differ, DESIGN part 16), and the two real lengths it was found for (this
    /// one's, the other's): used again only while both are still so (±0.5 s).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_shift: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift_lengths: Option<(f64, f64)>,
    /// A music video's song's cover link (the video's small cover, DESIGN part 13), kept on the
    /// video so a restored queue or a later run still shows it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub song_cover: String,
    /// A song's music video's wide picture (its still), kept with the song: shown at once at a
    /// Song | Video switch, also after a restart.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub other_picture: String,
    /// The pair's shifts found by sound, part by part (DESIGN part 20; see `shift_map`): in the
    /// SONG's time, the same on both versions; kept with `shift_lengths` like `other_shift`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shift_parts: Vec<ShiftPart>,
}

/// A part of a song where its video's place is the song's plus `shift` seconds: from `from` to
/// `to` seconds of the song's time (found by sound; see `shift_map`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShiftPart {
    pub from: f64,
    pub to: f64,
    pub shift: f64,
}

impl CatalogueIds {
    /// Take what `newer` knows (each id or link it gives, a length it says), keeping the rest:
    /// a list or a sync that does not carry an id never strips it.
    pub fn merge(&mut self, newer: &CatalogueIds) {
        for (own, new) in [
            (&mut self.artist_id, &newer.artist_id),
            (&mut self.album_id, &newer.album_id),
            (&mut self.video_id, &newer.video_id),
            (&mut self.song_id, &newer.song_id),
            (&mut self.picture, &newer.picture),
            (&mut self.web_url, &newer.web_url),
            (&mut self.song_title, &newer.song_title),
            (&mut self.song_cover, &newer.song_cover),
            (&mut self.other_picture, &newer.other_picture),
        ] {
            if !new.is_empty() {
                own.clone_from(new);
            }
        }
        if newer.other_length > 0. {
            self.other_length = newer.other_length;
        }
        self.looked_up |= newer.looked_up;
        if newer.looked_up && newer.looked_up_at > 0 {
            self.looked_up_at = newer.looked_up_at;
            self.looked_up_by.clone_from(&newer.looked_up_by);
        }
        if newer.other_shift.is_some() {
            self.other_shift = newer.other_shift;
            self.shift_lengths = newer.shift_lengths;
            self.shift_parts.clone_from(&newer.shift_parts);
        }
    }

    /// `old` with what `new` knows put over it (see `merge`).
    pub fn merged(old: Option<&CatalogueIds>, new: Option<&CatalogueIds>) -> Option<CatalogueIds> {
        match (old, new) {
            (Some(old), Some(new)) => {
                let mut ids = old.clone();
                ids.merge(new);
                Some(ids)
            }
            (old, new) => old.or(new).cloned(),
        }
    }
}

fn is_zero_i64(n: &i64) -> bool {
    *n == 0
}

fn is_zero(n: &f64) -> bool {
    *n == 0.
}

/// Where a CUE sheet's track lives in its album file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CueSpan {
    /// The album's audio file.
    pub audio: String,
    /// Seconds into it where the track starts, and ends (`None`: at the end of the file).
    pub start: f64,
    pub end: Option<f64>,
}

/// A song that many lists hold at once: a copy of it is a pointer, made whole only to change it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SharedTrack(Arc<Track>);

impl SharedTrack {
    pub fn into_track(self) -> Track {
        Arc::unwrap_or_clone(self.0)
    }
}

impl From<Track> for SharedTrack {
    fn from(track: Track) -> Self {
        Self(Arc::new(track))
    }
}

impl std::ops::Deref for SharedTrack {
    type Target = Track;
    fn deref(&self) -> &Track {
        &self.0
    }
}

impl std::ops::DerefMut for SharedTrack {
    fn deref_mut(&mut self) -> &mut Track {
        Arc::make_mut(&mut self.0)
    }
}

impl Track {
    /// The audio file to decode: the album file for a CUE track, else the track's own file.
    pub fn audio_path(&self) -> &str {
        self.cue.as_ref().map_or(&self.path, |c| &c.audio)
    }
    /// A song from a music source (a server a plugin connects to), streamed rather than a file
    /// on this computer. Its path is `source://<plugin>/<id>`.
    pub fn is_streamed(&self) -> bool {
        self.path.starts_with(crate::sources::SCHEME)
    }
    /// For a streamed song: the plugin that brings it, and its id on the server.
    pub fn source(&self) -> Option<(&str, String)> {
        crate::sources::parse_path(&self.path)
    }
    /// The file on disk this track comes from: the `.cue` sheet for a CUE track.
    pub fn file_path(&self) -> &str {
        match &self.cue {
            Some(_) => self
                .path
                .rsplit_once('#')
                .map_or(&self.path, |(file, _)| file),
            None => &self.path,
        }
    }
    pub fn display_artist(&self) -> &str {
        if self.artist.is_empty() {
            "Unknown artist"
        } else {
            &self.artist
        }
    }
    /// The album's artist: the album artist tag, else the track artist.
    pub fn display_album_artist(&self) -> &str {
        if self.album_artist.is_empty() {
            &self.artist
        } else {
            &self.album_artist
        }
    }
    pub fn display_album(&self) -> &str {
        if self.album.is_empty() {
            "Unknown album"
        } else {
            &self.album
        }
    }
    /// The short format text every app shows for the song: "FLAC 24/96", "FLAC 16/44.1",
    /// "MP3 320", "DSD64", or the format alone when nothing more is known. The same rules as
    /// the desktop's Quality (its player, Details panel, and Quality column).
    /// The quality badge's level, one rule for every app (from the real format: the stream's
    /// once it is open, the file's otherwise): "hi-res-lossless" for a lossless format above
    /// 48 kHz, "lossless" for one up to 48 kHz, "" for a lossy format (show the format's name,
    /// as today). The hover keeps `quality()`.
    pub fn quality_level(&self) -> &'static str {
        let dsd = self.bit_depth == 1 && self.sample_rate >= 2_822_400;
        let fmt = self.format.trim();
        let lossless = dsd
            || fmt.eq_ignore_ascii_case("flac")
            || fmt.eq_ignore_ascii_case("alac")
            || fmt.eq_ignore_ascii_case("wav")
            || fmt.eq_ignore_ascii_case("wave")
            || fmt.eq_ignore_ascii_case("aiff")
            || fmt.eq_ignore_ascii_case("aif")
            || fmt.eq_ignore_ascii_case("ape")
            || fmt.eq_ignore_ascii_case("wv")
            || fmt.eq_ignore_ascii_case("wavpack")
            || fmt.eq_ignore_ascii_case("tta")
            || fmt.eq_ignore_ascii_case("pcm")
            || fmt.eq_ignore_ascii_case("dsd")
            || fmt.eq_ignore_ascii_case("dsf")
            || fmt.eq_ignore_ascii_case("dff");
        if !lossless {
            ""
        } else if self.sample_rate > 48_000 {
            "hi-res-lossless"
        } else {
            "lossless"
        }
    }

    pub fn quality(&self) -> String {
        // 1-bit DSD is named by its multiple of 44.1 kHz: DSD64, DSD128, …
        if self.bit_depth == 1 && self.sample_rate >= 2_822_400 {
            return format!("DSD{}", self.sample_rate / 44_100);
        }
        let khz = self.sample_rate as f64 / 1000.;
        let rate = if khz.fract() == 0. {
            format!("{khz:.0}")
        } else {
            format!("{khz:.1}")
        };
        if self.bit_depth > 0 {
            format!("{} {}/{}", self.format, self.bit_depth, rate)
        } else if self.bitrate > 0 {
            format!("{} {}", self.format, self.bitrate)
        } else {
            self.format.clone()
        }
    }
}

#[cfg(test)]
mod quality_tests {
    use super::Track;

    #[test]
    fn the_badge_level_is_one_rule() {
        let level = |format: &str, bits: i64, rate: i64| {
            Track {
                format: format.into(),
                bit_depth: bits,
                sample_rate: rate,
                ..Track::default()
            }
            .quality_level()
        };
        assert_eq!(level("FLAC", 24, 96_000), "hi-res-lossless");
        assert_eq!(level("FLAC", 16, 44_100), "lossless");
        assert_eq!(level("ALAC", 24, 48_000), "lossless");
        assert_eq!(level("AAC", 0, 44_100), "");
        assert_eq!(level("MP3", 0, 48_000), "");
        assert_eq!(level("", 1, 2_822_400), "hi-res-lossless", "DSD");
    }

    fn track(format: &str, bit_depth: i64, sample_rate: i64, bitrate: i64) -> Track {
        Track {
            format: format.into(),
            bit_depth,
            sample_rate,
            bitrate,
            ..Track::default()
        }
    }

    #[test]
    fn quality_reads_as_the_desktop_shows_it() {
        assert_eq!(track("FLAC", 24, 48_000, 2_000).quality(), "FLAC 24/48");
        assert_eq!(track("FLAC", 24, 96_000, 0).quality(), "FLAC 24/96");
        assert_eq!(track("FLAC", 16, 44_100, 900).quality(), "FLAC 16/44.1");
        assert_eq!(track("WAV", 32, 352_800, 0).quality(), "WAV 32/352.8");
        assert_eq!(track("ALAC", 16, 88_200, 0).quality(), "ALAC 16/88.2");
        assert_eq!(track("MP3", 0, 44_100, 320).quality(), "MP3 320");
        assert_eq!(track("OPUS", 0, 48_000, 128).quality(), "OPUS 128");
        assert_eq!(track("M4A", 0, 0, 0).quality(), "M4A");
        assert_eq!(track("", 0, 0, 0).quality(), "");
    }

    #[test]
    fn one_bit_dsd_is_named_by_its_rate() {
        assert_eq!(track("DSF", 1, 2_822_400, 5_644).quality(), "DSD64");
        assert_eq!(track("DFF", 1, 5_644_800, 0).quality(), "DSD128");
        assert_eq!(track("DSF", 1, 11_289_600, 0).quality(), "DSD256");
        // 1-bit at a rate below DSD64 is not DSD: it reads as any other file does.
        assert_eq!(track("WAV", 1, 44_100, 0).quality(), "WAV 1/44.1");
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub query: Option<String>,
    pub track_ids: Vec<String>,
    pub updated_at: i64,
    /// A line or two about it.
    #[serde(default)]
    pub description: String,
    /// A picture chosen for it (a copy in Needle's artwork folder); otherwise its songs'
    /// covers make one.
    #[serde(default)]
    pub cover: Option<String>,
    /// How a smart playlist's rule was built in the rule builder, to open it the same way.
    /// `None` for a rule typed by hand.
    #[serde(default)]
    pub rules: Option<RuleSet>,
    /// For a playlist that lives on a music server (a Navidrome playlist): which one, and
    /// how it was when last synced. `None` for Needle's own playlists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerPlaylist>,
}

/// Where a server playlist lives, and how it was at the last sync (see
/// [`crate::server_playlists`]): what both sides are compared with, to know which side changed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerPlaylist {
    /// The source that brings it (its plugin id, such as "subsonic").
    pub plugin: String,
    /// Its id on the server.
    pub id: String,
    /// Its name at the last sync.
    pub name: String,
    /// Its songs (library ids) at the last sync, in order.
    pub songs: Vec<String>,
    /// Its comment on the server at the last sync.
    pub comment: String,
    /// The server lets this person only read it (another person's playlist, or a smart one):
    /// changes made in Needle never go to it, and it is never deleted there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// The server takes only new songs at the playlist's end (Apple Music): renaming,
    /// reordering, removing songs and deleting are refused in Needle with the source's plain
    /// line, and never sent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub append_only: bool,
    /// When the server last changed it, as the server writes it: a playlist whose time and
    /// count of songs are as at the last sync is not read again.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub changed: String,
    /// Entries of the server's list Needle cannot read (no title): their places in the list
    /// and their ids, sent back in place so a push does not take them off the server.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<(usize, String)>,
    /// After Needle's own push: the name and songs the push replaced, so a save read before
    /// the push does not take Needle's own change for one made on the server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed_over: Option<(String, Vec<String>)>,
    /// What the service lets the listener do to it, when it says (a plugin source's account
    /// playlists): in place of `read_only` and `append_only`. A change it does not allow is
    /// refused in Needle with a plain line, and never sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<PlaylistRights>,
    /// Its songs are not read yet (a plugin source's account playlist, listed at a sync): they
    /// come one playlist at a time in the background, or at once when it is opened or played.
    /// Until then it cannot be changed in Needle.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub songs_waiting: bool,
    /// How many songs the service's list says it has (while its songs wait).
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub listed_count: usize,
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

/// What a service lets the listener do to one of its playlists (see `ServerPlaylist::rights`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistRights {
    pub rename: bool,
    pub reorder: bool,
    /// Take songs out.
    pub remove: bool,
    pub delete: bool,
    /// Put songs in (at the end).
    pub add: bool,
}

impl ServerPlaylist {
    /// The same last-synced state (where it lives, its name, songs, and comment), whatever an
    /// app kept of the rest.
    pub fn same_state(&self, other: &Self) -> bool {
        self.plugin == other.plugin
            && self.id == other.id
            && self.name == other.name
            && self.songs == other.songs
            && self.comment == other.comment
    }
}

impl Playlist {
    /// The source that brings this playlist, when it lives on a music server.
    pub fn server_plugin(&self) -> Option<&str> {
        self.server.as_ref().map(|s| s.plugin.as_str())
    }
    /// A server playlist changed in Needle since the last sync (its name or its songs).
    pub fn edited_here(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|s| s.name != self.name || s.songs != self.track_ids)
    }
}

/// A smart playlist's rules as the builder shows them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuleSet {
    /// Songs match when any rule holds, not all of them.
    pub any: bool,
    pub rules: Vec<Rule>,
    /// How the songs are ordered: a label from the builder's list.
    pub order: String,
    /// At most this many songs.
    pub limit: Option<u32>,
}

/// One rule: what it looks at, how, and the value typed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub field: String,
    pub op: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Listen {
    pub id: String,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The album's artist (Last.fm's `albumArtist`), when the song has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub album_artist: String,
    /// The played item's small cover link (`video::small_cover_link`), for a history row of a
    /// song that is not in the library.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cover: String,
    pub started_at: i64,
    pub listened_seconds: f64,
    pub duration: f64,
    pub qualified: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub volume: f32,
    pub output_device: Option<String>,
    pub exclusive: bool,
    pub replay_gain: bool,
    /// Prefer album gain over track gain when ReplayGain is on.
    pub album_gain: bool,
    pub autoplay_query: String,
    pub theme: String,
    pub show_inspector: bool,
    pub lastfm_enabled: bool,
    pub listenbrainz_enabled: bool,
    /// Scrobble with the artist's name as Apple Music writes it when the tags write it
    /// another way (키키 → KiiiKiii), so Last.fm files the song under the right artist.
    pub scrobble_corrections: bool,
    pub layout: Layout,
    /// Look up lyrics, artist photos, and missing album art online.
    pub online_media: bool,
    /// On a metered network (mobile data, a hotspot, Low Data Mode), background lookups (the
    /// search for artists' pictures) wait for a free one. See `network`.
    pub fewer_lookups_on_metered: bool,
    /// Album and artist pages (and the window, on the Mac, while one is open) take the colours
    /// of their cover or photo.
    pub cover_colors: bool,
    /// The big player's cover fills it edge to edge, fading into the cover's colour, as Apple
    /// Music's does.
    pub immersive_cover: bool,
    /// Moving covers (a video beside the songs, such as cover.mp4) play in the big player.
    pub animated_covers: bool,
    /// Songs from a music server show a small server icon beside their artist.
    pub server_mark: bool,
    /// The line of the lyrics being sung shows under the player (off by default; the phone
    /// app's is `mini_player_lyrics`).
    pub player_lyrics: bool,
    /// Measure each song's sound in the background, for radio.
    pub sound_analysis: bool,
    /// Ask needle.nnx.fyi once a day whether a newer Needle is out.
    pub check_updates: bool,
    pub last_update_check: i64,
    pub dsp: crate::dsp::Dsp,
    /// Turn off interface animations (Windows' own setting also turns them off).
    pub reduce_motion: bool,
    /// Tint the interface with the colours of the playing song's cover.
    pub music_colors: bool,
    /// What Windows draws behind the back layer: "mica", "acrylic", "clear", or "solid".
    pub window_material: String,
    /// How see-through the glass is, 0 (solid) to 1 (most see-through).
    pub glass_amount: f32,
    /// What makes an album: "tags" (album artist and album) or "folder" (a folder's songs
    /// with one album name). See [`crate::grouping`].
    pub album_grouping: String,
    /// Songs tagged as part of a compilation, with no album artist, are one album by "Various
    /// Artists".
    pub compilations_various: bool,
    /// Let the glass show through the page too, not only the sidebar and bars.
    pub glass_page: bool,
    /// Windows: the playing song's cover, blurred, tints the glass (as macOS's glass takes the
    /// music's colours), with Glass on.
    pub glass_ambient: bool,
    /// Film grain over the window, 0 (off) to 1.
    pub grain: f32,
    /// Show what is playing on Discord, whenever Discord is running.
    pub discord_presence: bool,
    /// Look up covers online (artist and song name only) so Discord can show them.
    pub discord_covers: bool,
    /// Discord card: "Listening to <title>", then three lines ("song", "artist", "album",
    /// "needle", or "none"), and whether to show the Needle logo.
    pub discord_title: String,
    pub discord_top: String,
    pub discord_middle: String,
    pub discord_bottom: String,
    pub discord_logo: bool,
    /// Keep showing the song on Discord while it is paused.
    pub discord_paused: bool,
    /// Minutes of nothing playing (paused or stopped) before the Discord status is cleared;
    /// 0 keeps it.
    pub discord_idle_minutes: u32,
    /// Font for page titles: "system", "poster", "fraunces", "instrument_serif",
    /// "dm_serif", "space_grotesk", "bricolage", "outfit", or "own:<family>" for an installed
    /// font ("bahnschrift" from before 2.0 shows as "poster").
    pub display_font: String,
    /// Font for everything else: "system", "inter", "atkinson", "lexend", "plex_mono", or
    /// "own:<family>".
    pub text_font: String,
    /// The player's buttons, in order: "shuffle", "previous", "play", "next", "repeat",
    /// "favorite", "lyrics", "queue", "speakers", and on Windows and Linux also "volume",
    /// "sleep", "speed", "loop", "sound", and "mini" (see [`MORE_BUTTONS`]). Play always stays.
    pub player_buttons: Vec<String>,
    /// The tools in the pill under the player, in order, from [`PLAYER_TOOLS`] (see
    /// [`Settings::player_tools`]). "More" is never in it: the apps always put it last.
    pub player_tools: Vec<String>,
    /// The heart beside the song's title in the player shows.
    pub player_heart: bool,
    /// How the Artists page is ordered: "name", "most_played", "most_songs", or
    /// "recently_added".
    pub artist_order: String,
    /// The Artists page lists only album artists, not those only on someone else's song.
    pub album_artists_only: bool,
    /// The Artists page leaves out artists whose every song is on a Various Artists album.
    pub hide_compilation_artists: bool,
    /// Checking the music folders forgets songs whose file is gone or can no longer be read,
    /// instead of keeping them marked missing.
    pub forget_missing: bool,
    /// With online lookups on, find every artist's photo, logo, and wide picture slowly in the
    /// background (one artist at a time, while Needle is idle).
    pub artist_pictures: bool,
    /// The grain and title font someone had before a custom theme set its own; put back
    /// when they choose a look without them.
    pub theme_extras_before: Option<(f32, String)>,
    /// Color for the interface when colors from the music are off: a hex color like
    /// "#3e63dd", or empty for Needle's amber.
    pub accent_color: String,
    /// The cover (or the chosen color) fills the whole background, with any look.
    pub ambient: bool,
    /// Seconds songs overlap as one ends and the next begins (0 = off).
    pub crossfade: f32,
    /// Smart mixes: the crossfade starts where a song's music ends (not in its silent tail)
    /// and lasts whole bars of its tempo.
    pub smart_mix: bool,
    /// The shuffle button turns shuffle on and off, as in Spotify (the playing song goes on),
    /// instead of shuffling the list on screen at once.
    pub shuffle_stays: bool,
    /// The big player's look: "cover" (the cover and the lyrics beside it), "record" (the
    /// cover as a turning record), "lyrics" (only the words, very large), or "visualizer".
    #[serde(default = "default_big_look")]
    pub big_look: String,
    /// The big player's seek bar: "shape" (the song's loud and quiet parts), "wave" (a line
    /// that waves while the music plays), "line", or "thick" (as Android's).
    #[serde(default = "default_seek_style")]
    pub seek_style: String,
    /// The song table's columns, in order, with their widths.
    pub columns: Vec<ColumnSetting>,
    /// Send crash reports (without file paths or names) to needle.nnx.fyi.
    pub crash_reports: bool,
    /// The welcome guide was shown (or skipped).
    pub welcomed: bool,
    /// The version whose "What's new" card was shown (or skipped, on a new install).
    pub whats_new_seen: String,
    /// Let phones on this network control Needle from a web page.
    pub remote: bool,
    /// The secret in the remote's address; a new one locks out phones that had the old one.
    pub remote_key: String,
    /// Let AI assistants on this computer use Needle (crate::mcp).
    pub mcp: bool,
    /// The secret in the address assistants are given; a new one locks out the old address.
    pub mcp_key: String,
    /// Equalizer presets the listener saved.
    pub eq_presets: Vec<crate::dsp::UserPreset>,
    /// An icon in the notification area; closing the window hides it there and the music
    /// plays on.
    pub tray: bool,
    /// The speed songs play at (0.5 to 2), kept unless chosen for one song only.
    pub speed: f32,
    /// Semitones up or down (−12 to 12).
    pub pitch: f32,
    /// A new speed keeps the pitch (time-stretch); off, faster also sounds higher.
    pub keep_pitch: bool,
    /// The speed buttons in the Speed and pitch sheet, as the listener set them (read them
    /// through [`Settings::speed_presets`], which keeps them within the rules).
    pub speed_presets: Vec<f32>,
    /// The sleep timer fades the music out over its last minute.
    pub sleep_fade: bool,
    /// When the sleep timer stops the music, the computer goes to sleep too (desktop only).
    pub sleep_computer: bool,
    /// Keys that work everywhere, even with Needle in the background (desktop): an action
    /// ("play", "next", "previous", "favorite", "mini", "volume_up", "volume_down") and its
    /// keys, as "ctrl-alt-space". An action not listed has no keys. Out of the box: Ctrl+Alt
    /// with Space and the arrows.
    pub global_shortcuts: Vec<(String, String)>,
}

/// Every button the player can show, in Needle's own order.
pub const PLAYER_BUTTONS: [&str; 9] = [
    "shuffle", "previous", "play", "next", "repeat", "favorite", "lyrics", "queue", "speakers",
];

/// More buttons only the Windows and Linux player has: the volume, the sleep timer, speed and
/// pitch, the A–B loop, the equalizer, and the mini player. Phones skip them.
pub const MORE_BUTTONS: [&str; 6] = ["volume", "sleep", "speed", "loop", "sound", "mini"];

/// Every tool the pill under the player can show, in Needle's own order: the lyrics, Up next,
/// Play on (the speakers), the sleep timer, speed and pitch, the equalizer and sound effects,
/// the A–B loop, the Song | Video switch, and timing the lyrics. The same words as the
/// player's buttons where they name the same thing. What is not in the pill stays in More.
pub const PLAYER_TOOLS: [&str; 9] = [
    "lyrics", "queue", "speakers", "sleep", "speed", "sound", "loop", "video", "timing",
];

/// The pill out of the box, as Android's before it could be chosen.
pub const DEFAULT_PLAYER_TOOLS: [&str; 4] = ["lyrics", "queue", "speakers", "sleep"];

/// The most tools the pill holds, with More after them.
pub const MAX_PLAYER_TOOLS: usize = 4;

impl Settings {
    /// The speed and pitch kept for every song.
    pub fn tempo(&self) -> crate::tempo::Tempo {
        crate::tempo::Tempo {
            speed: self.speed,
            semitones: self.pitch,
            keep_pitch: self.keep_pitch,
        }
        .clamped()
    }
    /// The speed buttons, within the rules (see [`crate::tempo::speed_presets`]).
    pub fn speed_presets(&self) -> Vec<f32> {
        crate::tempo::speed_presets(&self.speed_presets)
    }
    /// The player's buttons, known ones only, each once, with Play/Pause always there.
    pub fn player_buttons(&self) -> Vec<&'static str> {
        let mut buttons: Vec<&'static str> = vec![];
        for name in &self.player_buttons {
            if let Some(known) = PLAYER_BUTTONS
                .iter()
                .chain(MORE_BUTTONS.iter())
                .find(|b| **b == name.as_str())
                && !buttons.contains(known)
            {
                buttons.push(known);
            }
        }
        if !buttons.contains(&"play") {
            buttons.insert(0, "play");
        }
        buttons
    }
    /// The pill's tools: known ones only, each once, at most [`MAX_PLAYER_TOOLS`]. It may be
    /// empty (only More shows then).
    pub fn player_tools(&self) -> Vec<&'static str> {
        let mut tools: Vec<&'static str> = vec![];
        for name in &self.player_tools {
            if let Some(known) = PLAYER_TOOLS.iter().find(|t| **t == name.as_str())
                && !tools.contains(known)
            {
                tools.push(known);
            }
        }
        tools.truncate(MAX_PLAYER_TOOLS);
        tools
    }
}

/// One column of the song table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnSetting {
    pub key: String,
    pub width: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 0.65,
            output_device: None,
            exclusive: false,
            replay_gain: false,
            album_gain: false,
            autoplay_query: String::new(),
            theme: "dark".into(),
            show_inspector: true,
            lastfm_enabled: false,
            listenbrainz_enabled: false,
            scrobble_corrections: true,
            layout: Layout::default(),
            online_media: false,
            fewer_lookups_on_metered: true,
            cover_colors: true,
            immersive_cover: true,
            animated_covers: true,
            server_mark: true,
            player_lyrics: false,
            sound_analysis: true,
            check_updates: true,
            last_update_check: 0,
            dsp: crate::dsp::Dsp::default(),
            reduce_motion: false,
            music_colors: true,
            window_material: "mica".into(),
            glass_amount: 0.6,
            album_grouping: "tags".into(),
            compilations_various: true,
            glass_page: false,
            glass_ambient: false,
            grain: 0.,
            discord_presence: true,
            discord_covers: true,
            discord_title: "song".into(),
            discord_top: "artist".into(),
            discord_middle: "song".into(),
            discord_bottom: "album".into(),
            discord_logo: true,
            discord_paused: true,
            discord_idle_minutes: 10,
            display_font: "system".into(),
            text_font: "system".into(),
            player_buttons: PLAYER_BUTTONS.iter().map(|b| b.to_string()).collect(),
            player_tools: DEFAULT_PLAYER_TOOLS.iter().map(|t| t.to_string()).collect(),
            player_heart: true,
            artist_order: "name".into(),
            album_artists_only: false,
            hide_compilation_artists: false,
            forget_missing: false,
            artist_pictures: true,
            theme_extras_before: None,
            accent_color: String::new(),
            ambient: false,
            crossfade: 0.,
            smart_mix: true,
            shuffle_stays: false,
            big_look: default_big_look(),
            seek_style: default_seek_style(),
            columns: [("album", 220.), ("quality", 92.), ("time", 52.)]
                .into_iter()
                .map(|(key, width)| ColumnSetting {
                    key: key.into(),
                    width,
                })
                .collect(),
            crash_reports: true,
            welcomed: false,
            whats_new_seen: String::new(),
            remote: false,
            remote_key: String::new(),
            mcp: false,
            mcp_key: String::new(),
            eq_presets: vec![],
            tray: false,
            speed: 1.,
            pitch: 0.,
            keep_pitch: true,
            speed_presets: crate::tempo::SPEED_PRESETS.to_vec(),
            sleep_fade: true,
            sleep_computer: false,
            global_shortcuts: [
                ("play", "ctrl-alt-space"),
                ("next", "ctrl-alt-right"),
                ("previous", "ctrl-alt-left"),
                ("volume_up", "ctrl-alt-up"),
                ("volume_down", "ctrl-alt-down"),
            ]
            .into_iter()
            .map(|(action, keys)| (action.to_string(), keys.to_string()))
            .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub version: u32,
    pub sidebar_width: f32,
    pub inspector_width: f32,
    pub row_height: f32,
    /// The left sidebar is folded to a strip of icons (Ctrl+B, or the button beside the Needle
    /// name).
    pub sidebar_hidden: bool,
    /// Folding the sidebar leaves a strip of page icons; off (the default), it hides it all.
    pub compact_sidebar: bool,
    /// No search field (the command palette, Ctrl+K, still searches). Off by default.
    pub search_hidden: bool,
    /// The player sits in the title bar, as in Apple Music, and the search field at the bottom.
    /// Off by default.
    pub player_on_top: bool,
    /// Collections added to the sidebar beside Favorites ("rated", "most-played", …), in order.
    pub collections: Vec<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            version: 1,
            sidebar_width: 212.0,
            inspector_width: 284.0,
            row_height: 52.0,
            sidebar_hidden: false,
            compact_sidebar: false,
            search_hidden: false,
            player_on_top: false,
            collections: vec![],
        }
    }
}
impl Layout {
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.version != 1 {
            anyhow::bail!("Unsupported layout version");
        }
        for (name, value, min, max) in [
            ("sidebar_width", self.sidebar_width, 175., 260.),
            ("inspector_width", self.inspector_width, 240., 340.),
            ("row_height", self.row_height, 32., 76.),
        ] {
            if !value.is_finite() || value < min || value > max {
                anyhow::bail!("{name} must be between {min} and {max}");
            }
        }
        Ok(())
    }
}

pub fn format_duration(seconds: f64) -> String {
    let secs = seconds.max(0.0) as u64;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

fn default_big_look() -> String {
    "cover".into()
}

fn default_seek_style() -> String {
    "shape".into()
}

/// The big player's seek bar styles, in Settings' order.
pub const SEEK_STYLES: [&str; 4] = ["shape", "wave", "line", "thick"];

/// The big player's looks, in the order its look button steps through them.
pub const BIG_LOOKS: [&str; 4] = ["cover", "record", "lyrics", "visualizer"];

#[cfg(test)]
mod player_tools_tests {
    use super::*;

    #[test]
    fn the_pill_keeps_known_tools_once_and_at_most_four() {
        let s = Settings::default();
        assert_eq!(s.player_tools(), DEFAULT_PLAYER_TOOLS);
        assert!(s.player_heart);
        let s = Settings {
            player_tools: [
                "speed", "more", "speed", "eq", "video", "sound", "loop", "sleep",
            ]
            .map(String::from)
            .to_vec(),
            ..Default::default()
        };
        assert_eq!(s.player_tools(), ["speed", "video", "sound", "loop"]);
        let s = Settings {
            player_tools: vec![],
            ..Default::default()
        };
        assert!(s.player_tools().is_empty());
        for tool in DEFAULT_PLAYER_TOOLS {
            assert!(PLAYER_TOOLS.contains(&tool));
        }
    }

    #[test]
    fn settings_from_before_the_pill_could_be_chosen_still_load() {
        let s: Settings =
            serde_json::from_str(r#"{ "player_buttons": ["play", "next"], "volume": 0.5 }"#)
                .unwrap();
        assert_eq!(s.player_tools(), DEFAULT_PLAYER_TOOLS);
        assert!(s.player_heart);
        assert_eq!(s.player_buttons(), ["play", "next"]);
        let s: Settings =
            serde_json::from_str(r#"{ "player_tools": ["timing"], "player_heart": false }"#)
                .unwrap();
        assert_eq!(s.player_tools(), ["timing"]);
        assert!(!s.player_heart);
    }
}
