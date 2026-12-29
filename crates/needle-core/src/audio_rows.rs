//! The playback worker's part for a song's pair wherever it plays from.
//!
//! A song of a catalogue source knows its music video (`Track.catalogue.video_id`) when its
//! source's list said so. A library row made from it keeps that (and its page and ids) in the
//! row's own data, and nothing that writes the row again strips it (`CatalogueIds::merge`:
//! "Add to library" again from a list without it, a source's sync, "Refresh everything").
//!
//! A row made before that, or from a list that did not carry the video: what the source's
//! lists gave lately is used, else the source is asked for the song (`song(id)`, on a helper
//! thread, first in the plugin's line). This is done for the playing song and the next one in
//! the queue (never more), so the next song's switch is there at its start:
//! - a request that fails is tried again after 5, 20 and 60 s, and again at the song's next
//!   start;
//! - while the source rests, nothing is asked; when the rest ends and the song still plays (or
//!   is still next), it is asked then;
//! - an answer is put on the playing item, its copies in the queue, and the row (marked
//!   `looked_up`, with when and by which plugin version). An answer of "no video" is kept
//!   [`NO_VIDEO_KEPT`], or until the plugin's version changes; then the song is asked again
//!   when it plays. One kept before these marks were kept is asked again once.
use super::*;
use crate::model::CatalogueIds;
use crate::video;

/// How long an answer of "no music video" is kept before the song is asked again: a source's
/// own answer can change (a video comes out, the plugin learns more), and asking a playing song
/// again every few days costs one request.
pub(crate) const NO_VIDEO_KEPT: i64 = 3 * 24 * 60 * 60;
/// The waits before a failed request is tried again (one start of the song).
const PAIR_WAITS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(20),
    Duration::from_secs(60),
];

/// One song's request for its pair in this run.
struct Asking {
    /// Requests made since the song's last start.
    tries: usize,
    /// Not asked before this.
    next_at: Instant,
    /// A request is under way.
    in_flight: bool,
}

/// What a request for a pair gave.
enum Outcome {
    Found(String, Box<CatalogueIds>),
    Failed(String),
}

#[derive(Default)]
pub(super) struct RowsRun {
    /// Songs asked of their source in this run, by library id.
    asking: HashMap<String, Asking>,
    /// What the source answered in this run, by library id: put on a copy of the song that
    /// does not have it yet (a song starts from the copy made when it was queued) with no new
    /// request.
    answers: HashMap<String, CatalogueIds>,
    /// What came back, for the tick to put in place.
    found: Arc<Mutex<Vec<Outcome>>>,
    /// Updated at the first sample, even for consecutive copies of the same item.
    started: Option<Instant>,
    /// Server song behind the one already staged. Recheck the queue before fetching it.
    pub(super) prefetch: Option<String>,
    /// Items whose pair kept beside the library was looked for in this run.
    filled: std::collections::HashSet<String>,
    /// Tests: every source's plugin version.
    #[cfg(test)]
    pub(super) version: Option<String>,
    /// Tests: the wait before each new try.
    #[cfg(test)]
    pub(super) wait: Option<Duration>,
}

/// What a source's song says of its own ids.
fn ids_of(song: &crate::catalogue::CatalogueSong) -> CatalogueIds {
    CatalogueIds {
        artist_id: song.artist_id.clone(),
        album_id: song.album_id.clone(),
        video_id: song.video_id.clone(),
        other_length: song.video_duration,
        web_url: crate::catalogue::web_url(&song.web_url),
        other_picture: song.video_cover.clone(),
        ..Default::default()
    }
}

/// A pair lookup waits this long after its item started (its own calls go first).
const PAIR_AFTER_START: Duration = Duration::from_secs(1);

/// Whether a kept answer of "no music video" is too old to trust: kept before the time was
/// kept, longer ago than [`NO_VIDEO_KEPT`], or by another version of the plugin.
pub(crate) fn no_video_is_old(ids: &CatalogueIds, version: Option<&str>, now: i64) -> bool {
    ids.looked_up_at <= 0
        || now - ids.looked_up_at > NO_VIDEO_KEPT
        || now < ids.looked_up_at
        || version.is_some_and(|v| !ids.looked_up_by.is_empty() && ids.looked_up_by != v)
}

impl Worker {
    /// The version of the plugin behind a source now (tests: their own).
    fn source_version(&self, source: &str) -> Option<String> {
        #[cfg(test)]
        if self.rows.version.is_some() {
            return self.rows.version.clone();
        }
        crate::catalogue::source_version(source)
    }

    /// The source and id to ask for a song's pair, when it needs one: a source's song with no
    /// video known, never asked, or with a "no video" answer that got old.
    fn pair_wanted(&self, track: &Track) -> Option<(String, String)> {
        if video::is_video(track) || !crate::catalogue::is_catalogue_track(track) {
            return None;
        }
        let ids = track.catalogue.clone().unwrap_or_default();
        if !ids.video_id.is_empty() {
            return None;
        }
        let (source, id) = track.source().map(|(s, i)| (s.to_string(), i))?;
        if ids.looked_up
            && !no_video_is_old(
                &ids,
                self.source_version(&source).as_deref(),
                chrono::Utc::now().timestamp(),
            )
        {
            return None;
        }
        Some((source, id))
    }

    /// A song started: its pair, and the next song's, are found (see the module's notes). A
    /// song whose tries were all used is tried again from its new start.
    pub(super) fn find_pair(&mut self, track: &Track) {
        self.rows.started = Some(Instant::now());
        self.rows.prefetch = None;
        if let Some(asking) = self.rows.asking.get_mut(&track.id)
            && !asking.in_flight
            && asking.tries > PAIR_WAITS.len()
        {
            asking.tries = 0;
            asking.next_at = Instant::now();
        }
        self.pairs_due();
    }

    /// The worker checks again on the next tick. No sleeping thread or delayed request
    /// retains an item the listener skipped.
    pub(super) fn settled_for(&self, delay: Duration) -> bool {
        self.playing
            && self.loading.is_none()
            && self.pending_seek.is_none()
            && self.switch.switching.is_none()
            && self.rows.started.is_some_and(|at| at.elapsed() >= delay)
            && !self.network_away()
            && self.queue.active.as_ref().is_some_and(|item| {
                !item.track.is_streamed() || !crate::sources::retrying(&item.track)
            })
    }

    fn prefetch_due(&mut self) {
        if self.rows.prefetch.is_none()
            || self.opening.is_some()
            || !self.settled_for(PAIR_AFTER_START)
        {
            return;
        }
        let candidate = self.rows.prefetch.take();
        if !self.queue.staged.is_empty()
            && let Some(item) = self.queue.pending.front()
            && candidate.as_ref() == Some(&item.track.id)
            && !crate::video_quality::low_data()
            && crate::network::background_lookups_allowed(self.settings.fewer_lookups_on_metered)
        {
            crate::sources::prefetch(&item.track);
        }
    }

    /// Ask for the pairs that are due: the playing song's and the next one's (already given to
    /// the output for a gapless start, or still waiting).
    pub(super) fn pairs_due(&mut self) {
        // The pair kept beside the library first (no request), once per item in a run.
        self.fill_pairs();
        let mut tracks = vec![];
        tracks.extend(self.queue.active.as_ref().map(|i| i.track.clone()));
        let next = self.queue.staged.front().or(self.queue.pending.front());
        tracks.extend(next.map(|i| i.track.clone()));
        for track in tracks {
            self.ask_pair(&track);
        }
    }

