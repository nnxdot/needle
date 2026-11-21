//! The playback worker's part for music videos: the switch between a song and its video, and
//! the clock a video's picture follows (see `crate::video`).
//!
//! **The switch** keeps the place in the queue: the other version takes the playing item's
//! place; it starts at the same position when the two lengths are within 2 seconds of each
//! other, else at its start; playing or paused as before. A song in the library plays as its
//! own row. The switch is not kept as a setting: a song starts as a song.
//!
//! **History and plays:** the song and its video are two recordings. What was heard of the one
//! that played counts for that one, by the usual rule (half of it or 4 minutes); at a switch the
//! version left behind ends its listen there. So a video's play counts for the video, and the
//! song gets a play only when the listener heard enough of the song itself.
//!
//! **The clock** is made fresh at every tick (the plain read, `PlaybackState::clock`) and told
//! to the app's listener at once on every change: play, pause, seek, a new rate, a stall (the
//! sound waits for data, or its time stands while it should move), its resume, and a new item.
use super::*;
use crate::video::{self, Clock};

pub(super) type ClockListener = Arc<dyn Fn(Clock) + Send + Sync>;
/// Where the app's clock listener is: shared by the player and its worker.
pub(super) type ClockSlot = Arc<Mutex<Option<ClockListener>>>;

#[derive(Default)]
pub(super) struct ClockState {
    pub(super) listener: ClockSlot,
    /// The last clock told: what the time now is checked against.
    told: Option<Clock>,
    generation: u64,
    /// The item the last clock was for.
    item: Option<String>,
    /// A seek happened since: tell, even if the time looks right.
    pub(super) dirty: bool,
}

/// How far the time may wander from the last clock told before the app is told again.
const DRIFT: f64 = 0.25;

impl Worker {
    /// The speed the sound plays at now.
    fn clock_rate(&self) -> f64 {
        if self.outside.run.is_some() {
            return 1.;
        }
        if self.exclusive() {
            1.
        } else {
            self.tempo.get().speed as f64
        }
    }

    /// Make the clock at `position`, keep it for the plain read, and tell the app when it
    /// changed.
    pub(super) fn publish_clock(&mut self, position: f64) {
        let item = self
            .loading
            .as_ref()
            .or(self.queue.active.as_ref())
            .map(|i| i.track.id.clone());
        let waiting = self.loading.is_some()
            || self.outside_loading()
            || self.pending_seek.is_some()
            || self.stream_waiting();
        let now = video::host_now_ns();
        let mut clock = Clock {
            position,
            at_ns: now,
            rate: self.clock_rate(),
            playing: self.playing,
            waiting,
            output_latency: video::output_latency(),
            generation: self.clock.generation,
        };
        let changed = match &self.clock.told {
            None => true,
            Some(told) => {
                told.playing != clock.playing
                    || told.waiting != clock.waiting
                    || (told.rate - clock.rate).abs() > 1e-6
                    || (told.output_latency - clock.output_latency).abs() > 1e-6
                    || self.clock.item != item
                    || self.clock.dirty
                    || (told.at(now) - position).abs() > DRIFT
            }
        };
        self.clock.dirty = false;
        if changed {
            self.clock.generation += 1;
            clock.generation = self.clock.generation;
            self.clock.told = Some(clock);
            self.clock.item = item;
        }
        self.state.lock().unwrap().clock = clock;
        if changed {
            let listener = self
                .clock
                .listener
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if let Some(listener) = listener {
                listener(clock);
            }
        }
    }

