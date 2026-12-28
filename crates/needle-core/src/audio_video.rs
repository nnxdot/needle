//! The playback worker's part for music videos: the switch between a song and its video, and
//! the clock a video's picture follows (see `crate::video`).
//!
//! **The switch** keeps the place in the queue: the other version takes the playing item's
//! place; it starts at the same position when the two lengths are within 2 seconds of each
//! other, else at its start; playing or paused as before. A song in the library plays as its
//! own row. The switch is not kept as a setting: a song starts as a song. Playing in Needle's
//! engine it is smooth: no silence, no hard cut (see `switch_run` and `crate::switch`).
//!
//! **History and plays** (DESIGN part 14): a video of a song is a play of the SONG, under the
//! song's id and names (`video::listen_key`, `video::told_names`). A switch between the two goes
//! on in the same play: a song switched to its video and back is one play, of the song, counted
//! by the usual rule (half of it or 4 minutes) against what plays. A video with no song is a
//! play of itself.
//!
//! **The other version's own data:** what the player played before the switch, else the
//! queue, else the library's row, else what the source's lists gave lately; else, for a song,
//! the source is asked once (`song(id)`, on a helper thread) and the queue's copy and the
//! playing item take its title, artists, album, cover, length and ids when it answers. Until
//! then the item shows the pair's artist and no title (never the other version's). A source
//! has no call for one video's data: a video known only by its id keeps the artist alone.
//!
//! **The picture's first frame:** an app may ask (`video::set_hold_for_picture`) that a video's
//! sound waits at its start until the app says its picture has its first frame
//! (`video::set_picture_state`), for at most `video::HOLD_MAX`. A seek never waits.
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
    /// The versions left at a switch, by library id: what a switch back plays.
    pub(super) left_behind: HashMap<String, Track>,
    /// A version's own data the source gave (by library id), for the tick to put in place.
    details: Arc<Mutex<Vec<(String, Track)>>>,
    /// Tests ask their own source for a song.
    #[cfg(test)]
    pub(super) song_finder: Option<Arc<crate::catalogue::SongFinder>>,
    /// A video's sound held at its start for its picture: its item and since when.
    pub(super) hold: Option<(String, Instant)>,
    /// Tests wait less than `video::HOLD_MAX`.
    #[cfg(test)]
    pub(super) hold_max: Option<Duration>,
    /// Tests wait less than `switch::OPEN_LIMIT`.
    #[cfg(test)]
    pub(super) open_limit: Option<Duration>,
}

/// How far the time may wander from the last clock told before the app is told again.
const DRIFT: f64 = 0.25;

impl Worker {
    /// The speed the sound plays at now.
    pub(super) fn clock_rate(&self) -> f64 {
        // An outside player plays at its own rate (Apple's player at the speed asked of it).
        if let Some(run) = &self.outside.run {
            return run.rate();
        }
        if self.exclusive() {
            1.
        } else if self.deck.control.held() {
            // Under the hand the place goes where the hand takes it, not on by itself.
            0.
        } else {
            self.tempo.get().speed as f64
        }
    }

    /// How far the sound is behind its position: what the app said, else what the output knows
    /// (Windows: WASAPI's shared period, or the exclusive output's buffer; elsewhere 0, not
    /// known; a speaker on the network: in the position already).
    pub(super) fn output_latency(&self) -> f64 {
        // The app's own output (Needle's USB DAC driver) says its buffer: only it knows it.
        if self.platform.is_some()
            && let Some(own) = crate::platform_output::latency()
        {
            return own;
        }
        if let Some(said) = video::app_output_latency() {
            return said;
        }
        #[cfg(windows)]
        if self.exclusive.is_some() {
            return crate::exclusive::LATENCY_US.load(std::sync::atomic::Ordering::SeqCst) as f64
                / 1e6;
        }
        if self.platform.is_some() {
            return 0.;
        }
        self.output.as_ref().map_or(0., |o| o.latency)
    }

