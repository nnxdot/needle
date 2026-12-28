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
    /// Stopped at a streamed song because the network is away (DESIGN part 18): it is tried
    /// again by itself (see `network_tick`).
    pub(super) network_wait: Option<NetworkWait>,
    /// Since when the network has been away, kept over the tries until a song starts.
    pub(super) network_since: Option<std::time::Instant>,
    /// Tests: whether the network is away (`network::seems_down` is shared by every test).
    #[cfg(test)]
    pub(super) network_down: Option<bool>,
}

/// A stop at a streamed song while the network is away.
pub(super) struct NetworkWait {
    // Releasing the output also advances this number when Next lands on a duplicate.
    output: u64,
    track: String,
    position: f64,
    sleep_ended: u64,
    source: String,
    account_changes: u64,
    since: std::time::Instant,
    tried_at: std::time::Instant,
    /// The network's change count then (`network::epoch`): another one tries again at once.
    epoch: u64,
}

/// What the player says while it waits for the network (DESIGN part 18, point 5).
pub const NO_NETWORK: &str = "No connection. Needle tries again when it is back.";
/// While the network is away: a stopped song is tried again this often...
const NETWORK_TRY_EVERY: std::time::Duration = std::time::Duration::from_secs(15);
/// ...for this long; after that only when the network comes back or changes, or on Play.
const NETWORK_TRY_FOR: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// Wait through quick skips before opening a stream for gapless playback.
pub(super) const PRELOAD_AFTER_START: Duration = Duration::from_millis(650);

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
    /// A helper-thread open carries its own exact seek, even after the small tolerance in
    /// settle_pending_seek has cleared the visible seek target.
    pub(super) fn open_failed(
        &mut self,
        item: QueueItem,
        error: anyhow::Error,
        popped: bool,
        seek: Option<f64>,
    ) {
        let offline = self.network_away()
            && crate::outside::kind_of(&item.track) == crate::outside::StreamKind::Link;
        if !offline && !crate::catalogue::is_catalogue_track(&item.track) {
            if !popped {
                self.queue.pending.pop_front();
            }
            if seek.is_some() {
                self.pending_seek = None;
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
        // restart() puts its seek on the still-opening stream. Capture it before suspend()
        // releases the output. A seek in the preceding song never belongs to this one.
        let position = if self.queue.active.is_none() && self.queue.staged.is_empty() {
            seek.or_else(|| self.pending_seek.map(|(target, _)| target))
                .unwrap_or(0.)
        } else {
            0.
        };
        self.loading = None;
        self.queue.touch();
        // The network is away (DESIGN part 18): stop at this song, paused, and try it again
        // when the network is back; the queue does not run through its songs meanwhile. A
        // source that said when to try again keeps its own rule.
        if offline && !resting {
            self.outside.failures = 0;
            if let Some(active) = self.queue.active.take() {
                self.finish_listen();
                self.queue.previous.push(active);
            }
            self.suspend_for_network(self.queue.tail(), position);
            return;
        }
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
            self.suspend(items, position);
            self.playing = false;
            self.set_error(line, ErrorKind::Source);
            return;
        }
        // The next song plays; the run of failures says its first sentence only.
        self.queue.pending.pop_front();
        self.pending_seek = None;
        if self.outside.failures == 1 {
            self.set_error(sentence, ErrorKind::Source);
        }
    }

    /// Whether the network seems away now (see `network::seems_down`).
    pub(super) fn network_away(&self) -> bool {
        // Tests share the global one: each player test says its own (away only when it says).
        #[cfg(test)]
        return self.links.network_down.unwrap_or(false);
        #[cfg(not(test))]
        crate::network::seems_down()
    }

    /// Capture play intent before suspend clears it. A paused reopen (including a held seek
    /// bar) must stay paused. Keep the listen for restart() to continue on the same song.
    pub(super) fn suspend_for_network(&mut self, items: Vec<QueueItem>, position: f64) {
        let resume = self.playing && !self.scrub_resume;
        self.suspend(items, position);
        if resume {
            self.wait_for_network();
        } else {
            self.cancel_network_wait();
        }
    }

    /// Stopped at a streamed song because the network is away: say so, and try again by itself.
    fn wait_for_network(&mut self) {
        let Some(item) = &self.queue.active else {
            return;
        };
        if crate::outside::kind_of(&item.track) != crate::outside::StreamKind::Link {
            return;
        }
        let Some((source, _)) = item.track.source() else {
            return;
        };
        let now = std::time::Instant::now();
        let since = *self.links.network_since.get_or_insert(now);
        self.links.network_wait = Some(NetworkWait {
            output: self.epoch,
            track: item.track.id.clone(),
            position: self.resume_position,
            sleep_ended: self.sleep_ended,
            source: source.to_owned(),
            account_changes: crate::web_sign_in::account(source).changes,
            since,
            tried_at: now,
            epoch: crate::network::epoch(),
        });
        crate::logfile::info("The network is away: the song waits for it");
        self.set_error(NO_NETWORK.into(), ErrorKind::Source);
    }

    /// A listener command wins even if it leaves the exact same song and second selected.
    /// Edits to the tail and unrelated commands (e.g. volume) need not cancel a retry.
    pub(super) fn check_network_command(&mut self, command: &Command) {
        if matches!(
            command,
            Command::Stop | Command::Play(_) | Command::PlayAt(..)
        ) {
            self.links.network_since = None;
        }
        if matches!(
            command,
            Command::Play(_)
                | Command::PlayAt(..)
                | Command::Jump(_)
                | Command::JumpTo(..)
                | Command::Toggle
                | Command::Next
                | Command::Previous
                | Command::Stop
                | Command::Seek(_)
                | Command::Scrub(true)
                | Command::SwitchVersion
                | Command::Shutdown
        ) {
            self.cancel_network_wait();
        }
    }

    /// While reconnecting, the interrupted item is still at the front of pending. A skip
    /// cannot use sink.skip_one() yet. Retire the old output (and its late open result)
    /// and put the item back in active so the ordinary queue navigation applies.
    pub(super) fn take_back_network_open(&mut self) -> bool {
        if self.links.network_since.is_none()
            || self.queue.active.is_some()
            || self.loading.is_none()
            || !self.queue.staged.is_empty()
        {
            return false;
        }
        let Some(opening) = &self.opening else {
            return false;
        };
        if self
            .queue
            .pending
            .front()
            .is_none_or(|i| i.track.id != opening.id)
        {
            return false;
        }
        self.resume_position = opening.seek.unwrap_or(0.);
        self.queue.active = self.queue.pending.pop_front();
        self.queue.touch();
        self.loading = None;
        self.links.network_since = None;
        self.release();
        true
    }

    fn cancel_network_wait(&mut self) {
        if self.links.network_wait.take().is_some() {
            self.links.network_since = None;
            let mut state = self.state.lock().unwrap();
            if state.error.as_deref() == Some(NO_NETWORK) {
                state.error = None;
                self.links.shown = None;
            }
        }
    }

    /// Waiting for the network: try the song again (as Play does) when the network came back or
    /// changed, else every [`NETWORK_TRY_EVERY`] for [`NETWORK_TRY_FOR`]. Anything that plays
    /// meanwhile (Play, another song chosen) ends the wait.
    pub(super) fn network_tick(&mut self) {
        let Some(wait) = &self.links.network_wait else {
            return;
        };
        if self.playing
            || self.scrub_resume
            || self.sink.is_some()
            || self.outside.run.is_some()
            || self.epoch != wait.output
            || self.sleep_ended != wait.sleep_ended
            || self
                .sleep
                .as_ref()
                .and_then(|s| s.deadline)
                .is_some_and(|at| at <= Instant::now())
            || self.resume_position != wait.position
            || self
                .queue
                .active
                .as_ref()
                .is_none_or(|i| i.track.id != wait.track)
        {
            self.cancel_network_wait();
            return;
        }
        let changed = crate::network::epoch() != wait.epoch;
        let due =
            wait.since.elapsed() < NETWORK_TRY_FOR && wait.tried_at.elapsed() >= NETWORK_TRY_EVERY;
        if !changed && !due {
            return;
        }
        // A different request may have received Retry-After since playback stopped.
        // Leave the change pending until the full rest has elapsed.
        if crate::web_sign_in::account(&wait.source).changes != wait.account_changes {
            self.cancel_network_wait();
            return;
        }
        if crate::sources::resting(&wait.source).is_some() {
            return;
        }
        self.links.network_wait = None;
        crate::logfile::info(if changed {
            "The network changed: the waiting song is tried again"
        } else {
            "The waiting song is tried again"
        });
        self.state.lock().unwrap().error = None;
        self.links.shown = None;
        if let Err(error) = self.handle(Command::Toggle) {
            crate::logfile::warn(format!("Trying the song again failed: {error:#}"));
        }
    }

    /// "Playing" with no item playing and none on its way, for more than 2 s: said once in the
    /// log, with what is known, so a report shows the cause (a moment between songs is no fault).
    pub(super) fn note_nothing_playing(&mut self) {
        // A video's start held for its picture is on its way (see `video_run`).
        let idle = self.playing
            && self.queue.active.is_none()
            && self.loading.is_none()
            && self.clock.hold.is_none()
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

    /// A requested start (empty output) never waits. Only defer network work, leaving local
    /// and cached songs available for immediate gapless playback.
    pub(super) fn waits_for_its_turn(&self, item: &QueueItem) -> bool {
        if self.sink.as_ref().is_none_or(|s| s.empty()) {
            return false;
        }
        if self.links.prep_failed.as_deref() == Some(item.track.id.as_str()) {
            return true;
        }
        if !item.track.is_streamed() || crate::sources::is_cached(&item.track) {
            return false;
        }
        if item
            .track
            .source()
            .is_some_and(|(source, _)| crate::sources::resting(source).is_some())
        {
            return true;
        }
        // A short track, or a seek near the end, may need the next sound immediately.
        let near_end = self.queue.active.as_ref().is_some_and(|active| {
            let length = active.track.duration;
            length > 0. && length - self.position() <= self.settings.crossfade as f64 + 3.
        });
        !self.settled_for(if near_end {
            Duration::ZERO
        } else {
            PRELOAD_AFTER_START
        })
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

    /// What the player's chip shows of a source song, kept on the song (the queue's copy and
    /// the one playing): the file type and the bitrate (kbps) its link gave, else what its
    /// stream on this device says of itself (a cached replay asks for no link; the link's
    /// facts are gone after a restart, and a catalogue song is often no library row). Its
    /// library row gets the link's facts when it has none, so a replay after a restart shows
    /// them too (a file's own guess stays off the row: the link is asked again one day).
    pub(super) fn note_chip(&self, item: &mut QueueItem) {
        let id = item.track.id.clone();
        let file = crate::sources::file_facts(&id).unwrap_or_default();
        let link_format = crate::sources::link_format(&id);
        let link_kbps = crate::sources::link_bitrate(&id);
        let mut row_format = None;
        if item.track.format.is_empty()
            && let Some(format) = link_format.clone().or(file.format)
        {
            item.track.format = crate::sources::chip_format(&format);
            row_format = link_format.is_some().then(|| item.track.format.clone());
        }
        let mut row_kbps = None;
        if item.track.bitrate <= 0
            && let Some(kbps) = link_kbps.or(file.kbps)
        {
            item.track.bitrate = i64::from(kbps);
            row_kbps = link_kbps;
        }
        if row_format.is_none() && row_kbps.is_none() {
            return;
        }
        if let Ok(Some(mut row)) = self.library.track(&id) {
            let mut changed = false;
            if let Some(format) = row_format.filter(|_| row.format.is_empty()) {
                row.format = format;
                changed = true;
            }
            if let Some(kbps) = row_kbps.filter(|_| row.bitrate <= 0) {
                row.bitrate = i64::from(kbps);
                changed = true;
            }
            if changed {
                let _ = self.library.upsert(&row);
            }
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
                    // A link for an id with "kbps" in it says its bitrate.
                    bitrate: id.contains("kbps").then_some(256),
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
                track: track.into(),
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

    /// A network change selected for this worker, independent of concurrent network tests.
    fn back(worker: &mut Worker) {
        worker.links.network_down = Some(false);
        if let Some(wait) = worker.links.network_wait.as_mut() {
            wait.epoch = crate::network::epoch().wrapping_sub(1);
        }
        worker.network_tick();
    }

    #[test]
    fn interrupted_open_keeps_the_seek_across_failed_retries_and_rest() {
        let mut s = setup("links-seek-retry", |_| plain("offline"));
        let fixture = s.rig.items(&["tone"])[0].track.clone();
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = attempts.clone();
        s.rig.worker.stream_opener = Some(Arc::new(move |_| {
            if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                bail!("Could not connect to the server")
            }
            crate::audio_file::decode_track(&fixture)
        }));
        let mut song = s.song("interrupted");
        song.track.duration = 60.;
        let items = vec![song, s.song("later")];
        let w = &mut s.rig.worker;
        w.playing = true;
        w.links.network_down = Some(true);
        w.queue.cycle = items.clone();
        w.song_started(items[0].clone());
        let listen = w.listen.as_ref().unwrap().id.clone();
        w.queue.pending.push_back(items[1].clone());
        w.state.lock().unwrap().position = 12.;
        w.pending_seek = Some((23.75, Instant::now()));
        w.stream_interrupted(items[0].clone());
        assert_eq!(
            w.resume_position, 23.75,
            "a pending seek wins over the last tick"
        );
        w.links.network_wait.as_mut().unwrap().tried_at -= NETWORK_TRY_EVERY;
        w.network_tick();
        assert_eq!(w.opening.as_ref().unwrap().seek, Some(23.75));
        s.watch(|w| w.links.network_wait.is_some());
        let w = &mut s.rig.worker;
        assert_eq!(w.resume_position, 23.75);
        assert_eq!(ids(&w.queue.upcoming()), ["later"]);
        crate::sources::rest_for_tests(s.source, 300);
        back(w);
        assert!(w.links.network_wait.is_some());
        assert!(w.opening.is_none());
        crate::sources::rest_for_tests(s.source, 0);
        w.network_tick();
        assert_eq!(w.opening.as_ref().unwrap().seek, Some(23.75));
        s.rig.until_active("interrupted");
        assert!(
            s.rig.state().position >= 23.7,
            "the seek reached the output"
        );
        assert_eq!(ids(&s.rig.worker.queue.cycle), ["interrupted", "later"]);
        assert_eq!(ids(&s.rig.worker.queue.upcoming()), ["later"]);
        assert_eq!(s.rig.worker.listen.as_ref().unwrap().id, listen);
        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn a_server_reopen_keeps_a_subsecond_target_and_respects_pause_while_connecting() {
        let mut s = setup("links-server-retry", |_| plain("unused"));
        let mut track = s.song("server");
        track.track.path = crate::sources::path_for("fake-plain-server", "server");
        let later = s.song("later");
        let w = &mut s.rig.worker;
        w.links.network_down = Some(true);
        w.stream_opener = Some(Arc::new(|_| bail!("Could not connect to the server")));
        w.restart(vec![track, later], 0.25, true).unwrap();
        w.settle_pending_seek();
        assert!(w.pending_seek.is_none());
        s.watch(|w| w.links.network_wait.is_some());
        let w = &mut s.rig.worker;
        assert_eq!(w.resume_position, 0.25);
        w.handle(Command::Repeat(Repeat::One)).unwrap();
        assert!(w.links.network_wait.is_some() && w.opening.is_none());
        assert_eq!(ids(&w.queue.upcoming()), ["later"]);
        w.handle(Command::Repeat(Repeat::Off)).unwrap();
        back(w);
        assert_eq!(w.opening.as_ref().unwrap().seek, Some(0.25));
        w.handle(Command::Toggle).unwrap();
        assert!(!w.playing);
        w.links.network_down = Some(true);
        s.watch(|w| w.sink.is_none());
        let w = &s.rig.worker;
        assert!(!w.playing && w.links.network_wait.is_none());
        assert_eq!(w.resume_position, 0.25);
        assert_eq!(ids(&w.queue.upcoming()), ["later"]);
    }

    #[test]
    fn next_during_a_reopen_discards_its_late_answer_and_keeps_history() {
        for paused in [false, true] {
            let mut s = setup("links-skip-retry", |_| plain("late error"));
            let first = s.song("skipped");
            let mut items = vec![first];
            items.extend(s.rig.items(&["second", "third"]));
            let w = &mut s.rig.worker;
            w.playing = true;
            w.queue.cycle = items.clone();
            w.suspend_for_network(items, 8.);
            back(w);
            // Let the asynchronous answer arrive, but apply the commands before the
            // worker takes it, just as the run loop does.
            let started = Instant::now();
            while w.opened_rx.is_empty() {
                assert!(started.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
            assert_eq!(w.opening.as_ref().unwrap().seek, Some(8.));
            w.handle(Command::Previous).unwrap();
            assert_eq!(w.opening.as_ref().unwrap().seek, Some(0.));
            if paused {
                w.handle(Command::Toggle).unwrap();
            }
            w.handle(Command::Next).unwrap();
            s.rig.until_active("second");
            s.rig.worker.tick().unwrap();
            let w = &s.rig.worker;
            assert!(w.opened_rx.is_empty());
            assert_eq!(w.playing, !paused);
            assert_eq!(ids(&w.queue.previous), ["skipped"]);
            assert_eq!(ids(&w.queue.upcoming()), ["third"]);
            assert!(s.rig.state().error.is_none());
        }
    }

    #[test]
    fn a_sleep_deadline_or_account_change_cancels_recovery() {
        let mut s = setup("links-sleep-retry", |_| plain("unused"));
        let items = vec![s.song("same")];
        let w = &mut s.rig.worker;
        w.playing = true;
        w.suspend_for_network(items.clone(), 0.4);
        crate::web_sign_in::changed(s.source);
        back(w);
        assert!(w.links.network_wait.is_none() && !w.playing);
        w.playing = true;
        w.suspend_for_network(items, 0.4);
        w.sleep_done();
        back(w);
        assert!(w.links.network_wait.is_none() && !w.playing);
        assert_eq!(s.all_asked(), 0);
    }

    #[test]
    fn a_network_change_cannot_undo_a_paused_command() {
        let mut s = setup("links-seek-user", |_| plain("offline"));
        let items = vec![s.song("same"), s.song("same"), s.song("last")];
        for command in [
            Command::Next,
            Command::Previous,
            Command::Seek(0.25),
            Command::Seek(8.),
            Command::Scrub(true),
            Command::Stop,
        ] {
            let w = &mut s.rig.worker;
            w.playing = true;
            w.suspend_for_network(items.clone(), 8.);
            w.handle(command).unwrap();
            back(w);
            assert!(!w.playing && w.sink.is_none() && w.links.network_wait.is_none());
            assert_ne!(w.state.lock().unwrap().error.as_deref(), Some(NO_NETWORK));
        }
        s.rig.worker.suspend_for_network(items, 0.4);
        assert!(s.rig.worker.links.network_wait.is_none(), "already paused");
        assert_eq!(s.all_asked(), 0);
    }

    #[test]
    fn rapid_changes_dont_open_the_following_stream() {
        let mut s = setup("links-skip", |_| plain("unused"));
        for id in ["one", "two", "three"] {
            let mut items = s.rig.items(&[id]);
            items.push(s.song("ok-ahead"));
            s.rig.run(Command::Play(items));
            s.rig.until_active(id);
            assert!(s.rig.worker.opening.is_none());
        }
        assert_eq!(s.asked("ok-ahead"), 0);
        s.rig.run(Command::Toggle);
        assert!(!s.rig.worker.playing);
        assert!(s.rig.worker.waits_for_its_turn(&s.song("ok-ahead")));
        s.rig.run(Command::Toggle);
        s.rig.run(Command::Next);
        s.rig.until_active("ok-ahead");
        assert_eq!(s.asked("ok-ahead"), 1, "requested playback goes first");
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

    /// A second play from the cache asks for no link, also after a restart (nothing is known
    /// of its link then): the chip still has the type and the kbps. A library row keeps the
    /// link's (256 kbps); a catalogue song that is no row gets them from its stream on this
    /// device (the WAV's type, and its size over its length: 128 kbps).
    #[test]
    fn a_cached_second_play_keeps_format_and_kbps() {
        let mut s = setup("links-kbps-test", |_| plain("No."));
        let folder = s._cache.path().to_path_buf();
        for (id, row, again) in [("ok-kbps-row", true, 256), ("ok-kbps-plain", false, 128)] {
            let song = s.song(id);
            if row {
                s.rig.worker.library.upsert(&song.track).unwrap();
            }
            let mut list = vec![song.clone()];
            list.extend(s.rig.items(&["a"]));
            s.rig.run(Command::PlayAt(list, 0));
            s.rig.until_active(id);
            s.rig.run(Command::Toggle);
            let state = s.rig.state();
            assert_eq!(state.current.as_ref().unwrap().track.id, id);
            assert_eq!(state.current.unwrap().track.format, "WAV");
            assert_eq!(state.bitrate, Some(256), "the link's");
            if row {
                let kept = s.rig.worker.library.track(id).unwrap().unwrap();
                assert_eq!((kept.format.as_str(), kept.bitrate), ("WAV", 256));
            }
            let whole = crate::sources::cache_path_in(&folder, &song.track).unwrap();
            s.rig.until("the whole stream", move |_| whole.is_file());
            s.rig.run(Command::Stop);
            // As after a restart: the link and its facts are forgotten.
            crate::sources::forget_stream_facts(id);
            let item = if row {
                QueueItem {
                    track: s.rig.worker.library.track(id).unwrap().unwrap().into(),
                    reason: "test".into(),
                }
            } else {
                s.song(id)
            };
            let mut list = vec![item];
            list.extend(s.rig.items(&["a"]));
            s.rig.run(Command::PlayAt(list, 0));
            s.rig.until_active(id);
            s.rig.run(Command::Toggle);
            let state = s.rig.state();
            assert_eq!(s.asked(id), 1, "no link asked for the cached play");
            assert_eq!(state.current.as_ref().unwrap().track.id, id);
            assert_eq!(state.current.unwrap().track.format, "WAV");
            assert_eq!(state.bitrate, Some(again), "{id}");
        }
    }

    /// The network is away (DESIGN part 18): a streamed song that cannot open stops there,
    /// paused, with the plain words, and the queue does not run through its songs; when the
    /// network is back (an app says it changed), it plays by itself.
    #[test]
    fn no_network_stops_at_the_song_and_goes_on_when_it_is_back() {
        let source = "links-network-test";
        crate::catalogue::describe_sources([crate::catalogue::ItemSource {
            id: source.into(),
            name: "Pretend Music".into(),
            mark: None,
            kind: crate::catalogue::SourceKind::Catalogue,
        }]);
        let (base, _) = serve(Serve::new(wav(), "audio/wav"));
        let back = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let is_back = back.clone();
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        let links = links_for(source, move |id, _| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if !is_back.load(std::sync::atomic::Ordering::SeqCst) {
                bail!("The connection could not be made");
            }
            Ok(Link {
                url: format!("{base}/{id}"),
                format: Some("wav".into()),
                ..Default::default()
            })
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
        rig.worker.links.network_down = Some(true);
        let mut s = Setup {
            rig,
            asked: Default::default(),
            source,
            _cache: cache,
        };
        let list = vec![s.song("n1"), s.song("n2"), s.song("n3")];
        s.rig.run(Command::PlayAt(list, 0));
        let shown = s.watch(|w| !w.playing && w.links.network_wait.is_some());
        assert_eq!(shown, [NO_NETWORK]);
        let state = s.rig.state();
        assert_eq!(
            state.current.unwrap().track.id,
            "n1",
            "stopped at that song"
        );
        assert_eq!(ids(state.queue.iter()), ["n2", "n3"], "the queue is kept");
        assert!(state.waiting_for_network);
        let tried = asked.load(std::sync::atomic::Ordering::SeqCst);
        for _ in 0..50 {
            s.rig.worker.tick().unwrap();
        }
        assert_eq!(
            asked.load(std::sync::atomic::Ordering::SeqCst),
            tried,
            "no run through the queue"
        );
        // Back: the app says the network changed.
        back.store(true, std::sync::atomic::Ordering::SeqCst);
        s.rig.worker.links.network_down = Some(false);
        crate::network::change_for_tests();
        s.watch(|w| w.playing && w.queue.active.as_ref().is_some_and(|i| i.track.id == "n1"));
        assert!(!s.rig.state().waiting_for_network);
    }

    /// A catalogue song plays from a source's real kind of stream (a fragmented MP4 as the
    /// service sends it: ftyp "dash", moov, sidx, then moof + mdat pairs; made up here), and
    /// its song names no file type. The player writes the link's type on it for the chip
    /// ("AAC"); its shape is still found: part of it while it downloads, all of it once whole
    /// (the stream's file name does not change with the type). A music video's sound too.
    #[test]
    fn a_playing_streams_shape_is_found_after_its_type_is_known() {
        let source = "links-shape-test";
        crate::catalogue::describe_sources([crate::catalogue::ItemSource {
            id: source.into(),
            name: "Pretend Music".into(),
            mark: None,
            kind: crate::catalogue::SourceKind::Catalogue,
        }]);
        let mut data = crate::sources::link_tests::fragmented();
        data[8..12].copy_from_slice(b"dash");
        let mut how = Serve::new(data, "audio/mp4");
        how.speed = Some(6 * 1024);
        let (base, _) = serve(how);
        let links = links_for(source, move |id, _| {
            Ok(Link {
                url: format!("{base}/{id}"),
                format: Some("m4a".into()),
                ..Default::default()
            })
        });
        let cache = tempfile::tempdir().unwrap();
        let folder = cache.path().to_path_buf();
        let opened = folder.clone();
        let mut rig = rig(
            FakeOpener::with(&["Speakers"], Some("Speakers")),
            Settings::default(),
        );
        let no_server = |_: &str, _: &str| -> Result<String> { bail!("not a server song") };
        rig.worker.stream_opener = Some(Arc::new(move |track| {
            crate::sources::open_with_links(track, &opened, &no_server, Some(&links))
        }));
        let mut track = catalogue_track(source, "shape", "");
        track.duration = 8.;
        rig.run(Command::PlayAt(
            vec![QueueItem {
                track: track.clone().into(),
                reason: "test".into(),
            }],
            0,
        ));
        rig.until("the link's type on the song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.format == "AAC")
        });
        let playing = rig.state().current.unwrap().track;
        let library = rig.worker.library.clone();
        let began = Instant::now();
        let part = loop {
            let shape =
                library.part_shape(&playing, crate::sources::partial_copy_in(&folder, &playing));
            if shape.known == Some(crate::waveform::ShapeKnown::Partly) {
                break shape;
            }
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the shape of the stream that downloads is found"
            );
            rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(part.until > 0. && part.waveform.loudness.iter().any(|&v| v > 0));
        let whole = crate::sources::cache_path_in(&folder, &playing).unwrap();
        rig.until("the whole stream", |_| whole.is_file());
        let shape = library.streamed_waveform(&playing, Some(whole)).unwrap();
        assert!(shape.loudness.iter().filter(|&&v| v > 0).count() > 200);
        // A music video's sound: its file's name does not change with its type either.
        let mut video = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
            source: crate::catalogue::ItemSource::plain(source),
            id: "v-shape".into(),
            title: "Video".into(),
            ..Default::default()
        });
        let before = crate::sources::cache_path_in(&folder, &video).unwrap();
        video.format = "AAC".into();
        assert_eq!(
            crate::sources::cache_path_in(&folder, &video).unwrap(),
            before
        );
    }
}
