//! Music videos for the apps (UniFFI; the Mac's JSON is in `mac_video.rs`): video items from
//! catalogue sources, playing them, the picture link of the playing video, the switch between a
//! song and its video, and the clock the picture follows (a plain read and a listener).
//!
//! The SOUND of a video plays in Needle's engine, as a song's. The app decodes and draws only
//! the PICTURE: it reads `Playback.picture` (or `playing_picture()`), keeps it in time with the
//! clock, and asks `fresh_picture` when the link expires or the server refuses it.
use crate::{Needle, NeedleError, Result, catalogue::SongSource};
use needle_core::{
    audio::{Command, QueueItem},
    catalogue as core,
    video::{self, Clock},
};
use std::sync::Arc;

fn failed(error: impl std::fmt::Display) -> NeedleError {
    NeedleError::Failed(error.to_string())
}

/// A music video of a catalogue source (a kind of its own: never in a song list). Give it back
/// as it is to play it.
#[derive(Clone, uniffi::Record)]
pub struct CatalogueVideo {
    /// `<source id>:<video id>`.
    pub key: String,
    pub source: SongSource,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: String,
    pub duration: f64,
    /// Its wide (16:9) picture.
    pub cover: String,
    /// Its song on the source ("" when not known): offer the Song | Video switch.
    pub song_id: String,
    pub song_duration: f64,
    /// The source's word for it ("omv" for an official video), when it says one.
    pub kind: String,
    pub explicit: bool,
    /// Its own page on the service (https; "" when there is none): show "Open in <source
    /// name>" and open it in the system's browser.
    #[uniffi(default = "")]
    pub web_url: String,
    /// The artists one by one, when the source gives them (see `CatalogueSong::artists`).
    #[uniffi(default = [])]
    pub artists: Vec<crate::SongArtist>,
}

impl From<core::CatalogueVideo> for CatalogueVideo {
    fn from(v: core::CatalogueVideo) -> Self {
        Self {
            key: core::catalogue_id(&v.source.id, &v.id),
            source: v.source.into(),
            id: v.id,
            title: v.title,
            artist: v.artist,
            artist_id: v.artist_id,
            duration: v.duration,
            cover: v.cover,
            song_id: v.song_id,
            song_duration: v.song_duration,
            kind: v.kind,
            explicit: v.explicit,
            artists: v.artists.iter().map(Into::into).collect(),
            web_url: v.web_url,
        }
    }
}

impl CatalogueVideo {
    pub(crate) fn core(&self) -> core::CatalogueVideo {
        self.to_core()
    }
    fn to_core(&self) -> core::CatalogueVideo {
        core::CatalogueVideo {
            source: self.source.to_core_source(),
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.artist.clone(),
            artist_id: self.artist_id.clone(),
            duration: self.duration,
            cover: self.cover.clone(),
            song_id: self.song_id.clone(),
            song_duration: self.song_duration,
            kind: self.kind.clone(),
            explicit: self.explicit,
            web_url: core::web_url(&self.web_url),
            artists: crate::catalogue::core_artists(&self.artists),
        }
    }
}

pub(crate) fn videos(list: Vec<core::CatalogueVideo>) -> Vec<CatalogueVideo> {
    list.into_iter().map(Into::into).collect()
}

/// One header to send with every request for a picture link.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

/// The playing video's picture: H.264 in fragmented MP4, picture only. Read it with these
/// headers on every request (ranges), and ask `fresh_picture` past `expires_at` or when the
/// server refuses it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PictureLink {
    pub url: String,
    pub headers: Vec<HttpHeader>,
    /// Unix seconds.
    pub expires_at: Option<i64>,
    /// Such as "avc1.4d401f".
    pub codec: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub bitrate: u64,
    pub size: u64,
}

impl From<video::PictureLink> for PictureLink {
    fn from(p: video::PictureLink) -> Self {
        Self {
            url: p.url,
            headers: p
                .headers
                .into_iter()
                .map(|(name, value)| HttpHeader { name, value })
                .collect(),
            expires_at: p.expires_at,
            codec: p.codec,
            mime: p.mime,
            width: p.width,
            height: p.height,
            fps: p.fps,
            bitrate: p.bitrate,
            size: p.size,
        }
    }
}

