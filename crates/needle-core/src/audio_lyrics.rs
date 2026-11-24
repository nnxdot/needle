//! The lyrics of a video follow its song's place (DESIGN part 20): the background check.
//!
//! A video with a known song shows the song's lyrics, on the song's clock. The time on that
//! clock is the video's place plus the pair's shift at that place, from the pair's map of parts
//! (`shift_map`). Switches grow the map; so does this check: while such a video plays in
//! Needle's engine, a helper listens again every [`EVERY`] (to what was just heard, the copy the
//! switch keeps) and finds its place in the song by sound, as a switch does. The first check
//! comes once enough was heard (about 8 s after the start, after the listener's own calls: its
//! plugin calls are marked as pair work). A part the map does not cover yet: the lyrics show
//! with no lit line; a scene the song does not have: the lit line stays where it was (see
//! `shift_map::lyrics_clock`).
//!
//! What it costs: the song is opened once for the pair in a run (one link from its source, then
//! its stream) and read once as the video plays (the song's own bytes, at most once each: a copy
//! of what was read is kept while the pair plays); then each check only compares. With "Low data
//! mode" on it runs only for a song kept on this device (its file or its cache): the map grows at
//! switches only. When the song cannot be opened, or its first [`TRIES`] checks find nothing, it
//! is not tried again for the pair in this run.
use super::*;
use crate::model::ShiftPart;
use crate::sound_place::{LISTEN, LISTEN_LEAST, RATE, Verdict, find_near, piece_around};
use crate::video;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

/// How often it listens again.
const EVERY: Duration = Duration::from_secs(3);
/// Checks in a row that find nothing, before any found, to give up for the pair in this run
/// (about a minute of the video: an intro of its own can be long).
const TRIES: u32 = 20;
/// The most of the song kept as a copy (seconds; past it the copy starts again).
const KEPT_MOST: f64 = 600.;

type Opener = Box<dyn FnOnce() -> Result<Box<dyn Source + Send>> + Send>;

/// What the helper and the worker share.
#[derive(Default)]
pub(super) struct Shared {
    stop: AtomicBool,
    /// The video is heard now in the engine, playing, with no switch on its way.
    pub(super) active: AtomicBool,
    /// The map known (its parts and the pair's last shift), for the guesses.
    known: Mutex<(Vec<ShiftPart>, Option<f64>)>,
    /// What the checks found: heard from, heard to (the video's time), the shift.
    found: Mutex<Vec<(f64, f64, f64)>>,
    gave_up: AtomicBool,
    /// The song's real length, once open, and the video's (µs; 0: not said).
    song_length_us: AtomicU64,
    video_length_us: AtomicU64,
    /// What it cost: the song's opens, the seconds of it read, the checks made.
    pub(super) opens: AtomicU32,
    pub(super) read_ms: AtomicU64,
    pub(super) checks: AtomicU32,
    /// How much longer the video is than its song (µs; 0: not known).
    apart_us: AtomicI64,
}

impl Shared {
    fn apart(&self) -> f64 {
        self.apart_us.load(Ordering::SeqCst) as f64 / 1e6
    }
}

/// The check of one video (its id).
pub(super) struct Check {
    pub(super) video_id: String,
    pub(super) shared: Arc<Shared>,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub(super) struct LyricsRun {
    pub(super) check: Option<Check>,
    /// Pairs given up on in this run (their videos' ids).
    given_up: HashSet<String>,
    /// A seek since the check last found the place: the place jumped, so a part the map does
    /// not cover is not known (the lit line is held only when the video played on into it).
    pub(super) sought: bool,
    /// The playing item whose pair's map kept beside the library was looked for.
    filled: Option<String>,
}

/// A copy of the song as it is read (mono, 8 kHz), from `from` seconds of its time.
struct SongCopy {
    source: Box<dyn Source + Send>,
    from: f64,
    samples: Vec<f32>,
    frame: u64,
    copier: crate::sound_place::Copier,
    ended: bool,
}

impl SongCopy {
    fn end(&self) -> f64 {
        self.from + self.samples.len() as f64 / RATE as f64
    }

