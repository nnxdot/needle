//! The switch between a song and its music video, inside the engine: no silence, no hard cut.
//!
//! A song that has another version plays through a [`Switch`]. At a switch the version heard
//! goes on while a helper thread opens the other one (its link, its first parts), puts it at its
//! start place, and decodes ahead into a buffer ([`prepare`]). The worker then hands that sound
//! to the switch ([`SwitchControl::hand`]). On the output's own thread the switch lines the two
//! up (the same second when the two are the same length, else the other one's beginning), and
//! blends them in [`BLEND`] seconds with an equal-power curve. The old sound is then dropped (its
//! stream closes) and the other one plays on as the song did, read straight from its decoder
//! again. The output is never restarted, so nothing else in the chain (the sound tools, the
//! speed, the crossfade, the queue on the output) notices.
//!
//! A second press before the blend drops the other sound (the version heard never stopped); a
//! press during the blend turns it round.
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, TrySendError};
use rodio::{Source, source::UniformSourceIterator};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

type Boxed = Box<dyn Source + Send>;
/// A place this close to the other version's end, or past it, is one it does not have for a
/// switch (it would end at once): no switch (DESIGN part 21).
pub const END_MARGIN: f64 = 1.;
/// Opens a version's sound (on the helper thread).
pub type Opener = Box<dyn FnOnce() -> Result<Boxed> + Send>;

/// What was heard, for the place by sound: the copy the output keeps of what it played, and
/// the playing version's own sound (for when that copy holds too little: just after a switch
/// or a seek).
#[derive(Default)]
pub struct Listened {
    pub ring: Option<Arc<crate::sound_place::HeardRing>>,
    pub own: Option<Opener>,
}

/// How long the two sounds blend, in seconds.
pub const BLEND: f64 = 0.3;
/// How much of the other version is decoded before it counts as ready, in seconds.
const READY: f64 = 0.5;
/// How far ahead the helper decodes, in seconds (the hold for a picture and a slow start wait in
/// it).
const AHEAD: f64 = 12.;
/// Samples in one piece handed from the helper.
const CHUNK: usize = 2048;

const IDLE: u8 = 0;
const ALIGNING: u8 = 1;
const BLENDING: u8 = 2;

/// Where a switch is, as the output's thread last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Nothing handed over (or it ended).
    Idle,
    /// Handed over, waiting for the start place.
    Aligning,
    /// The two sounds blend.
    Blending,
}

/// What the worker and the output's thread share for one playing song.
pub struct SwitchControl {
    /// The sound's shape on the output (the other version is made the same).
    pub channels: u16,
    pub rate: u32,
    slot: Mutex<Option<Incoming>>,
    /// The other version wanted now (its number; 0 for none): any other is let go.
    wanted: AtomicU64,
    /// The blend goes to the other version (else back).
    toward: AtomicBool,
    phase: AtomicU8,
    /// The last switch that ended on the other version, and the last that went back.
    completed: AtomicU64,
    returned: AtomicU64,
    /// Seconds from the place the output counts to the heard version's own place, in µs.
    offset_us: AtomicI64,
    /// The blend's length in frames (tests may make it longer).
    blend_frames: AtomicU64,
    /// What the output just played (a cheap copy), for the place found by sound. Made when the
    /// song starts playing (`listen`), on the worker's thread (never on the output's).
    pub heard: std::sync::OnceLock<Arc<crate::sound_place::HeardRing>>,
}

impl SwitchControl {
    pub fn new(channels: u16, rate: u32) -> Arc<Self> {
        let rate = rate.max(1);
        Arc::new(Self {
            channels: channels.max(1),
            rate,
            slot: Mutex::new(None),
            wanted: AtomicU64::new(0),
            toward: AtomicBool::new(true),
            phase: AtomicU8::new(IDLE),
            completed: AtomicU64::new(0),
            returned: AtomicU64::new(0),
            offset_us: AtomicI64::new(0),
            blend_frames: AtomicU64::new((BLEND * rate as f64).round() as u64),
            heard: std::sync::OnceLock::new(),
        })
    }

    /// The song plays: keep a copy of what it plays (512 KB, the last 16 s).
    pub fn listen(&self) -> Arc<crate::sound_place::HeardRing> {
        self.heard.get_or_init(Default::default).clone()
    }

    /// Give the output the other version (ready: see [`Prepared::ready`]); it blends in at its
    /// start place.
    pub fn hand(&self, prepared: &mut Prepared) {
        let Some(mut incoming) = prepared.incoming.take() else {
            return;
        };
        // Its start, as the helper settled it once it was open.
        incoming.same_place = prepared.shared.same_place.load(Ordering::SeqCst);
        incoming.frame = prepared.shared.start_frame.load(Ordering::SeqCst);
        incoming.shift = prepared.shared.shift_frames.load(Ordering::SeqCst);
        self.toward.store(true, Ordering::SeqCst);
        self.wanted.store(incoming.number, Ordering::SeqCst);
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(incoming);
    }