/// The other version of the playing item: a song's music video, or a video's song.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct OtherVersion {
    /// The other one is the video (the switch reads "Song | Video" with Song on now).
    pub is_video: bool,
    pub title: String,
    /// The picture to show AT ONCE when the listener presses the switch (DESIGN part 17), known
    /// before the press: for the video, its still (its wide picture: fade the cover to it,
    /// about 0.25 s, then let the first live frame take its place); for the song, its cover.
    /// "" while it is not known (keep what shows until the live frame). Load it ahead.
    #[uniffi(default = "")]
    pub still: String,
    /// The video's picture link (with its headers and expiry, as `Playback.picture`), once
    /// `ready_other_version` has run: for the app's picture engine to read the header and the
    /// index before the press (DESIGN part 17: at most 2 small requests, while the full player
    /// is in view). `None` for the song, or before get-ready. A refused or old one:
    /// `fresh_picture`.
    #[uniffi(default = None)]
    pub picture: Option<PictureLink>,
}

/// The clock a video's picture follows: `position` (seconds) was true at host time `at_ns`,
/// and moves at `rate` while `playing` and not `waiting`. Host time, in nanoseconds:
/// Windows `QueryPerformanceCounter` (ticks × 10⁹ / frequency), Apple `mach_absolute_time` in
/// nanoseconds (`CACurrentMediaTime()` × 10⁹), Android `System.nanoTime()`. Show the frame of
/// `position + (now − at_ns) × rate − output_latency`.
#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Record)]
pub struct PlaybackClock {
    pub position: f64,
    pub at_ns: u64,
    pub rate: f64,
    pub playing: bool,
    pub waiting: bool,
    pub output_latency: f64,
    /// Grows with each change.
    pub generation: u64,
}

impl From<Clock> for PlaybackClock {
    fn from(c: Clock) -> Self {
        Self {
            position: c.position,
            at_ns: c.at_ns,
            rate: c.rate,
            playing: c.playing,
            waiting: c.waiting,
            output_latency: c.output_latency,
            generation: c.generation,
        }
    }
}

/// Told the clock at once on each change (play, pause, seek, rate, a stall and its end, a new
/// item). Called on Needle's playback thread: copy the clock and return.
#[uniffi::export(with_foreign)]
pub trait ClockListener: Send + Sync {
    fn changed(&self, clock: PlaybackClock);
}

/// The video whose picture the app shows or makes ready now: the playing item when it is a
/// video, else the video a switch gets ready (the song still plays), else the playing song's
/// video (`OtherVersion.picture`, before any press).
pub(crate) fn picture_item(
    state: &needle_core::audio::PlaybackState,
) -> Option<needle_core::model::Track> {
    let current = state.current.as_ref().map(|c| &*c.track);
    current
        .filter(|t| video::is_video(t))
        .or(state.switch_other.as_ref().filter(|t| video::is_video(t)))
        .cloned()
        .or_else(|| {
            current
                .and_then(video::other_version)
                .filter(video::is_video)
        })
}

/// The other version of a track, for the bridges.
pub(crate) fn other_of(track: &needle_core::model::Track) -> Option<OtherVersion> {
    video::other_version(track).map(|other| OtherVersion {
        is_video: video::is_video(&other),
        picture: video::picture_for(&other).map(Into::into),
        still: video::other_still(track).unwrap_or_default(),
        title: other.title,
    })
}

/// A video's picture quality, for the player's More menu (DESIGN part 19).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct VideoQuality {
    /// The listener's choice: 0 for Auto, else a height (such as 720).
    pub choice: u32,
    /// "Low data mode" is on: Auto picks at most 480 lines.
    pub low_data: bool,
    /// The heights the video whose picture shows offers, largest first. Fewer than two: show no
    /// "Video quality" row.
    pub heights: Vec<u32>,
    /// The height that plays now (0 when not known): "Auto · 720p".
    pub playing_height: u32,
    /// Low data mode is why Auto plays this smaller picture: "Auto · 480p · Low data".
    pub low_data_limits: bool,
}

#[uniffi::export]
impl Needle {
    /// The video quality now, wait-free (any thread, also the drawing one): the choice, Low data
    /// mode, what the video whose picture shows offers, and the height that plays.
    pub fn video_quality(&self) -> VideoQuality {
        let track = picture_item(&self.player.state());
        VideoQuality {
            choice: needle_core::video_quality::choice(),
            low_data: needle_core::video_quality::low_data(),
            heights: track
                .as_ref()
                .map(needle_core::video_quality::heights)
                .unwrap_or_default(),
            playing_height: track
                .as_ref()
                .map(needle_core::video_quality::playing_height)
                .unwrap_or(0),
            low_data_limits: track
                .as_ref()
                .is_some_and(needle_core::video_quality::low_data_limits),
        }
    }

