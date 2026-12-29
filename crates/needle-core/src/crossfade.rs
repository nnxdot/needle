//! Crossfade between queued songs without giving up the single playback queue.
//!
//! Song A is split in two. Its [`Head`] plays until `fade` seconds before the end. If by then
//! the next song has claimed A's ending, the head stops and the next song's [`Blend`] plays
//! A's last seconds fading out under its own start fading in. If nothing claimed it (the queue
//! ran out, or crossfade was turned off), A simply plays to the end. Positions stay per song:
//! the head is A from 0, the blend is B from 0.
use rodio::{Source, source::UniformSourceIterator};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

type Boxed = Box<dyn Source + Send>;

const OPEN: u8 = 0;
const CLAIMED: u8 = 1;
const PASSED: u8 = 2;
/// The song was skipped before its end: the next one starts clean, without its ending.
const SKIPPED: u8 = 3;
/// A's head stopped at its ending, which the next song now plays.
const HANDED: u8 = 4;

/// Song A's decoder, shared by its head and the next song's blend.
pub struct Ending {
    /// The decoder while neither plays it (see [`Held`]).
    source: Mutex<Option<Boxed>>,
    state: AtomicU8,
    channels: u16,
    rate: u32,
    /// The frame where the ending starts.
    fade_at: u64,
    fade_frames: u64,
}

