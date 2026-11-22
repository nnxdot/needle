//! The playback worker's rules for songs a catalogue source brings as links, when they fail.
//!
//! - Only the next song is opened ahead of its turn. One that fails then, while another song
//!   plays, stays in the queue, shows nothing, and is tried again when its turn comes.
//! - At its turn, a failure says the source's own sentence once for the whole run of
//!   failures, and the next song plays. After [`MAX_FAILURES`] in a row (the same rule as for
//!   the outside player) the playback stops at that song with one plain line, the queue kept.
//! - A source that said "try again in a while" (`SourceError::retry_after`) is not asked
//!   again for that time: the playback stops at once with its sentence.
//!
//! Also here: what kind each shown error is, so the apps can show a source's sentence as it is,
//! and the file type a link gave, for the player's chip.
use super::outside_run::MAX_FAILURES;
use super::*;

/// What kind of error the player shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErrorKind {
    /// Anything else (the output, a music server, a seek).
    #[default]
    Playback,
    /// A file on this device that cannot be read ("Cannot decode …").
    File,
    /// A catalogue source's own sentence: show it as it is.
    Source,
}

impl ErrorKind {
    pub fn name(self) -> &'static str {
        match self {
            ErrorKind::Playback => "playback",
            ErrorKind::File => "file",
            ErrorKind::Source => "source",
        }
    }
}

#[derive(Default)]
pub(super) struct Links {
    /// A song opened ahead of its turn that failed: tried again at its turn.
    pub(super) prep_failed: Option<String>,
    /// The error this worker showed last, and its kind.
    shown: Option<(String, ErrorKind)>,
    /// Since when it is "playing" with no item playing and none on its way, and whether the log
    /// was told (see `note_nothing_playing`).
    idle_since: Option<std::time::Instant>,
    idle_told: bool,
}

/// What the listener calls a song's source ("The music source" when it is not known).
pub(super) fn source_name(track: &Track) -> String {
    track
        .source()
        .and_then(|(id, _)| crate::catalogue::source_name(id))
        .unwrap_or_else(|| "The music source".into())
}

impl Worker {
    /// Show `text` as the player's error.
    pub(super) fn set_error(&mut self, text: String, kind: ErrorKind) {
        self.state.lock().unwrap().error = Some(text.clone());
        self.links.shown = Some((text, kind));
    }

    /// The kind of the error shown now (one set elsewhere is a playback error).
    pub(super) fn error_kind(&self, shown: Option<&str>) -> ErrorKind {
        match (shown, &self.links.shown) {
            (Some(shown), Some((text, kind))) if shown == text => *kind,
            _ => ErrorKind::Playback,
        }
    }

    /// A song could not be opened. `popped`: it was taken out of the queue already.
    pub(super) fn open_failed(&mut self, item: QueueItem, error: anyhow::Error, popped: bool) {
        if !crate::catalogue::is_catalogue_track(&item.track) {
            if !popped {
                self.queue.pending.pop_front();
            }
            self.cannot_decode(&item, error);
            return;
        }
        if popped {
            self.queue.pending.push_front(item.clone());
        }
        // The source's own sentence, when it gave one, is shown as it is. Anything else (a
        // refused link, a status, a step that failed) goes to the log; the listener reads one
        // plain line that names the source.
        let own = crate::sources::source_error(&error);
        let name = source_name(&item.track);
        let sentence = own.map_or_else(
            || format!("{name} did not let this song play."),
            |e| e.message.clone(),
        );
        let resting = own.is_some_and(|e| e.retry_after.is_some());
        crate::logfile::warn(format!(
            "A song from {name} could not play ({}): {error:#}",
            item.track.title
        ));
        // Only while another item really plays: an output with nothing active in it would
        // otherwise hold this song back with nothing playing and no line shown.
        let another_plays =
            self.queue.active.is_some() && self.sink.as_ref().is_some_and(|s| !s.empty());
        if another_plays {
            // Opened ahead of its turn: quietly tried again when its turn comes.
            self.links.prep_failed = Some(item.track.id.clone());
            return;
        }
        self.links.prep_failed = None;
        self.loading = None;
        self.queue.touch();
        self.outside.failures += 1;
        if resting || self.outside.failures >= MAX_FAILURES {
            // The source's own sentence wins; else one line for the stop.
            let line = if own.is_some() {
                sentence
            } else {
                format!(
                    "{name} could not play {MAX_FAILURES} songs in a row, so Needle stopped. Try again in a few minutes."
                )
            };
            self.outside.failures = 0;
            // Stop at this song, paused, with the queue as it is: Play tries it again.
            self.finish_listen();
            if let Some(active) = self.queue.active.take() {
                self.queue.previous.push(active);
            }
            let items = self.queue.tail();
            self.suspend(items, 0.);
            self.playing = false;
            self.set_error(line, ErrorKind::Source);
            return;
        }
        // The next song plays; the run of failures says its first sentence only.
        self.queue.pending.pop_front();
        if self.outside.failures == 1 {
            self.set_error(sentence, ErrorKind::Source);
        }
    }