    /// Set the choice for every video on this device: 0 for Auto, else a height. It is kept,
    /// and the playing video changes at once: its new picture link comes in `Playback.picture`
    /// (read on at the same second, the last frame standing in, as with a fresh link).
    pub fn set_video_quality(&self, height: u32) -> Result<()> {
        Ok(needle_core::video_quality::set_choice(
            &self.library,
            height,
        )?)
    }

    /// Turn "Low data mode" on or off (kept; off at the start): Auto picks at most 480 lines on
    /// every network. A height the listener chose is kept.
    pub fn set_low_data_mode(&self, on: bool) -> Result<()> {
        Ok(needle_core::video_quality::set_low_data(&self.library, on)?)
    }

    /// What only the app knows, for Auto (wait-free): the lines (pixels, not points; the
    /// shorter side of the drawn picture, as a standing video's height counts its shorter side)
    /// the picture is drawn with, whether the player is full screen, and the picture reader's
    /// measured speed in bytes a second (0 before a measure). Say it when one changes.
    pub fn picture_view(&self, lines: u32, full_screen: bool, bytes_per_second: u64) {
        needle_core::video_quality::set_view(lines, full_screen, bytes_per_second);
    }

    /// The picture stalled (it waited for its next part). Two in 30 s step Auto down one height
    /// (a new link in `Playback.picture`, at the same second). Wait-free.
    pub fn picture_stalled(&self) {
        needle_core::video_quality::stalled();
    }

    /// Play catalogue music videos from `start` (their sound in Needle's engine; the picture
    /// is the app's to show: `Playback.picture`).
    pub fn play_catalogue_videos(&self, videos: Vec<CatalogueVideo>, start: u32) {
        let items: Vec<QueueItem> = videos
            .iter()
            .map(|v| QueueItem {
                track: core::video_track(&v.to_core()).into(),
                reason: "From a music source".into(),
            })
            .collect();
        if items.is_empty() {
            return;
        }
        let start = (start as usize).min(items.len() - 1);
        self.player.send(Command::PlayAt(items, start));
    }

    /// "Switch to the other version" (Song | Video): the place in the queue is kept; the other
    /// starts at the same place when the two lengths are within 2 seconds, else at its start.
    /// Playing, the version heard goes on until the other is ready, then the two blend
    /// (`Playback.switch_state`); a second press while it gets ready lets it go, in the blend
    /// it blends back. If the other cannot start, the playing one goes on and `Playback.error`
    /// says why (`error_kind` "source").
    pub fn switch_version(&self) {
        self.player.send(Command::SwitchVersion);
    }

    /// Get the playing item's other version ready (its link only, kept until it expires;
    /// nothing is downloaded), so a later press starts at once. At most one request for each
    /// playing item; nothing while paused, for other items, or while the source said to try
    /// again later. Call it when the player opens on a song or video that has a pair.
    pub fn ready_other_version(&self) {
        self.player.send(Command::ReadyOther);
    }

    /// The other version of the playing item, when its source knows the pair.
    pub fn other_version(&self) -> Option<OtherVersion> {
        other_of(&self.player.state().current?.track)
    }

    /// The playing video's picture link (none for a song, before the source gave one, or when
    /// the app said it shows no pictures).
    pub fn playing_picture(&self) -> Option<PictureLink> {
        video::picture_for(&self.player.state().current?.track).map(Into::into)
    }

    /// A fresh picture link for the video whose picture the app shows: the playing video, or,
    /// while a switch into a video gets ready (the song still plays), that video
    /// (`Playback.switch_picture`), or, before any press, the playing song's video
    /// (`Playback.other_version.picture`). Ask when the old link expired, or (`refused`) when the server
    /// refused it. After a refusal one fresh link is given; a second refusal fails with a plain
    /// line (the sound plays on). The fresh link also comes in `Playback.picture` /
    /// `switch_picture`. `None` when no video's picture is shown now. Asks the source: call off
    /// the main thread.
    pub fn fresh_picture(&self, refused: bool) -> Result<Option<PictureLink>> {
        let Some(track) = picture_item(&self.player.state()) else {
            return Ok(None);
        };
        let Some((source, _)) = video::video_of(&track) else {
            return Ok(None);
        };
        let source = core::source(&self.plugins, &source)
            .ok_or_else(|| failed("That music source is not on."))?;
        Ok(Some(
            video::fresh_picture(&*source, &track, refused)?.into(),
        ))
    }

    /// The clock now (a plain read; `set_clock_listener` tells each change).
    pub fn playback_clock(&self) -> PlaybackClock {
        self.player.state().clock.into()
    }