    /// The song from `a` to `b` seconds (less at its end): its first second and samples.
    fn piece(&mut self, a: f64, b: f64, shared: &Shared) -> Option<(f64, &[f32])> {
        let a = a.max(0.);
        if a < self.from || a > self.end() + 30. || b - self.from > KEPT_MOST {
            self.source.try_seek(Duration::from_secs_f64(a)).ok()?;
            self.from = a;
            self.samples.clear();
            self.frame = 0;
            self.copier = Default::default();
            self.ended = false;
        }
        let channels = self.source.channels().max(1) as usize;
        let rate = self.source.sample_rate().max(1);
        let before = self.end();
        'read: while !self.ended && self.end() < b {
            if shared.stop.load(Ordering::SeqCst) {
                return None;
            }
            let mut sum = 0.;
            for _ in 0..channels {
                match self.source.next() {
                    Some(x) => sum += x,
                    None => {
                        self.ended = true;
                        break 'read;
                    }
                }
            }
            self.copier
                .frame_into(&mut self.samples, self.frame, rate, sum / channels as f32);
            self.frame += 1;
        }
        let read = (self.end() - before).max(0.);
        shared
            .read_ms
            .fetch_add((read * 1000.) as u64, Ordering::SeqCst);
        let start = ((a - self.from) * RATE as f64) as usize;
        let end = (((b - self.from) * RATE as f64) as usize).min(self.samples.len());
        (start < end).then(|| (a, &self.samples[start..end]))
    }
}