    /// Drop the other version, whatever it is doing: before the blend it is let go; in the blend
    /// it blends back.
    pub fn cancel(&self) {
        self.wanted.store(0, Ordering::SeqCst);
        self.toward.store(false, Ordering::SeqCst);
        *self.slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Turn the blend round (to the other version, or back).
    pub fn set_toward(&self, other: bool) {
        self.toward.store(other, Ordering::SeqCst);
    }

    pub fn phase(&self) -> Phase {
        match self.phase.load(Ordering::SeqCst) {
            ALIGNING => Phase::Aligning,
            BLENDING => Phase::Blending,
            _ => Phase::Idle,
        }
    }

    /// The switch `number` ended on the other version.
    pub fn completed(&self, number: u64) -> bool {
        self.completed.load(Ordering::SeqCst) == number
    }

    /// The switch `number` blended back.
    pub fn returned(&self, number: u64) -> bool {
        self.returned.load(Ordering::SeqCst) == number
    }

    /// Seconds to add to the place the output counts to get the heard version's own place (0
    /// until a switch to a version of another length).
    pub fn offset(&self) -> f64 {
        self.offset_us.load(Ordering::SeqCst) as f64 / 1e6
    }

    #[cfg(test)]
    pub(crate) fn set_blend(&self, seconds: f64) {
        self.blend_frames.store(
            (seconds * self.rate as f64).round() as u64,
            Ordering::SeqCst,
        );
    }
}

enum Msg {
    Samples(Vec<f32>),
    /// The decoder itself, after the last piece: the output reads it straight again.
    Source(Boxed),
}

#[derive(Default)]
enum Status {
    #[default]
    Opening,
    Ready,
    Failed(Option<anyhow::Error>),
}

struct Shared {
    status: Mutex<Status>,
    /// Hand the decoder back after the piece being made.
    stop: AtomicBool,
    /// The helper has sent everything it will (the decoder is in the pieces).
    finished: AtomicBool,
    /// Where it starts, as the helper settled it once open: lined up with the heard version's
    /// place (else its beginning), and its first frame.
    same_place: AtomicBool,
    start_frame: AtomicU64,
    /// Its real length once open, in µs (0: the stream did not say).
    length_us: AtomicU64,
    /// Lined up at the heard version's place plus this many frames (a shift found by sound,
    /// or kept); 0 for the same second.
    shift_frames: AtomicI64,
    /// The shift in seconds when one was found or used, and how the search went.
    found: Mutex<Option<f64>>,
    searched: Mutex<Option<crate::sound_place::Verdict>>,
    /// A clear match by sound: the shift, for what was heard from .0 to .1 (the heard
    /// version's time), for the pair's map (`shift_map::note`).
    checked: Mutex<Option<(f64, f64, f64)>>,
    /// When it was found.
    checked_at: Mutex<Option<std::time::Instant>>,
    /// A kept shift that did not fit the opened stream (to be thrown away).
    kept_wrong: AtomicBool,
    /// Its stream opened (the source gave a link, and the link answered).
    opened: AtomicBool,
    /// The place mapped to it is at or past its real end (a video's outro has no place in its
    /// song): it has ended there.
    past_end: AtomicBool,
}

/// Where the other version starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// At this second, lined up with the heard version (the two are the same length).
    Same(f64),
    /// At its beginning (the lengths differ).
    Beginning,
    /// Decided once it is open, from its REAL length (the listed one, `guess`, only when the
    /// stream does not say): at `at` when it is within 2 s of `length` (the heard version's
    /// real length); else at the place found by sound (DESIGN part 16, when what was heard is
    /// given); else at its beginning.
    Decide { at: f64, length: f64, guess: f64 },
    /// Shifts kept from earlier switches (DESIGN part 20), when the opened stream is still
    /// `other_length` long (±0.5 s; else as `Decide`): only first guesses. The place is checked
    /// by sound at THIS place, near `shift`, then near `also`, then near the same second; the
    /// first clear match is used. Not sure: `at + unsure` (never the same second while a shift
    /// is known; never before what was heard, DESIGN part 21; past its end: no switch; before
    /// its start: its beginning).
    ///
    /// `shift` is the best guess: the shift of this item's last switch in this play (turned
    /// round), else the map's part here or nearest, else an old kept shift. `unsure`: the same,
    /// held so the other is not put before what was heard (`shift_map::unsure_shift`).
    /// `exact`: the way back right after a switch, by the same mapping, with no search.
    Kept {
        at: f64,
        shift: f64,
        also: Option<f64>,
        unsure: f64,
        exact: bool,
        length: f64,
        other_length: f64,
        guess: f64,
    },
}

/// The other version, opening and decoding ahead on a helper thread.
pub struct Prepared {
    number: u64,
    shared: Arc<Shared>,
    incoming: Option<Incoming>,
    /// When it was asked for.
    began: std::time::Instant,
}

/// Tests: the time line of a switch (each step's name, when it happened), while it is on.
#[cfg(test)]
pub(crate) mod timeline {
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };
    use std::time::Instant;
    pub(crate) static ON: AtomicBool = AtomicBool::new(false);
    pub(crate) static MARKS: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());
    pub(crate) fn mark(what: impl Into<String>) {
        if ON.load(Ordering::SeqCst) {
            MARKS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((Instant::now(), what.into()));
        }
    }
}
/// A step of a switch, for the tests' time line (nothing in a real build).
#[cfg(test)]
pub(crate) use timeline::mark;
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn mark(_: &str) {}

/// How long a switch waits for the other version's stream to open before it gives up (the
/// playing version goes on meanwhile). Opening is the source's answer for the link and the
/// link's first answer: under 3 s on a steady network, but a fast phone line that is not steady
/// has requests of 3 to 10 s, and the link may wait for a call under way. A server that is off
/// would otherwise be asked again for as long as a dropped song would be (made for a phone's
/// Wi-Fi asleep in the middle of a song), which a switch does not need.
pub const OPEN_LIMIT: Duration = Duration::from_secs(15);

/// What a preparation came to.
pub enum Readiness {
    Opening,
    Ready,
    Failed(anyhow::Error),
}

impl Prepared {
    pub fn number(&self) -> u64 {
        self.number
    }

