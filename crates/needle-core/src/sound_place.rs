//! Where a song's place is in its video (or the other way round) when the two lengths differ:
//! found by sound (DESIGN part 16).
//!
//! The output's thread keeps a cheap copy of what it just played: mono, 8,000 samples a second,
//! the last 16 seconds ([`HeardRing`]). At a switch the helper decodes about 40 s of the other
//! version round the same second, makes both into a loudness summary (one value every 10 ms),
//! and slides the last [`LISTEN`] seconds heard along the other's summary, up to [`SEARCH`]
//! seconds either way. The match must be CLEAR: its score at least [`FLOOR`], and at least
//! [`MARGIN`] above the best other place more than half a second away (a repeating beat matches
//! in many places: no clear one). Then a fine check on the 8 kHz sound itself, ±15 ms, lines the
//! two up to a sample (1/8,000 s); its score must be at least [`FINE_FLOOR`]. Anything less is
//! "not sure": the other version starts at its beginning, as before. The core never guesses.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// The rate of the copy of what was heard, and of the other version's piece.
pub const RATE: u32 = 8000;
/// One loudness value every 10 ms.
const BLOCK: usize = 80;
/// How much of what was heard is compared (seconds), and the least to compare at all.
pub const LISTEN: f64 = 8.;
pub const LISTEN_LEAST: f64 = 6.;
/// How far either way the place is looked for (seconds).
pub const SEARCH: f64 = 15.;
/// A clear match: its score (a normalized correlation, -1 to 1) at least this…
pub const FLOOR: f64 = 0.7;
/// …and this much above the best other place more than [`APART`] seconds away.
pub const MARGIN: f64 = 0.1;
pub const APART: f64 = 0.5;
/// The fine check: the last half second heard against the other's sound, ±15 ms.
const FINE_WINDOW: f64 = 0.5;
const FINE_SPAN: f64 = 0.015;
pub const FINE_FLOOR: f64 = 0.5;

/// The other version's piece the search reads: from [`LISTEN`] + [`SEARCH`] seconds before the
/// place to [`SEARCH`] seconds after it (about 38 s). Near a guessed shift: round `at` plus it.
pub fn piece_around(at: f64) -> (f64, f64) {
    let from = (at - LISTEN - SEARCH).max(0.);
    (from, at + SEARCH + 1.)
}

const RING: usize = 1 << 17;
const TAG: usize = 128;

/// What the output just played, as the output's thread writes it (no lock): the last 16 s,
/// mono, 8 kHz, by the heard version's own time.
pub struct HeardRing {
    samples: Box<[AtomicU32]>,
    /// For each run of [`TAG`] samples: which run of which stretch it holds.
    tags: Box<[AtomicU64]>,
    /// The stretch (a seek or a switch starts a new one) and the next sample's number.
    stretch: AtomicU64,
    next: AtomicU64,
}

impl Default for HeardRing {
    fn default() -> Self {
        Self {
            samples: (0..RING).map(|_| AtomicU32::new(0)).collect(),
            tags: (0..RING / TAG).map(|_| AtomicU64::new(u64::MAX)).collect(),
            stretch: AtomicU64::new(1),
            next: AtomicU64::new(0),
        }
    }
}

impl HeardRing {
    fn tag(stretch: u64, run: u64) -> u64 {
        (stretch << 40) | (run & ((1 << 40) - 1))
    }

    /// The output's thread: sample number `n` (by the heard version's own time) is `value`.
    pub fn push(&self, n: u64, value: f32) {
        let stretch = self.stretch.load(Ordering::Relaxed);
        let slot = (n as usize) % RING;
        self.samples[slot].store(value.to_bits(), Ordering::Relaxed);
        self.tags[slot / TAG].store(Self::tag(stretch, n / TAG as u64), Ordering::Release);
        self.next.store(n + 1, Ordering::Release);
    }

    /// A seek or a switch: what was heard before is not before what comes next.
    pub fn new_stretch(&self) {
        self.stretch.fetch_add(1, Ordering::AcqRel);
    }

