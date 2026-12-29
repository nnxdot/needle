//! DJ mode on the Record look: the record under the hand, and the arm that stops and starts it.
//!
//! The [`Deck`] sits last on a song's way to the output, after the speed and pitch. It keeps the
//! last [`HISTORY_SECONDS`] of the sound it handed out, and plays from there at a speed of its
//! own (its "velocity", in frames of that sound for each frame out): 1 as it comes, so a song
//! nobody touches passes through untouched, sample for sample. The hand, the motor, and the arm
//! only move that velocity:
//!
//! - **The hand** ([`DeckControl::begin`], [`DeckControl::hand`], [`DeckControl::end`]): while
//!   the record is held, the place follows it. One turn of the record is [`TURN_SECONDS`] of
//!   sound (33⅓ turns a minute), forwards and backwards. A spring (critically damped, about
//!   25 ms) follows the hand's place, so the rate is smooth however the touches come: no clicks,
//!   and backwards from what was kept.
//! - **The motor** ([`DeckControl::motor`]): let go, the record comes back to its speed in
//!   [`RELEASE_SECONDS`]; the arm lifted, it slows to a stop in [`STOP_SECONDS`] (the pitch
//!   falls, as a turntable switched off); put back, it spins up in [`START_SECONDS`].
//!
//! Near a standstill the sound fades out (a record at rest makes none), so a stop or a turn of
//! the hand's direction never clicks. The place each frame out came from is kept with it, so the
//! song's place stays true while the record is held, and after (the song plays on from where the
//! hand left it, behind what was read).
use rodio::Source;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// Seconds of sound in one turn of the record (33⅓ turns a minute).
pub const TURN_SECONDS: f64 = 1.8;
/// Let go, the record is back at its speed after this long (the motor's pull).
pub const RELEASE_SECONDS: f64 = 0.25;
/// The arm lifted, the record slows to a stop over this long.
pub const STOP_SECONDS: f64 = 0.6;
/// The arm put back, the record spins up over this long.
pub const START_SECONDS: f64 = 0.3;
/// How much of what was played is kept, to play backwards.
pub const HISTORY_SECONDS: f64 = 10.;
/// The hand's spring: how fast the record catches up with the hand (radians a second).
const SPRING: f64 = 2. * std::f64::consts::PI * 7.;
/// The fastest the hand may move the record, either way, against its own speed.
const MOST: f64 = 4.;
/// Below this velocity the sound fades out to nothing at rest.
const QUIET_BELOW: f64 = 0.12;

/// Where the playing song's deck is told what the hand and the motor do (shared by the app's
/// calls and the output's thread; a new song's deck reads the same control).
#[derive(Default)]
pub struct DeckControl {
    held: AtomicBool,
    /// The hand's place, in seconds of sound from where the record was taken (f64 bits).
    hand: AtomicU64,
    /// Bumped at each new hold.
    grabs: AtomicU64,
    /// What the motor does now: (its speed to reach, seconds to reach it, the speed to start
    /// from (`None`: where it is)), bumped at each command.
    motor: Mutex<(f64, f64, Option<f64>)>,
    motors: AtomicU64,
    /// The velocity now (f64 bits), as the output last played it.
    velocity: AtomicU64,
}