    /// "Playing" with no item playing and none on its way, for more than 2 s: said once in the
    /// log, with what is known, so a report shows the cause (a moment between songs is no fault).
    pub(super) fn note_nothing_playing(&mut self) {
        let idle = self.playing
            && self.queue.active.is_none()
            && self.loading.is_none()
            && self.outside.run.is_none()
            && self.switch.switching.is_none();
        if !idle {
            self.links.idle_since = None;
            self.links.idle_told = false;
            return;
        }
        let since = *self
            .links
            .idle_since
            .get_or_insert_with(std::time::Instant::now);
        if self.links.idle_told || since.elapsed() < std::time::Duration::from_secs(2) {
            return;
        }
        self.links.idle_told = true;
        crate::logfile::warn(format!(
            "A play request ended with no playing item: {} waiting, {} staged, the output {} ({} in it), held back: {:?}, failures in a row: {}, repeat {:?}, the last played {:?} (a video: {}), the line shown: {:?}",
            self.queue.pending.len(),
            self.queue.staged.len(),
            match &self.sink {
                None => "closed",
                Some(sink) if sink.empty() => "empty",
                Some(_) => "not empty",
            },
            self.sink.as_ref().map_or(0, |s| s.len()),
            self.links.prep_failed,
            self.outside.failures,
            self.queue.repeat,
            self.queue.previous.last().map(|i| i.track.title.clone()),
            self.queue
                .previous
                .last()
                .is_some_and(|i| crate::video::is_video(&i.track)),
            self.state.lock().unwrap().error,
        ));
        // Never left so: what the output still holds is no item's (the queue does not know it).
        // It goes, and the end is played as at any end: Repeat One plays the last item again,
        // Repeat All goes round, else it stops and says so ("playing" with nothing playing is
        // never shown for long).
        self.recover_from_nothing_playing();
    }

    /// Tests: since when it is "playing" with nothing playing.
    #[cfg(test)]
    pub(super) fn links_idle_since(&self) -> Option<std::time::Instant> {
        self.links.idle_since
    }

    fn recover_from_nothing_playing(&mut self) {
        self.release();
        if self.queue.active.is_none()
            && let Some(last) = self.queue.previous.pop()
        {
            self.queue.active = Some(last);
        }
        self.queue.touch();
        if let Err(error) = self.played_to_end() {
            crate::logfile::warn(format!("After nothing played: {error:#}"));
            self.playing = false;
        }
    }

    /// The plain line for a catalogue song whose stream gave up part way (the detail is in the
    /// log).
    pub(super) fn cut_short_line(track: &Track) -> String {
        format!(
            "{} stopped sending this song, so it paused here. Press Play to try again.",
            source_name(track)
        )
    }

    /// Whether the song first in line waits for its turn after a failed early open.
    pub(super) fn waits_for_its_turn(&self, item: &QueueItem) -> bool {
        self.links.prep_failed.as_deref() == Some(item.track.id.as_str())
            && self.sink.as_ref().is_some_and(|s| !s.empty())
    }