    /// Make the clock at `position`, keep it for the plain read, and tell the app when it
    /// changed.
    pub(super) fn publish_clock(&mut self, position: f64) {
        self.take_details();
        self.hold_tick();
        let item = self
            .loading
            .as_ref()
            .or(self.queue.active.as_ref())
            .map(|i| i.track.id.clone());
        let waiting = self.loading.is_some()
            || self.clock.hold.is_some()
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
            output_latency: self.output_latency(),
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
        // A press while a switch gets ready or blends turns it round.
        if self.switch_turn() {
            return Ok(());
        }
        let Some(active) = self.queue.active.clone().or_else(|| self.loading.clone()) else {
            return Ok(());
        };
        let Some(other) = video::other_version(&active.track) else {
            return Ok(());
        };
        let mut other = self.known_version(other);
        // A video shows its song's names where its own are missing.
        video::fill_from_song(&mut other, &active.track);
        // The pair the switch goes across: one fact, for good, readable from both sides.
        crate::pair_store::keep(&self.library, &other);
        if self.clock.left_behind.len() > 100 {
            self.clock.left_behind.clear();
        }
        self.clock
            .left_behind
            .insert(active.track.id.clone(), (*active.track).clone());
        // The same second when the two REAL lengths are within 2 s; else the place found by
        // sound (DESIGN parts 16 and 20: a kept shift is only a first guess, checked).
        let length = active.track.duration;
        let at = self.position();
        let last = self.last_switch_back(&active.track.id, &other.id, at);
        let place = switch_start(&active.track, at, other.duration, last);
        // A press after a refused one is a plain press (DESIGN part 21 rule 5).
        self.clear_refusal();
        // The other version has no such place at its end (by the shift known here): no
        // switch; the playing version goes on (DESIGN part 21 rule 2).
        if let crate::switch::Start::Kept { unsure, .. } = place
            && other.duration > 0.
            && at + unsure >= other.duration - crate::switch::END_MARGIN
        {
            self.switch_refused(&other);
            return Ok(());
        }
        // Playing in Needle's engine: the playing version goes on until the other is ready,
        // then the two blend (see `switch_run`).
        let item = QueueItem {
            track: other.clone().into(),
            reason: active.reason.clone(),
        };
        if self.smooth_switch(&active, item.clone(), place) {
            return Ok(());
        }
        // Paused (nothing plays): when the lengths may differ and enough was heard before the
        // pause, the place is looked for by sound first, near the kept shifts too (the switch
        // shows it is getting ready); else the first-guess rule below.
        let guess_fits = other.duration > 0. && video::same_length(length, other.duration);
        if !self.playing
            && !guess_fits
            && length > 0.
            && self.search_while_paused(&active, item, place)
        {
            return Ok(());
        }
        // Nothing to check by sound: the best guess (the last switch's mapping, the map's
        // part, an old kept shift), never the same second while a shift is known.
        if let crate::switch::Start::Kept { unsure, .. } = place {
            return self.switch_in_place(&active, other, (at + unsure).max(0.), None);
        }
        // Connecting, or too little heard: the same second (DESIGN part 16, changed 2026-11-23),
        // held inside the other version's listed length; past it, no switch (DESIGN part 21:
        // never its beginning).
        if other.duration > 0. && at >= other.duration - crate::switch::END_MARGIN {
            self.switch_refused(&other);
            return Ok(());
        }
        let check = (length > 0.).then(|| (other.id.clone(), length));
        self.switch_in_place(&active, other, at, check)
    }