/// The helper: open the song, then check every [`EVERY`] while the video is heard.
fn run(shared: Arc<Shared>, ring: Arc<crate::sound_place::HeardRing>, open: Opener) {
    crate::plugin_calls::set_why(crate::plugin_calls::Why::Pair);
    let wait = |time: Duration| {
        let until = Instant::now() + time;
        while Instant::now() < until {
            if shared.stop.load(Ordering::SeqCst) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    };
    // Enough heard first (the first check needs it anyway), and the listener's calls first.
    loop {
        if !wait(Duration::from_millis(500)) {
            return;
        }
        let heard = ring
            .last(LISTEN)
            .map_or(0., |(_, s)| s.len() as f64 / RATE as f64);
        if shared.active.load(Ordering::SeqCst) && heard >= LISTEN_LEAST {
            break;
        }
    }
    shared.opens.fetch_add(1, Ordering::SeqCst);
    let source = match open() {
        Ok(source) => source,
        Err(error) => {
            crate::logfile::info(format!(
                "The lyrics' check could not open the song: {error:#}"
            ));
            shared.gave_up.store(true, Ordering::SeqCst);
            return;
        }
    };
    if let Some(length) = source.total_duration() {
        shared
            .song_length_us
            .store(length.as_micros() as u64, Ordering::SeqCst);
        let video = shared.video_length_us.load(Ordering::SeqCst) as f64 / 1e6;
        if video > 0. {
            shared.apart_us.store(
                ((video - length.as_secs_f64()) * 1e6) as i64,
                Ordering::SeqCst,
            );
        }
    }
    let mut copy = SongCopy {
        source,
        from: 0.,
        samples: vec![],
        frame: 0,
        copier: Default::default(),
        ended: false,
    };
    // The end of what was checked last (paused: the same; not again).
    let (mut last_end, mut misses, mut ever) = (None::<f64>, 0, false);
    loop {
        if shared.active.load(Ordering::SeqCst)
            && let Some((end, heard)) = ring.last(LISTEN)
            && heard.len() as f64 >= LISTEN_LEAST * RATE as f64
            && last_end.is_none_or(|last| (end - last).abs() >= 1.)
        {
            last_end = Some(end);
            shared.checks.fetch_add(1, Ordering::SeqCst);
            let ids = {
                let known = shared.known.lock().unwrap_or_else(|e| e.into_inner());
                crate::model::CatalogueIds {
                    shift_parts: known.0.clone(),
                    other_shift: known.1,
                    ..Default::default()
                }
            };
            let (mut guesses, _) = crate::shift_map::guesses(&ids, true, end);
            // Then the same second, then the two lengths' difference (an intro or a scene of
            // its own longer than the search's reach).
            guesses.extend([0., -shared.apart()]);
            let mut tried: Vec<f64> = vec![];
            let mut found = None;
            for near in guesses.into_iter().chain([0.]) {
                if tried.len() >= 3 || tried.iter().any(|t| (t - near).abs() < 10.) {
                    continue;
                }
                tried.push(near);
                let (from, to) = piece_around(end + near);
                if to <= 0. {
                    continue;
                }
                let Some((piece_from, piece)) = copy.piece(from, to, &shared) else {
                    continue;
                };
                if let Verdict::Found { shift, .. } =
                    find_near(&heard, end, piece, piece_from, near)
                {
                    found = Some(shift);
                    break;
                }
            }
            match found {
                Some(shift) => {
                    (ever, misses) = (true, 0);
                    shared
                        .found
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((end - LISTEN, end, shift));
                }
                None => {
                    misses += 1;
                    if !ever && misses >= TRIES {
                        crate::logfile::info("The lyrics' check found no place: given up");
                        shared.gave_up.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            }
        }
        if !wait(EVERY) {
            return;
        }
    }
}

impl Worker {
    /// The video whose lyrics' clock is checked now, with what was heard of it: the playing
    /// item when it is a video with a known song, played in Needle's engine.
    fn lyrics_video(&self) -> Option<(Track, Arc<crate::sound_place::HeardRing>)> {
        let active = self.queue.active.as_ref()?;
        if !video::is_video(&active.track) || video::other_version(&active.track).is_none() {
            return None;
        }
        let (heard, ring) = self.heard_now()?;
        (heard == active.track.id).then(|| (active.track.clone(), ring))
    }

    /// Each tick: what the check found goes into the pair's map; the check starts for a video
    /// that needs it, and stops when its pair no longer plays.
    pub(super) fn lyrics_tick(&mut self) {
        // A new playing item: its pair's map kept beside the library, when it has none.
        let active = self.queue.active.as_ref().map(|a| a.track.id.clone());
        if active != self.lyrics.filled {
            self.lyrics.filled = active;
            let library = self.library.clone();
            if let Some(item) = self.queue.active.as_mut()
                && crate::shift_map::fill(&library, &mut item.track)
            {
                self.queue.touch();
                self.clock.dirty = true;
            }
        }
        if let Some(check) = self.lyrics.check.as_ref() {
            let found =
                std::mem::take(&mut *check.shared.found.lock().unwrap_or_else(|e| e.into_inner()));
            let (id, shared) = (check.video_id.clone(), check.shared.clone());
            for one in found {
                self.learn_lyrics_shift(&id, one, &shared);
            }
            if shared.gave_up.load(Ordering::SeqCst) {
                self.lyrics.given_up.insert(id);
                self.lyrics.check = None;
            }
        }
        // The pair playing now (the video, or its song after a switch): its check stays (its
        // copy of the song too), and listens only while the video is heard.
        let pair = self.queue.active.as_ref().map(|a| {
            if video::is_video(&a.track) {
                a.track.id.clone()
            } else {
                video::other_version(&a.track).map_or_else(String::new, |o| o.id)
            }
        });
        if let Some(check) = &self.lyrics.check
            && pair.as_deref() != Some(check.video_id.as_str())
        {
            self.lyrics.check = None;
        }
        let video = self.lyrics_video();
        if let Some(check) = &self.lyrics.check {
            let heard = video.as_ref().is_some_and(|(v, _)| v.id == check.video_id);
            check.shared.active.store(
                heard && self.playing && self.switch.switching.is_none(),
                Ordering::SeqCst,
            );
            return;
        }
        let Some((video, ring)) = video else {
            return;
        };
        if self.lyrics.given_up.contains(&video.id) {
            return;
        }
        let Some(song) = video::other_version(&video) else {
            return;
        };
        // The same length: the same second (the lyrics are timed with shift 0).
        if song.duration > 0.
            && video.duration > 0.
            && video::same_length(song.duration, video.duration)
        {
            return;
        }
        // Low data mode: only a song kept on this device costs nothing to read.
        if crate::video_quality::low_data()
            && song.is_streamed()
            && !crate::sources::is_cached(&song)
        {
            return;
        }
        let song = self.known_version(song);
        let shared = Arc::new(Shared::default());
        shared
            .video_length_us
            .store((video.duration.max(0.) * 1e6) as u64, Ordering::SeqCst);
        shared.apart_us.store(
            ((video.duration - song.duration).max(0.) * 1e6) as i64,
            Ordering::SeqCst,
        );
        if let Some(ids) = &video.catalogue {
            *shared.known.lock().unwrap() = (ids.shift_parts.clone(), ids.other_shift);
        }
        #[cfg(test)]
        let opener = self.stream_opener.clone();
        let open: Opener = Box::new(move || {
            #[cfg(test)]
            if let Some(open) = opener {
                return open(&song);
            }
            crate::audio_file::decode_track(&song)
        });
        let helper = shared.clone();
        std::thread::spawn(move || run(helper, ring, open));
        self.lyrics.check = Some(Check {
            video_id: video.id.clone(),
            shared,
        });
    }

    /// A clear place found by the check: the pair's map learns it (on both versions, their
    /// copies in the queue, the song's library row).
    fn learn_lyrics_shift(
        &mut self,
        video_id: &str,
        (from, to, shift): (f64, f64, f64),
        shared: &Shared,
    ) {
        let Some(video) = self
            .queue
            .active
            .as_ref()
            .map(|a| &a.track)
            .filter(|t| t.id == video_id)
            .or_else(|| self.clock.left_behind.get(video_id))
            .cloned()
        else {
            return;
        };
        let Some(mut song) = video::other_version(&video) else {
            return;
        };
        let length = shared.song_length_us.load(Ordering::SeqCst) as f64 / 1e6;
        if length > 0. {
            song.duration = length;
        }
        let mut parts = video
            .catalogue
            .as_ref()
            .filter(|ids| {
                ids.shift_lengths
                    .is_some_and(|(a, _)| (a - video.duration).abs() <= 0.5)
            })
            .map(|ids| ids.shift_parts.clone())
            .unwrap_or_default();
        crate::shift_map::note(&mut parts, true, from, to, shift);
        self.lyrics.sought = false;
        *shared.known.lock().unwrap_or_else(|e| e.into_inner()) = (parts.clone(), Some(shift));
        self.keep_shift(&video, &mut song, Some(shift), parts);
        self.clock.dirty = true;
    }

    /// Whether the check listens for the playing video now and it played on from the last
    /// place found (`shift_map::lyrics_clock` holds the lit line in a scene only then).
    pub(super) fn lyrics_checking(&self, id: &str) -> bool {
        !self.lyrics.sought
            && self
                .lyrics
                .check
                .as_ref()
                .is_some_and(|c| c.video_id == id && !c.shared.gave_up.load(Ordering::SeqCst))
    }

    /// The lyrics' clock of the playing item at `position` (DESIGN part 20): the seconds to add
    /// to it, and whether they are known.
    pub(super) fn lyrics_now(&self, item: Option<&QueueItem>, position: f64) -> (f64, bool) {
        item.map_or((0., true), |item| {
            crate::shift_map::lyrics_clock(
                &item.track,
                position,
                self.lyrics_checking(&item.track.id),
            )
        })
    }

    /// `seek_lyrics`: the place of the playing item for `seconds` of its lyrics' clock (a song:
    /// the same; a video: the line's time moved back by the shift there).
    pub(super) fn lyrics_place(&self, seconds: f64) -> f64 {
        let Some(item) = self.queue.active.as_ref().or(self.loading.as_ref()) else {
            return seconds;
        };
        let now = self.lyrics_now(Some(item), self.position());
        crate::shift_map::video_place(&item.track, seconds, now).max(0.)
    }
}