    /// The last `seconds` heard without a gap (fewer when less was heard): where it ends (its
    /// own time, seconds) and its samples.
    pub fn last(&self, seconds: f64) -> Option<(f64, Vec<f32>)> {
        let stretch = self.stretch.load(Ordering::Acquire);
        let end = self.next.load(Ordering::Acquire);
        let want = ((seconds * RATE as f64) as u64)
            .min(end)
            .min(RING as u64 - 4 * TAG as u64);
        let mut start = end;
        while start > end - want {
            let n = start - 1;
            let slot = (n as usize) % RING;
            if self.tags[slot / TAG].load(Ordering::Acquire) != Self::tag(stretch, n / TAG as u64) {
                break;
            }
            start = n;
        }
        if start == end {
            return None;
        }
        let samples = (start..end)
            .map(|n| f32::from_bits(self.samples[(n as usize) % RING].load(Ordering::Relaxed)))
            .collect();
        Some((end as f64 / RATE as f64, samples))
    }
}

/// The output's thread side: makes the heard frames into the 8 kHz mono copy.
#[derive(Default)]
pub struct Copier {
    sum: f32,
    count: u32,
    /// The 8 kHz sample being gathered.
    n: Option<u64>,
}

impl Copier {
    /// One heard frame (its channels' mean) at the heard version's own frame `frame`.
    pub fn frame(&mut self, ring: &HeardRing, frame: u64, rate: u32, value: f32) {
        let n = frame * RATE as u64 / rate.max(1) as u64;
        match self.n {
            Some(current) if current == n => {}
            Some(current) => {
                ring.push(current, self.sum / self.count.max(1) as f32);
                self.sum = 0.;
                self.count = 0;
                self.n = Some(n);
            }
            None => self.n = Some(n),
        }
        self.sum += value;
        self.count += 1;
    }

    /// The same copy into a list (the other version's piece): its samples in order.
    pub fn frame_into(&mut self, out: &mut Vec<f32>, frame: u64, rate: u32, value: f32) {
        let n = frame * RATE as u64 / rate.max(1) as u64;
        match self.n {
            Some(current) if current == n => {}
            Some(_) => {
                out.push(self.sum / self.count.max(1) as f32);
                self.sum = 0.;
                self.count = 0;
                self.n = Some(n);
            }
            None => self.n = Some(n),
        }
        self.sum += value;
        self.count += 1;
    }

    /// A seek or a switch: start again.
    pub fn restart(&mut self, ring: &HeardRing) {
        *self = Self::default();
        ring.new_stretch();
    }
}

/// What the search came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    /// The other version's time is the heard version's time plus `shift` seconds.
    Found {
        shift: f64,
        score: f64,
        second: f64,
        fine: f64,
    },
    /// No clear place (its numbers, for the log; `shift`: where the best first match was, 0
    /// when none).
    NotSure {
        score: f64,
        second: f64,
        fine: f64,
        shift: f64,
    },
}

/// For the lyrics' clock (DESIGN part 20): a first match clearly the best is enough (lyrics
/// bear a few tenths of a second), also when the fine step fails (the video's sound is another
/// mix of the song): its score at least this, and [`MARGIN`] above the best other place. From
/// the owner's log: 0.91 against 0.67 passes; 0.32 against 0.28 does not.
pub const LYRICS_FLOOR: f64 = 0.8;

impl Verdict {
    /// The shift for the lyrics' clock (see [`LYRICS_FLOOR`]); the switch takes `Found` only.
    pub fn for_lyrics(&self) -> Option<f64> {
        match *self {
            Verdict::Found { shift, .. } => Some(shift),
            Verdict::NotSure {
                score,
                second,
                shift,
                ..
            } if score >= LYRICS_FLOOR && score - second >= MARGIN => Some(shift),
            _ => None,
        }
    }
}

/// The loudness summary: the log of the mean level of each 10 ms.
fn summary(samples: &[f32]) -> Vec<f32> {
    samples
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .map(|b| (1e-4 + b.iter().map(|x| x.abs()).sum::<f32>() / BLOCK as f32).ln())
        .collect()
}

