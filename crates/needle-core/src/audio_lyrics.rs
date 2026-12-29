//! The lyrics of a video follow its song's place (DESIGN part 20): the background check.
//!
//! A video with a known song shows the song's lyrics, on the song's clock: the video's place plus
//! the pair's shift there, from the pair's map of parts (`shift_map`), kept for good. Switches
//! grow the map; so does this check, once for a pair whose map is not whole yet:
//! - "Low data mode" off: the pair's WHOLE map at once, from the two sounds (the owner: "lyrics
//!   are slow and buggy"). The song's sound is read once (only while the video plays and no
//!   switch is on its way: it never takes a download from the player); the video's own sound
//!   once its download is whole (it downloads whole as it plays). A window of 8 s every 4 s
//!   along the video is found in the song, the place that plays first; each place found is in
//!   the map at once (a 3.5 min pair: about 0.3 s of work once the two are read).
//! - Low data mode on (for a song kept on the device only): it listens again every [`EVERY`] to
//!   what was just heard.
//!
//! For the lyrics a first match clearly the best is enough (`Verdict::for_lyrics`: another mix of
//! the song); such a rough place is held at the shift before it when within 0.25 s, so a line
//! never jumps between two near shifts. Its plugin calls wait behind the listener's. When the
//! song cannot be opened, or nothing is found, it is not tried again for the pair in this run.
//! The log says when it looked, what it found, and how long it took.
use super::*;
use crate::model::ShiftPart;
use crate::sound_place::{LISTEN, LISTEN_LEAST, RATE, find_near, piece_around};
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
/// The most of a version read whole for the map (seconds).
const WHOLE_MOST: f64 = 900.;
/// The whole map: a window every this many seconds along the video.
const STEP: f64 = 4.;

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
    /// The video's place now (µs): the whole map starts there.
    place_us: AtomicU64,
    /// The whole map is made: nothing more to look for.
    pub(super) done: AtomicBool,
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
    /// The next item whose lyrics were asked ahead.
    asked_ahead: Option<String>,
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