    /// The switch outside the engine's blend (paused, connecting, in an outside player): the
    /// other version takes the playing item's place at `start`, playing or paused as before.
    /// `check`: its first seek once open keeps the place only when its real length fits.
    pub(super) fn switch_in_place(
        &mut self,
        active: &QueueItem,
        other: Track,
        start: f64,
        check: Option<(String, f64)>,
    ) -> Result<()> {
        // Held inside the other version's length: past its end it starts at its end (it has
        // ended there; the item ends as any item).
        let start = if other.duration > 0. && start >= other.duration - super::switch_run::END_TAIL
        {
            (other.duration - super::switch_run::END_TAIL).max(0.)
        } else {
            start.max(0.)
        };
        self.switch.place = check;
        let playing = self.playing || self.loading.is_some();
        // A song and its video are one play (of the song): it goes on across the switch.
        if video::listen_key(&active.track) != video::listen_key(&other) {
            self.finish_listen();
        }
        let mut items = vec![QueueItem {
            track: other.into(),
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

/// Where a switch from `track` at `at` seconds starts the other version (listed `guess`
/// seconds long). The same second when the two REAL lengths are within 2 s; else the place found
/// by sound (DESIGN part 16) at THIS place, near the shifts the pair's map knows (part 20: only
/// first guesses); else the same second. Decided once the other is open (the playing one's
/// length is real by then; a listed length is only a first guess, used when the stream does
/// not say).
///
/// `last`: the shift of this item's last switch in this play, turned round (the best guess by
/// far: a shift changes only at a scene's border), and whether the way back is exact (right
/// after that switch: by the same mapping, no search).
/// The playing video's own picture: the large still its source's `video(id)` gave, once it is
/// here (the queue's copy and what an app reads as the item's picture; no request).
pub(super) fn take_still(item: &mut QueueItem) -> bool {
    let Some(still) = video::kept_still(&item.track) else {
        return false;
    };
    if item
        .track
        .catalogue
        .as_ref()
        .is_some_and(|ids| ids.picture == still)
    {
        return false;
    }
    item.track
        .catalogue
        .get_or_insert_with(Default::default)
        .picture = still;
    true
}

pub(super) fn switch_start(
    track: &Track,
    at: f64,
    guess: f64,
    last: Option<(f64, bool)>,
) -> crate::switch::Start {
    let length = track.duration;
    let kept = kept_guesses(track, at);
    // Not sure: the best guess, never before what was heard (DESIGN part 21).
    let fits = kept.is_some();
    let unsure = |guess: f64| match (&track.catalogue, fits) {
        (Some(ids), true) => crate::shift_map::unsure_shift(ids, video::is_video(track), at, guess),
        _ => guess,
    };
    if length <= 0. {
        // The playing version's own length is not known (old kept data): the same second,
        // never its beginning (a playing song is never reset).
        return crate::switch::Start::Same(at);
    }
    match (last, kept) {
        (Some((shift, exact)), kept) => crate::switch::Start::Kept {
            at,
            shift,
            also: kept.map(|k| k.0).filter(|s| (s - shift).abs() >= 10.),
            unsure: unsure(shift),
            exact,
            length,
            other_length: kept.map_or(guess, |k| k.3),
            guess,
        },
        (None, Some((shift, also, _, other_length))) => crate::switch::Start::Kept {
            at,
            shift,
            also,
            unsure: unsure(shift),
            exact: false,
            length,
            other_length,
            guess,
        },
        (None, None) => crate::switch::Start::Decide { at, length, guess },
    }
}

/// The shifts kept on this version for its pair, while they still fit its real length, as
/// guesses for a switch at `at`: the best, the next, the one of a part found by sound that
/// covers this place, and the other's length they were found for.
pub(super) fn kept_guesses(track: &Track, at: f64) -> Option<(f64, Option<f64>, Option<f64>, f64)> {
    let ids = track.catalogue.as_ref()?;
    let (this, other) = ids.shift_lengths?;
    if (this - track.duration).abs() > 0.5 {
        return None;
    }
    let (guesses, here) = crate::shift_map::guesses(ids, video::is_video(track), at);
    Some((*guesses.first()?, guesses.get(1).copied(), here, other))
}

impl Worker {
    /// The other version as fully as it is known (see the notes at the top); a song known only
    /// by its id is asked of its source, on a helper thread.
    pub(super) fn known_version(&mut self, other: Track) -> Track {
        // A song in the library plays as the listener's own row (its ratings, its plays),
        // which learns its video from here.
        if !video::is_video(&other)
            && let Ok(Some(mut row)) = self.library.track(&other.id)
            && !row.missing
        {
            if let Some(ids) = &other.catalogue {
                self.keep_on_row(&row.id, ids);
            }
            row.catalogue = crate::model::CatalogueIds::merged(
                row.catalogue.as_ref(),
                other.catalogue.as_ref(),
            );
            return row;
        }
        // What played before the switch (with the pair the switch knows: a copy may lack it).
        if let Some(before) = self.clock.left_behind.get(&other.id) {
            return with_pair(before.clone(), &other);
        }
        // The queue: played before, up next, the Repeat list.
        let queued = self
            .queue
            .previous
            .iter()
            .rev()
            .chain(self.queue.cycle.iter())
            .chain(self.queue.pending.iter())
            .chain(self.queue.staged.iter())
            .chain(self.queue.repeat_tail.iter())
            .find(|i| i.track.id == other.id && !i.track.title.is_empty());
        if let Some(item) = queued {
            return with_pair((*item.track).clone(), &other);
        }
        let is_video = video::is_video(&other);
        let Some((source, id)) = other.source().map(|(s, i)| (s.to_string(), i)) else {
            return other;
        };
        // What the source's lists gave lately.
        if is_video {
            let video_id = id.strip_prefix(video::PREFIX).unwrap_or(&id).to_string();
            // A list's entry often does not name the video's song (a search result, an artist's
            // page): the way back the switch knows stays (the tester: "When I switch to Video,
            // the button to toggle back to cover art disappears").
            if let Some(found) = crate::catalogue::seen_video(&source, &video_id) {
                return with_pair(crate::catalogue::video_track(&found), &other);
            }
            crate::logfile::info(
                "A music video known only by its id: its source has no call for one video's data",
            );
            return other;
        }
        if let Some(found) = crate::catalogue::seen_song(&source, &id) {
            return with_pair(crate::catalogue::song_track(&found), &other);
        }
        // Ask the source, once, beside the playback.
        #[cfg(test)]
        let finder = self
            .clock
            .song_finder
            .clone()
            .or_else(crate::catalogue::song_finder);
        #[cfg(not(test))]
        let finder = crate::catalogue::song_finder();
        if let Some(finder) = finder {
            let (details, wanted) = (self.clock.details.clone(), other.clone());
            // The song's own data (its names) after a switch: behind the switch's links.
            std::thread::spawn(move || {
                let found = crate::plugin_calls::as_why(crate::plugin_calls::Why::Pair, || {
                    finder(&source, &id)
                });
                if let Some(song) = found {
                    let track = with_pair(crate::catalogue::song_track(&song), &wanted);
                    details
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((wanted.id.clone(), track));
                }
            });
        }
        other
    }

    /// Put a version's own data, when its source answered, on every copy of it in the queue
    /// and on its listen.
    fn take_details(&mut self) {
        let found: Vec<(String, Track)> =
            std::mem::take(&mut *self.clock.details.lock().unwrap_or_else(|e| e.into_inner()));
        if found.is_empty() {
            return;
        }
        for (id, track) in found {
            let fill = |item: &mut QueueItem| {
                if item.track.id != id {
                    return;
                }
                let own = &mut item.track;
                own.title = track.title.clone();
                own.artist = track.artist.clone();
                own.album = track.album.clone();
                own.album_artist = track.album_artist.clone();
                own.year = track.year;
                own.track_number = track.track_number;
                own.disc = track.disc;
                if track.duration > 0. {
                    own.duration = track.duration;
                }
                if own.format.is_empty() {
                    own.format = track.format.clone();
                }
                // Merged: the pair, a kept shift and its map stay.
                own.catalogue = crate::model::CatalogueIds::merged(
                    own.catalogue.as_ref(),
                    track.catalogue.as_ref(),
                );
            };
            self.queue.active.iter_mut().for_each(fill);
            self.loading.iter_mut().for_each(fill);
            self.queue.staged.iter_mut().for_each(fill);
            self.queue.pending.iter_mut().for_each(fill);
            self.queue.previous.iter_mut().for_each(fill);
            self.queue.repeat_tail.iter_mut().for_each(fill);
            if let Some(switching) = self.switch.switching.as_mut() {
                fill(&mut switching.other);
            }
            if let Some(listen) = self.listen.as_mut().filter(|l| l.track_id == id) {
                listen.title = track.title.clone();
                listen.artist = track.artist.clone();
                listen.album = track.album.clone();
                if listen.duration <= 0. {
                    listen.duration = track.duration;
                }
            }
        }
        self.queue.touch();
    }

    /// Whether a video's sound waits at its start for its picture: the app asked for it, the
    /// app shows the picture, and the sound starts from nothing (not a seek, not a song that
    /// runs into the next).
    pub(super) fn begins_held(&mut self, item: &QueueItem) -> bool {
        let empty = self.sink.as_ref().is_some_and(|s| s.empty());
        if !(video::hold_for_picture()
            && video::shows_picture(&item.track)
            && self.playing
            && empty)
        {
            return false;
        }
        self.clock.hold = Some((item.track.id.clone(), Instant::now()));
        true
    }

    /// A held start goes on once the picture is ready, or after the longest wait.
    fn hold_tick(&mut self) {
        let Some((id, since)) = self.clock.hold.clone() else {
            return;
        };
        // The held item: loading, playing, or (a stream already here, opened at once) first on
        // the output and not started yet, since the output waits for it.
        let playing_it = self
            .loading
            .as_ref()
            .or(self.queue.active.as_ref())
            .or(self.queue.staged.front())
            .is_some_and(|i| i.track.id == id);
        if !self.playing || !playing_it {
            self.clock.hold = None;
            return;
        }
        #[cfg(test)]
        let most = self.clock.hold_max.unwrap_or(video::HOLD_MAX);
        #[cfg(not(test))]
        let most = video::HOLD_MAX;
        if video::picture_ready(&id) == Some(true) || since.elapsed() >= most {
            self.clock.hold = None;
            if let Some(sink) = &self.sink {
                sink.play();
            }
        }
    }
}

/// A song's own data with the pair's ids kept (its video).
/// `found` with the pair `wanted` knows (a song's video, a video's song, the other's length,
/// names and cover, a kept shift) where `found` says nothing of it.
fn with_pair(mut found: Track, wanted: &Track) -> Track {
    if let (Some(ids), Some(want)) = (found.catalogue.as_mut(), wanted.catalogue.as_ref()) {
        if ids.video_id.is_empty() {
            ids.video_id = want.video_id.clone();
        }
        if ids.song_id.is_empty() {
            ids.song_id = want.song_id.clone();
        }
        if ids.other_length <= 0. {
            ids.other_length = want.other_length;
        }
        if ids.song_title.is_empty() {
            ids.song_title = want.song_title.clone();
        }
        if ids.song_cover.is_empty() {
            ids.song_cover = want.song_cover.clone();
        }
        if ids.other_shift.is_none() && want.other_shift.is_some() {
            ids.other_shift = want.other_shift;
            ids.shift_lengths = want.shift_lengths;
            ids.shift_parts.clone_from(&want.shift_parts);
        }
    } else if found.catalogue.is_none() {
        found.catalogue = wanted.catalogue.clone();
    }
    found
}

#[cfg(test)]
pub(super) mod tests {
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
    pub(in crate::audio) fn wav(seconds: u32) -> Vec<u8> {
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
    pub(in crate::audio) struct Pair {
        base: String,
        /// The video answers given (`video(id)`, which a video's link comes from).
        pub(in crate::audio) given: AtomicUsize,
        /// A video's link is refused: with this sentence of the source's own, or (empty) a
        /// plain failure.
        pub(in crate::audio) refuse: Mutex<Option<String>>,
        /// A video's link takes this long to come.
        pub(in crate::audio) slow: Mutex<Duration>,
        /// How long each of its plugin calls takes (`video`, `stream`): a real plugin's.
        pub(in crate::audio) call: Mutex<Duration>,
        /// The file type its links say ("wav" unless a test says otherwise).
        pub(in crate::audio) format: Mutex<String>,
        /// A server of its own for the videos' sound (another length than the songs').
        pub(in crate::audio) video_base: Mutex<Option<String>>,
        /// Its videos come with picture and sound in one file only (no sound of their own).
        pub(in crate::audio) muxed_only: std::sync::atomic::AtomicBool,
        /// Every picture its videos have (`VideoLinks::pictures`; none unless a test says).
        pub(in crate::audio) pictures: Mutex<Vec<crate::video::PictureLink>>,
        /// The bitrate (kbps) its songs' links and its videos' sound parts say (none unless a
        /// test says).
        pub(in crate::audio) kbps: Mutex<(Option<u32>, Option<u32>)>,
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
            crate::switch::mark("plugin call: stream");
            std::thread::sleep(*self.call.lock().unwrap());
            crate::switch::mark("plugin answered");
            Ok(Stream::Link(Link {
                url: format!("{}/song/{id}", self.base),
                format: Some(self.format.lock().unwrap().clone()),
                bitrate: self.kbps.lock().unwrap().0,
                ..Default::default()
            }))
        }
        fn library(&self, _: u32) -> Result<LibraryPage> {
            bail!("no")
        }
        fn video(&self, id: &str) -> Result<VideoLinks> {
            let n = self.given.fetch_add(1, Ordering::SeqCst);
            crate::switch::mark("plugin call: video");
            std::thread::sleep(*self.call.lock().unwrap());
            std::thread::sleep(*self.slow.lock().unwrap());
            crate::switch::mark("plugin answered");
            if let Some(sentence) = self.refuse.lock().unwrap().clone() {
                if sentence.is_empty() {
                    bail!("403 Forbidden");
                }
                return Err(crate::sources::SourceError {
                    message: sentence,
                    retry_after: None,
                }
                .into());
            }
            if self.muxed_only.load(Ordering::SeqCst) {
                return Ok(VideoLinks {
                    id: id.into(),
                    muxed: Some(crate::video::PictureLink {
                        url: format!("{}/muxed/{id}", self.base),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
            Ok(VideoLinks {
                id: id.into(),
                still: None,
                sound: Some(Link {
                    url: format!(
                        "{}/video-sound/{id}",
                        self.video_base
                            .lock()
                            .unwrap()
                            .as_deref()
                            .unwrap_or(&self.base)
                    ),
                    format: Some(self.format.lock().unwrap().clone()),
                    bitrate: self.kbps.lock().unwrap().1,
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
                pictures: self.pictures.lock().unwrap().clone(),
            })
        }
    }

    pub(in crate::audio) const SOURCE: &str = "video-run-test";

    pub(in crate::audio) fn source() -> ItemSource {
        ItemSource {
            id: SOURCE.into(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: SourceKind::Catalogue,
        }
    }

    pub(in crate::audio) struct Setup {
        pub(in crate::audio) rig: Rig,
        pub(in crate::audio) pair: Arc<Pair>,
        /// How the source gives its links (for the worker's "get ready").
        pub(in crate::audio) links: Arc<crate::sources::LinkResolver>,
        /// A place among the tests with a real-time output, when it has one.
        pub(in crate::audio) place: Option<super::super::tests::RealTime>,
        pub(in crate::audio) cache: tempfile::TempDir,
        /// What the songs' server was asked (each request and its range).
        pub(in crate::audio) served: Arc<Mutex<Vec<crate::sources::link_tests::Served>>>,
    }

    /// A worker whose streams come from `Pair` (30 s of sound for the song and for the video).
    pub(in crate::audio) fn setup() -> Setup {
        setup_with(Serve::new(wav(30), "audio/wav"))
    }

    /// `setup`, with the fake server answering `how`.
    pub(in crate::audio) fn setup_with(how: Serve) -> Setup {
        crate::catalogue::describe_sources([source()]);
        let (base, served) = serve(how);
        let pair = Arc::new(Pair {
            base,
            given: AtomicUsize::new(0),
            refuse: Mutex::new(None),
            slow: Mutex::new(Duration::ZERO),
            call: Mutex::new(Duration::ZERO),
            format: Mutex::new("wav".into()),
            video_base: Mutex::new(None),
            muxed_only: Default::default(),
            pictures: Default::default(),
            kbps: Default::default(),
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
        let opener_links = links.clone();
        rig.worker.stream_opener = Some(Arc::new(move |track| {
            crate::sources::open_with_links(track, &folder, &no_server, Some(&opener_links))
        }));
        Setup {
            rig,
            pair,
            links,
            place: None,
            cache,
            served,
        }
    }

    /// The videos' sound is really `seconds` long (the songs' stays 30 s).
    pub(in crate::audio) fn videos_last(s: &Setup, seconds: u32) {
        videos_sound(s, wav(seconds));
    }

    /// A stereo WAV (8 kHz) whose LEFT side tells its own time (a ramp from -0.45 to 0.45 over
    /// 256 s, to about 10 ms: `told_time`) and whose two sides together are `sound` (half as
    /// loud): the place by sound hears only `sound` (it mixes the two sides).
    pub(in crate::audio) fn told_wav(sound: &[f32]) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(
            &mut bytes,
            hound::WavSpec {
                channels: 2,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for (i, x) in sound.iter().enumerate() {
            let left = -0.45 + 0.9 * (i as f32 / 8000.) / 256.;
            let right = 0.45 * x.clamp(-1., 1.) - left;
            for side in [left, right] {
                writer
                    .write_sample((side * i16::MAX as f32) as i16)
                    .unwrap();
            }
        }
        writer.finalize().unwrap();
        bytes.into_inner()
    }

    /// The time (seconds) a left sample of `told_wav` tells.
    pub(in crate::audio) fn told_time(sample: f32) -> f64 {
        (sample as f64 + 0.45) / 0.9 * 256.
    }

    /// The videos' sound is this WAV.
    pub(in crate::audio) fn videos_sound(s: &Setup, wav: Vec<u8>) {
        let (base, _) = serve(Serve::new(wav, "audio/wav"));
        *s.pair.video_base.lock().unwrap() = Some(base);
    }

    /// The song and its video, `video_length` long (the song is 30 s).
    pub(in crate::audio) fn pair_items(video_length: f64) -> (QueueItem, QueueItem) {
        pair_items_as("1", video_length)
    }

    /// `pair_items`, with the ids `s<n>` and `v<n>`.
    pub(in crate::audio) fn pair_items_as(n: &str, video_length: f64) -> (QueueItem, QueueItem) {
        let song = CatalogueSong {
            source: source(),
            id: format!("s{n}"),
            title: "Girls".into(),
            artist: "Band".into(),
            duration: 30.,
            video_id: format!("v{n}"),
            video_duration: video_length,
            ..Default::default()
        };
        let video = CatalogueVideo {
            source: source(),
            id: format!("v{n}"),
            title: "Girls".into(),
            artist: "Band".into(),
            duration: video_length,
            song_id: format!("s{n}"),
            song_duration: 30.,
            ..Default::default()
        };
        let item = |track| QueueItem {
            track,
            reason: "test".into(),
        };
        (
            item(catalogue::song_track(&song).into()),
            item(catalogue::video_track(&video).into()),
        )
    }

    fn playing_id(rig: &Rig) -> Option<String> {
        rig.state().current.map(|c| c.track.id.clone())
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
        // It plays to its end (30 s at the fake device's 20 times speed) and counts as a play of
        // its SONG (DESIGN part 14: what goes out and the play counts are the song's).
        s.rig.worker.listen.as_mut().unwrap().listened_seconds = 20.;
        let id = crate::video::song_id_of(&video.track).unwrap();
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
        assert_eq!(counted(), 1, "a play of the song, once");
        assert!(s.pair.given.load(Ordering::SeqCst) >= 1);
    }

    /// The switch, both ways: the place in the queue is kept; the same position when the two
    /// lengths are within 2 s, else the start; playing or paused as before.
    #[test]
    fn the_switch_keeps_the_place_and_the_position_rule() {
        let _shape = crate::video::shape_lock();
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
        // A video of another length starts at its start (a new pair with the same ids: what
        // the player keeps of the first one is let go).
        // Its sound is really 45 s.
        videos_last(&s, 45);
        let (song, video) = pair_items(45.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until_active(&song.track.id);
        s.rig.worker.clock.left_behind.clear();
        s.rig.worker.queue.previous.clear();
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
        // Not sure where: the same second (DESIGN part 16, changed 2026-11-23).
        assert!(s.rig.state().position > 11., "{}", s.rig.state().position);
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

    /// The item a switch goes to, else the one playing now (still opening, or on the output).
    fn now(w: &Worker) -> Track {
        if let Some(switching) = &w.switch.switching {
            return (*switching.other.track).clone();
        }
        w.loading
            .as_ref()
            .or(w.queue.active.as_ref())
            .unwrap()
            .track
            .clone()
            .into_track()
    }

    fn picture(track: &Track) -> &str {
        track.catalogue.as_ref().map_or("", |c| c.picture.as_str())
    }

    /// The switch shows each version's own data: a video's song known only by its id is asked
    /// of its source once (the artist alone until it answers, never the video's title); a
    /// switch back plays what played before; what the source's lists gave lately is used
    /// without asking.
    #[test]
    fn the_switch_shows_each_versions_own_data() {
        let _shape = crate::video::shape_lock();
        let mut s = setup();
        let video = CatalogueVideo {
            source: source(),
            id: "v7".into(),
            title: "Girls (Video)".into(),
            artist: "Band".into(),
            duration: 30.,
            cover: "http://pictures/wide-7".into(),
            song_id: "s7".into(),
            song_duration: 30.,
            ..Default::default()
        };
        let song = CatalogueSong {
            source: source(),
            id: "s7".into(),
            title: "Girls".into(),
            artist: "Band".into(),
            album: "The Album".into(),
            cover: "http://pictures/cover-7".into(),
            duration: 30.,
            video_id: "v7".into(),
            video_duration: 30.,
            ..Default::default()
        };
        // The source answers when the test lets it, so the wait can be seen.
        let (answer, gate) = crossbeam_channel::unbounded::<()>();
        let asked = Arc::new(AtomicUsize::new(0));
        let (count, given) = (asked.clone(), song.clone());
        s.rig.worker.clock.song_finder = Some(Arc::new(move |source: &str, id: &str| {
            let _ = gate.recv_timeout(Duration::from_secs(10));
            count.fetch_add(1, Ordering::SeqCst);
            (source == SOURCE && id == "s7").then(|| given.clone())
        }));
        let item = |track| QueueItem {
            track,
            reason: "test".into(),
        };
        let video_item = item(catalogue::video_track(&video).into());
        let song_id = catalogue::song_track(&song).id;
        s.rig.run(Command::PlayAt(vec![video_item.clone()], 0));
        s.rig.until_active(&video_item.track.id);
        // Video to song: the artist only, until the source answers.
        s.rig.run(Command::SwitchVersion);
        let waiting = now(&s.rig.worker);
        assert_eq!(waiting.id, song_id);
        assert_eq!(waiting.title, "", "never the video's title");
        assert_eq!(waiting.artist, "Band");
        assert_eq!(waiting.album, "");
        answer.send(()).unwrap();
        s.rig
            .until("the song's own data", |w| now(w).title == "Girls");
        let own = now(&s.rig.worker);
        assert_eq!(
            (own.artist.as_str(), own.album.as_str()),
            ("Band", "The Album")
        );
        assert_eq!(picture(&own), "http://pictures/cover-7");
        assert_eq!(
            own.catalogue.as_ref().unwrap().video_id,
            "v7",
            "its pair is kept"
        );
        assert!((own.duration - 30.).abs() < 1e-9);
        s.rig.until("the state", |w| {
            w.state
                .lock()
                .unwrap()
                .current
                .as_ref()
                .is_some_and(|c| c.track.title == "Girls")
        });
        if let Some(listen) = &s.rig.worker.listen {
            assert_eq!(
                listen.title, "Girls",
                "the play is kept under the song's title"
            );
        }
        // Song back to video: what played before, with its title and wide picture.
        s.rig.run(Command::SwitchVersion);
        let back = now(&s.rig.worker);
        assert_eq!(back.id, video_item.track.id);
        assert_eq!(back.title, "Girls (Video)");
        assert_eq!(picture(&back), "http://pictures/wide-7");
        let video_id = video_item.track.id.clone();
        s.rig.until("the video plays", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video_id)
        });
        // And to the song again: known now, no second question.
        s.rig.run(Command::SwitchVersion);
        assert_eq!(now(&s.rig.worker).title, "Girls");
        assert_eq!(asked.load(Ordering::SeqCst), 1, "the source was asked once");
        // What the source's lists gave lately: song to video, and video to song.
        let video = CatalogueVideo {
            id: "v8".into(),
            title: "Other (Video)".into(),
            cover: "http://pictures/wide-8".into(),
            song_id: "s8".into(),
            ..video
        };
        let song = CatalogueSong {
            id: "s9".into(),
            title: "Third".into(),
            album: "Third Album".into(),
            video_id: "v9".into(),
            ..song
        };
        catalogue::remember(std::slice::from_ref(&song), std::slice::from_ref(&video));
        let song8 = CatalogueSong {
            id: "s8".into(),
            title: "Other".into(),
            video_id: "v8".into(),
            ..song.clone()
        };
        let song8 = item(catalogue::song_track(&song8).into());
        s.rig.run(Command::PlayAt(vec![song8.clone()], 0));
        s.rig.until_active(&song8.track.id);
        s.rig.run(Command::SwitchVersion);
        let seen = now(&s.rig.worker);
        assert_eq!(seen.title, "Other (Video)");
        assert_eq!(picture(&seen), "http://pictures/wide-8");
        let video9 = CatalogueVideo {
            id: "v9".into(),
            title: "Third (Video)".into(),
            song_id: "s9".into(),
            ..video
        };
        let video9 = item(catalogue::video_track(&video9).into());
        s.rig.run(Command::PlayAt(vec![video9.clone()], 0));
        s.rig.until_active(&video9.track.id);
        s.rig.run(Command::SwitchVersion);
        let seen = now(&s.rig.worker);
        assert_eq!(
            (seen.title.as_str(), seen.album.as_str()),
            ("Third", "Third Album")
        );
        assert_eq!(
            asked.load(Ordering::SeqCst),
            1,
            "no question for what was seen"
        );
    }

    /// "Hold the sound for the picture": a video's start waits (paused, the clock waiting)
    /// until the app says its picture is ready, or for the longest wait; a seek never waits.
    #[test]
    fn a_videos_start_waits_for_its_picture() {
        let _shape = crate::video::shape_lock();
        let mut s = setup();
        // A real-time output: the fast fake one plays the 30 s video in 1.5 s, which a busy
        // machine can let run out between two steps.
        s.place = Some(super::super::tests::real_time_place());
        s.rig.worker.opener = Box::new(super::super::tests::ClockedOpener::default());
        s.rig.worker.stall_timeout = Duration::from_secs(3);
        s.rig.worker.seek_timeout = Duration::from_secs(3);
        crate::video::set_shape(Shape::Apart);
        crate::video::set_hold_for_picture(true);
        s.rig.worker.clock.hold_max = Some(Duration::from_secs(8));
        let (_, video) = pair_items(30.);
        let id = video.track.id.clone();
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        // A held start is not on the output yet: wait for the hold, not for the start.
        s.rig.until("the hold", |w| w.clock.hold.is_some());
        for _ in 0..30 {
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        let sink = s.rig.worker.sink.clone().unwrap();
        assert!(sink.is_paused(), "the sound waits for the picture");
        assert!(s.rig.state().playing, "it still says it plays");
        assert!(s.rig.state().clock.waiting, "the clock waits");
        assert_eq!(
            playing_id(&s.rig).as_deref(),
            Some(id.as_str()),
            "the app sees the video it is to say \"ready\" for"
        );
        assert!(s.rig.state().position < 0.01);
        crate::video::set_picture_state(&id, true);
        s.rig.worker.tick().unwrap();
        assert!(!sink.is_paused(), "the picture is ready: the sound goes");
        s.rig.until_active(&id);
        s.rig.worker.tick().unwrap();
        assert!(!s.rig.state().clock.waiting);
        s.rig.until("the sound moves", |w| w.position() > 0.5);
        // A seek goes on at once: the picture catches up.
        s.rig.run(Command::Seek(10.));
        s.rig.worker.tick().unwrap();
        assert!(!sink.is_paused() && s.rig.worker.clock.hold.is_none());
        // No word from the app: the sound goes after the longest wait.
        s.rig.worker.clock.hold_max = Some(Duration::from_millis(150));
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        s.rig.until("the hold", |w| w.clock.hold.is_some());
        let held = Instant::now();
        s.rig.until("the longest wait", |w| {
            w.sink.as_ref().is_some_and(|s| !s.is_paused())
        });
        assert!(held.elapsed() < Duration::from_secs(5));
        assert!(s.rig.worker.clock.hold.is_none());
        // Off (as it is until asked): no wait.
        crate::video::set_hold_for_picture(false);
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        s.rig.until_active(&id);
        s.rig.worker.tick().unwrap();
        assert!(s.rig.worker.clock.hold.is_none());
        assert!(!s.rig.worker.sink.as_ref().unwrap().is_paused());
        crate::video::set_shape(Shape::None);
    }

    /// The playing item and the queue item keep their own page on the service.
    #[test]
    fn the_playing_and_queued_items_keep_their_page() {
        let mut s = setup();
        let (mut song, _) = pair_items_as("30", 30.);
        let (mut next, _) = pair_items_as("31", 30.);
        for (item, n) in [(&mut song, "30"), (&mut next, "31")] {
            item.track.catalogue.as_mut().unwrap().web_url =
                format!("https://music.example.com/s{n}");
        }
        s.rig
            .run(Command::PlayAt(vec![song.clone(), next.clone()], 0));
        s.rig.until_active(&song.track.id);
        s.rig.run(Command::Toggle);
        let state = s.rig.state();
        let page = |t: &Track| {
            t.catalogue
                .as_ref()
                .map(|c| c.web_url.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            page(&state.current.unwrap().track),
            "https://music.example.com/s30"
        );
        assert_eq!(page(&state.queue[0].track), "https://music.example.com/s31");
    }

    /// The clock's output delay: what the app said, else what the output knows.
    #[test]
    fn the_clock_carries_the_outputs_delay() {
        let _shape = crate::video::shape_lock();
        let mut s = setup();
        let (song, _) = pair_items(30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until_active(&song.track.id);
        s.rig.worker.output.as_mut().unwrap().latency = 0.03;
        s.rig.worker.tick().unwrap();
        assert!((s.rig.state().clock.output_latency - 0.03).abs() < 1e-9);
        crate::video::set_output_latency(0.2);
        s.rig.worker.tick().unwrap();
        assert!(
            (s.rig.state().clock.output_latency - 0.2).abs() < 1e-9,
            "the app's wins"
        );
        crate::video::set_output_latency(-1.);
        s.rig.worker.tick().unwrap();
        assert!((s.rig.state().clock.output_latency - 0.03).abs() < 1e-9);
        // What Windows tells of the shared output (none on a machine with no sound device).
        #[cfg(windows)]
        if let Some(latency) = crate::exclusive::shared_latency(None) {
            assert!(latency > 0. && latency < 0.5, "{latency}");
        }
    }
}