/// The normalized correlation of `a` with `b` (the same lengths); `None` for a flat one.
fn correlation(a: &[f32], b: &[f32]) -> Option<f64> {
    let n = a.len() as f64;
    let (ma, mb) = (
        a.iter().map(|x| *x as f64).sum::<f64>() / n,
        b.iter().map(|x| *x as f64).sum::<f64>() / n,
    );
    let (mut ab, mut aa, mut bb) = (0., 0., 0.);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as f64 - ma, *y as f64 - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    (aa > 1e-9 && bb > 1e-9).then(|| ab / (aa * bb).sqrt())
}

/// Find where `heard` (8 kHz mono, its last sample at `heard_end` seconds of its own time) is in
/// `other` (8 kHz mono, its first sample at `other_start` seconds of the other's time).
pub fn find(heard: &[f32], heard_end: f64, other: &[f32], other_start: f64) -> Verdict {
    find_near(heard, heard_end, other, other_start, 0.)
}

/// As [`find`], looked for up to [`SEARCH`] seconds either way of the shift `near` (a guess: a
/// shift found before for the pair, DESIGN part 20); the shift it gives is the whole shift.
pub fn find_near(
    heard: &[f32],
    heard_end: f64,
    other: &[f32],
    other_start: f64,
    near: f64,
) -> Verdict {
    let not_sure = |score: f64, second: f64, fine: f64, shift: f64| Verdict::NotSure {
        score,
        second,
        fine,
        shift,
    };
    let listen = ((LISTEN * RATE as f64) as usize).min(heard.len()) / BLOCK * BLOCK;
    if listen < (LISTEN_LEAST * RATE as f64) as usize {
        return not_sure(0., 0., 0., 0.);
    }
    let heard = &heard[heard.len() - listen..];
    let heard_start = heard_end - listen as f64 / RATE as f64;
    let ours = summary(heard);
    let theirs = summary(other);
    let blocks = ours.len();
    // Shift `near`: the heard start's block (plus it) in the other's summary.
    let near = (near * 100.).round() / 100.;
    let zero = ((heard_start + near - other_start) * 100.).round() as i64;
    let span = (SEARCH * 100.) as i64;
    let mut scores: Vec<(i64, f64)> = vec![];
    for lag in -span..=span {
        let at = zero + lag;
        if at < 0 || at as usize + blocks > theirs.len() {
            continue;
        }
        if let Some(score) = correlation(&ours, &theirs[at as usize..at as usize + blocks]) {
            scores.push((lag, score));
        }
    }
    let Some(&(best_lag, best)) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
        return not_sure(0., 0., 0., 0.);
    };
    let apart = (APART * 100.) as i64;
    let second = scores
        .iter()
        .filter(|(lag, _)| (lag - best_lag).abs() > apart)
        .map(|(_, s)| *s)
        .fold(f64::MIN, f64::max)
        .max(-1.);
    if best < FLOOR || best - second < MARGIN {
        return not_sure(best, second, 0., near + best_lag as f64 / 100.);
    }
    // The fine check: the last half second heard, ±15 ms round the place found.
    let coarse = near + best_lag as f64 / 100.;
    let window = (FINE_WINDOW * RATE as f64) as usize;
    let span = (FINE_SPAN * RATE as f64) as i64;
    let tail = &heard[heard.len() - window..];
    let tail_start = heard_end - FINE_WINDOW;
    let predicted = ((tail_start + coarse - other_start) * RATE as f64).round() as i64;
    let mut fine = (0i64, f64::MIN);
    for lag in -span..=span {
        let at = predicted + lag;
        if at < 0 || at as usize + window > other.len() {
            continue;
        }
        if let Some(score) = correlation(tail, &other[at as usize..at as usize + window])
            && score > fine.1
        {
            fine = (lag, score);
        }
    }
    if fine.1 < FINE_FLOOR {
        return not_sure(best, second, fine.1.max(-1.), coarse);
    }
    Verdict::Found {
        shift: coarse + fine.0 as f64 / RATE as f64,
        score: best,
        second,
        fine: fine.1,
    }
}

/// A made-up recording (tests): noise whose loudness changes every 50 ms in a way that never
/// repeats (a seeded generator), `seconds` long, at 8 kHz.
#[cfg(test)]
pub(crate) fn recording(seconds: f64, seed: u64) -> Vec<f32> {
    tests::recording(seconds, seed)
}