    /// "Switch to the other version" of the playing item (a song's video, a video's song).
    pub(super) fn switch_version(&mut self) -> Result<()> {
        let Some(active) = self.queue.active.clone().or_else(|| self.loading.clone()) else {
            return Ok(());
        };
        let Some(mut other) = video::other_version(&active.track) else {
            return Ok(());
        };
        // A song that is in the library plays as its own row (its ratings, its plays).
        if !video::is_video(&other)
            && let Ok(Some(row)) = self.library.track(&other.id)
            && !row.missing
        {
            let ids = other.catalogue.take();
            other = Track {
                catalogue: row.catalogue.clone().or(ids),
                ..row
            };
        }
        let start = if video::same_length(active.track.duration, other.duration) {
            self.position()
        } else {
            0.
        };
        let playing = self.playing || self.loading.is_some();
        // The version left behind ends its listen here; the other starts its own.
        self.finish_listen();
        let mut items = vec![QueueItem {
            track: other,
            reason: active.reason.clone(),
        }];
        items.extend(self.queue.tail());
        let cycle = self.queue.cycle.clone();
        if playing {
            self.restart(items, start, true)?;
        } else {
            // Paused: it waits at its place for Play, as a paused Next does.
            self.suspend(items, start);
        }
        // Repeat All plays the list as it was chosen (a song as a song).
        self.queue.cycle = cycle;
        self.clock.dirty = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOpener, Rig, rig};
    use super::*;
    use crate::{
        catalogue::{
            self, AlbumPage, ArtistPage, Catalogue, CatalogueInfo, CatalogueSong, CatalogueVideo,
            HomePage, ItemSource, Kind, LibraryPage, PlaylistPage, SearchResults, Seed, SourceKind,
            Stream,
        },
        sources::{
            Link, Resolved,
            link_tests::{Serve, serve},
        },
        video::{Shape, VideoLinks},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A quiet tone, as a WAV file of `seconds`.
    fn wav(seconds: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(
            &mut bytes,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..8000 * seconds {
            writer
                .write_sample(((i as f32 * 0.1).sin() * 300.) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
        bytes.into_inner()
    }

    /// A source with one song and its video, whose sound and picture come from a fake server.
    struct Pair {
        base: String,
        given: AtomicUsize,
    }

    impl Catalogue for Pair {
        fn info(&self) -> CatalogueInfo {
            CatalogueInfo {
                id: "video-run-test".into(),
                name: "Pretend Videos".into(),
                ..Default::default()
            }
        }
        fn search(&self, _: &str, _: &[Kind], _: u32) -> Result<SearchResults> {
            bail!("no")
        }
        fn album(&self, _: &str) -> Result<AlbumPage> {
            bail!("no")
        }
        fn artist(&self, _: &str) -> Result<ArtistPage> {
            bail!("no")
        }
        fn playlist(&self, _: &str, _: u32) -> Result<PlaylistPage> {
            bail!("no")
        }
        fn home(&self) -> Result<HomePage> {
            bail!("no")
        }
        fn radio(&self, _: &Seed) -> Result<Vec<CatalogueSong>> {
            bail!("no")
        }
        fn song(&self, _: &str) -> Result<CatalogueSong> {
            bail!("no")
        }
        fn stream(&self, id: &str, _: Option<u16>) -> Result<Stream> {
            Ok(Stream::Link(Link {
                url: format!("{}/song/{id}", self.base),
                format: Some("wav".into()),
                ..Default::default()
            }))
        }
        fn library(&self, _: u32) -> Result<LibraryPage> {
            bail!("no")
        }
        fn video(&self, id: &str) -> Result<VideoLinks> {
            let n = self.given.fetch_add(1, Ordering::SeqCst);
            Ok(VideoLinks {
                id: id.into(),
                sound: Some(Link {
                    url: format!("{}/video-sound/{id}", self.base),
                    format: Some("wav".into()),
                    ..Default::default()
                }),
                picture: Some(crate::video::PictureLink {
                    url: format!("{}/picture/{id}?n={n}", self.base),
                    codec: "avc1.4d401f".into(),
                    width: 640,
                    height: 360,
                    fps: 25.,
                    ..Default::default()
                }),
                muxed: None,
            })
        }
    }

    const SOURCE: &str = "video-run-test";

    fn source() -> ItemSource {
        ItemSource {
            id: SOURCE.into(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: SourceKind::Catalogue,
        }
    }

    struct Setup {
        rig: Rig,
        pair: Arc<Pair>,
        _cache: tempfile::TempDir,
    }

    /// A worker whose streams come from `Pair` (30 s of sound for the song and for the video).
    fn setup() -> Setup {
        crate::catalogue::describe_sources([source()]);
        let (base, _) = serve(Serve::new(wav(30), "audio/wav"));
        let pair = Arc::new(Pair {
            base,
            given: AtomicUsize::new(0),
        });
        let links: Arc<crate::sources::LinkResolver> = {
            let pair = pair.clone();
            Arc::new(move |plugin, id, failed| {
                (plugin == SOURCE).then(|| match id.strip_prefix(crate::video::PREFIX) {
                    Some(video) => catalogue::resolve_video(&*pair, SOURCE, video),
                    None => pair.stream(id, failed).map(|s| match s {
                        Stream::Link(link) => Resolved::Link(link),
                        Stream::Outside { player, id } => Resolved::Outside { player, id },
                    }),
                })
            })
        };
        let cache = tempfile::tempdir().unwrap();
        let folder = cache.path().to_path_buf();
        let mut rig = rig(
            FakeOpener::with(&["Speakers"], Some("Speakers")),
            Settings::default(),
        );
        let no_server = |_: &str, _: &str| -> Result<String> { bail!("not a server song") };
        rig.worker.stream_opener = Some(Arc::new(move |track| {
            crate::sources::open_with_links(track, &folder, &no_server, Some(&links))
        }));
        Setup {
            rig,
            pair,
            _cache: cache,
        }
    }

    /// The song and its video, `video_length` long (the song is 30 s).
    fn pair_items(video_length: f64) -> (QueueItem, QueueItem) {
        let song = CatalogueSong {
            source: source(),
            id: "s1".into(),
            title: "Girls".into(),
            artist: "Band".into(),
            duration: 30.,
            video_id: "v1".into(),
            video_duration: video_length,
            ..Default::default()
        };
        let video = CatalogueVideo {
            source: source(),
            id: "v1".into(),
            title: "Girls".into(),
            artist: "Band".into(),
            duration: video_length,
            song_id: "s1".into(),
            song_duration: 30.,
            ..Default::default()
        };
        let item = |track| QueueItem {
            track,
            reason: "test".into(),
        };
        (
            item(catalogue::song_track(&song)),
            item(catalogue::video_track(&video)),
        )
    }

    fn playing_id(rig: &Rig) -> Option<String> {
        rig.state().current.map(|c| c.track.id)
    }

    /// A music video's sound plays through the engine and counts as a play of the video; the
    /// app that shows pictures gets the picture link and the `video` ability; one with no video
    /// part plays the same sound, with no picture and no ability.
    #[test]
    fn a_videos_sound_plays_and_counts() {
        let _shape = crate::video::shape_lock();
        let mut s = setup();
        let (_, video) = pair_items(30.);
        let id = video.track.id.clone();
        crate::video::set_shape(Shape::None);
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        s.rig.until_active(&id);
        assert!(s.rig.worker.sink.is_some(), "Needle's own engine plays it");
        assert!(!s.rig.state().abilities.video, "no video part: no picture");
        assert!(crate::video::picture_for(&video.track).is_none());
        crate::video::set_shape(Shape::Apart);
        s.rig.worker.tick().unwrap();
        let abilities = s.rig.state().abilities;
        assert!(abilities.video && abilities.eq_and_effects && !abilities.save && !abilities.keep);
        let picture = crate::video::picture_for(&video.track).unwrap();
        assert_eq!((picture.width, picture.height), (640, 360));
        crate::video::set_shape(Shape::None);
        // It plays to its end (30 s at the fake device's 20 times speed) and counts for itself.
        s.rig.worker.listen.as_mut().unwrap().listened_seconds = 20.;
        let library = s.rig.worker.library.clone();
        let counted = || -> i64 {
            library
                .connection()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM listens WHERE track_id=?1 AND qualified=1",
                    [&id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let start = Instant::now();
        while counted() == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "no play counted; the player says {:?}",
                s.rig.state().error
            );
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(counted(), 1, "a play of the video, once");
        assert!(s.pair.given.load(Ordering::SeqCst) >= 1);
    }

    /// The switch, both ways: the place in the queue is kept; the same position when the two
    /// lengths are within 2 s, else the start; playing or paused as before.
    #[test]
    fn the_switch_keeps_the_place_and_the_position_rule() {
        let mut s = setup();
        let (song, video) = pair_items(30.);
        let mut list = vec![song.clone()];
        list.extend(s.rig.items(&["next"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until_active(&song.track.id);
        s.rig.run(Command::Toggle);
        s.rig.run(Command::Seek(12.));
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                || w.loading
                    .as_ref()
                    .is_some_and(|i| i.track.id == video.track.id)
        });
        for _ in 0..20 {
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(playing_id(&s.rig).as_deref(), Some(video.track.id.as_str()));
        assert!(!s.rig.state().playing, "paused as before");
        let at = s.rig.state().position;
        assert!((at - 12.).abs() < 0.5, "the same place: {at}");
        assert_eq!(
            super::super::tests::ids(s.rig.state().queue.iter()),
            ["next"],
            "the place in the queue"
        );
        // Back to the song.
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == song.track.id)
        });
        // A video of another length starts at its start.
        let (song, video) = pair_items(45.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until_active(&song.track.id);
        s.rig.run(Command::Toggle);
        s.rig.run(Command::Seek(12.));
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
        });
        for _ in 0..10 {
            s.rig.worker.tick().unwrap();
        }
        assert!(s.rig.state().position < 1., "{}", s.rig.state().position);
        // A song with no video has nothing to switch to.
        let mut plain = s.rig.items(&["plain"]);
        s.rig.run(Command::PlayAt(std::mem::take(&mut plain), 0));
        s.rig.until_active("plain");
        s.rig.run(Command::SwitchVersion);
        assert_eq!(playing_id(&s.rig).as_deref(), Some("plain"));
    }

    /// The clock: told at once on play, pause, seek, a new rate, waiting, and a new item, with
    /// the host time it was true at.
    #[test]
    fn the_clock_is_told_of_every_change() {
        let mut s = setup();
        let told: Arc<Mutex<Vec<crate::video::Clock>>> = Arc::default();
        let into = told.clone();
        let slot = s.rig.worker.clock.listener.clone();
        *slot.lock().unwrap() = Some(Arc::new(move |clock| into.lock().unwrap().push(clock)));
        let (song, _) = pair_items(30.);
        let mut list = vec![song.clone()];
        list.extend(s.rig.items(&["file"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until_active(&song.track.id);
        s.rig.worker.tick().unwrap();
        let seen = told.lock().unwrap().clone();
        assert!(seen.iter().any(|c| c.waiting), "connecting: waiting");
        assert!(seen.iter().any(|c| c.playing && !c.waiting), "then playing");
        let last = *seen.last().unwrap();
        assert!(last.at_ns > 0 && last.at_ns <= crate::video::host_now_ns());
        assert!((last.rate - 1.).abs() < 1e-9);
        let generations = |told: &Mutex<Vec<crate::video::Clock>>| told.lock().unwrap().len();
        let before = generations(&told);
        s.rig.run(Command::Toggle);
        let paused = *told.lock().unwrap().last().unwrap();
        assert!(
            !paused.playing && generations(&told) > before,
            "pause is told"
        );
        s.rig.run(Command::Seek(10.));
        s.rig.worker.tick().unwrap();
        let sought = *told.lock().unwrap().last().unwrap();
        assert!((sought.position - 10.).abs() < 0.5, "{sought:?}");
        assert!(sought.generation > paused.generation);
        s.rig.run(Command::Tempo(
            crate::tempo::Tempo {
                speed: 1.25,
                ..Default::default()
            },
            true,
        ));
        let faster = *told.lock().unwrap().last().unwrap();
        assert!((faster.rate - 1.25).abs() < 1e-6, "{faster:?}");
        s.rig.run(Command::Toggle);
        assert!(told.lock().unwrap().last().unwrap().playing, "play is told");
        // The plain read is the same clock.
        assert_eq!(
            s.rig.state().clock.generation,
            told.lock().unwrap().last().unwrap().generation
        );
        // A new item is told.
        s.rig.run(Command::Next);
        s.rig.until_active("file");
        s.rig.worker.tick().unwrap();
        assert!(told.lock().unwrap().last().unwrap().generation > faster.generation);
    }
}
