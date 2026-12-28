//! A song's file decoded a moment ahead, so a slow disk or decoder leaves no gap in the sound.
use crossbeam_channel::{Receiver, Sender, bounded};
use rodio::{Source, source::SeekError};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

type Boxed = Box<dyn Source + Send>;

/// How many pieces wait for the output, and how long each is, in seconds.
const PIECES: usize = 6;
const PIECE: f64 = 0.25;
/// The first piece after a start or a seek, in seconds; each one after it is twice as long.
const FIRST: f64 = 0.025;
/// Samples that go out after a seek before the thread wakes, so it takes no time from them.
const BEFORE_WAKING: usize = 256;

/// Samples in whole frames (none: the song is over), and the seeks made before them.
type Piece = (u64, Vec<f32>);

struct Song {
    source: Boxed,
    seeks: u64,
}

impl Song {
    fn piece(&mut self, mut samples: Vec<f32>, seconds: f64) -> Piece {
        let frames = (self.source.sample_rate() as f64 * seconds) as usize;
        let channels = self.source.channels().max(1) as usize;
        samples.clear();
        samples.extend(self.source.by_ref().take(frames.max(1) * channels));
        (self.seeks, samples)
    }
}

/// The output's side of a song decoded ahead.
struct Ahead {
    /// Let go before the channels below, so it is the thread that closes the file.
    song: Arc<Mutex<Song>>,
    pieces: Receiver<Piece>,
    /// Pieces played, to be filled again.
    played: Sender<Vec<f32>>,
    /// Tells the thread, which rests after the song's end, that a seek went back.
    sought: Sender<()>,
    piece: Vec<f32>,
    at: usize,
    /// What follows `piece` and is here already.
    next: VecDeque<Vec<f32>>,
    seeks: u64,
    /// A seek was made, and what was decoded for the old place still waits.
    stale: bool,
    over: bool,
    channels: u16,
    rate: u32,
    duration: Option<Duration>,
}

#[cfg(test)]
thread_local! {
    // Each synthetic player runs on its calling test thread.
    pub(crate) static DECODERS: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
}

/// `source`, decoded ahead.
pub fn read(source: Boxed) -> Boxed {
    let (channels, rate) = (source.channels(), source.sample_rate());
    let duration = source.total_duration();
    let song = Arc::new(Mutex::new(Song { source, seeks: 0 }));
    let (give, pieces) = bounded::<Piece>(PIECES);
    let (played, empty) = bounded(PIECES);
    let (sought, again) = bounded(1);
    let theirs = song.clone();
    #[cfg(test)]
    let live = DECODERS.with(Arc::clone);
    // When the system gives no thread, the output decodes the song itself (see `next`).
    let _ = std::thread::Builder::new()
        .name("song decoder".into())
        .spawn(move || {
            #[cfg(test)]
            let _guard = {
                struct Live(Arc<std::sync::atomic::AtomicUsize>);
                impl Drop for Live {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                live.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Live(live)
            };
            decode(&theirs, &give, &empty, &again)
        });
    // No wait for the first piece: an output that just opened would fill up with silence.
    Box::new(Ahead {
        song,
        pieces,
        played,
        sought,
        over: false,
        piece: vec![],
        at: 0,
        next: VecDeque::with_capacity(2),
        seeks: 0,
        stale: false,
        channels,
        rate,
        duration,
    })
}

/// Decodes piece after piece until nobody wants the song any more.
fn decode(
    song: &Mutex<Song>,
    give: &Sender<Piece>,
    empty: &Receiver<Vec<f32>>,
    again: &Receiver<()>,
) {
    let (mut seconds, mut seeks) = (FIRST, 0);
    loop {
        let samples = empty.try_recv().unwrap_or_default();
        let piece = {
            let Ok(mut song) = song.lock() else {
                return;
            };
            if song.seeks != seeks {
                // The seek itself gave the first one.
                (seconds, seeks) = (FIRST * 2., song.seeks);
            }
            song.piece(samples, seconds)
        };
        seconds = (seconds * 2.).min(PIECE);
        let over = piece.1.is_empty();
        // Waits here while enough is ready, and after the end for a seek.
        if give.send(piece).is_err() || (over && again.recv().is_err()) {
            return;
        }
    }
}

impl Ahead {
    fn play(&mut self, samples: Vec<f32>, at: usize) {
        self.over = samples.is_empty();
        self.at = at.min(samples.len());
        let played = std::mem::replace(&mut self.piece, samples);
        let _ = self.played.try_send(played);
    }
    /// Makes room for what comes from the new place, and says so to the thread.
    fn drop_stale(&mut self) {
        self.stale = false;
        while let Ok((seeks, samples)) = self.pieces.try_recv() {
            if seeks == self.seeks {
                self.next.push_back(samples);
                break;
            }
            let _ = self.played.try_send(samples);
        }
        let _ = self.sought.try_send(());
    }
}

impl Iterator for Ahead {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        loop {
            if let Some(sample) = self.piece.get(self.at) {
                self.at += 1;
                return Some(*sample);
            }
            if self.stale {
                self.drop_stale();
            }
            if let Some(samples) = self.next.pop_front() {
                self.play(samples, 0);
                continue;
            }
            if self.over {
                return None;
            }
            match self.pieces.recv() {
                Ok((seeks, samples)) if seeks == self.seeks => self.play(samples, 0),
                // Decoded before the last seek.
                Ok((_, samples)) => {
                    let _ = self.played.try_send(samples);
                }
                // No thread decodes. When the decoder broke there, the song ends here.
                Err(_) => {
                    let samples = std::mem::take(&mut self.piece);
                    let piece = self.song.lock().map(|mut song| song.piece(samples, FIRST));
                    self.play(piece.map_or(vec![], |piece| piece.1), 0);
                }
            }
        }
    }
}