    fn ask_pair(&mut self, track: &Track) {
        let Some((source, id)) = self.pair_wanted(track) else {
            return;
        };
        let now = Instant::now();
        // Answered in this run (and still fresh): no request.
        if let Some(answer) = self.rows.answers.get(&track.id)
            && (!answer.video_id.is_empty()
                || !no_video_is_old(
                    answer,
                    self.source_version(&source).as_deref(),
                    chrono::Utc::now().timestamp(),
                ))
        {
            let answer = answer.clone();
            self.rows
                .found
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Outcome::Found(track.id.clone(), Box::new(answer)));
            return;
        }
        // What the source's lists gave lately: no request.
        if let Some(seen) = crate::catalogue::seen_song(&source, &id)
            && !seen.video_id.is_empty()
        {
            if !self.rows.asking.get(&track.id).is_some_and(|a| a.in_flight) {
                self.rows
                    .found
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(Outcome::Found(track.id.clone(), Box::new(ids_of(&seen))));
                self.rows.asking.insert(
                    track.id.clone(),
                    Asking {
                        tries: 0,
                        next_at: now,
                        in_flight: true,
                    },
                );
            }
            return;
        }
        // A request: never while an item opens or connects (its own stream call goes first),
        // and not before its sound has started (the tester: the listener waited 0.9 s behind a
        // pair lookup sent 1 ms before the stream's call).
        if self.opening.is_some() || !self.settled_for(PAIR_AFTER_START) {
            return;
        }
        let asking = self.rows.asking.entry(track.id.clone()).or_insert(Asking {
            tries: 0,
            next_at: now,
            in_flight: false,
        });
        if asking.in_flight || asking.tries > PAIR_WAITS.len() || now < asking.next_at {
            return;
        }
        // Resting: asked when the rest ends, if the song still plays or is next.
        if let Some(rest) = crate::sources::resting(&source) {
            asking.next_at = now + Duration::from_secs(rest.retry_after.unwrap_or(30).max(1));
            return;
        }
        #[cfg(test)]
        let finder = self
            .clock
            .song_finder
            .clone()
            .or_else(crate::catalogue::song_finder);
        #[cfg(not(test))]
        let finder = crate::catalogue::song_finder();
        let Some(finder) = finder else {
            return;
        };
        asking.in_flight = true;
        asking.tries += 1;
        let version = self.source_version(&source).unwrap_or_default();
        let (found, library_id) = (self.rows.found.clone(), track.id.clone());
        std::thread::spawn(move || {
            let started = Instant::now();
            let outcome = match crate::plugin_calls::as_why(crate::plugin_calls::Why::Pair, || {
                finder(&source, &id)
            }) {
                // The source could not look for the video now: a failed request (tried again),
                // not an answer of "no video".
                Some(song) if song.video_id.is_empty() && song.video_checked == Some(false) => {
                    crate::logfile::info(format!(
                        "Pair of {source}:{id}: the source could not look now ({} ms)",
                        started.elapsed().as_millis()
                    ));
                    Outcome::Failed(library_id)
                }
                Some(song) => {
                    let mut ids = ids_of(&song);
                    // Answered: a song with no video is not asked again for a while.
                    ids.looked_up = true;
                    ids.looked_up_at = chrono::Utc::now().timestamp();
                    ids.looked_up_by = version;
                    crate::logfile::info(format!(
                        "Pair of {source}:{id}: answered in {} ms, {}",
                        started.elapsed().as_millis(),
                        if ids.video_id.is_empty() {
                            "no music video"
                        } else {
                            "a music video"
                        }
                    ));
                    Outcome::Found(library_id, Box::new(ids))
                }
                None => {
                    crate::logfile::info(format!(
                        "Pair of {source}:{id}: no answer after {} ms",
                        started.elapsed().as_millis()
                    ));
                    Outcome::Failed(library_id)
                }
            };
            found
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(outcome);
        });
    }

    /// Put a pair found on the playing item, its copies in the queue, and its row; set a
    /// failed request's next try; and ask for pairs that are due.
    pub(super) fn take_pairs(&mut self) {
        let found: Vec<Outcome> =
            std::mem::take(&mut *self.rows.found.lock().unwrap_or_else(|e| e.into_inner()));
        let mut changed = false;
        for outcome in found {
            let (id, ids) = match outcome {
                Outcome::Found(id, ids) => (id, *ids),
                Outcome::Failed(id) => {
                    if let Some(asking) = self.rows.asking.get_mut(&id) {
                        asking.in_flight = false;
                        // After the last wait: not again before the song's next start.
                        #[allow(unused_mut)]
                        let mut wait = PAIR_WAITS
                            .get(asking.tries.saturating_sub(1))
                            .copied()
                            .unwrap_or(Duration::from_secs(86_400));
                        #[cfg(test)]
                        if let Some(short) = self.rows.wait
                            && asking.tries <= PAIR_WAITS.len()
                        {
                            wait = short;
                        }
                        asking.next_at = Instant::now() + wait;
                    }
                    continue;
                }
            };
            self.rows.asking.remove(&id);
            self.rows.answers.insert(id.clone(), ids.clone());
            let fill = |item: &mut QueueItem| {
                if item.track.id == id {
                    item.track.catalogue =
                        CatalogueIds::merged(item.track.catalogue.as_ref(), Some(&ids));
                }
            };
            self.queue.active.iter_mut().for_each(fill);
            self.loading.iter_mut().for_each(fill);
            self.queue.staged.iter_mut().for_each(fill);
            self.queue.pending.iter_mut().for_each(fill);
            self.queue.previous.iter_mut().for_each(fill);
            self.queue.cycle.iter_mut().for_each(fill);
            self.queue.repeat_tail.iter_mut().for_each(fill);
            self.keep_on_row(&id, &ids);
            // For good, readable from both sides (also for a song not in the library).
            let library = self.library.clone();
            if let Some(item) = self
                .queue
                .active
                .iter()
                .chain(self.queue.staged.iter())
                .chain(self.queue.pending.iter())
                .find(|i| i.track.id == id)
            {
                crate::pair_store::keep(&library, &item.track);
            }
            changed = true;
        }
        if changed {
            self.queue.touch();
            self.clock.dirty = true;
        }
        self.pairs_due();
        self.prefetch_due();
    }

    /// The playing and the next item: the pair kept beside the library, when they do not carry
    /// it (once per item in a run).
    fn fill_pairs(&mut self) {
        let library = self.library.clone();
        // The playing video's own picture: the large still once its source gave it.
        let mut changed = self
            .queue
            .active
            .as_mut()
            .is_some_and(super::video_run::take_still);
        let filled = &mut self.rows.filled;
        let mut fill = |item: &mut QueueItem| {
            // Only an item that lacks its pair is looked for (once per item in a run).
            if crate::pair_store::lacks(&item.track) && filled.insert(item.track.id.clone()) {
                changed |= crate::pair_store::fill(&library, &mut item.track);
            }
        };
        if let Some(item) = self.queue.active.as_mut() {
            fill(item);
        }
        if let Some(item) = self.queue.staged.front_mut() {
            fill(item);
        } else if let Some(item) = self.queue.pending.front_mut() {
            fill(item);
        }
        if changed {
            self.queue.touch();
            self.clock.dirty = true;
        }
    }

    /// Keep what is known of a song's source on its library row, when it has one.
    pub(super) fn keep_on_row(&self, id: &str, ids: &CatalogueIds) {
        if let Ok(Some(mut row)) = self.library.track(id) {
            let merged = CatalogueIds::merged(row.catalogue.as_ref(), Some(ids));
            if merged != row.catalogue {
                row.catalogue = merged;
                let _ = self.library.upsert(&row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::video_run::tests::{SOURCE, pair_items_as, source};
    use super::*;
    use crate::catalogue::{self, CatalogueSong, CatalogueVideo};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// `setup` with a real-time output: the fast fake one plays a 30 s song in 1.5 s, which a
    /// busy machine can let run out between two steps.
    fn setup() -> super::super::video_run::tests::Setup {
        let mut s = super::super::video_run::tests::setup();
        s.place = Some(super::super::tests::real_time_place());
        s.rig.worker.opener = Box::new(super::super::tests::ClockedOpener::default());
        s.rig.worker.stall_timeout = Duration::from_secs(3);
        s.rig.worker.seek_timeout = Duration::from_secs(3);
        s
    }

    fn song(n: &str, video: bool) -> CatalogueSong {
        CatalogueSong {
            source: source(),
            id: format!("s{n}"),
            title: format!("Song {n}"),
            artist: "Band".into(),
            artist_id: "r1".into(),
            album: "Album".into(),
            album_id: "a1".into(),
            duration: 30.,
            video_id: if video {
                format!("v{n}")
            } else {
                String::new()
            },
            video_duration: if video { 30. } else { 0. },
            web_url: format!("https://music.example.com/s{n}"),
            ..Default::default()
        }
    }

    fn row_of(s: &super::super::video_run::tests::Setup, id: &str) -> Track {
        s.rig.worker.library.track(id).unwrap().unwrap()
    }

    fn play(s: &mut super::super::video_run::tests::Setup, track: Track) {
        let id = track.id.clone();
        s.rig.run(Command::PlayAt(
            vec![QueueItem {
                track: track.into(),
                reason: "Songs".into(),
            }],
            0,
        ));
        s.rig.until_active(&id);
    }

    /// The listener's calls first (the tester: 0.9 s behind a pair lookup sent 1 ms before the
    /// stream's call): the pair lookup for an item goes after its stream was asked and its sound
    /// started; a song the source said has no video is not asked again, also after a start of
    /// the app (it is not in the library).
    #[test]
    fn the_pair_lookup_waits_for_the_item_and_is_kept() {
        let mut s = super::super::video_run::tests::setup();
        let asked_at = Arc::new(Mutex::new(Vec::<Instant>::new()));
        let at = asked_at.clone();
        s.rig.worker.clock.song_finder = Some(Arc::new(move |_: &str, id: &str| {
            at.lock().unwrap().push(Instant::now());
            Some(CatalogueSong {
                video_checked: Some(true),
                ..song(id.trim_start_matches('s'), false)
            })
        }));
        let lone = catalogue::song_track(&song("48", false));
        let pressed = Instant::now();
        play(&mut s, lone.clone());
        let started = Instant::now();
        s.rig
            .until("asked", |_| !asked_at.lock().unwrap().is_empty());
        let first = asked_at.lock().unwrap()[0];
        assert!(
            first >= started && first.duration_since(pressed) >= Duration::from_millis(900),
            "after the item's start: {:?}",
            first.duration_since(pressed)
        );
        // Answered "no video": kept for good. A start of the app, the same song again.
        tick_for(&mut s, Duration::from_millis(300));
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        let library = s.rig.worker.library.clone();
        let opener = s.rig.worker.stream_opener.clone();
        let finder = s.rig.worker.clock.song_finder.clone();
        let mut again = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(super::super::tests::FakeOpener::with(
                &["Speakers"],
                Some("Speakers"),
            )),
        );
        again.stream_opener = opener;
        again.clock.song_finder = finder;
        s.rig.worker = again;
        play(&mut s, catalogue::song_track(&song("48", false)));
        tick_for(&mut s, Duration::from_millis(2500));
        assert_eq!(asked_at.lock().unwrap().len(), 1, "not asked again");
    }

    /// A video started directly from a search row (its small picture): once its source's
    /// `video(id)` answer brings the large still, the playing item's own picture is it (what an
    /// app reads as the item's picture changes; no request of its own).
    #[test]
    fn the_playing_video_takes_the_large_still() {
        let mut s = super::super::video_run::tests::setup();
        let (_, mut video) = super::super::video_run::tests::pair_items_as("88", 30.);
        video.track.catalogue.as_mut().unwrap().picture = "https://i.example/v88/small.jpg".into();
        play(&mut s, (*video.track).clone());
        let (source, id) = video::video_of(&video.track).unwrap();
        let large = "https://i.example/v88/maxres.jpg";
        video::keep(
            &source,
            &id,
            &video::VideoLinks {
                id: id.clone(),
                picture: Some(video::PictureLink {
                    url: "https://media.example/v88.mp4".into(),
                    ..Default::default()
                }),
                still: Some(large.into()),
                ..Default::default()
            },
        );
        tick_for(&mut s, Duration::from_millis(100));
        let playing = s
            .rig
            .worker
            .queue
            .active
            .clone()
            .unwrap()
            .track
            .into_track();
        assert_eq!(playing.catalogue.unwrap().picture, large);
        assert_eq!(
            video::still_of(&s.rig.state().current.unwrap().track).as_deref(),
            Some(large)
        );
    }

    fn other(s: &super::super::video_run::tests::Setup) -> Option<String> {
        s.rig
            .state()
            .current
            .and_then(|c| video::other_version(&c.track))
            .map(|t| t.id)
    }

    /// End to end: a catalogue song with its video, added to the library, played from Songs:
    /// the row has the pair, the page and the ids as the catalogue item does; "get ready" asks
    /// once; the switch goes to the video.
    #[test]
    fn a_row_from_a_source_has_its_pair() {
        let mut s = setup();
        s.rig.worker.switch.links = Some(s.links.clone());
        let ids = catalogue::add_to_library(&s.rig.worker.library, &[song("40", true)]).unwrap();
        let row = row_of(&s, &ids[0]);
        let item = catalogue::song_track(&song("40", true));
        assert_eq!(row.id, item.id);
        assert_eq!(row.catalogue, item.catalogue, "the pair, page and ids");
        assert_eq!(
            crate::sources::is_stream_only(&row),
            crate::sources::is_stream_only(&item)
        );
        play(&mut s, row.clone());
        assert!(other(&s).is_some(), "the switch shows");
        s.rig.run(Command::ReadyOther);
        let pair = s.pair.clone();
        s.rig
            .until("ready", move |_| pair.given.load(Ordering::SeqCst) == 1);
        s.rig.run(Command::SwitchVersion);
        let video_id = video::other_version(&row).unwrap().id;
        s.rig.until_active(&video_id);
        assert_eq!(s.pair.given.load(Ordering::SeqCst), 1);
    }

    /// Added again from a list that does not carry the video (an album page): the pair stays;
    /// a new id the list gives is taken.
    #[test]
    fn adding_again_without_the_pair_keeps_it() {
        let s = setup();
        let library = &s.rig.worker.library;
        catalogue::add_to_library(library, &[song("41", true)]).unwrap();
        let mut again = song("41", false);
        again.album_id = "a2".into();
        again.web_url = String::new();
        let ids = catalogue::add_to_library(library, &[again]).unwrap();
        let ids_now = row_of(&s, &ids[0]).catalogue.unwrap();
        assert_eq!(ids_now.video_id, "v41");
        assert_eq!(ids_now.album_id, "a2", "a new id is taken");
        assert_eq!(ids_now.web_url, "https://music.example.com/s41");
    }

    /// A source's sync (and "Refresh everything") rewrites the rows: the pair, page and ids
    /// stay unless the list gives new ones.
    #[test]
    fn a_sync_keeps_the_pair() {
        let s = setup();
        let library = &s.rig.worker.library;
        let ids = catalogue::add_to_library(library, &[song("42", true)]).unwrap();
        let listed = |extra: serde_json::Value| {
            let mut value = serde_json::json!({ "id": "s42", "title": "Song 42 (new title)" });
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            crate::sources::Song::from_value(&value).unwrap()
        };
        for full in [false, true] {
            crate::sources::apply_with(library, SOURCE, &[listed(serde_json::json!({}))], full)
                .unwrap();
            let row = row_of(&s, &ids[0]);
            assert_eq!(row.title, "Song 42 (new title)");
            assert_eq!(row.catalogue.unwrap().video_id, "v42", "full: {full}");
        }
        let new =
            listed(serde_json::json!({ "video_id": "v99", "web_url": "http://x.example.com" }));
        crate::sources::apply_with(library, SOURCE, &[new], false).unwrap();
        let ids_now = row_of(&s, &ids[0]).catalogue.unwrap();
        assert_eq!(ids_now.video_id, "v99", "the source's new video");
        assert_eq!(
            ids_now.web_url, "https://music.example.com/s42",
            "a bad link is no change"
        );
    }

    /// Played (its stream cached) and played again, the catalogue item is still itself: no
    /// row is made, and it keeps its pair.
    #[test]
    fn a_cached_song_keeps_its_pair() {
        // The fast fake output: the song plays to its end in about 1.5 s.
        let mut s = super::super::video_run::tests::setup();
        let (song_item, _) = pair_items_as("43", 30.);
        s.rig.run(Command::PlayAt(vec![song_item.clone()], 0));
        s.rig.until_active(&song_item.track.id);
        s.rig.until("played to its end", |w| !w.playing);
        assert!(
            s.rig
                .worker
                .library
                .track(&song_item.track.id)
                .unwrap()
                .is_none()
        );
        play(&mut s, (*song_item.track).clone());
        assert!(other(&s).is_some());
    }

    /// A queue saved and restored (a restart): a catalogue item that is not a row comes back
    /// whole with its pair; a row comes back as the row, with the pair the item knew.
    #[test]
    fn a_restored_queue_keeps_its_pairs() {
        let s = setup();
        let library = &s.rig.worker.library;
        let (lone, _) = pair_items_as("44", 30.);
        // A row made before this fix: no pair stored.
        let mut old_row = catalogue::song_track(&song("45", false));
        old_row.catalogue = None;
        library.upsert(&old_row).unwrap();
        let queued = QueueItem {
            track: catalogue::song_track(&song("45", true)).into(),
            reason: "Album".into(),
        };
        let queue = Queue {
            active: Some(lone.clone()),
            pending: vec![queued].into(),
            ..Default::default()
        };
        let saved = serde_json::to_string(&queue.session(12.)).unwrap();
        let back: Session = serde_json::from_str(&saved).unwrap();
        let restored = back.resolve(library);
        assert_eq!(restored.items.len(), 2, "the catalogue item is not dropped");
        assert_eq!(restored.items[0].track.id, lone.track.id);
        assert!(video::other_version(&restored.items[0].track).is_some());
        assert_eq!(restored.items[1].track.id, old_row.id);
        assert_eq!(
            restored.items[1].track.catalogue.as_ref().unwrap().video_id,
            "v45",
            "the row, with the pair the queue knew"
        );
        // An old session (no catalogue items saved) still reads.
        let old: Session =
            serde_json::from_str(r#"{"current":null,"queue":[],"position":0,"repeat":"Off"}"#)
                .unwrap();
        assert!(old.catalogue.is_empty());
    }

    /// A row with no pair stored asks its source once when it plays; the pair then shows, and
    /// stays on the row. Played again: no second request. A source with no video for it is not
    /// asked again (even after a restart). A source that said "try again later" is not asked.
    #[test]
    fn an_old_row_asks_its_source_once() {
        let mut s = setup();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        s.rig.worker.clock.song_finder = Some(Arc::new(move |_: &str, id: &str| {
            count.fetch_add(1, Ordering::SeqCst);
            Some(song(id.trim_start_matches('s'), id == "s46"))
        }));
        let mut old = catalogue::song_track(&song("46", false));
        old.catalogue = None;
        s.rig.worker.library.upsert(&old).unwrap();
        play(&mut s, old.clone());
        s.rig.until("the pair", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| video::other_version(&i.track).is_some())
        });
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let row = row_of(&s, &old.id);
        let ids = row.catalogue.unwrap();
        assert_eq!(
            (ids.video_id.as_str(), ids.looked_up),
            ("v46", true),
            "kept on the row"
        );
        assert_eq!(ids.web_url, "https://music.example.com/s46");
        play(&mut s, old.clone());
        s.rig.worker.tick().unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1, "no second request");
        // A song its source has no video for: asked once, then never again.
        let mut plain = catalogue::song_track(&song("47", false));
        plain.catalogue = None;
        s.rig.worker.library.upsert(&plain).unwrap();
        play(&mut s, plain.clone());
        s.rig.until("answered", |w| {
            w.library
                .track(&plain.id)
                .ok()
                .flatten()
                .and_then(|t| t.catalogue)
                .is_some_and(|c| c.looked_up)
        });
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        s.rig.worker.rows = Default::default();
        let answered = row_of(&s, &plain.id);
        play(&mut s, answered);
        s.rig.worker.tick().unwrap();
        assert_eq!(
            asked.load(Ordering::SeqCst),
            2,
            "not asked again after a restart"
        );
    }

    /// A finder that counts its requests and answers from `answer` (by song id and the
    /// request's number; `None`: it could not answer now).
    fn counting(
        s: &mut super::super::video_run::tests::Setup,
        answer: impl Fn(&str, usize) -> Option<CatalogueSong> + Send + Sync + 'static,
    ) -> Arc<AtomicUsize> {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        s.rig.worker.clock.song_finder = Some(Arc::new(move |_: &str, id: &str| {
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            answer(id, n)
        }));
        s.rig.worker.rows.wait = Some(Duration::from_millis(100));
        asked
    }

    fn unpaired(n: &str) -> Track {
        let mut track = catalogue::song_track(&song(n, false));
        track.catalogue = None;
        track
    }

    fn has_pair(w: &Worker) -> bool {
        w.queue
            .active
            .as_ref()
            .is_some_and(|i| video::other_version(&i.track).is_some())
    }

    fn tick_for(s: &mut super::super::video_run::tests::Setup, time: Duration) {
        let until = Instant::now() + time;
        while Instant::now() < until {
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A request that fails is tried again after a wait (not dropped): the switch comes with
    /// the answer. One that keeps failing stops after 4 tries, and is tried again at the
    /// song's next start.
    #[test]
    fn a_failed_request_is_tried_again() {
        let mut s = setup();
        let asked = counting(&mut s, |id, n| {
            (id == "s60" && n >= 3).then(|| song("60", true))
        });
        play(&mut s, unpaired("60"));
        s.rig.until("the pair after two failures", has_pair);
        assert_eq!(asked.load(Ordering::SeqCst), 3);

        let mut s = setup();
        let asked = counting(&mut s, |_, _| None);
        let never = unpaired("61");
        play(&mut s, never.clone());
        s.rig
            .until("four tries", |_| asked.load(Ordering::SeqCst) == 4);
        tick_for(&mut s, Duration::from_millis(600));
        assert_eq!(asked.load(Ordering::SeqCst), 4, "not more in one start");
        play(&mut s, never);
        s.rig.until("tried again at the next start", |_| {
            asked.load(Ordering::SeqCst) == 5
        });
    }

    /// What the source says of its looking (`video_checked`): "looked, no video" is kept;
    /// (Song numbers of its own: other tests put theirs in the list of songs seen lately.)
    /// "could not look" is a failed request, tried again until it looks; not said is as before
    /// (kept).
    #[test]
    fn a_source_that_could_not_look_is_asked_again() {
        let answer = |checked: Option<bool>| {
            move |id: &str, n: usize| {
                let mut found = song(id.trim_start_matches('s'), false);
                found.video_checked = checked;
                // Could not look, two times; then it looks and finds the video.
                if checked == Some(false) && n >= 3 {
                    found = song(id.trim_start_matches('s'), true);
                    found.video_checked = Some(true);
                }
                Some(found)
            }
        };
        let kept = |s: &super::super::video_run::tests::Setup, id: &str| {
            s.rig
                .worker
                .library
                .track(id)
                .ok()
                .flatten()
                .and_then(|t| t.catalogue)
                .is_some_and(|c| c.looked_up)
        };
        // Looked, no video: kept, not asked again.
        let mut s = setup();
        let asked = counting(&mut s, answer(Some(true)));
        let looked = unpaired("170");
        s.rig.worker.library.upsert(&looked).unwrap();
        play(&mut s, looked.clone());
        let id = looked.id.clone();
        let until = Instant::now() + Duration::from_secs(5);
        while !kept(&s, &id) {
            assert!(Instant::now() < until, "kept as no video");
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        tick_for(&mut s, Duration::from_millis(400));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Could not look: asked again (not kept), until it looks and finds the video.
        drop(s);
        let mut s = setup();
        let asked = counting(&mut s, answer(Some(false)));
        let unsure = unpaired("171");
        s.rig.worker.library.upsert(&unsure).unwrap();
        play(&mut s, unsure.clone());
        s.rig.until("the pair after it could look", has_pair);
        assert_eq!(asked.load(Ordering::SeqCst), 3);
        assert_eq!(row_of(&s, &unsure.id).catalogue.unwrap().video_id, "v171");
        // Not said (an older plugin, another source): as before, kept.
        drop(s);
        let mut s = setup();
        let asked = counting(&mut s, answer(None));
        let older = unpaired("172");
        s.rig.worker.library.upsert(&older).unwrap();
        play(&mut s, older.clone());
        let id = older.id.clone();
        let until = Instant::now() + Duration::from_secs(5);
        while !kept(&s, &id) {
            assert!(Instant::now() < until, "kept as before");
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        tick_for(&mut s, Duration::from_millis(400));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    /// "No video" is an answer: not asked again while fresh (ticks, plays, a restart); asked
    /// again when the plugin's version changed, when it is older than `NO_VIDEO_KEPT`, and once
    /// for one kept before its time was kept.
    #[test]
    fn a_no_video_answer_is_kept_and_gets_old() {
        let mut s = setup();
        let asked = counting(&mut s, |id, _| {
            Some(song(id.trim_start_matches('s'), false))
        });
        s.rig.worker.rows.version = Some("0.6.3".into());
        let plain = unpaired("62");
        s.rig.worker.library.upsert(&plain).unwrap();
        play(&mut s, plain.clone());
        let kept_by = |w: &Worker, version: &str| {
            w.library
                .track(&plain.id)
                .ok()
                .flatten()
                .and_then(|t| t.catalogue)
                .is_some_and(|c| c.looked_up && c.looked_up_by == version)
        };
        s.rig.until("answered", |w| kept_by(w, "0.6.3"));
        assert!(row_of(&s, &plain.id).catalogue.unwrap().looked_up_at > 0);
        tick_for(&mut s, Duration::from_millis(300));
        // A restart.
        s.rig.worker.rows = Default::default();
        s.rig.worker.rows.version = Some("0.6.3".into());
        let row = row_of(&s, &plain.id);
        play(&mut s, row);
        tick_for(&mut s, Duration::from_millis(300));
        assert_eq!(asked.load(Ordering::SeqCst), 1, "fresh: not asked again");
        // Another version of the plugin.
        s.rig.worker.rows.version = Some("0.6.4".into());
        let row = row_of(&s, &plain.id);
        play(&mut s, row);
        s.rig
            .until("asked of the new version", |w| kept_by(w, "0.6.4"));
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        // Old (days later: another run).
        s.rig.worker.rows = Default::default();
        s.rig.worker.rows.version = Some("0.6.4".into());
        s.rig.worker.rows.wait = Some(Duration::from_millis(100));
        let mut row = row_of(&s, &plain.id);
        row.catalogue.as_mut().unwrap().looked_up_at -= NO_VIDEO_KEPT + 60;
        s.rig.worker.library.upsert(&row).unwrap();
        play(&mut s, row);
        s.rig
            .until("asked when old", |_| asked.load(Ordering::SeqCst) == 3);
        // Kept before the time was kept.
        let mut old = unpaired("63");
        old.catalogue = Some(CatalogueIds {
            looked_up: true,
            ..Default::default()
        });
        play(&mut s, old);
        s.rig
            .until("asked once", |_| asked.load(Ordering::SeqCst) == 4);
        assert!(!no_video_is_old(
            &CatalogueIds {
                looked_up: true,
                looked_up_at: 1_000_000,
                looked_up_by: "1".into(),
                ..Default::default()
            },
            Some("1"),
            1_000_000 + NO_VIDEO_KEPT - 1
        ));
    }

    /// While the source rests nothing is asked; when the rest ends and the song still plays, it
    /// is asked then.
    #[test]
    fn a_rest_that_ends_asks_while_the_song_plays() {
        let mut s = setup();
        let asked = counting(&mut s, |id, _| Some(song(id.trim_start_matches('s'), true)));
        // Use a separate source and already-local audio. A rest before an uncached open
        // prevents playback itself, and a rest on SOURCE would affect other tests.
        let mut tag = source();
        tag.id = "pair-rest-test".into();
        crate::catalogue::describe_sources([tag.clone()]);
        let mut song = song("64", false);
        song.source = tag.clone();
        let fixture = s.rig.items(&["local"])[0].track.clone();
        s.rig.worker.stream_opener =
            Some(Arc::new(move |_| crate::audio_file::decode_track(&fixture)));
        play(&mut s, catalogue::song_track(&song));
        assert!(s.rig.worker.playing);
        crate::sources::rest_for_tests(&tag.id, 2);
        tick_for(&mut s, PAIR_AFTER_START + Duration::from_millis(200));
        assert_eq!(asked.load(Ordering::SeqCst), 0, "resting: not asked");
        s.rig.until("asked after the rest", has_pair);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_server_prefetch_is_discarded_after_a_skip_or_queue_edit() {
        let mut s = setup();
        let mut items = s.rig.items(&["now", "staged", "server", "replacement"]);
        items[2].track.path = crate::sources::path_for("pretend-server-ahead", "server");
        s.rig.run(Command::Play(items.clone()));
        s.rig.until_active("now");
        assert_eq!(s.rig.worker.rows.prefetch.as_deref(), Some("server"));
        s.rig.run(Command::Move(1, 2));
        let w = &mut s.rig.worker;
        w.rows.started = Some(Instant::now() - PAIR_AFTER_START);
        w.prefetch_due();
        assert!(w.rows.prefetch.is_none());
        assert_eq!(w.queue.pending.front().unwrap().track.id, "replacement");

        s.rig.run(Command::Play(items));
        s.rig.until_active("now");
        assert_eq!(s.rig.worker.rows.prefetch.as_deref(), Some("server"));
        s.rig.run(Command::Next);
        s.rig.until_active("staged");
        assert!(s.rig.worker.rows.prefetch.is_none());
        assert!(s.rig.worker.opening.is_none());
    }

    /// The next song's pair is asked ahead (one request), so its switch is there at its start;
    /// never more than the next song.
    #[test]
    fn the_next_songs_pair_is_asked_ahead() {
        let mut s = setup();
        let asked = counting(&mut s, |id, _| Some(song(id.trim_start_matches('s'), true)));
        let items: Vec<QueueItem> = ["65", "66", "67"]
            .into_iter()
            .map(|n| QueueItem {
                track: unpaired(n).into(),
                reason: "Songs".into(),
            })
            .collect();
        let (first, next) = (items[0].track.id.clone(), items[1].track.id.clone());
        s.rig.run(Command::PlayAt(items, 0));
        s.rig.until_active(&first);
        s.rig.until("the next song's pair", |w| {
            w.queue
                .pending
                .iter()
                .chain(w.queue.staged.iter())
                .any(|i| i.track.id == next && video::other_version(&i.track).is_some())
        });
        tick_for(&mut s, Duration::from_millis(200));
        assert_eq!(
            asked.load(Ordering::SeqCst),
            2,
            "this song and the next only"
        );
        s.rig.run(Command::Next);
        s.rig.until_active(&next);
        assert!(has_pair(&s.rig.worker), "there at its start");
    }

    /// What the source's lists gave lately gives an old row its pair with no request.
    #[test]
    fn a_seen_list_gives_the_pair_without_asking() {
        let mut s = setup();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        s.rig.worker.clock.song_finder = Some(Arc::new(move |_: &str, _: &str| {
            count.fetch_add(1, Ordering::SeqCst);
            None
        }));
        let mut old = catalogue::song_track(&song("49", false));
        old.catalogue = None;
        s.rig.worker.library.upsert(&old).unwrap();
        catalogue::remember(&[song("49", true)], &[]);
        play(&mut s, old.clone());
        s.rig.until("the pair", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| video::other_version(&i.track).is_some())
        });
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        assert_eq!(row_of(&s, &old.id).catalogue.unwrap().video_id, "v49");
    }

    /// From a video, the switch goes to the song's library row when there is one (its rating
    /// and plays), and the row learns its video.
    #[test]
    fn from_a_video_the_switch_goes_to_the_library_row() {
        let mut s = setup();
        let mut row = catalogue::song_track(&song("50", false));
        row.catalogue = None;
        row.rating = 4;
        s.rig.worker.library.upsert(&row).unwrap();
        let video = catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v50".into(),
            title: "Song 50 (Video)".into(),
            artist: "Band".into(),
            duration: 30.,
            song_id: "s50".into(),
            song_duration: 30.,
            ..Default::default()
        });
        play(&mut s, video.clone());
        s.rig.run(Command::SwitchVersion);
        s.rig.until_active(&row.id);
        let active = s.rig.worker.queue.active.clone().unwrap().track;
        assert_eq!(active.rating, 4, "the listener's own row");
        assert_eq!(active.title, "Song 50");
        assert_eq!(row_of(&s, &row.id).catalogue.unwrap().video_id, "v50");
    }

    /// A video that has a song shares the song's names (its artist, artist id and album where
    /// its own are missing), the heart, the radio seed, and the names that go out; its play is
    /// its own listen.
    #[test]
    fn a_video_shares_its_songs_names_heart_radio_and_what_goes_out() {
        let mut s = setup();
        let (mut song_item, video_item) = pair_items_as("70", 30.);
        song_item.track.album = "REVIVE+".into();
        song_item.track.catalogue.as_mut().unwrap().artist_id = "r70".into();
        // The video as an artist's own list gives it: no artist of its own.
        catalogue::remember(
            &[],
            &[CatalogueVideo {
                source: source(),
                id: "v70".into(),
                title: "Girls (Official MV)".into(),
                duration: 30.,
                song_id: "s70".into(),
                song_duration: 30.,
                ..Default::default()
            }],
        );
        s.rig.run(Command::PlayAt(vec![song_item.clone()], 0));
        s.rig.until_active(&song_item.track.id);
        s.rig.run(Command::SwitchVersion);
        s.rig.until_active(&video_item.track.id);
        let playing = s.rig.worker.queue.active.clone().unwrap().track;
        assert_eq!(playing.title, "Girls (Official MV)", "its own title");
        assert_eq!(playing.artist, "Band", "never Unknown artist");
        assert_eq!(playing.album, "REVIVE+", "the From <album> line");
        let ids = playing.catalogue.clone().unwrap();
        assert_eq!(ids.artist_id, "r70");
        assert_eq!(ids.song_title, "Girls");
        // What goes out: the song's names; the listen is the video's own.
        let (title, artist, album) = video::told_names(&playing);
        assert_eq!(
            (title.as_str(), artist.as_str(), album.as_str()),
            ("Girls", "Band", "REVIVE+")
        );
        let now = crate::integrations::NowPlaying::of(&playing);
        assert_eq!(now.title, "Girls");
        let listen = s.rig.worker.listen.clone().unwrap();
        assert_eq!(listen.track_id, song_item.track.id, "a play of the song");
        assert_eq!(listen.title, "Girls", "sent as the song");
        // The radio starts from the song.
        assert_eq!(
            video::radio_seed(&playing),
            Some(catalogue::Seed::Song("s70".into()))
        );
        // The heart: the song's, also while the song is not in the library (it does what a heart
        // on that song does); the song's row once it is.
        assert_eq!(
            video::heart_id(&s.rig.worker.library, &playing),
            Some(song_item.track.id.clone())
        );
        s.rig.worker.library.upsert(&song_item.track).unwrap();
        assert_eq!(
            video::heart_id(&s.rig.worker.library, &playing),
            Some(song_item.track.id.clone())
        );
        // A video played straight from the artist's list, its song seen: the song's names too.
        catalogue::remember(&[song("71", true)], &[]);
        let from_list = catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v71".into(),
            title: "Song 71 MV".into(),
            song_id: "s71".into(),
            ..Default::default()
        });
        assert_eq!(from_list.artist, "Band");
        assert_eq!(from_list.album, "Album");
    }

    /// The plays recorded for an item: (heard seconds, qualified).
    fn plays_of(s: &super::super::video_run::tests::Setup, id: &str) -> Vec<(f64, bool)> {
        let db = s.rig.worker.library.connection().unwrap();
        let mut statement = db
            .prepare("SELECT data FROM listens WHERE track_id=?1")
            .unwrap();
        statement
            .query_map([id], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|d| {
                let l: Listen = serde_json::from_str(&d.unwrap()).unwrap();
                (l.listened_seconds, l.qualified)
            })
            .collect()
    }

    /// A source song from a link stream: what counts as heard is how far its place moved
    /// while it played. A jump forward is no listening (no false scrobble); a whole play is one
    /// play that counts.
    #[test]
    fn a_link_songs_play_counts_what_was_heard() {
        // The fast fake output: 30 s songs play in about 1.5 s.
        let mut s = super::super::video_run::tests::setup();
        let (song, _) = pair_items_as("110", 30.);
        let mut list = vec![song.clone()];
        list.extend(s.rig.items(&["next"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until_active(&song.track.id);
        s.rig.until("3 s in", |w| w.position() > 3.);
        s.rig.run(Command::Seek(25.));
        s.rig.until("the next song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "next")
        });
        let plays = plays_of(&s, &song.track.id);
        assert_eq!(plays.len(), 1);
        assert!(plays[0].0 < 12., "the jump is not heard: {}", plays[0].0);
        assert!(!plays[0].1, "not half of it: no scrobble");
        // Played whole: it counts.
        let (whole, _) = pair_items_as("111", 30.);
        let mut list = vec![whole.clone()];
        list.extend(s.rig.items(&["next2"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until("the next song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "next2")
        });
        let plays = plays_of(&s, &whole.track.id);
        assert_eq!(plays.len(), 1, "one play");
        // More than half heard (the fast fake output can end between two ticks of a busy
        // machine: its last seconds are not counted), so it counts.
        assert!(plays[0].0 > 15. && plays[0].1, "{plays:?}");
    }

    /// A play open at the quit goes on after the restart when the same song resumes: one
    /// play, not two.
    #[test]
    fn a_play_goes_on_after_a_restart() {
        let mut s =
            super::super::video_run::tests::setup_with(crate::sources::link_tests::Serve::new(
                super::super::video_run::tests::wav(120),
                "audio/wav",
            ));
        let (mut song, _) = pair_items_as("112", 120.);
        song.track.duration = 120.;
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until_active(&song.track.id);
        s.rig.until("20 s in", |w| w.position() > 20.);
        let play = s.rig.worker.listen.clone().unwrap();
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        assert!(
            plays_of(&s, &song.track.id).is_empty(),
            "kept, not recorded yet"
        );
        // Start again on the same library: the play waits with its song.
        let library = s.rig.worker.library.clone();
        let opener = s.rig.worker.stream_opener.clone();
        let mut again = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(super::super::tests::FakeOpener::with(
                &["Speakers"],
                Some("Speakers"),
            )),
        );
        again.stream_opener = opener;
        s.rig.worker = again;
        let kept = s.rig.worker.listen.clone().unwrap();
        assert_eq!(kept.id, play.id, "the same play");
        s.rig.run(Command::Toggle);
        s.rig.until_active(&song.track.id);
        let id = song.track.id.clone();
        s.rig.until("the play is recorded at the end", move |w| {
            w.library
                .connection()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM listens WHERE track_id=?1",
                    [&id],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
                > 0
        });
        let plays = plays_of(&s, &song.track.id);
        assert_eq!(plays.len(), 1, "one play for the whole song: {plays:?}");
        assert!(plays[0].1);
    }

    /// A source's song and a music video of it, not in the library: their cover links come back
    /// with the queue after a restart (no list needed), and the play keeps its cover for history.
    #[test]
    fn covers_come_back_after_a_restart() {
        let mut s = super::super::video_run::tests::setup();
        let (mut song, mut video) = pair_items_as("130", 30.);
        song.track.catalogue.as_mut().unwrap().picture = "https://covers.example/s130.jpg".into();
        crate::video::fill_from_song(&mut video.track, &song.track);
        let cover = Some("https://covers.example/s130.jpg".to_string());
        s.rig
            .run(Command::PlayAt(vec![song.clone(), video.clone()], 0));
        s.rig.until_active(&song.track.id);
        assert_eq!(
            s.rig.worker.listen.as_ref().map(|l| l.cover.clone()),
            cover.clone(),
            "the play keeps its cover"
        );
        s.rig.run(Command::Toggle);
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        let library = s.rig.worker.library.clone();
        let again = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(super::super::tests::FakeOpener::with(
                &["Speakers"],
                Some("Speakers"),
            )),
        );
        let active = again.queue.active.clone().expect("the queue comes back");
        assert_eq!(active.track.id, song.track.id);
        assert_eq!(crate::video::small_cover_link(&active.track), cover);
        let next = again.queue.upcoming();
        let restored = next
            .iter()
            .find(|i| i.track.id == video.track.id)
            .expect("the video comes back");
        assert_eq!(
            crate::video::small_cover_link(&restored.track),
            cover,
            "the video wears its song's cover"
        );
    }

    /// A kept stream of a video that cannot be read (a bad file in the cache, as a long-used
    /// test copy may hold) no longer fails every play, a restart too: it goes, and the video is
    /// fetched again and plays.
    #[test]
    fn a_kept_stream_that_cannot_be_read_is_fetched_again() {
        let mut s = super::super::video_run::tests::setup();
        let (_, video) = pair_items_as("150", 30.);
        let path = crate::sources::cache_path_in(s.cache.path(), &video.track).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"not a sound file at all").unwrap();
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        s.rig.until("the video plays", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                && w.playing
                && w.position() > 0.5
        });
        assert!(s.rig.state().error.is_none());
    }

    /// A video that only an app's own player could play (picture and sound in one file) where
    /// the app has none: it stops with one plain line, never "playing" with nothing playing.
    #[test]
    fn a_video_nothing_here_can_play_stops_with_a_line() {
        let mut s = super::super::video_run::tests::setup();
        s.pair
            .muxed_only
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let (_, video) = pair_items_as("151", 30.);
        s.rig.run(Command::PlayAt(vec![video], 0));
        s.rig.until("stopped, with its line", |w| {
            !w.playing && w.state.lock().unwrap().error.is_some()
        });
    }

    /// A song that failed to open while nothing is active is a failure that shows its line, even
    /// when the output still holds something: it is not held back for a turn that never comes.
    #[test]
    fn a_failed_open_with_nothing_active_is_not_held_back() {
        let mut s = super::super::video_run::tests::setup();
        let (song, video) = pair_items_as("152", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until("the song plays", |w| w.position() > 0.5);
        assert!(!s.rig.worker.sink.as_ref().unwrap().empty());
        // Something left in the output with nothing active (how it got there is not known).
        s.rig.worker.queue.active = None;
        s.rig.worker.queue.pending.push_front(video.clone());
        s.rig
            .worker
            .open_failed(video, anyhow::anyhow!("403 Forbidden"), false, None);
        assert!(s.rig.worker.links.prep_failed.is_none(), "not held back");
        assert_eq!(s.rig.worker.outside.failures, 1, "counted");
        assert!(s.rig.state().error.is_some(), "its line shows");
    }

    /// "Playing" with no item and nothing on its way while the output still holds something
    /// (what an iPhone run logged after a switched video's end on Repeat One): within 2 s the
    /// end is played as at any end. Repeat One plays the last item again; Repeat Off stops and
    /// says so, the output closed.
    #[test]
    fn playing_with_no_item_recovers_as_an_end() {
        for repeat in [Repeat::One, Repeat::Off] {
            let s0 = super::super::video_run::tests::setup();
            let place = super::super::tests::real_time_place();
            let mut s = s0;
            s.place = Some(place);
            s.rig.worker.opener = Box::new(super::super::tests::ClockedOpener::default());
            let (song, _) = pair_items_as("160", 30.);
            s.rig.run(Command::Repeat(repeat));
            s.rig.run(Command::PlayAt(vec![song.clone()], 0));
            s.rig.until_active(&song.track.id);
            s.rig.until("playing", |w| w.position() > 0.3);
            // The state the iPhone logged: the item gone from the queue, the output still on.
            let active = s.rig.worker.queue.active.take().unwrap();
            s.rig.worker.queue.previous.push(active);
            assert!(!s.rig.worker.sink.as_ref().unwrap().empty());
            let start = Instant::now();
            s.rig.until("recovered", |w| {
                w.queue.active.is_some() || w.loading.is_some() || !w.playing
            });
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "{:?}",
                start.elapsed()
            );
            match repeat {
                Repeat::One => {
                    s.rig.until_active(&song.track.id);
                    assert!(s.rig.worker.playing, "it plays again");
                }
                _ => {
                    assert!(!s.rig.worker.playing, "it stops and says so");
                    assert!(s.rig.worker.sink.is_none(), "the output closed");
                }
            }
        }
    }

    /// A catalogue video whose stream is already here (it played before, as after a restart)
    /// opens at once, and its sound waits at its start for its picture (an app that shows
    /// pictures): it starts, and plays; the item is never dropped and the old one never comes
    /// back. Played again after a restart with it paused in the kept session: it plays again
    /// (from its start: a press of an item is a new play of it). Its song after it: plays too.
    #[test]
    fn a_video_already_here_plays_again_after_a_restart() {
        let _quality = crate::video_quality::test_lock();
        let _shape = crate::video::shape_lock();
        crate::video::set_shape(crate::video::Shape::Apart);
        crate::video::set_hold_for_picture(true);
        let source = "replay-here-test";
        crate::catalogue::describe_sources([crate::catalogue::ItemSource {
            id: source.into(),
            name: "Pretend Music".into(),
            mark: None,
            kind: crate::catalogue::SourceKind::Catalogue,
        }]);
        let cache = tempfile::tempdir().unwrap();
        crate::sources::set_cache_dir(cache.path().join("stream-cache"));
        crate::sources::set_resolver(|_: &str, _: &str| -> Result<String> {
            anyhow::bail!("not asked: the streams are here")
        });
        let video = QueueItem {
            track: catalogue::video_track(&CatalogueVideo {
                source: catalogue::ItemSource {
                    id: source.into(),
                    name: "Pretend Music".into(),
                    mark: None,
                    kind: catalogue::SourceKind::Catalogue,
                },
                id: "lemonade".into(),
                title: "Video".into(),
                duration: 120.,
                ..Default::default()
            })
            .into(),
            reason: "From a music source".into(),
        };
        let mut song = catalogue::song_track(&CatalogueSong {
            source: catalogue::ItemSource {
                id: source.into(),
                name: "Pretend Music".into(),
                mark: None,
                kind: catalogue::SourceKind::Catalogue,
            },
            ..song("lemonade", true)
        });
        song.duration = 120.;
        let song = QueueItem {
            track: song.into(),
            reason: "Songs".into(),
        };
        // Both streams are here (kept from an earlier play).
        for item in [&video, &song] {
            let file = crate::sources::cache_path(&item.track).unwrap();
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, super::super::video_run::tests::wav(120)).unwrap();
        }
        let mut s = setup();
        // No answer of the source in this run (its sound is here): when the video plays with
        // its picture shown, its source is asked once (its `video(id)`, as the app's source
        // would answer it), and the picture link and what it offers come.
        *s.pair.pictures.lock().unwrap() = [1080u32, 720, 480, 360]
            .into_iter()
            .map(|height| crate::video::PictureLink {
                url: format!("https://pictures.example/lemonade-{height}.mp4"),
                height,
                bitrate: height as u64 * 1000,
                ..Default::default()
            })
            .collect();
        let asked = Arc::new(AtomicUsize::new(0));
        let (count, answers) = (asked.clone(), s.pair.clone());
        *crate::video_quality::ASKER.lock().unwrap() =
            Some(Arc::new(move |source: &str, id: &str| {
                if id == "lemonade" {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = catalogue::resolve_video(&*answers, source, id);
                }
            }));
        let plays = |s: &mut super::super::video_run::tests::Setup, item: &QueueItem| {
            s.rig.run(Command::PlayAt(vec![item.clone()], 0));
            let id = item.track.id.clone();
            s.rig.until("it plays", |w| {
                w.playing
                    && w.queue.active.as_ref().is_some_and(|i| i.track.id == id)
                    && w.position() > 1.
            });
            // Never dropped: it goes on.
            tick_for(s, Duration::from_millis(2500));
            let state = s.rig.state();
            assert_eq!(
                state.current.map(|c| c.track.id.clone()),
                Some(id),
                "still it"
            );
            assert!(state.playing);
        };
        plays(&mut s, &video);
        assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once");
        assert!(
            crate::video::picture_for(&video.track).is_some(),
            "its picture link came"
        );
        assert!(
            crate::video_quality::heights(&video.track).len() >= 2,
            "{:?}",
            crate::video_quality::heights(&video.track)
        );
        // Paused, the app stops, and starts again with the kept session.
        s.rig.run(Command::Toggle);
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        let restart = |s: &mut super::super::video_run::tests::Setup| {
            let library = s.rig.worker.library.clone();
            let opener = s.rig.worker.stream_opener.clone();
            let mut again = Worker::new(
                library,
                Arc::new(Mutex::new(PlaybackState::default())),
                Settings::default(),
                Box::new(super::super::tests::FakeOpener::with(
                    &["Speakers"],
                    Some("Speakers"),
                )),
            );
            again.stream_opener = opener;
            s.rig.worker = again;
        };
        restart(&mut s);
        assert!(!s.rig.worker.playing);
        plays(&mut s, &video);
        // Its song, after another restart with the video paused.
        s.rig.run(Command::Toggle);
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        restart(&mut s);
        plays(&mut s, &song);
        assert_eq!(asked.load(Ordering::SeqCst), 1, "not again in this run");
        *crate::video_quality::ASKER.lock().unwrap() = None;
        crate::video::set_hold_for_picture(false);
        crate::video::set_shape(crate::video::Shape::None);
    }
}