    /// Once ready: the shift it is lined up by (found by sound, or kept), in seconds.
    pub fn shift(&self) -> Option<f64> {
        *self.shared.found.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Once ready: what the search by sound said, when it ran.
    pub fn searched(&self) -> Option<crate::sound_place::Verdict> {
        *self
            .shared
            .searched
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Once ready: where it starts, in seconds of its own time.
    pub fn start(&self, rate: u32) -> f64 {
        self.shared.start_frame.load(Ordering::SeqCst) as f64 / rate.max(1) as f64
    }

    /// Once ready: what the check by sound found (heard from, heard to, the shift), when it
    /// found a clear place.
    pub fn checked(&self) -> Option<(f64, f64, f64)> {
        *self
            .shared
            .checked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Seconds since the check by sound found its place (0 when it did not).
    pub fn checked_ago(&self) -> f64 {
        self.shared
            .checked_at
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map_or(0., |at| at.elapsed().as_secs_f64())
    }

    /// Once ready: a kept shift did not fit (throw it away).
    pub fn kept_wrong(&self) -> bool {
        self.shared.kept_wrong.load(Ordering::SeqCst)
    }

    /// Once ready: it is lined up with the heard version's place (else it starts at its
    /// beginning).
    pub fn same_place(&self) -> bool {
        self.shared.same_place.load(Ordering::SeqCst)
    }

    /// Once ready: its real length, when its stream said one.
    pub fn length(&self) -> Option<f64> {
        let us = self.shared.length_us.load(Ordering::SeqCst);
        (us > 0).then(|| us as f64 / 1e6)
    }

    /// Once ready: the place mapped to it is past its real end (it has ended there).
    pub fn past_end(&self) -> bool {
        self.shared.past_end.load(Ordering::SeqCst)
    }

    /// Whether the other version is ready to blend in (or why it cannot start). A stream that
    /// has not opened within `limit` cannot start.
    pub fn ready_within(&self, limit: Duration) -> Readiness {
        match self.ready() {
            Readiness::Opening
                if !self.shared.opened.load(Ordering::SeqCst) && self.began.elapsed() > limit =>
            {
                // Let it go: the helper ends once its stream answers or gives up.
                self.shared.stop.store(true, Ordering::SeqCst);
                Readiness::Failed(anyhow::anyhow!(
                    "Its stream did not open within {} s",
                    limit.as_secs()
                ))
            }
            other => other,
        }
    }

    /// Whether the other version is ready to blend in (or why it cannot start).
    pub fn ready(&self) -> Readiness {
        let mut status = self.shared.status.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *status {
            Status::Opening => Readiness::Opening,
            Status::Ready => Readiness::Ready,
            Status::Failed(error) => Readiness::Failed(
                error
                    .take()
                    .unwrap_or_else(|| anyhow::anyhow!("It could not start")),
            ),
        }
    }
}

/// Open the other version on a helper thread (`open`), put it at its start place (`start`;
/// decided once open when its length was not known), make it `channels` × `rate` with its own
/// `gain`, and decode ahead.
pub fn prepare(
    number: u64,
    open: Box<dyn FnOnce() -> Result<Boxed> + Send>,
    start: Start,
    channels: u16,
    rate: u32,
    gain: f32,
) -> Prepared {
    prepare_listening(
        number,
        open,
        start,
        channels,
        rate,
        gain,
        Listened::default(),
    )
}

/// `prepare`, with what the output just played (`heard`): when the lengths differ, the place is
/// looked for by sound (see `crate::sound_place`).
pub fn prepare_listening(
    number: u64,
    open: Box<dyn FnOnce() -> Result<Boxed> + Send>,
    start: Start,
    channels: u16,
    rate: u32,
    gain: f32,
    listened: Listened,
) -> Prepared {
    let Listened {
        ring: heard,
        own: heard_own,
    } = listened;
    let channels = channels.max(1);
    let rate = rate.max(1);
    let per_second = rate as usize * channels as usize;
    let capacity = (AHEAD * per_second as f64 / CHUNK as f64).ceil() as usize;
    let (tx, rx) = crossbeam_channel::bounded(capacity.max(4));
    let shared = Arc::new(Shared {
        status: Mutex::new(Status::Opening),
        stop: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        same_place: AtomicBool::new(false),
        start_frame: AtomicU64::new(0),
        length_us: AtomicU64::new(0),
        shift_frames: AtomicI64::new(0),
        found: Mutex::new(None),
        searched: Mutex::new(None),
        checked: Mutex::new(None),
        checked_at: Mutex::new(None),
        kept_wrong: AtomicBool::new(false),
        opened: AtomicBool::new(false),
        past_end: AtomicBool::new(false),
    });
    // Settled by the helper once open (see `SwitchControl::hand`).
    let incoming = Incoming {
        number,
        rx,
        shared: shared.clone(),
        buffer: VecDeque::new(),
        source: None,
        same_place: false,
        frame: 0,
        shift: 0,
        sub: 0,
        channels,
    };
    let helper = shared.clone();
    std::thread::spawn(move || {
        let mut source = match open() {
            Ok(source) => {
                mark("opened");
                helper.opened.store(true, Ordering::SeqCst);
                source
            }
            Err(error) => {
                *helper.status.lock().unwrap_or_else(|e| e.into_inner()) =
                    Status::Failed(Some(error));
                return;
            }
        };
        // Its real length (a fragmented MP4's from its index): it decides the start place
        // when its length was not known before.
        let length = source
            .total_duration()
            .map(|d| d.as_secs_f64())
            .filter(|l| l.is_finite() && *l > 0.);
        if let Some(length) = length {
            helper
                .length_us
                .store((length * 1e6).round() as u64, Ordering::SeqCst);
        }
        // At `at + shift` of the other; before its start: its start (a place it does not have,
        // as in a video's extra intro).
        let shifted = |at: f64, shift: f64| {
            if at + shift < 0. {
                (false, 0., shift)
            } else {
                (true, at + shift, shift)
            }
        };
        // What was heard, to compare: the copy of what left the output; when it holds too
        // little (just after a switch or a seek), the playing version's own sound before `at`
        // (its stream is here, or its file: no request).
        let own = std::cell::Cell::new(heard_own);
        let heard_at = |at: f64| -> Option<(f64, Vec<f32>)> {
            if let Some(ring) = &heard
                && let Some(got) = ring_heard(ring, &helper, own_given(&own))
            {
                return Some(got);
            }
            let open = own.take()?;
            let looked = std::time::Instant::now();
            let got = own_heard(open, at);
            crate::logfile::info(format!(
                "What was heard, from the playing version itself: {:.1} s in {} ms",
                got.as_ref()
                    .map_or(0., |(_, s)| s.len() as f64 / RATE_8K as f64),
                looked.elapsed().as_millis()
            ));
            got
        };
        // The place by sound, near each guessed shift in turn (then near the same second): the
        // first clear match. `None` when no search found one.
        let look = |at: f64, guesses: &[f64], source: &mut Boxed| {
            let (end, heard) = heard_at(at)?;
            let mut tried: Vec<f64> = vec![];
            for near in guesses.iter().copied().chain([0.]) {
                if tried.len() >= 3 || tried.iter().any(|t| (t - near).abs() < 10.) {
                    continue;
                }
                tried.push(near);
                let looked = std::time::Instant::now();
                let verdict = search(end, &heard, source, near);
                *helper.searched.lock().unwrap_or_else(|e| e.into_inner()) = verdict.map(|v| v.0);
                crate::logfile::info(format!(
                    "The place by sound (near {near:+.1} s): {:?} in {} ms",
                    verdict.map(|v| v.0),
                    looked.elapsed().as_millis()
                ));
                match verdict {
                    Some((crate::sound_place::Verdict::Found { shift, .. }, end)) => {
                        *helper.checked.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((end - crate::sound_place::LISTEN, end, shift));
                        *helper.checked_at.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(std::time::Instant::now());
                        return Some(shifted(end, shift));
                    }
                    // Too little heard: no search can tell.
                    None => return None,
                    Some(_) => {}
                }
            }
            None
        };
        let decide = |at: f64, heard_length: f64, guess: f64, source: &mut Boxed| {
            let real = length.or((guess > 0.).then_some(guess));
            if real.is_some_and(|l| crate::video::same_length(l, heard_length)) {
                return (true, at.max(0.), 0.);
            }
            // The lengths differ: the place by sound, when what was heard is given. Not sure
            // where (DESIGN part 16, changed 2026-11-23): the same second, held inside the other
            // version; its beginning only when it has no such second. A later switch on the pair
            // searches again; a found shift is kept.
            // Near the same second first, then near the two lengths' difference (an intro or a
            // scene longer than the search's reach, as the owner's 17 s).
            let apart = real.map_or(0., |l| l - heard_length);
            // With the same second past its end it has no such place: no switch (DESIGN part
            // 21: never its beginning).
            look(at, &[0., apart], source).unwrap_or((true, at.max(0.), 0.))
        };
        let (same_place, start, shift) = match start {
            Start::Same(at) => (true, at.max(0.), 0.),
            Start::Beginning => (false, 0., 0.),
            Start::Decide {
                at,
                length: heard_length,
                guess,
            } => decide(at, heard_length, guess, &mut source),
            Start::Kept {
                at,
                shift,
                also,
                exact,
                length: heard_length,
                other_length,
                guess,
                unsure,
            } => {
                if length.is_some_and(|l| (l - other_length).abs() <= 0.5) {
                    if exact {
                        // Back right after a switch: the mapping the two were lined up by a
                        // moment ago, turned round (no search; nothing adds up over presses).
                        mark("the way back, by the last switch");
                        shifted(at, shift)
                    } else {
                        // A kept shift is only a first guess: checked by sound at this place
                        // (the owner: a +17 s found late in the song took the video 19 s ahead
                        // at 0:07). Not sure: the best guess, never the same second while a
                        // shift is known (the owner: quick presses "break it").
                        let guesses: Vec<f64> = [Some(shift), also].into_iter().flatten().collect();
                        look(at, &guesses, &mut source).unwrap_or_else(|| shifted(at, unsure))
                    }
                } else {
                    helper.kept_wrong.store(true, Ordering::SeqCst);
                    decide(at, heard_length, guess, &mut source)
                }
            }
        };
        mark("place settled");
        // A place is always held inside the other version's REAL length: at its end or past
        // it (within [`END_MARGIN`]: it would end at once), it has no such place and the switch
        // does not happen (DESIGN part 21: the playing version goes on); before its start it
        // starts at its beginning (see `Start::Kept`).
        if same_place
            && let Some(real) = length
            && start >= real - END_MARGIN
        {
            mark("past its end");
            if shift != 0. {
                *helper.found.lock().unwrap_or_else(|e| e.into_inner()) = Some(shift);
            }
            helper.past_end.store(true, Ordering::SeqCst);
            helper.finished.store(true, Ordering::SeqCst);
            *helper.status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Ready;
            return;
        }
        if shift != 0. {
            *helper.found.lock().unwrap_or_else(|e| e.into_inner()) = Some(shift);
        }
        helper.same_place.store(same_place, Ordering::SeqCst);
        helper
            .shift_frames
            .store((shift * rate as f64).round() as i64, Ordering::SeqCst);
        helper
            .start_frame
            .store((start * rate as f64).round() as u64, Ordering::SeqCst);
        #[cfg(test)]
        mark(format!("seek to {start:.1} s"));
        if (start > 0.05 || heard.is_some())
            && let Err(error) = source.try_seek(Duration::from_secs_f64(start))
        {
            *helper.status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Failed(Some(
                anyhow::anyhow!("The other version could not go to its place: {error}"),
            ));
            return;
        }
        mark("at its place");
        let shaped: Boxed = Box::new(UniformSourceIterator::new(source, channels, rate));
        let mut source: Boxed = Box::new(shaped.amplify(gain));
        decode_ahead(
            &mut source,
            &tx,
            &helper,
            (READY * per_second as f64) as usize,
        );
        // Hand the decoder back, so the output reads it straight once the pieces are played.
        helper.finished.store(true, Ordering::SeqCst);
        if send(&tx, Msg::Source(source)).is_err() {
            // Let go: the decoder (and its stream) closes here.
        }
        let mut status = helper.status.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*status, Status::Opening) {
            *status = Status::Ready;
        }
    });
    Prepared {
        number,
        shared,
        incoming: Some(incoming),
        began: std::time::Instant::now(),
    }
}

/// How many searches by sound ran (tests: a kept shift makes none).
#[cfg(test)]
pub(crate) static SEARCHES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Look for the place by sound: what was heard last against the other version's piece round
/// the same second. Waits up to 2 s for enough to be heard when a little is missing (and not
/// when it does not grow, as while paused). The verdict, and where what was heard ends (its own
/// time); `None` when too little was heard or the piece could not be read.
const RATE_8K: u32 = crate::sound_place::RATE;

/// Whether the playing version's own sound is there to compare (see `own_heard`).
fn own_given(own: &std::cell::Cell<Option<Opener>>) -> bool {
    let given = own.take();
    let some = given.is_some();
    own.set(given);
    some
}

/// What the output played (the copy it keeps), when it holds enough to compare: its end (the
/// heard version's time) and its samples. Just short of enough with no other way: wait for it,
/// at most 2 s.
fn ring_heard(
    ring: &crate::sound_place::HeardRing,
    shared: &Shared,
    other_way: bool,
) -> Option<(f64, Vec<f32>)> {
    use crate::sound_place::{LISTEN, LISTEN_LEAST, RATE};
    let heard_seconds = |ring: &crate::sound_place::HeardRing| {
        ring.last(LISTEN)
            .map_or(0., |(_, s)| s.len() as f64 / RATE as f64)
    };
    let waited = std::time::Instant::now();
    let mut last = heard_seconds(ring);
    while !other_way
        && (LISTEN_LEAST - 2.0..LISTEN_LEAST).contains(&last)
        && waited.elapsed() < Duration::from_secs(2)
    {
        std::thread::sleep(Duration::from_millis(50));
        let now = heard_seconds(ring);
        if now <= last {
            // Not growing (paused): what is here.
            break;
        }
        last = now;
        if shared.stop.load(Ordering::SeqCst) {
            return None;
        }
    }
    let (end, heard) = ring.last(LISTEN)?;
    ((heard.len() as f64) >= LISTEN_LEAST * RATE as f64).then_some((end, heard))
}

/// The playing version's own sound, from its stream or file, for the [`LISTEN`] seconds
/// before `at` (its place), as mono 8 kHz: what was heard, when the output's copy holds too
/// little.
///
/// [`LISTEN`]: crate::sound_place::LISTEN
fn own_heard(open: Opener, at: f64) -> Option<(f64, Vec<f32>)> {
    use crate::sound_place::{LISTEN, LISTEN_LEAST, RATE};
    let from = (at - LISTEN).max(0.);
    if at - from < LISTEN_LEAST {
        return None;
    }
    let mut source = open().ok()?;
    source.try_seek(Duration::from_secs_f64(from)).ok()?;
    let channels = source.channels().max(1) as usize;
    let rate_in = source.sample_rate().max(1);
    let mut copier = crate::sound_place::Copier::default();
    let frames = ((at - from) * rate_in as f64) as u64;
    let mut heard = Vec::with_capacity(((at - from) * RATE as f64) as usize + 8);
    let mut frame = 0u64;
    'read: while frame < frames {
        let mut sum = 0.;
        for _ in 0..channels {
            match source.next() {
                Some(x) => sum += x,
                None => break 'read,
            }
        }
        copier.frame_into(&mut heard, frame, rate_in, sum / channels as f32);
        frame += 1;
    }
    drop_elsewhere(source);
    let end = from + heard.len() as f64 / RATE as f64;
    ((heard.len() as f64) >= LISTEN_LEAST * RATE as f64).then_some((end, heard))
}

/// Find `heard` (ending at `end` of the heard version's time) in the other version, near the
/// shift `near`.
fn search(
    end: f64,
    heard: &[f32],
    source: &mut Boxed,
    near: f64,
) -> Option<(crate::sound_place::Verdict, f64)> {
    use crate::sound_place::{RATE, find_near, piece_around};
    // The other version's piece, as mono 8 kHz (the same copy as the heard one).
    let (from, to) = piece_around(end + near);
    if to <= 0. {
        return Some((
            crate::sound_place::Verdict::NotSure {
                score: 0.,
                second: 0.,
                fine: 0.,
                shift: 0.,
            },
            end,
        ));
    }
    source.try_seek(Duration::from_secs_f64(from)).ok()?;
    let channels = source.channels().max(1) as usize;
    let rate_in = source.sample_rate().max(1);
    let mut copier = crate::sound_place::Copier::default();
    let frames = ((to - from) * rate_in as f64) as u64;
    let mut piece = Vec::with_capacity(((to - from) * RATE as f64) as usize + 8);
    let mut frame = 0u64;
    'read: while frame < frames {
        let mut sum = 0.;
        for _ in 0..channels {
            match source.next() {
                Some(x) => sum += x,
                None => break 'read,
            }
        }
        copier.frame_into(&mut piece, frame, rate_in, sum / channels as f32);
        frame += 1;
    }
    #[cfg(test)]
    SEARCHES.fetch_add(1, Ordering::SeqCst);
    Some((find_near(heard, end, &piece, from, near), end))
}