    /// Be told the clock on each change.
    pub fn set_clock_listener(&self, listener: Arc<dyn ClockListener>) {
        self.player
            .on_clock(Some(Arc::new(move |clock| listener.changed(clock.into()))));
    }

    pub fn clear_clock_listener(&self) {
        self.player.on_clock(None);
    }

    /// How far the system's sound output plays behind, in seconds, as the device reports it
    /// (`AVAudioSession.outputLatency`, Android's output for its route, Bluetooth): the clock
    /// carries it. A value below 0 goes back to what the core's output knows (Windows: the
    /// shared device period or the exclusive buffer; elsewhere 0, not known). While Needle's
    /// own USB DAC driver plays, the driver's own number is used instead (the music it holds in
    /// flight, 16 or 32 ms): give no number for it.
    pub fn set_output_latency(&self, seconds: f64) {
        video::set_output_latency(seconds);
    }

    /// Ask (at start) that the sound of an item that STARTS as a video waits at its start until
    /// the app says its picture has its first frame (`picture_state(true)`), for at most 1.5 s.
    /// A seek never waits, and a Song | Video switch never waits (DESIGN part 17: the app shows
    /// `other_version.still` at the press, and the sound goes in as soon as it is ready). Off
    /// until asked.
    pub fn set_picture_hold(&self, on: bool) {
        video::set_hold_for_picture(on);
    }

    /// The playing video's picture: waiting (false) or ready with its first frame (true). Only a
    /// video's start waits for it (`set_picture_hold`); during a switch into a video it is still
    /// told (that video's picture, `Playback.switch_picture`), and nothing waits for it.
    pub fn picture_state(&self, ready: bool) {
        let state = self.player.state();
        let into = state.switch_other.filter(video::is_video);
        if let Some(track) = into.or(state.current.map(|c| c.track.into_track())) {
            video::set_picture_state(&track.id, ready);
        }
    }