/// 8 kHz mono samples as a WAV file (tests).
#[cfg(test)]
pub(crate) fn wav_of(samples: &[f32]) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for x in samples {
        writer
            .write_sample((x.clamp(-1., 1.) * 32000.) as i16)
            .unwrap();
    }
    writer.finalize().unwrap();
    bytes.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up recording: noise whose loudness changes every 50 ms in a way that never
    /// repeats (a seeded generator), `seconds` long, at 8 kHz.
    pub(super) fn recording(seconds: f64, seed: u64) -> Vec<f32> {
        let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) as f64 / (1u64 << 31) as f64) as f32
        };
        let n = (seconds * RATE as f64) as usize;
        let mut level = 0.5;
        (0..n)
            .map(|i| {
                if i % 400 == 0 {
                    level = 0.05 + next() * 0.9;
                }
                (next() * 2. - 1.) * level
            })
            .collect()
    }

    /// The same recording, its video with 8 s more at its start: found, to a few ms.
    #[test]
    fn the_same_recording_shifted_is_found() {
        let song = recording(60., 1);
        let mut video = recording(8., 99);
        video.extend_from_slice(&song);
        // Heard: the song up to 30 s; the video's piece round 30 s.
        let heard = &song[..30 * RATE as usize];
        let (from, to) = piece_around(30.);
        let piece = &video[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
        match find(heard, 30., piece, from) {
            Verdict::Found { shift, score, .. } => {
                assert!((shift - 8.).abs() < 0.003, "{shift}");
                assert!(score > 0.9);
            }
            other => panic!("{other:?}"),
        }
        // And back: the song's place from the video (shift -8).
        let heard = &video[..38 * RATE as usize];
        let (from, to) = piece_around(38.);
        let piece =
            &song[(from * RATE as f64) as usize..((to * RATE as f64) as usize).min(song.len())];
        match find(heard, 38., piece, from) {
            Verdict::Found { shift, .. } => assert!((shift + 8.).abs() < 0.003, "{shift}"),
            other => panic!("{other:?}"),
        }
    }

    /// A repeating beat matches in many places equally: no clear one.
    #[test]
    fn a_repeating_beat_is_not_sure() {
        let bar = recording(0.5, 7);
        let beat: Vec<f32> = bar
            .iter()
            .cycle()
            .take(60 * RATE as usize)
            .copied()
            .collect();
        let mut video = vec![0.01; 8 * RATE as usize];
        video.extend_from_slice(&beat);
        let (from, to) = piece_around(30.);
        let piece = &video[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
        assert!(matches!(
            find(&beat[..30 * RATE as usize], 30., piece, from),
            Verdict::NotSure { .. }
        ));
    }

    /// Another mix (here: another recording altogether) or noise: not sure.
    #[test]
    fn another_sound_is_not_sure() {
        let song = recording(60., 3);
        let video = recording(68., 4);
        let (from, to) = piece_around(30.);
        let piece = &video[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
        assert!(matches!(
            find(&song[..30 * RATE as usize], 30., piece, from),
            Verdict::NotSure { .. }
        ));
        // Too little heard.
        let piece = &song[..20 * RATE as usize];
        assert!(matches!(
            find(&song[..4 * RATE as usize], 4., piece, 0.),
            Verdict::NotSure { .. }
        ));
    }

    /// The ring keeps what was heard by its own time; a seek starts a new stretch.
    #[test]
    fn the_ring_keeps_the_last_seconds_heard() {
        let ring = HeardRing::default();
        let mut copier = Copier::default();
        for frame in 0..(10 * 48_000u64) {
            copier.frame(&ring, frame, 48_000, (frame % 100) as f32 / 100.);
        }
        let (end, samples) = ring.last(8.).unwrap();
        assert!((end - 10.).abs() < 0.001, "{end}");
        assert_eq!(samples.len(), 8 * RATE as usize);
        copier.restart(&ring);
        assert!(ring.last(8.).is_none(), "a new stretch: nothing before it");
        for frame in (60 * 48_000u64)..(62 * 48_000) {
            copier.frame(&ring, frame, 48_000, 0.5);
        }
        let (end, samples) = ring.last(8.).unwrap();
        assert!((end - 62.).abs() < 0.001);
        assert!((samples.len() as f64 / RATE as f64 - 2.).abs() < 0.01);
    }
}