impl DeckControl {
    pub fn new() -> Arc<Self> {
        let control = Self::default();
        control.velocity.store(1f64.to_bits(), Ordering::Relaxed);
        *control.motor.lock().unwrap_or_else(|e| e.into_inner()) = (1., 0., None);
        Arc::new(control)
    }
    /// The record is taken by the hand: it follows [`DeckControl::hand`] from here.
    pub fn begin(&self) {
        self.hand.store(0f64.to_bits(), Ordering::Relaxed);
        self.grabs.fetch_add(1, Ordering::AcqRel);
        self.held.store(true, Ordering::Release);
    }
    /// The hand moved the record `seconds` of sound from where it was taken (one turn is
    /// [`TURN_SECONDS`]; back is below 0).
    pub fn hand(&self, seconds: f64) {
        if seconds.is_finite() {
            self.hand.store(seconds.to_bits(), Ordering::Relaxed);
        }
    }
    /// The hand lets go: the motor brings the record to `speed` (1 playing, 0 at rest) in
    /// [`RELEASE_SECONDS`].
    pub fn end(&self, speed: f64) {
        self.motor(speed, RELEASE_SECONDS, None);
        self.held.store(false, Ordering::Release);
    }
    /// The motor takes the record to `speed` over `seconds`, from `from` (`None`: from where it
    /// is).
    pub fn motor(&self, speed: f64, seconds: f64, from: Option<f64>) {
        *self.motor.lock().unwrap_or_else(|e| e.into_inner()) = (speed, seconds.max(0.), from);
        self.motors.fetch_add(1, Ordering::AcqRel);
    }
    pub fn held(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }
    /// The velocity the output plays at now (1: as it comes).
    pub fn velocity(&self) -> f64 {
        f64::from_bits(self.velocity.load(Ordering::Relaxed))
    }
    fn hand_now(&self) -> f64 {
        f64::from_bits(self.hand.load(Ordering::Relaxed))
    }
}

/// A source that can say where in the song the sound it hands out next is (the speed and
/// pitch's [`crate::tempo::Stretched`]).
pub trait SongTime {
    /// The song's place, in seconds, of the next frame out.
    fn song_time(&self) -> f64;
}

/// A ramp of the motor: from one velocity to another over some frames.
struct Ramp {
    from: f64,
    to: f64,
    frames: f64,
    done: f64,
}

/// The last stretch of the song's way to the output (see the module).
pub struct Deck<S: Source + SongTime> {
    inner: S,
    control: Arc<DeckControl>,
    tempo: Arc<crate::tempo::TempoControl>,
    id: Arc<str>,
    rate: u32,
    channels: usize,
    /// What was played, `capacity` frames round (interleaved), and each frame's place in the
    /// song as seconds after `base`.
    sound: Vec<f32>,
    places: Vec<f32>,
    capacity: usize,
    base: f64,
    /// Frames read from `inner` since the last seek.
    written: u64,
    ended: bool,
    /// The place played, in frames since the last seek (with a part between frames).
    head: f64,
    /// Frames of sound for each frame out.
    velocity: f64,
    /// The hand's spring: the velocity in frames a second (only while held).
    spring_velocity: f64,
    /// Where the hand took the record, in frames (`None`: not held).
    grab: Option<f64>,
    grabs: u64,
    motors: u64,
    ramp: Option<Ramp>,
    /// The frame out, waiting to be handed out a sample at a time.
    frame: Vec<f32>,
    /// The frame being read in.
    incoming: Vec<f32>,
    next_sample: usize,
    unmarked: usize,
    finished: bool,
}

impl<S: Source + SongTime> Deck<S> {
    pub fn new(
        inner: S,
        control: Arc<DeckControl>,
        tempo: Arc<crate::tempo::TempoControl>,
        id: &str,
    ) -> Self {
        let rate = inner.sample_rate().max(1);
        let channels = inner.channels().max(1) as usize;
        let base = inner.song_time();
        let capacity = (HISTORY_SECONDS * rate as f64) as usize;
        Self {
            capacity,
            inner,
            grabs: control.grabs.load(Ordering::Acquire),
            motors: control.motors.load(Ordering::Acquire),
            control,
            tempo,
            id: Arc::from(id),
            rate,
            channels,
            // All the room is taken here: growing later would copy it all on the output thread.
            sound: Vec::with_capacity(capacity * channels),
            places: Vec::with_capacity(capacity),
            base,
            written: 0,
            ended: false,
            head: 0.,
            velocity: 1.,
            spring_velocity: 0.,
            grab: None,
            ramp: None,
            frame: vec![0.; channels],
            incoming: Vec::with_capacity(channels),
            next_sample: channels,
            unmarked: 0,
            finished: false,
        }
    }