    /// A song that came with no length (0) gets the one its opened stream knows, before it is
    /// put on the output (so crossfade, the seek bar, the listen and the sleep timer have it):
    /// on the queue's copy, the one playing, and its library row when that has none.
    ///
    /// A catalogue source's song or video from a link stream: the stream's real length wins
    /// over the length the source listed when the two differ by more than half a second (a
    /// listed length is a guess; a song and its video differ). Its library row keeps its own
    /// length (only an empty one is filled, as for a file).
    pub(super) fn note_length(&self, item: &mut QueueItem, source: &dyn Source) {
        let Some(length) = source
            .total_duration()
            .map(|d| d.as_secs_f64())
            .filter(|d| d.is_finite() && *d > 0.)
        else {
            return;
        };
        let listed = item.track.duration;
        let link = crate::catalogue::is_catalogue_track(&item.track) && item.track.is_streamed();
        if listed > 0. && !(link && (length - listed).abs() > 0.5) {
            return;
        }
        item.track.duration = length;
        if let Ok(Some(mut row)) = self.library.track(&item.track.id)
            && row.duration <= 0.
        {
            row.duration = length;
            let _ = self.library.upsert(&row);
        }
    }

    /// The file type a catalogue song's link gave, on the song (the queue's copy and the one
    /// playing), and on its library row when that has none. For the player's chip.
    pub(super) fn note_format(&self, item: &mut QueueItem) {
        if !item.track.format.is_empty() {
            return;
        }
        let Some(format) = crate::sources::link_format(&item.track.id) else {
            return;
        };
        item.track.format = crate::sources::chip_format(&format);
        if let Ok(Some(mut row)) = self.library.track(&item.track.id)
            && row.format.is_empty()
        {
            row.format = item.track.format.clone();
            let _ = self.library.upsert(&row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOpener, Rig, ids, rig};
    use super::*;
    use crate::sources::{
        Link, SourceError,
        link_tests::{Serve, catalogue_track, links_for, serve},
    };

    /// One second of a quiet tone, as a WAV file.
    fn wav() -> Vec<u8> {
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
        for i in 0..8000 {
            writer
                .write_sample(((i as f32 * 0.1).sin() * 300.) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
        bytes.into_inner()
    }

    struct Setup {
        rig: Rig,
        /// How often each song's link was asked for.
        asked: Arc<Mutex<HashMap<String, usize>>>,
        source: &'static str,
        _cache: tempfile::TempDir,
    }

    /// A worker whose catalogue source `source` gives a working link for an id that starts
    /// with "ok", and for any other id the answer `fail` gives.
    fn setup(
        source: &'static str,
        fail: impl Fn(&str) -> SourceError + Send + Sync + 'static,
    ) -> Setup {
        crate::catalogue::describe_sources([crate::catalogue::ItemSource {
            id: source.into(),
            name: "Pretend Music".into(),
            mark: None,
            kind: crate::catalogue::SourceKind::Catalogue,
        }]);
        // A link for an id that starts with "x" is refused by the server (403).
        let mut how = Serve::new(wav(), "audio/wav");
        how.refuse = Arc::new(|served, _| served.path.starts_with("/x"));
        let (base, _) = serve(how);
        let asked: Arc<Mutex<HashMap<String, usize>>> = Arc::default();
        let count = asked.clone();
        let links = links_for(source, move |id, _| {
            *count.lock().unwrap().entry(id.to_string()).or_default() += 1;
            if id.starts_with("ok") || id.starts_with('x') {
                Ok(Link {
                    url: format!("{base}/{id}"),
                    format: Some("wav".into()),
                    ..Default::default()
                })
            } else {
                Err(fail(id).into())
            }
        });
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
            asked,
            source,
            _cache: cache,
        }
    }

    impl Setup {
        fn song(&self, id: &str) -> QueueItem {
            let mut track = catalogue_track(self.source, id, "");
            track.id = id.into();
            track.duration = 1.;
            QueueItem {
                track,
                reason: "test".into(),
            }
        }
        fn asked(&self, id: &str) -> usize {
            self.asked.lock().unwrap().get(id).copied().unwrap_or(0)
        }
        fn all_asked(&self) -> usize {
            self.asked.lock().unwrap().values().sum()
        }
        /// Tick, writing down each error shown, until `done`.
        fn watch(&mut self, done: impl Fn(&Worker) -> bool) -> Vec<String> {
            let mut shown: Vec<String> = vec![];
            let start = Instant::now();
            while !done(&self.rig.worker) {
                assert!(
                    start.elapsed() < Duration::from_secs(15),
                    "timed out: {shown:?}"
                );
                self.rig.worker.tick().unwrap();
                if let Some(error) = self.rig.state().error
                    && shown.last() != Some(&error)
                {
                    shown.push(error);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            shown
        }
    }

    fn plain(message: &str) -> SourceError {
        SourceError {
            message: message.into(),
            retry_after: None,
        }
    }

    /// A song opened ahead of its turn that fails while another plays stays in the queue,
    /// shows nothing, and is not asked again until its turn; then it says its sentence once and
    /// the next one plays. Only the next song is opened ahead.
    #[test]
    fn a_song_that_fails_early_waits_for_its_turn() {
        let mut s = setup("links-early-test", |_| plain("This song is not available."));
        let mut list = s.rig.items(&["a"]);
        list.extend([s.song("bad"), s.song("ok-1"), s.song("ok-2")]);
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until_active("a");
        let shown = s.watch(|w| w.links.prep_failed.is_some());
        for _ in 0..100 {
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(shown.is_empty(), "{shown:?}");
        assert!(s.rig.state().error.is_none());
        assert_eq!(s.asked("bad"), 1, "asked once while another plays");
        assert_eq!(
            s.asked("ok-1") + s.asked("ok-2"),
            0,
            "nothing further ahead"
        );
        assert_eq!(ids(&s.rig.worker.queue.upcoming()), ["bad", "ok-1", "ok-2"]);
        // Its turn: asked again, its sentence alone, once; the next one plays.
        s.rig.run(Command::Next);
        let shown = s.watch(|w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "ok-1")
        });
        assert_eq!(shown, ["This song is not available."]);
        assert_eq!(s.rig.state().error_kind, ErrorKind::Source);
        assert_eq!(s.asked("bad"), 2);
        assert_eq!(ids(&s.rig.worker.queue.upcoming()), ["ok-2"]);
    }

    /// Songs whose links are refused at their turn: one plain line naming the source (no
    /// status code) for the run, and after three in a row the playback stops at the third
    /// with one plain line, the rest of the queue kept and not asked for.
    #[test]
    fn three_refused_songs_stop_with_one_plain_line() {
        let mut s = setup("links-refused-test", |_| plain("unused"));
        let list = vec![s.song("x1"), s.song("x2"), s.song("x3"), s.song("ok-4")];
        s.rig.run(Command::PlayAt(list, 0));
        let shown = s.watch(|w| !w.playing);
        assert_eq!(
            shown,
            [
                "Pretend Music did not let this song play.",
                "Pretend Music could not play 3 songs in a row, so Needle stopped. Try again in a few minutes."
            ]
        );
        assert!(shown.iter().all(|line| !line.contains("403")));
        let state = s.rig.state();
        assert_eq!(state.error_kind, ErrorKind::Source);
        assert_eq!(state.current.unwrap().track.id, "x3");
        assert_eq!(ids(state.queue.iter()), ["ok-4"]);
    }

    /// Songs that fail at their turn with the source's own words: one message for the run,
    /// and after three in a row the playback stops at the third with its own sentence alone.
    #[test]
    fn three_failures_in_a_row_stop_with_one_line() {
        let mut s = setup("links-three-test", |id| match id {
            "l1" => plain("One is gone."),
            "l2" => plain("Two is gone."),
            _ => plain("Three is gone."),
        });
        let list = vec![
            s.song("l1"),
            s.song("l2"),
            s.song("l3"),
            s.song("ok-4"),
            s.song("ok-5"),
        ];
        s.rig.run(Command::PlayAt(list, 0));
        let shown = s.watch(|w| !w.playing);
        assert_eq!(shown, ["One is gone.", "Three is gone."]);
        let state = s.rig.state();
        assert_eq!(state.error_kind, ErrorKind::Source);
        assert_eq!(
            state.current.unwrap().track.id,
            "l3",
            "stopped at that song"
        );
        assert_eq!(
            ids(state.queue.iter()),
            ["ok-4", "ok-5"],
            "the queue is kept"
        );
        assert_eq!(s.all_asked(), 3, "each asked once, nothing further");
        for _ in 0..50 {
            s.rig.worker.tick().unwrap();
        }
        assert_eq!(s.all_asked(), 3, "no endless run");
        // Play tries again from there.
        s.rig.run(Command::Toggle);
        s.watch(|w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "ok-4")
        });
        assert_eq!(s.asked("l3"), 2);
    }

    /// A source that says "try again in a while" stops the playback at once with its sentence,
    /// and is not asked again for that time, also when Play is pressed.
    #[test]
    fn a_source_that_asks_for_a_rest_stops_at_once() {
        let mut s = setup("links-rest-test", |_| SourceError {
            message: "Too many plays. Try again in ten minutes.".into(),
            retry_after: Some(600),
        });
        let list = vec![s.song("l1"), s.song("l2"), s.song("ok-3")];
        s.rig.run(Command::PlayAt(list, 0));
        let shown = s.watch(|w| !w.playing);
        assert_eq!(shown, ["Too many plays. Try again in ten minutes."]);
        assert_eq!(s.rig.state().current.unwrap().track.id, "l1");
        assert_eq!(s.all_asked(), 1);
        s.rig.run(Command::Toggle);
        s.watch(|w| !w.playing);
        assert_eq!(s.all_asked(), 1, "not asked again while it rests");
        assert_eq!(
            s.rig.state().error.as_deref(),
            Some("Too many plays. Try again in ten minutes.")
        );
    }

    /// A broken file still says "Cannot decode" (kind file); a source's sentence is alone.
    #[test]
    fn the_words_for_a_file_and_for_a_source() {
        let mut s = setup("links-words-test", |_| plain("Not in your country."));
        let mut list = s.rig.items(&["broken"]);
        list[0].track.path = "C:/nowhere/at/all.flac".into();
        let shown = {
            s.rig.run(Command::PlayAt(list, 0));
            s.rig.state().error
        };
        let broken = shown.unwrap();
        assert!(broken.starts_with("Cannot decode broken:"), "{broken}");
        assert_eq!(s.rig.state().error_kind, ErrorKind::File);
        let mut list = vec![s.song("l1")];
        list.extend(s.rig.items(&["a"]));
        s.rig.run(Command::PlayAt(list, 0));
        let shown = s.watch(|w| w.queue.active.as_ref().is_some_and(|i| i.track.id == "a"));
        assert_eq!(shown, ["Not in your country."]);
        assert_eq!(s.rig.state().error_kind, ErrorKind::Source);
    }

    /// A song whose stream gives up part way pauses with one plain line naming its source.
    #[test]
    fn a_song_cut_short_names_its_source() {
        let s = setup("links-cut-test", |_| plain("unused"));
        let line = Worker::cut_short_line(&s.song("x").track);
        assert_eq!(
            line,
            "Pretend Music stopped sending this song, so it paused here. Press Play to try again."
        );
    }

    /// The file type a link gives goes on the playing song and its queue item for the chip,
    /// and on its library row when that has none.
    #[test]
    fn the_links_file_type_reaches_the_chip() {
        let mut s = setup("links-format-test", |_| plain("No."));
        let song = s.song("ok-format");
        s.rig.worker.library.upsert(&song.track).unwrap();
        let mut list = vec![song];
        list.extend(s.rig.items(&["a"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until_active("ok-format");
        // Paused at once: the song is one second long (50 ms on the fast fake output).
        s.rig.run(Command::Toggle);
        let current = s.rig.state().current.unwrap();
        assert_eq!(current.track.id, "ok-format");
        assert_eq!(current.track.format, "WAV");
        let row = s.rig.worker.library.track("ok-format").unwrap().unwrap();
        assert_eq!(row.format, "WAV");
        assert_eq!(crate::sources::chip_format("m4a"), "AAC");
        assert_eq!(crate::sources::chip_format("webm"), "OPUS");
    }
}