impl Source for Ahead {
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
        self.duration
    }
    fn try_seek(&mut self, place: Duration) -> Result<(), SeekError> {
        let (seeks, mut samples) = {
            let Ok(mut song) = self.song.lock() else {
                return Err(SeekError::NotSupported {
                    underlying_source: "a decoder that broke",
                });
            };
            song.source.try_seek(place)?;
            song.seeks += 1;
            song.piece(vec![], FIRST)
        };
        self.seeks = seeks;
        self.stale = true;
        self.next.clear();
        // In the middle of a frame, the channel that is next stays next.
        let channels = self.channels.max(1) as usize;
        let side = self.at % channels;
        let start = BEFORE_WAKING.next_multiple_of(channels);
        if samples.len() > start {
            self.next.push_back(samples.split_off(start));
        }
        self.play(samples, side);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering::SeqCst},
        },
        thread::ThreadId,
        time::Instant,
    };

    /// Counts up, one number for each sample, and remembers who asked.
    struct Numbers {
        at: usize,
        end: usize,
        channels: u16,
        seekable: bool,
        breaks_at: usize,
        delay: Duration,
        asked: Arc<Asked>,
    }
    #[derive(Default)]
    struct Asked {
        samples: AtomicUsize,
        by: Mutex<Vec<ThreadId>>,
    }
    impl Iterator for Numbers {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if self.at == 0 {
                std::thread::sleep(self.delay);
            }
            assert!(self.at != self.breaks_at, "a decoder that breaks (a test)");
            self.asked.samples.fetch_add(1, SeqCst);
            let here = std::thread::current().id();
            let mut by = self.asked.by.lock().unwrap();
            if by.last() != Some(&here) {
                by.push(here);
            }
            let at = self.at;
            self.at += 1;
            (at < self.end).then_some(at as f32)
        }
    }
    impl Source for Numbers {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            self.channels
        }
        fn sample_rate(&self) -> u32 {
            8000
        }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs(7))
        }
        fn try_seek(&mut self, place: Duration) -> Result<(), SeekError> {
            if !self.seekable {
                return Err(SeekError::NotSupported {
                    underlying_source: "a test",
                });
            }
            std::thread::sleep(self.delay);
            let frame = (place.as_secs_f64() * 8000.).round() as usize;
            self.at = (frame * self.channels as usize).min(self.end);
            Ok(())
        }
    }
    fn numbers(channels: u16, end: usize) -> (Numbers, Arc<Asked>) {
        let asked = Arc::new(Asked::default());
        let source = Numbers {
            at: 0,
            end,
            channels,
            seekable: true,
            breaks_at: usize::MAX,
            delay: Duration::ZERO,
            asked: asked.clone(),
        };
        (source, asked)
    }

    #[test]
    #[ignore = "reports blocking latency using synthetic delays"]
    fn review_slow_read_and_seek() {
        let (mut source, _) = numbers(1, 100000);
        source.delay = Duration::from_millis(25);
        let start = Instant::now();
        let mut buffered = read(Box::new(source));
        assert_eq!(buffered.next(), Some(0.));
        let first = start.elapsed();
        let start = Instant::now();
        buffered.try_seek(Duration::from_secs(2)).unwrap();
        let seek = start.elapsed();
        assert_eq!(buffered.next(), Some(16000.));
        println!("25 ms simulated delay, first sample {first:?}, seek {seek:?}");
    }
    #[test]
    fn the_same_samples_come_out_and_another_thread_makes_them() {
        for (channels, end) in [(1, 0), (1, 1), (2, 2048), (2, 90_001), (6, 100_000)] {
            let (source, asked) = numbers(channels, end);
            let mut song = read(Box::new(source));
            assert_eq!((song.channels(), song.sample_rate()), (channels, 8000));
            assert_eq!(song.total_duration(), Some(Duration::from_secs(7)));
            assert!(song.by_ref().eq((0..end).map(|number| number as f32)));
            assert_eq!(song.next(), None, "over stays over");
            let by = asked.by.lock().unwrap();
            assert!(!by.contains(&std::thread::current().id()));
        }
    }

    #[test]
    fn it_reads_a_moment_ahead_and_no_further_and_lets_the_file_go() {
        let (source, asked) = numbers(2, 10_000_000);
        let song = read(Box::new(source));
        // The pieces that wait, and one more in hand.
        let most = (FIRST + (PIECES + 1) as f64 * PIECE) * 16_000.;
        let started = Instant::now();
        let mut before = 0;
        loop {
            std::thread::sleep(Duration::from_millis(30));
            let now = asked.samples.load(SeqCst);
            if now > 0 && now == before {
                break;
            }
            before = now;
            assert!(started.elapsed().as_secs() < 20);
        }
        assert!((8000..=most as usize).contains(&before), "{before} samples");
        assert_eq!(Arc::strong_count(&asked), 2);
        drop(song);
        while Arc::strong_count(&asked) > 1 {
            assert!(
                started.elapsed().as_secs() < 20,
                "the decoder is still open"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_seek_goes_on_from_the_new_place_with_the_channel_that_is_next() {
        for channels in [1u16, 2, 6] {
            let second = 8000 * channels as usize;
            let (source, _) = numbers(channels, second * 10);
            let mut song = read(Box::new(source));
            let at = |sample: usize| Some(sample as f32);
            let next = |song: &mut Boxed| song.next();
            assert_eq!(song.by_ref().take(6000).last(), at(5999));
            song.try_seek(Duration::from_secs(4)).unwrap();
            assert_eq!(next(&mut song), at(second * 4));
            // In the middle of a frame, twice: the side that is next stays next.
            song.try_seek(Duration::from_secs(2)).unwrap();
            song.try_seek(Duration::from_secs(1)).unwrap();
            let side = 1 % channels as usize;
            assert_eq!(next(&mut song), at(second + side));
            assert_eq!(next(&mut song), at(second + side + 1));
            // Nothing is left out where one piece ends and the next begins.
            let rest = song.by_ref().take(second * 3);
            assert!(rest.eq((0..second * 3).map(|number| (second + side + 2 + number) as f32)));
            // Back from the end, and past it.
            assert_eq!(song.by_ref().last(), at(second * 10 - 1));
            song.try_seek(Duration::from_secs(9)).unwrap();
            assert_eq!(song.by_ref().count(), second);
            song.try_seek(Duration::from_secs(60)).unwrap();
            assert_eq!(next(&mut song), None);
            song.try_seek(Duration::ZERO).unwrap();
            assert_eq!(song.by_ref().count(), second * 10);
        }
    }

    #[test]
    fn any_mix_of_playing_and_seeking_gives_every_sample_in_its_place() {
        use rand::{Rng, SeedableRng, rngs::StdRng};
        for seed in 0..12 {
            let mut random = StdRng::seed_from_u64(seed);
            let channels = random.gen_range(1..4u16);
            let end = 8000 * channels as usize * 20;
            let (source, _) = numbers(channels, end);
            let mut song = read(Box::new(source));
            let mut at = 0;
            for _ in 0..160 {
                // Few or many samples and a pause at times: the next step meets pieces of any age.
                let most = [1, 300, 3000, 30_000][random.gen_range(0..4)];
                for _ in 0..random.gen_range(0..most) {
                    let next = song.next();
                    assert_eq!(next, (at < end).then_some(at as f32), "seed {seed}");
                    at += next.is_some() as usize;
                }
                if random.gen_bool(0.3) {
                    std::thread::sleep(Duration::from_micros(random.gen_range(0..800)));
                }
                if random.gen_bool(0.4) {
                    continue;
                }
                let frame = random.gen_range(0..8000 * 21);
                let place = Duration::from_secs_f64(frame as f64 / 8000.);
                song.try_seek(place).unwrap();
                let side = at % channels as usize;
                at = (frame * channels as usize + side).min(end);
            }
        }
    }

    #[test]
    fn a_seek_that_fails_loses_nothing() {
        let (mut source, _) = numbers(1, 50_000);
        source.seekable = false;
        let mut song = read(Box::new(source));
        for number in 0..50_000 {
            if number % 7001 == 0 {
                assert!(song.try_seek(Duration::from_secs(1)).is_err());
            }
            assert_eq!(song.next(), Some(number as f32));
        }
        assert_eq!(song.next(), None);
        assert!(song.try_seek(Duration::from_secs(1)).is_err());
        assert_eq!(song.next(), None);
    }

    #[test]
    fn a_decoder_that_breaks_ends_the_song() {
        for (breaks_at, least) in [(30_000, 20_000), (0, 0)] {
            let (mut source, _) = numbers(1, 50_000);
            source.breaks_at = breaks_at;
            let mut song = read(Box::new(source));
            let played = song.by_ref().count();
            assert!((least..=breaks_at).contains(&played), "{played}");
            assert_eq!(song.next(), None);
            assert!(song.try_seek(Duration::ZERO).is_err());
        }
    }
}