    /// What this app can do with a video's picture: "apart" (it shows the picture in time with
    /// Needle's clock), "together" (it can only play picture and sound together in its own
    /// player: videos are then outside streams, not built yet), or "none" (no video part, or
    /// no decoder: the sound plays alone). "none" until said.
    pub fn set_video_shape(&self, shape: String) {
        video::set_shape(match shape.as_str() {
            "apart" => video::Shape::Apart,
            "together" => video::Shape::Together,
            _ => video::Shape::None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use needle_core::catalogue::{
        AlbumPage, ArtistPage, Catalogue, CatalogueInfo, CatalogueSong, HomePage, ItemSource, Kind,
        LibraryPage, PlaylistPage, SearchResults, Seed, SourceKind, Stream,
    };

    /// A built-in source with one song and its video.
    struct Pair;
    fn tag() -> ItemSource {
        ItemSource {
            id: "bridge-video-test".into(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: SourceKind::BuiltIn,
        }
    }
    impl Catalogue for Pair {
        fn info(&self) -> CatalogueInfo {
            CatalogueInfo {
                id: "bridge-video-test".into(),
                name: "Pretend Videos".into(),
                built_in: true,
                capabilities: needle_core::catalogue::Capabilities {
                    search: true,
                    artist: true,
                    video: true,
                    ..Default::default()
                },
                ..Default::default()
            }
        }
        fn search(&self, _: &str, _: &[Kind], _: u32) -> anyhow::Result<SearchResults> {
            Ok(SearchResults {
                songs: vec![CatalogueSong {
                    source: tag(),
                    id: "s1".into(),
                    title: "Girls".into(),
                    video_id: "v1".into(),
                    video_duration: 200.,
                    web_url: "https://videos.example.com/s1".into(),
                    ..Default::default()
                }],
                videos: vec![core::CatalogueVideo {
                    source: tag(),
                    id: "v1".into(),
                    title: "Girls".into(),
                    song_id: "s1".into(),
                    duration: 200.,
                    web_url: "https://videos.example.com/v1".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
        }
        fn album(&self, _: &str) -> anyhow::Result<AlbumPage> {
            anyhow::bail!("no")
        }
        fn artist(&self, id: &str) -> anyhow::Result<ArtistPage> {
            if id != "r2" {
                anyhow::bail!("Not on this service any more.")
            }
            let list = |id: &str| core::CataloguePlaylist {
                source: tag(),
                id: id.into(),
                title: id.into(),
                ..Default::default()
            };
            Ok(ArtistPage {
                artist: core::CatalogueArtist {
                    source: tag(),
                    id: "r2".into(),
                    name: "Band".into(),
                    ..Default::default()
                },
                songs: vec![CatalogueSong {
                    source: tag(),
                    id: "s3".into(),
                    title: "Video sound".into(),
                    sound_of_video: true,
                    playable: false,
                    ..Default::default()
                }],
                description: "Words.".into(),
                banner: "https://pictures.example/wide.jpg".into(),
                subscribers: "1M subscribers".into(),
                audience: "2M monthly audience".into(),
                songs_playlist: Some(Box::new(list("all"))),
                playlists: vec![list("own")],
                featured_on: vec![list("on")],
                appears_on: vec![core::CatalogueAlbum {
                    source: tag(),
                    id: "a9".into(),
                    title: "Others".into(),
                    release: "ep".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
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
    }

    #[test]
    fn videos_through_the_bridge() {
        let dir = tempfile::tempdir().unwrap();
        let needle = Needle::new(dir.path().to_string_lossy().into()).unwrap();
        needle_core::catalogue::register(Arc::new(Pair));
        let source = needle
            .catalogue_sources()
            .into_iter()
            .find(|s| s.id == "bridge-video-test")
            .unwrap();
        assert!(source.can_video);
        let group = needle
            .catalogue_search("girls".into(), 0)
            .into_iter()
            .find(|g| g.source.id == "bridge-video-test")
            .unwrap();
        assert_eq!(group.songs.len(), 1);
        assert_eq!(group.songs[0].video_id, "v1");
        assert_eq!(group.videos.len(), 1);
        assert_eq!(group.videos[0].key, "bridge-video-test:v1");
        assert_eq!(group.videos[0].song_id, "s1");
        // Each item's own page reaches the app, and the playing (or queued) song's too.
        assert_eq!(group.songs[0].web_url, "https://videos.example.com/s1");
        assert_eq!(group.videos[0].web_url, "https://videos.example.com/v1");
        let track = core::song_track(&group.songs[0].to_core());
        assert_eq!(
            crate::Song::from(&track).web_url,
            "https://videos.example.com/s1"
        );
        let video = core::video_track(&group.videos[0].to_core());
        assert_eq!(
            crate::Song::from(&video).web_url,
            "https://videos.example.com/v1"
        );
        // A video of a song shows (and gives the media controls) the song's title; its own
        // upload title stays in `title`.
        let mut video = video;
        video.catalogue.as_mut().unwrap().song_title = "Girls".into();
        video.title = "Girls (Official Video)".into();
        let shown = crate::Song::from(&video);
        assert_eq!(
            (shown.title.as_str(), shown.shown_title.as_str()),
            ("Girls (Official Video)", "Girls")
        );
        // A song: nothing to show instead.
        assert_eq!(crate::Song::from(&track).shown_title, "");
        // A link an app hands back that is not a plain https one is dropped.
        let mut bad = group.songs[0].clone();
        bad.web_url = "javascript:alert(1)".into();
        assert_eq!(bad.to_core().web_url, "");
        // A page's own sentence comes back as it is.
        let error = needle
            .catalogue_artist("bridge-video-test".into(), "r1".into())
            .err()
            .unwrap()
            .to_string();
        assert_eq!(error, "Not on this service any more.");
        // The artist page's new fields reach the app.
        let page = needle
            .catalogue_artist("bridge-video-test".into(), "r2".into())
            .unwrap();
        assert_eq!(page.description, "Words.");
        assert_eq!(page.banner, "https://pictures.example/wide.jpg");
        assert_eq!(
            (page.subscribers.as_str(), page.audience.as_str()),
            ("1M subscribers", "2M monthly audience")
        );
        assert_eq!(page.songs_playlist.as_ref().unwrap().id, "all");
        assert_eq!(page.playlists[0].id, "own");
        assert_eq!(page.featured_on[0].id, "on");
        assert_eq!(page.appears_on[0].release, "ep");
        assert!(page.songs[0].sound_of_video && !page.songs[0].playable);
        // An app handing the song back keeps both.
        let back = page.songs[0].to_core();
        assert!(back.sound_of_video && !back.playable);
        // Nothing plays: no picture, no other version; the clock reads.
        assert!(needle.playing_picture().is_none());
        assert!(needle.other_version().is_none());
        assert!(needle.fresh_picture(true).unwrap().is_none());
        assert!(!needle.playback_clock().playing);
        needle.set_output_latency(0.15);
        needle.set_output_latency(-1.);
        needle.set_picture_hold(false);
        needle.picture_state(true);
        needle.ready_other_version();
        assert_eq!(needle.playback().switch_state, "none");
        assert!(needle.playback().switch_picture.is_none());
        needle.set_video_shape("none".into());
        needle.shutdown();
    }
}