    /// Read one more frame of the song into what is kept; false at its end.
    fn read(&mut self) -> bool {
        if self.ended {
            return false;
        }
        let place = (self.inner.song_time() - self.base) as f32;
        let ch = self.channels;
        self.incoming.clear();
        for _ in 0..ch {
            match self.inner.next() {
                Some(s) => self.incoming.push(s),
                None => {
                    // Ended (a part frame is dropped: the output stays on whole frames).
                    self.ended = true;
                    return false;
                }
            }
        }
        if self.places.len() < self.capacity {
            self.sound.extend_from_slice(&self.incoming);
            self.places.push(place);
        } else {
            let at = (self.written as usize) % self.capacity;
            self.sound[at * ch..at * ch + ch].copy_from_slice(&self.incoming);
            self.places[at] = place;
        }
        self.written += 1;
        true
    }

    /// The oldest frame still kept.
    fn oldest(&self) -> u64 {
        self.written.saturating_sub(self.capacity as u64)
    }

    fn sample(&self, frame: i64, channel: usize) -> f32 {
        if frame < self.oldest() as i64 || frame >= self.written as i64 || frame < 0 {
            return 0.;
        }
        let at = (frame as usize) % self.capacity;
        self.sound[at * self.channels + channel]
    }

    fn place_of(&self, frame: u64) -> f64 {
        if self.places.is_empty() {
            return self.base;
        }
        let frame = frame.clamp(self.oldest(), self.written.saturating_sub(1));
        self.base + self.places[(frame as usize) % self.capacity] as f64
    }

    /// The song's place of the sound at `head`.
    fn place(&self) -> f64 {
        let whole = self.head.floor().max(0.) as u64;
        let part = self.head - self.head.floor();
        let a = self.place_of(whole);
        if part <= 0. || whole + 1 >= self.written {
            return a + part / self.rate as f64 * self.tempo.get().speed as f64;
        }
        a + (self.place_of(whole + 1) - a) * part
    }

    /// Take in what the app asked of the hand and the motor.
    fn follow(&mut self) {
        let grabs = self.control.grabs.load(Ordering::Acquire);
        let held = self.control.held();
        if held && (self.grab.is_none() || grabs != self.grabs) {
            // Taken here: a new hold starts at this frame (the hand's 0); taken again after a
            // seek, the hand's place now is this frame.
            let hand = if grabs != self.grabs {
                0.
            } else {
                self.control.hand_now()
            };
            self.grab = Some(self.head - hand * self.rate as f64);
            self.spring_velocity = self.velocity * self.rate as f64;
            self.ramp = None;
        }
        self.grabs = grabs;
        let motors = self.control.motors.load(Ordering::Acquire);
        if motors != self.motors {
            self.motors = motors;
            let (to, seconds, from) = *self.control.motor.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(from) = from {
                self.velocity = from;
            }
            self.ramp = Some(Ramp {
                from: self.velocity,
                to,
                frames: (seconds * self.rate as f64).max(1.),
                done: 0.,
            });
        }
        if !held && self.grab.is_some() {
            self.grab = None;
        }
    }

    /// The velocity for the next frame out.
    fn steer(&mut self) {
        let rate = self.rate as f64;
        if let Some(grab) = self.grab {
            // The spring: the record's place follows the hand's.
            let target = grab + self.control.hand_now() * rate;
            let dt = 1. / rate;
            let pull = SPRING * SPRING * (target - self.head) - 2. * SPRING * self.spring_velocity;
            self.spring_velocity += pull * dt;
            self.spring_velocity = self.spring_velocity.clamp(-MOST * rate, MOST * rate);
            self.velocity = self.spring_velocity / rate;
            return;
        }
        if let Some(ramp) = &mut self.ramp {
            ramp.done += 1.;
            let t = (ramp.done / ramp.frames).min(1.);
            self.velocity = ramp.from + (ramp.to - ramp.from) * t;
            if t >= 1. {
                self.velocity = ramp.to;
                self.ramp = None;
                // Back at the speed it comes: on whole frames again, so the sound is untouched.
                if (self.velocity - 1.).abs() < 1e-9 {
                    self.head = self.head.round();
                }
            }
        }
    }