impl Ending {
    /// Let the next song take over A's ending. False if A is already past that point.
    pub fn claim(&self) -> bool {
        self.state
            .compare_exchange(OPEN, CLAIMED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    /// The next song is taken off the queue before it started: A plays its own ending
    /// again, so another song may claim it. False when A's head has already stopped at the
    /// ending and handed it to that song.
    pub fn give_back(&self) -> bool {
        match self
            .state
            .compare_exchange(CLAIMED, OPEN, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => true,
            Err(state) => state != HANDED,
        }
    }
    /// A later song has claimed this ending (for tests).
    #[cfg(test)]
    pub fn claimed(&self) -> bool {
        self.state.load(Ordering::Acquire) == CLAIMED
    }
    /// The song was skipped: whatever is left of it must not fade under the next one.
    pub fn skip(&self) {
        self.state.store(SKIPPED, Ordering::Release);
    }
}

/// Song A's decoder, held by the part that plays it so that no sample needs a lock.
struct Held {
    shared: Arc<Ending>,
    source: Option<Boxed>,
}

impl Held {
    fn new(shared: Arc<Ending>) -> Self {
        Self {
            shared,
            source: None,
        }
    }
    /// The decoder; `None` while the other part has it.
    fn source(&mut self) -> Option<&mut Boxed> {
        if self.source.is_none() {
            self.source = self.shared.source.lock().ok()?.take();
        }
        self.source.as_mut()
    }
    fn put_back(&mut self) {
        if let Some(source) = self.source.take()
            && let Ok(mut place) = self.shared.source.lock()
        {
            *place = Some(source);
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.put_back();
    }
}

/// Song A until its ending, or to its real end when nothing takes the ending over.
pub struct Head {
    held: Held,
    frame: u64,
    sample: u16,
}

/// Split `source` (of `duration` seconds) so its last `fade` seconds can be handed on.
pub fn split(source: Boxed, duration: f64, fade: f64) -> (Head, Arc<Ending>) {
    let (channels, rate) = (source.channels().max(1), source.sample_rate().max(1));
    let fade_frames = (fade * rate as f64) as u64;
    let fade_at = ((duration - fade).max(0.) * rate as f64) as u64;
    let shared = Arc::new(Ending {
        source: Mutex::new(Some(source)),
        state: AtomicU8::new(OPEN),
        channels,
        rate,
        fade_at,
        fade_frames,
    });
    (
        Head {
            held: Held::new(shared.clone()),
            frame: 0,
            sample: 0,
        },
        shared,
    )
}

impl Iterator for Head {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.sample == 0 && self.frame >= self.held.shared.fade_at {
            // At the ending: stop if the next song took it (and say so, so it can no longer be
            // given back); otherwise play on to the end.
            let state = &self.held.shared.state;
            loop {
                match state.compare_exchange(OPEN, PASSED, Ordering::AcqRel, Ordering::Acquire) {
                    Err(CLAIMED) => {
                        if state
                            .compare_exchange(CLAIMED, HANDED, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                        {
                            self.held.put_back();
                            return None;
                        }
                        // Given back meanwhile: look again.
                    }
                    Err(HANDED) => {
                        self.held.put_back();
                        return None;
                    }
                    _ => break,
                }
            }
        }
        let value = self.held.source().and_then(|source| source.next());
        if value.is_none() {
            // Shorter than its length said.
            self.held.put_back();
            return None;
        }
        self.sample += 1;
        if self.sample >= self.held.shared.channels {
            self.sample = 0;
            self.frame += 1;
        }
        value
    }
}

impl Source for Head {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.held.shared.channels
    }
    fn sample_rate(&self) -> u32 {
        self.held.shared.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        let source = self
            .held
            .source()
            .ok_or(rodio::source::SeekError::NotSupported {
                underlying_source: "crossfade head",
            })?;
        source.try_seek(pos)?;
        self.frame = (pos.as_secs_f64() * self.held.shared.rate as f64) as u64;
        self.sample = 0;
        // Seeking back before the ending reopens it, so the next song can take it again.
        if self.frame < self.held.shared.fade_at {
            let _ = self.held.shared.state.compare_exchange(
                PASSED,
                OPEN,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
        Ok(())
    }
}

/// A's ending as a source of its own, fading out.
struct Tail {
    held: Held,
    frame: u64,
    sample: u16,
    gain: f32,
}

impl Iterator for Tail {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let shared = &self.held.shared;
        if self.frame >= shared.fade_frames || shared.state.load(Ordering::Acquire) == SKIPPED {
            return None;
        }
        let channels = shared.channels;
        if self.sample == 0 {
            // Equal-power curve: the sum stays about as loud through the blend.
            let t = self.frame as f32 / shared.fade_frames.max(1) as f32;
            self.gain = (t * std::f32::consts::FRAC_PI_2).cos();
        }
        let value = match self.held.source() {
            Some(source) => source.next()?,
            // Its head still plays.
            None => 0.,
        };
        self.sample += 1;
        if self.sample >= channels {
            self.sample = 0;
            self.frame += 1;
        }
        Some(value * self.gain)
    }
}

impl Source for Tail {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.held.shared.channels
    }
    fn sample_rate(&self) -> u32 {
        self.held.shared.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Song B, with A's ending mixed under its first seconds.
pub struct Blend {
    next: Boxed,
    /// A's ending until B's first sample: a converter reads two frames as soon as it is made.
    ending: Option<Tail>,
    tail: Option<UniformSourceIterator<Tail>>,
    channels: u16,
    rate: u32,
    frame: u64,
    sample: u16,
    fade_frames: u64,
    gain: f32,
}

/// Start `next` over the ending of the previous song.
pub fn blend(ending: Arc<Ending>, next: Boxed) -> Blend {
    let (channels, rate) = (next.channels().max(1), next.sample_rate().max(1));
    let fade_frames = (ending.fade_frames as f64 * rate as f64 / ending.rate as f64) as u64;
    let ending = Tail {
        held: Held::new(ending),
        frame: 0,
        sample: 0,
        gain: 1.,
    };
    Blend {
        next,
        ending: Some(ending),
        tail: None,
        channels,
        rate,
        frame: 0,
        sample: 0,
        fade_frames,
        gain: 1.,
    }
}

impl Iterator for Blend {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let own = self.next.next();
        if let Some(ending) = self.ending.take() {
            self.tail = Some(UniformSourceIterator::new(ending, self.channels, self.rate));
        }
        let under = match self.tail.as_mut() {
            Some(tail) => match tail.next() {
                Some(v) => Some(v),
                None => {
                    self.tail = None;
                    // Nothing to blend from the start (the last song was skipped): play at
                    // full strength straight away.
                    if self.frame == 0 && self.sample == 0 {
                        self.fade_frames = 0;
                    }
                    None
                }
            },
            None => None,
        };
        if self.sample == 0 {
            self.gain = if self.frame < self.fade_frames {
                let t = self.frame as f32 / self.fade_frames as f32;
                (t * std::f32::consts::FRAC_PI_2).sin()
            } else {
                1.
            };
        }
        self.sample += 1;
        if self.sample >= self.channels {
            self.sample = 0;
            self.frame += 1;
        }
        match (own, under) {
            (None, None) => None,
            (own, under) => Some(own.unwrap_or(0.) * self.gain + under.unwrap_or(0.)),
        }
    }
}

impl Source for Blend {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.next.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        // Seeking within B drops what is left of A.
        self.ending = None;
        self.tail = None;
        self.frame = self.fade_frames;
        self.next.try_seek(pos)
    }
}

/// Smart mixes: where a song's music really ends (before a silent or fading tail), and a
/// fade that lasts a whole number of bars at its tempo. `fade` is the crossfade setting,
/// `duration` the song's length, `shape` its waveform, `bpm` its tempo when known. Returns
/// (where the ending ends, how long it fades), in seconds.
pub fn smart_ending(
    fade: f64,
    duration: f64,
    shape: Option<&crate::waveform::Waveform>,
    bpm: Option<f64>,
) -> (f64, f64) {
    let mut end = duration;
    if let Some(shape) = shape.filter(|s| !s.loudness.is_empty()) {
        let mut sorted: Vec<u8> = shape.loudness.iter().copied().filter(|&v| v > 0).collect();
        sorted.sort_unstable();
        if let Some(&median) = sorted.get(sorted.len() / 2) {
            let quiet = (median as f64 * 0.25).max(1.);
            let bins = shape.loudness.len();
            if let Some(last) = shape.loudness.iter().rposition(|&v| v as f64 >= quiet) {
                let music_end = (last + 1) as f64 / bins as f64 * duration;
                // A second or more of near silence at the end is left out; never more than
                // half the song.
                if duration - music_end >= 1. {
                    end = music_end.max(duration * 0.5);
                }
            }
        }
    }
    let mut length = fade;
    if let Some(bpm) = bpm.filter(|b| (60.0..=200.0).contains(b)) {
        let bar = 4. * 60. / bpm;
        let bars = (fade / bar).round().max(1.);
        let barred = bars * bar;
        if (fade * 0.5..=fade * 1.6).contains(&barred) {
            length = barred;
        }
    }
    (end, length.min(end * 0.4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    #[test]
    fn smart_endings_leave_out_the_silent_tail_and_fade_in_bars() {
        let mut loudness = vec![200u8; 240];
        // The last 24 parts (a tenth of a 100 s song) are near silent.
        loudness[216..].iter_mut().for_each(|v| *v = 3);
        let shape = crate::waveform::Waveform {
            version: 1,
            peaks: loudness.clone(),
            loudness,
        };
        let (end, fade) = smart_ending(6., 100., Some(&shape), Some(120.));
        assert!((end - 90.).abs() < 0.5, "{end}");
        // At 120 BPM a bar is 2 s: 6 s is three bars.
        assert!((fade - 6.).abs() < 1e-9);
        let (_, fade) = smart_ending(5., 100., None, Some(128.));
        assert!((fade - 5.625).abs() < 1e-9, "three bars at 128 BPM: {fade}");
        assert_eq!(smart_ending(5., 100., None, None), (100., 5.));
    }

    fn tone(value: f32, seconds: f32) -> Boxed {
        Box::new(SamplesBuffer::new(
            1,
            100,
            vec![value; (seconds * 100.) as usize],
        ))
    }

    #[test]
    fn hands_the_ending_to_the_next_song() {
        let (head, ending) = split(tone(1., 10.), 10., 2.);
        assert!(ending.claim());
        let head: Vec<f32> = head.collect();
        assert_eq!(head.len(), 800, "A stops two seconds early");
        let blended: Vec<f32> = blend(ending, tone(1., 5.)).collect();
        assert_eq!(blended.len(), 500, "B keeps its own length");
        // Through the blend the level stays near full (equal power); at the start it is all A.
        assert!((blended[0] - 1.).abs() < 0.01);
        assert!(blended[100] > 0.9 && blended[100] < 1.5);
        assert_eq!(blended[300], 1.);
    }

    #[test]
    fn an_ending_given_back_plays_in_its_own_song() {
        let (head, ending) = split(tone(1., 10.), 10., 2.);
        assert!(ending.claim());
        // The next song is taken off the queue before A's ending: A plays to its real end,
        // and another song could have claimed the ending again.
        assert!(ending.give_back());
        assert!(ending.claim() && ending.give_back());
        assert_eq!(head.count(), 1000, "A plays all ten seconds");
        // Once A's head has stopped and handed its ending on, it cannot be given back.
        let (head, ending) = split(tone(1., 10.), 10., 2.);
        assert!(ending.claim());
        assert_eq!(head.count(), 800);
        assert!(!ending.give_back());
    }

    #[test]
    fn a_next_song_at_another_rate_takes_nothing_from_the_one_playing() {
        let ramp = |rate: u32| -> Boxed {
            let frames: Vec<f32> = (0..rate * 10).map(|frame| frame as f32).collect();
            Box::new(SamplesBuffer::new(1, rate, frames))
        };
        let (head, ending) = split(ramp(100), 10., 2.);
        assert!(ending.claim());
        // Put on the queue while A plays, and only then does A play on to its ending.
        let mut blended = blend(ending, ramp(200));
        let played: Vec<f32> = head.collect();
        assert!(
            played
                .iter()
                .copied()
                .eq((0..800).map(|frame| frame as f32))
        );
        assert_eq!(blended.next(), Some(800.), "A goes on where it stopped");
    }

    #[test]
    fn a_seek_back_after_the_ending_was_handed_on_plays_it_again() {
        let (mut head, ending) = split(tone(1., 10.), 10., 2.);
        assert!(ending.claim());
        assert_eq!(head.by_ref().count(), 800);
        // The output is a moment behind: the next song has not started.
        head.try_seek(Duration::from_secs(5)).unwrap();
        assert_eq!(head.by_ref().count(), 300);
        let mut blended = blend(ending, tone(0., 5.));
        assert_eq!(blended.next(), Some(1.));
        // Now the next song has it.
        assert!(head.try_seek(Duration::from_secs(5)).is_err());
        assert_eq!(blended.count(), 499);
    }

    #[test]
    fn a_skipped_song_does_not_fade_under_the_next() {
        let (head, ending) = split(tone(1., 10.), 10., 2.);
        assert!(ending.claim());
        // A plays a second, then Next skips it.
        let _: Vec<f32> = head.take(100).collect();
        ending.skip();
        let next: Vec<f32> = blend(ending, tone(0.5, 5.)).collect();
        assert_eq!(next.len(), 500);
        // Nothing of A, and B starts at its full level, not faded in.
        assert!(
            next.iter().all(|v| (*v - 0.5).abs() < 1e-6),
            "{:?}",
            &next[..5]
        );
    }

    #[test]
    fn plays_to_the_end_when_nothing_takes_over() {
        let (head, ending) = split(tone(1., 10.), 10., 2.);
        let played: Vec<f32> = head.collect();
        assert_eq!(played.len(), 1000);
        assert!(
            !ending.claim(),
            "too late to take over once A is past its ending"
        );
    }
}