/// Decode pieces until told to stop, the end, or nobody wants them.
fn decode_ahead(source: &mut Boxed, tx: &Sender<Msg>, shared: &Shared, ready_after: usize) {
    let mut made = 0usize;
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        let mut piece = Vec::with_capacity(CHUNK);
        for _ in 0..CHUNK {
            match source.next() {
                Some(sample) => piece.push(sample),
                None => break,
            }
        }
        let ended = piece.len() < CHUNK;
        made += piece.len();
        if !piece.is_empty() && send(tx, Msg::Samples(piece)).is_err() {
            return;
        }
        if made >= ready_after || ended {
            let mut status = shared.status.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*status, Status::Opening) {
                mark("decoded ahead (ready)");
                *status = Status::Ready;
            }
        }
        if ended {
            return;
        }
    }
}

/// Send one message, waiting while the buffer is full (a piece is never dropped: the pieces
/// play in order); `Err` when nobody wants it any more.
fn send(tx: &Sender<Msg>, mut msg: Msg) -> Result<(), ()> {
    loop {
        match tx.try_send(msg) {
            Ok(()) => return Ok(()),
            Err(TrySendError::Disconnected(_)) => return Err(()),
            Err(TrySendError::Full(back)) => {
                msg = back;
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

/// The other version on the output's side: the helper's pieces, then its decoder.
struct Incoming {
    number: u64,
    rx: Receiver<Msg>,
    shared: Arc<Shared>,
    buffer: VecDeque<f32>,
    source: Option<Boxed>,
    /// Lined up with the heard version's place (else it starts from its beginning).
    same_place: bool,
    /// Lined up at the heard place plus this many frames (a shift found by sound, or kept).
    shift: i64,
    /// Its own place, in frames, of the next sample.
    frame: u64,
    sub: u16,
    channels: u16,
}

impl Incoming {
    /// The next sample. `wait`: as a song does when its stream is slow; else only what is here.
    fn next(&mut self, wait: bool) -> Option<f32> {
        let sample = loop {
            if let Some(sample) = self.buffer.pop_front() {
                break Some(sample);
            }
            if let Some(source) = &mut self.source {
                break source.next();
            }
            let msg = if wait {
                self.rx.recv().ok()
            } else {
                self.rx.try_recv().ok()
            };
            match msg {
                Some(Msg::Samples(piece)) => self.buffer.extend(piece),
                Some(Msg::Source(source)) => self.source = Some(source),
                None => break None,
            }
        };
        if sample.is_some() {
            self.sub += 1;
            if self.sub >= self.channels {
                self.sub = 0;
                self.frame += 1;
            }
        }
        sample
    }

    /// Drop what is here up to the frame `target` (whole pieces at a time; never waits).
    fn skip_to(&mut self, target: u64) {
        let channels = self.channels as u64;
        let mut at = self.frame * channels + self.sub as u64;
        let want = target * channels;
        while at < want {
            if !self.buffer.is_empty() {
                let n = (self.buffer.len() as u64).min(want - at);
                self.buffer.drain(..n as usize);
                at += n;
                continue;
            }
            if let Some(source) = &mut self.source {
                // All of it was decoded and handed back: a little at a time from the decoder.
                let n = (want - at).min(4096);
                let mut read = 0;
                while read < n && source.next().is_some() {
                    read += 1;
                }
                at += read;
                break;
            }
            match self.rx.try_recv() {
                Ok(Msg::Samples(piece)) => {
                    let n = piece.len() as u64;
                    if at + n <= want {
                        at += n;
                    } else {
                        self.buffer.extend(piece);
                    }
                }
                Ok(Msg::Source(source)) => self.source = Some(source),
                Err(_) => break,
            }
        }
        self.frame = at / channels;
        self.sub = (at % channels) as u16;
    }

    /// Frames here to play without waiting (all of it, once the helper sent everything).
    fn here(&self) -> u64 {
        if self.source.is_some() || self.shared.finished.load(Ordering::SeqCst) {
            return u64::MAX;
        }
        ((self.buffer.len() + self.rx.len() * CHUNK) / self.channels as usize) as u64
    }

    /// Read the decoder straight from now on: what was decoded ahead is dropped.
    fn take_source(&mut self) -> Option<Boxed> {
        if self.source.is_none() {
            self.shared.stop.store(true, Ordering::SeqCst);
            loop {
                match self.rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Msg::Samples(_)) => {}
                    Ok(Msg::Source(source)) => {
                        self.source = Some(source);
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        self.buffer.clear();
        self.source.take()
    }
}

/// Closing a decoder closes its stream, which may wait (for its download's locks): never on
/// the output's thread. What the switch lets go is dropped here instead.
fn drop_elsewhere(gone: impl Send + 'static) {
    static DROPS: std::sync::LazyLock<Sender<Box<dyn Send>>> = std::sync::LazyLock::new(|| {
        let (tx, rx) = crossbeam_channel::unbounded::<Box<dyn Send>>();
        std::thread::spawn(move || {
            for gone in rx {
                drop(gone);
            }
        });
        tx
    });
    let _ = DROPS.send(Box::new(gone));
}

/// The version heard: its decoder straight, or the other version taken over from its helper.
enum Heard {
    Direct(Boxed),
    Incoming(Box<Incoming>),
}

impl Heard {
    fn next(&mut self) -> Option<f32> {
        match self {
            Heard::Direct(source) => source.next(),
            Heard::Incoming(incoming) => {
                let sample = incoming.next(true);
                // The helper handed its decoder back and its pieces are played: straight again.
                if incoming.buffer.is_empty()
                    && let Some(source) = incoming.source.take()
                {
                    drop_elsewhere(std::mem::replace(self, Heard::Direct(source)));
                }
                sample
            }
        }
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        if let Heard::Incoming(incoming) = self {
            match incoming.take_source() {
                Some(source) => *self = Heard::Direct(source),
                None => {
                    return Err(rodio::source::SeekError::NotSupported {
                        underlying_source: "the switched version",
                    });
                }
            }
        }
        match self {
            Heard::Direct(source) => source.try_seek(pos),
            Heard::Incoming(_) => Ok(()),
        }
    }
}

enum Mode {
    Plain,
    Aligning(Box<Incoming>),
    Blending {
        other: Box<Incoming>,
        /// Frames into the blend.
        at: u64,
        frames: u64,
    },
}

/// A song with another version, as the output plays it.
pub struct Switch {
    heard: Heard,
    control: Arc<SwitchControl>,
    mode: Mode,
    /// The copy of what is heard (for the place found by sound), and this frame's sum.
    copier: crate::sound_place::Copier,
    frame_sum: f32,
    /// The place the output counts (from the start, or the last seek), in frames; and the heard
    /// version's own place.
    out: u64,
    own: u64,
    sub: u16,
}

impl Switch {
    /// `source` must already be `control.channels` × `control.rate` (it is the song's own sound,
    /// whose shape the control was made from).
    pub fn new(source: Boxed, control: Arc<SwitchControl>) -> Self {
        Self {
            heard: Heard::Direct(source),
            control,
            mode: Mode::Plain,
            copier: Default::default(),
            frame_sum: 0.,
            out: 0,
            own: 0,
            sub: 0,
        }
    }

    /// At each frame's start: take what was handed over, line it up, move the blend.
    fn step(&mut self) {
        enum Next {
            Stay,
            LetGo,
            Blend(u64),
            Complete,
            Returned(u64),
        }
        let wanted = self.control.wanted.load(Ordering::SeqCst);
        let next = match &mut self.mode {
            Mode::Plain => {
                if wanted != 0
                    && let Ok(mut slot) = self.control.slot.try_lock()
                    && let Some(incoming) = slot.take()
                    && incoming.number == wanted
                {
                    drop(slot);
                    self.mode = Mode::Aligning(Box::new(incoming));
                    self.control.phase.store(ALIGNING, Ordering::SeqCst);
                    mark("output took it");
                }
                Next::Stay
            }
            Mode::Aligning(other) if other.number != wanted => Next::LetGo,
            Mode::Aligning(other) => {
                // Its place: the heard version's, moved by the shift (never before its start).
                let own = (self.own as i64 + other.shift).max(0) as u64;
                if other.same_place && other.frame < own {
                    // It starts behind: drop what is here (never wait) up to the place.
                    other.skip_to(own);
                }
                let frames = self.control.blend_frames.load(Ordering::SeqCst).max(1);
                let placed = !other.same_place || other.frame == own;
                if placed && other.here() >= frames {
                    Next::Blend(frames)
                } else {
                    Next::Stay
                }
            }
            Mode::Blending { other, at, frames } => {
                let toward = other.number == wanted && self.control.toward.load(Ordering::SeqCst);
                if toward {
                    *at += 1;
                    if *at >= *frames {
                        Next::Complete
                    } else {
                        Next::Stay
                    }
                } else if *at == 0 {
                    Next::Returned(other.number)
                } else {
                    *at -= 1;
                    Next::Stay
                }
            }
        };
        match next {
            Next::Stay => {}
            Next::LetGo => self.let_go(),
            Next::Blend(frames) => {
                if let Mode::Aligning(other) = std::mem::replace(&mut self.mode, Mode::Plain) {
                    self.mode = Mode::Blending {
                        other,
                        at: 0,
                        frames,
                    };
                    self.control.phase.store(BLENDING, Ordering::SeqCst);
                    mark("first sample of the blend");
                }
            }
            Next::Complete => {
                mark("blend done");
                self.complete()
            }
            Next::Returned(number) => {
                self.let_go();
                self.control.returned.store(number, Ordering::SeqCst);
            }
        }
    }

    /// The other version is heard alone now: the old one (and its stream) goes.
    fn complete(&mut self) {
        let Mode::Blending { other, .. } = std::mem::replace(&mut self.mode, Mode::Plain) else {
            return;
        };
        // The helper stops decoding ahead; its pieces play, then its decoder straight.
        other.shared.stop.store(true, Ordering::SeqCst);
        let number = other.number;
        self.own = other.frame;
        // What is heard from here is the other version, by its own time.
        self.restart_copy();
        // The old version (and its stream) closes on another thread.
        drop_elsewhere(std::mem::replace(&mut self.heard, Heard::Incoming(other)));
        let offset = (self.own as f64 - self.out as f64) / self.control.rate as f64;
        self.control
            .offset_us
            .store((offset * 1e6).round() as i64, Ordering::SeqCst);
        self.control.phase.store(IDLE, Ordering::SeqCst);
        self.control.completed.store(number, Ordering::SeqCst);
    }

    fn restart_copy(&mut self) {
        match self.control.heard.get() {
            Some(ring) => self.copier.restart(ring),
            None => self.copier = Default::default(),
        }
    }

    fn let_go(&mut self) {
        let gone = std::mem::replace(&mut self.mode, Mode::Plain);
        if !matches!(gone, Mode::Plain) {
            drop_elsewhere(gone);
        }
        self.control.phase.store(IDLE, Ordering::SeqCst);
    }
}

impl Iterator for Switch {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.sub == 0 {
            self.step();
        }
        let sample = match &mut self.mode {
            Mode::Plain | Mode::Aligning(_) => {
                let sample = self.heard.next();
                if let Some(x) = sample {
                    self.frame_sum += x;
                }
                sample
            }
            Mode::Blending { other, at, frames } => {
                let t = *at as f32 / *frames as f32 * std::f32::consts::FRAC_PI_2;
                let (old, new) = (self.heard.next(), other.next(false));
                if old.is_none() && new.is_none() {
                    None
                } else {
                    Some(old.unwrap_or(0.) * t.cos() + new.unwrap_or(0.) * t.sin())
                }
            }
        };
        if sample.is_some() {
            self.sub += 1;
            if self.sub >= self.control.channels {
                self.sub = 0;
                let mean = self.frame_sum / self.control.channels as f32;
                self.frame_sum = 0.;
                if matches!(self.mode, Mode::Plain | Mode::Aligning(_))
                    && let Some(ring) = self.control.heard.get()
                {
                    self.copier.frame(ring, self.own, self.control.rate, mean);
                }
                self.out += 1;
                self.own += 1;
            }
        } else {
            // The song ended under the switch: nothing more to switch.
            self.let_go();
        }
        sample
    }
}

impl Source for Switch {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.control.channels
    }
    fn sample_rate(&self) -> u32 {
        self.control.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        // A seek in the blend ends it where it was going; before the blend the other version
        // is let go (the worker gets it ready again at the new place).
        match &self.mode {
            Mode::Blending { other, .. } => {
                if other.number == self.control.wanted.load(Ordering::SeqCst)
                    && self.control.toward.load(Ordering::SeqCst)
                {
                    self.complete();
                } else {
                    let number = other.number;
                    self.let_go();
                    self.control.returned.store(number, Ordering::SeqCst);
                }
            }
            Mode::Aligning(_) => self.let_go(),
            Mode::Plain => {}
        }
        self.heard.try_seek(pos)?;
        let frame = (pos.as_secs_f64() * self.control.rate as f64).round() as u64;
        self.out = frame;
        self.own = frame;
        self.sub = 0;
        self.frame_sum = 0.;
        self.restart_copy();
        self.control.offset_us.store(0, Ordering::SeqCst);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;
    use std::time::Instant;

    const RATE: u32 = 1000;

    /// A mono ramp: frame `i` is `sign × i / 100 000`.
    fn ramp(sign: f32, seconds: u32) -> Boxed {
        let samples: Vec<f32> = (0..RATE * seconds)
            .map(|i| sign * i as f32 / 100_000.)
            .collect();
        Box::new(SamplesBuffer::new(1, RATE, samples))
    }

    fn ready(prepared: &Prepared) {
        let start = Instant::now();
        loop {
            match prepared.ready() {
                Readiness::Ready => return,
                Readiness::Failed(e) => panic!("{e}"),
                Readiness::Opening => {}
            }
            assert!(start.elapsed() < Duration::from_secs(5), "never ready");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn take(switch: &mut Switch, n: usize) -> Vec<f32> {
        (0..n).map(|_| switch.next().unwrap()).collect()
    }

    /// Same place: the old one plays 2 s, the other is made ready at 1.5 s (behind), and is
    /// lined up with the place; the blend is 0.3 s long, both sounds are in it, and after it
    /// the other version plays at the same place.
    #[test]
    fn the_blend_lines_up_and_holds_both_sounds() {
        let control = SwitchControl::new(1, RATE);
        let mut switch = Switch::new(ramp(1., 20), control.clone());
        assert!(take(&mut switch, 2000).iter().all(|s| *s >= 0.));
        let mut prepared = prepare(
            1,
            Box::new(|| Ok(ramp(-1., 20))),
            Start::Same(1.5),
            1,
            RATE,
            1.,
        );
        ready(&prepared);
        control.hand(&mut prepared);
        let out = take(&mut switch, 1000);
        // Frames 2000..3000 of the output: the old ramp, then the blend, then the other ramp.
        let place = |i: usize| (2000 + i) as f32 / 100_000.;
        let first_mixed = out
            .iter()
            .enumerate()
            .position(|(i, s)| (s - place(i)).abs() > 1e-6)
            .unwrap();
        let first_other = out
            .iter()
            .enumerate()
            .position(|(i, s)| (s + place(i)).abs() < 1e-6 && i > first_mixed)
            .unwrap();
        assert!(
            first_mixed <= 2,
            "it blends at once: it was ready and lined up"
        );
        let length = first_other - first_mixed;
        assert!((length as i64 - 300).abs() <= 2, "0.3 s: {length} frames");
        // In the blend both are heard: neither ramp alone.
        let middle = first_mixed + length / 2;
        let (s, p) = (out[middle], place(middle));
        assert!((s - p).abs() > 1e-4 && (s + p).abs() > 1e-4, "{s} {p}");
        // Equal power at the middle: each at cos(π/4).
        let expected =
            p * std::f32::consts::FRAC_PI_4.cos() - p * std::f32::consts::FRAC_PI_4.sin();
        assert!((s - expected).abs() < 2e-3, "{s} {expected}");
        assert!(control.completed(1));
        assert!(control.offset().abs() < 1e-9, "same place: no offset");
        // After it, the other version alone at the same place.
        assert!(
            out[first_other..]
                .iter()
                .enumerate()
                .all(|(i, s)| (s + place(first_other + i)).abs() < 1e-6)
        );
    }

    /// Another length: the other version starts at its beginning; the place moves with it.
    #[test]
    fn another_length_starts_at_the_beginning() {
        let control = SwitchControl::new(1, RATE);
        let mut switch = Switch::new(ramp(1., 20), control.clone());
        take(&mut switch, 4000);
        let mut prepared = prepare(
            2,
            Box::new(|| Ok(ramp(-1., 20))),
            Start::Beginning,
            1,
            RATE,
            1.,
        );
        ready(&prepared);
        control.hand(&mut prepared);
        let out = take(&mut switch, 1000);
        // The blend runs 300 frames; then the other plays from its frame 300.
        assert!((out[400] + 400. / 100_000.).abs() < 3e-5, "{}", out[400]);
        assert!(control.completed(2));
        assert!((control.offset() - (400. - 4400.) / RATE as f64).abs() < 0.01);
    }

    /// A press before the blend lets the other go (the old one never stopped); a press in the
    /// blend turns it back.
    #[test]
    fn a_second_press_lets_go_or_turns_back() {
        let control = SwitchControl::new(1, RATE);
        let mut switch = Switch::new(ramp(1., 20), control.clone());
        take(&mut switch, 100);
        // Ready at 10 s (ahead): it waits for its place; the press lets it go.
        let mut prepared = prepare(
            3,
            Box::new(|| Ok(ramp(-1., 20))),
            Start::Same(10.),
            1,
            RATE,
            1.,
        );
        ready(&prepared);
        control.hand(&mut prepared);
        let out = take(&mut switch, 200);
        assert_eq!(control.phase(), Phase::Aligning);
        control.cancel();
        let more = take(&mut switch, 2000);
        assert!(
            out.iter().chain(&more).all(|s| *s >= 0.),
            "only the old one"
        );
        assert_eq!(control.phase(), Phase::Idle);
        // In the blend: turned round, it ends on the old one.
        control.set_blend(1.);
        let mut prepared = prepare(
            4,
            Box::new(|| Ok(ramp(-1., 20))),
            Start::Beginning,
            1,
            RATE,
            1.,
        );
        ready(&prepared);
        control.hand(&mut prepared);
        take(&mut switch, 400);
        assert_eq!(control.phase(), Phase::Blending);
        control.set_toward(false);
        take(&mut switch, 600);
        assert!(control.returned(4) && !control.completed(4));
        let after = take(&mut switch, 100);
        assert!(after.iter().all(|s| *s > 0.), "the old one alone again");
    }

    /// After a switch the other version seeks as a song does.
    #[test]
    fn the_other_version_seeks_after_the_switch() {
        let control = SwitchControl::new(1, RATE);
        let mut switch = Switch::new(ramp(1., 20), control.clone());
        let mut prepared = prepare(
            5,
            Box::new(|| Ok(ramp(-1., 20))),
            Start::Same(0.),
            1,
            RATE,
            1.,
        );
        ready(&prepared);
        control.hand(&mut prepared);
        take(&mut switch, 1000);
        assert!(control.completed(5));
        switch.try_seek(Duration::from_secs(7)).unwrap();
        let s = switch.next().unwrap();
        assert!((s + 7000. / 100_000.).abs() < 1e-6, "{s}");
        assert_eq!(control.offset(), 0.);
    }

    /// A length not known before: decided once open, from the stream's own length.
    #[test]
    fn an_unknown_length_is_decided_once_open() {
        // The heard version is 20 s; the other's stream says 20 s: the same place.
        let control = SwitchControl::new(1, RATE);
        let mut switch = Switch::new(ramp(1., 20), control.clone());
        take(&mut switch, 2000);
        let decide = Start::Decide {
            at: 2.,
            length: 20.5,
            guess: 0.,
        };
        let mut prepared = prepare(7, Box::new(|| Ok(ramp(-1., 20))), decide, 1, RATE, 1.);
        ready(&prepared);
        assert!(prepared.same_place());
        assert_eq!(prepared.length(), Some(20.));
        control.hand(&mut prepared);
        take(&mut switch, 1000);
        assert!(control.completed(7));
        assert!(control.offset().abs() < 1e-9, "the same place");
        // 60 s against 20 s at 25 s: the 20 s version has no such second: no switch (DESIGN
        // part 21: never its beginning).
        let decide = Start::Decide {
            at: 25.,
            length: 60.,
            guess: 60.,
        };
        let prepared = prepare(8, Box::new(|| Ok(ramp(-1., 20))), decide, 1, RATE, 1.);
        ready(&prepared);
        assert!(prepared.past_end(), "no such place");
    }

    /// The other version that cannot open says why.
    #[test]
    fn a_failed_open_is_told() {
        let prepared = prepare(
            6,
            Box::new(|| anyhow::bail!("refused")),
            Start::Beginning,
            1,
            RATE,
            1.,
        );
        let start = Instant::now();
        loop {
            match prepared.ready() {
                Readiness::Failed(e) => {
                    assert_eq!(e.to_string(), "refused");
                    break;
                }
                Readiness::Ready => panic!("ready"),
                Readiness::Opening => {}
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