    /// Make the next frame out; false at the song's end.
    fn step(&mut self) -> bool {
        self.follow();
        let passing = self.grab.is_none() && self.ramp.is_none() && self.velocity == 1.;
        if !passing {
            self.steer();
        }
        let ch = self.channels;
        if passing && self.head == self.written as f64 {
            // Untouched: the frame as it comes, kept for later.
            if !self.read() {
                return false;
            }
            let at = (self.head as usize) % self.capacity;
            self.frame
                .copy_from_slice(&self.sound[at * ch..at * ch + ch]);
            self.head += 1.;
        } else {
            // Read on as far as the curve needs (two frames past the place).
            while !self.ended && (self.written as f64) < self.head.floor() + 3. {
                if !self.read() {
                    break;
                }
            }
            let last = self.written as f64 - 1.;
            let lowest = self.oldest() as f64 + 1.;
            if self.ended && self.head >= last && self.grab.is_none() && self.velocity > 0. {
                return false;
            }
            // Not past what is kept, either way.
            if self.head > last.max(0.) {
                self.head = last.max(0.);
                self.spring_velocity = self.spring_velocity.min(0.);
            }
            if self.head < lowest.min(last.max(0.)) {
                self.head = lowest.min(last.max(0.));
                self.spring_velocity = self.spring_velocity.max(0.);
            }
            let whole = self.head.floor() as i64;
            let t = (self.head - self.head.floor()) as f32;
            // Near a standstill the sound fades to nothing (a record at rest is silent).
            let speed = self.velocity.abs();
            let loud = if speed >= QUIET_BELOW {
                1.
            } else {
                let x = (speed / QUIET_BELOW) as f32;
                x * x * (3. - 2. * x)
            };
            for c in 0..ch {
                let y0 = self.sample(whole - 1, c);
                let y1 = self.sample(whole, c);
                let y2 = self.sample(whole + 1, c);
                let y3 = self.sample(whole + 2, c);
                self.frame[c] = catmull_rom(y0, y1, y2, y3, t) * loud;
            }
            self.head += self.velocity;
        }
        self.control
            .velocity
            .store(self.velocity.to_bits(), Ordering::Relaxed);
        self.unmarked += 1;
        if self.unmarked >= 256 {
            self.unmarked = 1;
            self.mark();
        }
        true
    }

    fn mark(&self) {
        self.tempo.mark(&self.id, self.place());
    }
}

/// A Catmull-Rom curve through four samples, at `t` between the middle two (exactly `y1` at 0).
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    if t == 0. {
        return y1;
    }
    let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
    let b = y0 - 2.5 * y1 + 2. * y2 - 0.5 * y3;
    let c = -0.5 * y0 + 0.5 * y2;
    ((a * t + b) * t + c) * t + y1
}

impl<S: Source + SongTime> Iterator for Deck<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.finished {
            return None;
        }
        if self.next_sample >= self.channels {
            if !self.step() {
                self.finished = true;
                self.mark();
                return None;
            }
            self.next_sample = 0;
        }
        let sample = self.frame[self.next_sample];
        self.next_sample += 1;
        Some(sample)
    }
}