/// A whole version's sound as mono 8 kHz (at most [`WHOLE_MOST`] seconds), and its seconds.
///
/// `politely`: it reads only while the video plays and no switch is on its way, so it never
/// takes a download from the player or from a switch.
fn decode_all(
    mut source: Box<dyn Source + Send>,
    shared: &Shared,
    politely: bool,
) -> Option<Vec<f32>> {
    let channels = source.channels().max(1) as usize;
    let rate = source.sample_rate().max(1);
    let mut copier = crate::sound_place::Copier::default();
    let mut out = Vec::with_capacity((240. * RATE as f64) as usize);
    let most = (WHOLE_MOST * rate as f64) as u64;
    let mut frame = 0u64;
    'read: while frame < most {
        if frame.is_multiple_of(8192) {
            while politely && !shared.active.load(Ordering::SeqCst) {
                if shared.stop.load(Ordering::SeqCst) {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if shared.stop.load(Ordering::SeqCst) {
                return None;
            }
        }
        let mut sum = 0.;
        for _ in 0..channels {
            match source.next() {
                Some(x) => sum += x,
                None => break 'read,
            }
        }
        copier.frame_into(&mut out, frame, rate, sum / channels as f32);
        frame += 1;
    }
    Some(out)
}

/// The shift for the lyrics of what was heard from `end - LISTEN` to `end` (the video's time),
/// near each guess in turn, from the song's sound `song` (from its start); and whether it is an
/// exact place (else a first match clearly the best, good for the lyrics only).
fn lyrics_place(heard: &[f32], end: f64, song: &[f32], guesses: &[f64]) -> Option<(f64, bool)> {
    let mut tried: Vec<f64> = vec![];
    for &near in guesses {
        if tried.len() >= 3 || tried.iter().any(|t| (t - near).abs() < 10.) {
            continue;
        }
        tried.push(near);
        let (from, to) = piece_around(end + near);
        let (a, b) = (
            ((from.max(0.)) * RATE as f64) as usize,
            ((to.max(0.)) * RATE as f64) as usize,
        );
        let b = b.min(song.len());
        if a >= b {
            continue;
        }
        let verdict = find_near(heard, end, &song[a..b], a as f64 / RATE as f64, near);
        if let Some(shift) = verdict.for_lyrics() {
            return Some((
                shift,
                matches!(verdict, crate::sound_place::Verdict::Found { .. }),
            ));
        }
    }
    None
}

/// The guesses for a place: the shift found just before, the map's, the same second, the two
/// lengths' difference (an intro of its own longer than the search's reach).
fn guesses_at(shared: &Shared, end: f64, last: Option<f64>) -> Vec<f64> {
    let ids = {
        let known = shared.known.lock().unwrap_or_else(|e| e.into_inner());
        crate::model::CatalogueIds {
            shift_parts: known.0.clone(),
            other_shift: known.1,
            ..Default::default()
        }
    };
    let (map, _) = crate::shift_map::guesses(&ids, true, end);
    last.into_iter()
        .chain(map)
        .chain([0., -shared.apart()])
        .collect()
}

/// A shift this close to the one found just before is that one (DESIGN part 20: lyrics bear a
/// few tenths of a second; a line never jumps back and forth between two near shifts).
const SAME_FOR_LYRICS: f64 = 0.25;

/// An exact place is kept as it is (the switch lines up by it); a rough one this close to the
/// shift before is that one.
fn steady((shift, exact): (f64, bool), last: Option<f64>) -> f64 {
    match last {
        Some(last) if !exact && (shift - last).abs() < SAME_FOR_LYRICS => last,
        _ => shift,
    }
}

fn found(shared: &Shared, from: f64, to: f64, shift: f64) {
    shared
        .found
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((from, to, shift));
}

/// The helper. With the video's own sound to hand (its stream downloads whole as it plays,
/// "Low data mode" off): the pair's whole map at once, from the two sounds, the place that
/// plays first. Else: listen again every [`EVERY`] to what was just heard.
fn run(
    shared: Arc<Shared>,
    ring: Arc<crate::sound_place::HeardRing>,
    open: Opener,
    video: Option<Opener>,
    video_whole: Box<dyn Fn() -> bool + Send>,
    title: String,
) {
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
    // The listener's own calls first (the video's start).
    if !wait(Duration::from_millis(500)) {
        return;
    }
    let began = Instant::now();
    crate::logfile::info(format!("The lyrics' place of {title}: looked for"));
    shared.opens.fetch_add(1, Ordering::SeqCst);
    let source = match open() {
        Ok(source) => source,
        Err(error) => {
            crate::logfile::info(format!(
                "The lyrics' place of {title}: the song would not open ({error:#}); not again in this run"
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
    if let Some(video) = video {
        whole_map(&shared, source, video, &*video_whole, began, &title);
        return;
    }
    listen(&shared, &ring, source, &wait, &title);
}

/// The pair's whole map from the two sounds: a window of [`LISTEN`] every [`STEP`] along the
/// video, from the place that plays (forward, then the start), each found handed over at once.
fn whole_map(
    shared: &Shared,
    song: Box<dyn Source + Send>,
    video: Opener,
    video_whole: &dyn Fn() -> bool,
    began: Instant,
    title: &str,
) {
    let Some(song) = decode_all(song, shared, true) else {
        return;
    };
    shared.read_ms.fetch_add(
        (song.len() as f64 / RATE as f64 * 1000.) as u64,
        Ordering::SeqCst,
    );
    let read = began.elapsed();
    // The video's own sound once it is whole on the device (it downloads whole as it plays):
    // read from there, never pulling its download away from the player.
    while !video_whole() {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let Some(video) = video().ok().and_then(|v| decode_all(v, shared, false)) else {
        return;
    };
    let video_seconds = video.len() as f64 / RATE as f64;
    let at = shared.place_us.load(Ordering::SeqCst) as f64 / 1e6;
    let Some((windows, hits)) = places(&video, &song, at, shared, &mut |from, to, shift| {
        found(shared, from, to, shift)
    }) else {
        return;
    };
    shared.done.store(true, Ordering::SeqCst);
    crate::logfile::info(format!(
        "The lyrics' place of {title}: the whole map, {hits} of {windows} places found, in {} ms ({:.0} s of the song read in {} ms, {video_seconds:.0} s of the video)",
        began.elapsed().as_millis(),
        song.len() as f64 / RATE as f64,
        read.as_millis()
    ));
    if hits == 0 {
        shared.gave_up.store(true, Ordering::SeqCst);
    }
}

/// The places of the video's sound `video` in the song's `song` (both mono 8 kHz from their
/// starts): a window of [`LISTEN`] every [`STEP`], from `at` forward, then from the start. Each
/// place found is given to `each` (heard from, heard to, the shift) at once. How many windows,
/// and how many found (`None`: stopped).
fn places(
    video: &[f32],
    song: &[f32],
    at: f64,
    shared: &Shared,
    each: &mut dyn FnMut(f64, f64, f64),
) -> Option<(usize, usize)> {
    let window = (LISTEN * RATE as f64) as usize;
    let step = (STEP * RATE as f64) as usize;
    let mut ends: Vec<usize> = (window..=video.len()).step_by(step).collect();
    let first = ends
        .iter()
        .position(|&e| e as f64 / RATE as f64 >= at)
        .unwrap_or(0);
    ends.rotate_left(first);
    let (mut last, mut hits) = (None, 0);
    for end in &ends {
        if shared.stop.load(Ordering::SeqCst) {
            return None;
        }
        shared.checks.fetch_add(1, Ordering::SeqCst);
        let end_s = *end as f64 / RATE as f64;
        let heard = &video[end - window..*end];
        // Back at the start after the end: the shift found just before is not a neighbour.
        if end_s < at && end_s - LISTEN < STEP {
            last = None;
        }
        let guesses = guesses_at(shared, end_s, last);
        if let Some(place) = lyrics_place(heard, end_s, song, &guesses) {
            let shift = steady(place, last);
            last = Some(shift);
            hits += 1;
            each(end_s - LISTEN, end_s, shift);
        }
    }
    Some((ends.len(), hits))
}

/// Listen again every [`EVERY`] to what was just heard (Low data mode: the video's sound is not
/// read ahead).
fn listen(
    shared: &Shared,
    ring: &crate::sound_place::HeardRing,
    source: Box<dyn Source + Send>,
    wait: &dyn Fn(Duration) -> bool,
    title: &str,
) {
    let mut copy = SongCopy {
        source,
        from: 0.,
        samples: vec![],
        frame: 0,
        copier: Default::default(),
        ended: false,
    };
    // The end of what was checked last (paused: the same; not again).
    let (mut last_end, mut misses, mut last) = (None::<f64>, 0, None::<f64>);
    loop {
        if shared.active.load(Ordering::SeqCst)
            && let Some((end, heard)) = ring.last(LISTEN)
            && heard.len() as f64 >= LISTEN_LEAST * RATE as f64
            && last_end.is_none_or(|before| (end - before).abs() >= 1.)
        {
            last_end = Some(end);
            shared.checks.fetch_add(1, Ordering::SeqCst);
            let mut shift = None;
            let mut tried: Vec<f64> = vec![];
            for near in guesses_at(shared, end, last) {
                if tried.len() >= 3 || tried.iter().any(|t| (t - near).abs() < 10.) {
                    continue;
                }
                tried.push(near);
                let (from, to) = piece_around(end + near);
                if to <= 0. {
                    continue;
                }
                let Some((piece_from, piece)) = copy.piece(from, to, shared) else {
                    continue;
                };
                let verdict = find_near(&heard, end, piece, piece_from, near);
                if let Some(found) = verdict.for_lyrics() {
                    shift = Some((
                        found,
                        matches!(verdict, crate::sound_place::Verdict::Found { .. }),
                    ));
                    break;
                }
            }
            match shift {
                Some(place) => {
                    if last.is_none() {
                        crate::logfile::info(format!(
                            "The lyrics' place of {title}: found by listening ({:+.2} s)",
                            place.0
                        ));
                    }
                    let shift = steady(place, last);
                    (last, misses) = (Some(shift), 0);
                    found(shared, end - LISTEN, end, shift);
                }
                None => {
                    misses += 1;
                    if last.is_none() && misses >= TRIES {
                        crate::logfile::info(format!(
                            "The lyrics' place of {title}: none found by listening; not again in this run"
                        ));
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

/// The pair's map on the video covers most of it already (kept from an earlier play): nothing
/// to look for.
fn map_is_whole(video: &Track) -> bool {
    let Some(ids) = video.catalogue.as_ref() else {
        return false;
    };
    let fits = ids
        .shift_lengths
        .is_some_and(|(this, _)| (this - video.duration).abs() <= 0.5);
    let covered: f64 = ids
        .shift_parts
        .iter()
        .map(|p| (p.to - p.from).max(0.))
        .sum();
    fits && video.duration > 0. && covered >= 0.8 * video.duration.min(ids.other_length.max(1.))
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
        (heard == active.track.id).then(|| ((*active.track).clone(), ring))
    }

    /// Each tick: what the check found goes into the pair's map; the check starts for a video
    /// that needs it, and stops when its pair no longer plays.
    pub(super) fn lyrics_tick(&mut self) {
        // The next item's lyrics, asked ahead (once; LRCLIB's answer is kept on disk, so the
        // app's own call for it at its start is quick).
        let next = self
            .queue
            .staged
            .front()
            .or(self.queue.pending.front())
            .map(|i| i.track.clone());
        if let Some(next) = next
            && self.lyrics.asked_ahead.as_deref() != Some(next.id.as_str())
        {
            self.lyrics.asked_ahead = Some(next.id.clone());
            let library = self.library.clone();
            std::thread::spawn(move || {
                crate::plugin_calls::set_why(crate::plugin_calls::Why::Ahead);
                let online = library.settings().is_ok_and(|s| s.online_media);
                let _ = crate::media::lyrics(&library, &next, online, None);
            });
        }
        // A new playing item: its pair's map kept beside the library, when it has none.
        let active = self.queue.active.as_ref().map(|a| a.track.id.clone());
        if active != self.lyrics.filled {
            self.lyrics.filled = active;
            let library = self.library.clone();
            if let Some(item) = self.queue.active.as_mut()
                && crate::shift_map::fill_shared(&library, &mut item.track)
            {
                self.queue.touch();
                self.clock.dirty = true;
            }
        }
        if let Some(check) = self.lyrics.check.as_ref() {
            let found =
                std::mem::take(&mut *check.shared.found.lock().unwrap_or_else(|e| e.into_inner()));
            let (id, shared) = (check.video_id.clone(), check.shared.clone());
            shared
                .place_us
                .store((self.position().max(0.) * 1e6) as u64, Ordering::SeqCst);
            if !found.is_empty() {
                self.learn_lyrics_shift(&id, &found, &shared);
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
        if self.lyrics.given_up.contains(&video.id) || map_is_whole(&video) {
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
        shared
            .place_us
            .store((self.position().max(0.) * 1e6) as u64, Ordering::SeqCst);
        #[cfg(test)]
        let opener = self.stream_opener.clone();
        let title = video.title.clone();
        let open: Opener = Box::new(move || {
            #[cfg(test)]
            if let Some(open) = opener {
                return open(&song);
            }
            crate::audio_file::decode_track(&song)
        });
        // The video's own sound, to make the whole map at once: not with Low data mode on (it
        // would read the video ahead of where it plays).
        let video_sound = (!crate::video_quality::low_data())
            .then(|| self.own_opener(&video.id))
            .flatten();
        let helper = shared.clone();
        let video_track = video.clone();
        let video_whole: Box<dyn Fn() -> bool + Send> =
            Box::new(move || !crate::sources::downloading(&video_track));
        std::thread::spawn(move || run(helper, ring, open, video_sound, video_whole, title));
        self.lyrics.check = Some(Check {
            video_id: video.id.clone(),
            shared,
        });
    }

    /// Places found by the check: the pair's map learns them (on both versions, their copies in
    /// the queue, the song's library row, beside the library), in one write.
    fn learn_lyrics_shift(&mut self, video_id: &str, found: &[(f64, f64, f64)], shared: &Shared) {
        let Some(video) = self
            .queue
            .active
            .as_ref()
            .map(|a| &*a.track)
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
        for &(from, to, shift) in found {
            crate::shift_map::note(&mut parts, true, from, to, shift);
        }
        let Some(&(.., shift)) = found.last() else {
            return;
        };
        self.lyrics.sought = false;
        *shared.known.lock().unwrap_or_else(|e| e.into_inner()) = (parts.clone(), Some(shift));
        self.keep_shift(&video, &mut song, Some(shift), parts);
        self.clock.dirty = true;
    }

    /// The lyrics' clock of the playing item at `position` (DESIGN part 20): the seconds to add
    /// to it, and whether they are known.
    pub(super) fn lyrics_now(&self, item: Option<&QueueItem>, position: f64) -> (f64, bool) {
        item.map_or((0., true), |item| {
            crate::shift_map::lyrics_clock(&item.track, position, self.lyrics.sought)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound_place::{Verdict, recording};

    /// Another mix of the song (the video's sound has the song's loudness but not its waveform:
    /// its sign turns every 1 ms; a steady hiss; 3 s of its own first): the switch's search is
    /// not sure (its fine step fails), the first match is clearly the best; the lyrics get the
    /// shift (to 0.05 s).
    #[test]
    fn another_mix_gets_a_shift_for_the_lyrics() {
        let song = recording(60., 131);
        let mut video = recording(3., 132);
        let mut state = 7u64;
        let mut hiss = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as f64 / (1u64 << 31) as f64) as f32 * 2. - 1.
        };
        video.extend(song.iter().enumerate().map(|(i, x)| {
            let sign = if (i / 8) % 2 == 0 { 1. } else { -1. };
            x * sign * 0.8 + 0.05 * hiss()
        }));
        let end = 30.;
        let heard = &video[((end - LISTEN) * RATE as f64) as usize..(end * RATE as f64) as usize];
        let (from, to) = piece_around(end - 3.);
        let piece =
            &song[(from * RATE as f64) as usize..((to * RATE as f64) as usize).min(song.len())];
        let strict = find_near(heard, end, piece, from, -3.);
        println!("the switch's search: {strict:?}");
        assert!(
            matches!(strict, Verdict::NotSure { .. }),
            "another mix: the switch is not sure ({strict:?})"
        );
        let (shift, exact) =
            lyrics_place(heard, end, &song, &[0., -3.]).expect("a shift for the lyrics");
        assert!(!exact, "a rough place, for the lyrics only");
        assert!((shift + 3.).abs() < 0.05, "{shift}");
    }

    /// The whole map of a pair of 3.5 min (the video has a 5 s intro of its own): every place
    /// found, and how long it takes (the two sounds already read).
    #[test]
    fn the_whole_map_of_a_pair() {
        let song = recording(210., 133);
        let mut video = recording(5., 134);
        video.extend_from_slice(&song);
        video.extend(recording(3., 135));
        let shared = Shared::default();
        shared.apart_us.store(8_000_000, Ordering::SeqCst);
        let began = Instant::now();
        let mut found = vec![];
        let (windows, hits) = places(&video, &song, 60., &shared, &mut |from, to, shift| {
            found.push((from, to, shift));
        })
        .unwrap();
        println!(
            "the whole map of a 3.5 min pair: {hits} of {windows} places in {} ms (this build)",
            began.elapsed().as_millis()
        );
        assert!(hits + 3 >= windows, "{hits} of {windows}");
        assert!(
            found
                .iter()
                .filter(|f| f.1 > 13.)
                .all(|f| (f.2 + 5.).abs() < 0.01),
            "{found:?}"
        );
        // The place that plays first.
        assert!(found[0].1 >= 60., "{:?}", found[0]);
    }
}