impl<S: Source + SongTime> Source for Deck<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels as u16
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)?;
        self.base = self.inner.song_time();
        self.sound.clear();
        self.places.clear();
        self.written = 0;
        self.ended = false;
        self.finished = false;
        self.head = 0.;
        self.next_sample = self.channels;
        // Held: taken again at the new place; else at its speed at once.
        self.grab = None;
        if self.ramp.is_none() && !self.control.held() {
            self.velocity = 1.;
        }
        self.tempo.mark(&self.id, self.base);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempo::{Stretched, Tempo, TempoControl};
    use rodio::buffer::SamplesBuffer;

    const RATE: u32 = 8000;

    /// A stereo sound whose left side tells its own time (a ramp: seconds / 100), the right a
    /// soft tone.
    fn told(seconds: f64) -> Vec<f32> {
        let frames = (seconds * RATE as f64) as usize;
        (0..frames)
            .flat_map(|i| {
                let t = i as f32 / RATE as f32;
                [t / 100., (t * 440. * std::f32::consts::TAU).sin() * 0.3]
            })
            .collect()
    }

    fn deck(
        seconds: f64,
    ) -> (
        Deck<Stretched<SamplesBuffer>>,
        Arc<DeckControl>,
        Arc<TempoControl>,
    ) {
        let tempo = TempoControl::new(Tempo::default());
        let control = DeckControl::new();
        let source = SamplesBuffer::new(2, RATE, told(seconds));
        let stretched = Stretched::new(source, tempo.clone(), "song").quiet();
        let deck = Deck::new(stretched, control.clone(), tempo.clone(), "song");
        (deck, control, tempo)
    }

    /// Hand out `seconds` of frames: the song's place of each.
    fn play(deck: &mut Deck<Stretched<SamplesBuffer>>, seconds: f64) -> Vec<f64> {
        let frames = (seconds * RATE as f64) as usize;
        let mut places = Vec::with_capacity(frames);
        for _ in 0..frames {
            places.push(deck.place());
            if deck.next().is_none() {
                break;
            }
            deck.next();
        }
        places
    }

    #[test]
    fn untouched_it_passes_through_sample_for_sample() {
        let (mut deck, _, tempo) = deck(3.);
        let out: Vec<f32> = deck.by_ref().collect();
        assert_eq!(out, told(3.));
        assert!((tempo.position("song").unwrap() - 3.).abs() < 0.01);
    }

    #[test]
    fn held_the_sound_follows_the_hand_back_and_forth() {
        let (mut deck, control, tempo) = deck(10.);
        play(&mut deck, 4.);
        control.begin();
        // Half a turn back, in a quarter of a second, in small steps as a finger moves.
        for step in 1..=15 {
            control.hand(-0.5 * TURN_SECONDS * step as f64 / 15.);
            play(&mut deck, 1. / 60.);
        }
        // Held still there: the place settles on the hand's.
        let told = play(&mut deck, 0.2);
        let place = 4. - 0.5 * TURN_SECONDS;
        assert!(
            (told.last().unwrap() - place).abs() < 0.01,
            "{}",
            told.last().unwrap()
        );
        let shown = tempo.position("song").unwrap();
        assert!((shown - place).abs() < 0.02, "the song's place {shown}");
        // Still, it is silent (the tone side too).
        let quiet: f32 = (0..200)
            .map(|_| {
                deck.next();
                deck.next().unwrap().abs()
            })
            .fold(0., f32::max);
        assert!(quiet < 1e-3, "{quiet}");
        // A full turn forward: 1.8 s on.
        for step in 1..=30 {
            control.hand(-0.5 * TURN_SECONDS + TURN_SECONDS * step as f64 / 30.);
            play(&mut deck, 1. / 60.);
        }
        let told = play(&mut deck, 0.2);
        let place = 4. + 0.5 * TURN_SECONDS;
        assert!(
            (told.last().unwrap() - place).abs() < 0.01,
            "{}",
            told.last().unwrap()
        );
    }

    #[test]
    fn let_go_it_comes_back_to_its_speed_in_a_quarter_second() {
        let (mut deck, control, _) = deck(10.);
        play(&mut deck, 2.);
        control.begin();
        play(&mut deck, 0.2);
        let held = control.velocity();
        assert!(held.abs() < 0.01, "held still: {held}");
        control.end(1.);
        let told = play(&mut deck, 0.5);
        // Speeds through the release (sound seconds per second), each 50 ms.
        let speed = |from: f64| {
            let (a, b) = (
                (from * RATE as f64) as usize,
                ((from + 0.05) * RATE as f64) as usize,
            );
            (told[b] - told[a]) / 0.05
        };
        assert!(speed(0.) < 0.35, "{}", speed(0.));
        assert!((speed(0.1) - 0.5).abs() < 0.2, "{}", speed(0.1));
        assert!((speed(0.3) - 1.).abs() < 0.01, "{}", speed(0.3));
        assert_eq!(control.velocity(), 1.);
        // Back on whole frames: untouched again.
        let tail = play(&mut deck, 0.1);
        assert_eq!(deck.head.fract(), 0., "on a whole frame");
        let step = tail[1] - tail[0];
        assert!((step - 1. / RATE as f64).abs() < 1e-6, "{step}");
    }

    #[test]
    fn the_arm_slows_it_to_a_stop_and_spins_it_up_again() {
        let (mut deck, control, _) = deck(10.);
        play(&mut deck, 2.);
        control.motor(0., STOP_SECONDS, None);
        let told = play(&mut deck, 1.);
        // Slowing evenly from 1 to 0 over 0.6 s covers 0.3 s of sound, then stands.
        let moved = told[(0.7 * RATE as f64) as usize] - told[0];
        assert!((moved - 0.3).abs() < 0.01, "{moved}");
        assert_eq!(told[(0.7 * RATE as f64) as usize], *told.last().unwrap());
        // The pitch falls: a quarter of the way in, faster than three quarters in.
        let speed = |at: f64| {
            let a = (at * RATE as f64) as usize;
            (told[a + 80] - told[a]) / 0.01
        };
        assert!(
            speed(0.15) > speed(0.45) && speed(0.45) > 0.1,
            "{} {}",
            speed(0.15),
            speed(0.45)
        );
        control.motor(1., START_SECONDS, Some(0.));
        let told = play(&mut deck, 0.6);
        let moved = told[(0.3 * RATE as f64) as usize] - told[0];
        assert!((moved - 0.15).abs() < 0.01, "spun up over 0.3 s: {moved}");
        assert_eq!(control.velocity(), 1.);
    }

    /// A scratch never clicks: with a hand that jumps from touch to touch, the tone side moves
    /// no more from one sample to the next than it does at 4× (the fastest the record goes).
    #[test]
    fn a_jerky_hand_makes_no_clicks() {
        let (mut deck, control, _) = deck(10.);
        play(&mut deck, 3.);
        control.begin();
        let mut worst = 0f32;
        let mut last = None::<f32>;
        let mut hand = 0.;
        for touch in 0..120 {
            // Back and forth, in jumps of up to 40 ms of sound each 1/60 s.
            hand += if (touch / 15) % 2 == 0 { 0.04 } else { -0.035 };
            control.hand(hand);
            for _ in 0..(RATE / 60) {
                deck.next();
                let right = deck.next().unwrap();
                if let Some(last) = last {
                    worst = worst.max((right - last).abs());
                }
                last = Some(right);
            }
        }
        // A 440 Hz tone of 0.3 at 4×: at most 0.3 × 2π × 1760 / 8000 a sample.
        let most = 0.3 * std::f32::consts::TAU * 1760. / RATE as f32;
        assert!(worst <= most * 1.05, "{worst} against {most}");
    }

    #[test]
    fn a_seek_starts_afresh_at_the_new_place() {
        let (mut deck, _, tempo) = deck(10.);
        play(&mut deck, 1.);
        deck.try_seek(Duration::from_secs(6)).unwrap();
        let told = play(&mut deck, 0.5);
        assert!((told[0] - 6.).abs() < 0.01, "{}", told[0]);
        assert!((tempo.position("song").unwrap() - 6.5).abs() < 0.05);
    }
}
