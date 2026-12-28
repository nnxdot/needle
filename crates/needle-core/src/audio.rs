use crate::{
    database::Library,
    model::{Listen, Settings, SharedTrack, Track},
};
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender};
use rodio::{
    OutputStreamBuilder, Sink, Source,
    cpal::traits::{DeviceTrait, HostTrait},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueueItem {
    pub track: SharedTrack,
    pub reason: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Session {
    current: Option<(String, String)>,
    queue: Vec<(String, String)>,
    position: f64,
    repeat: Repeat,
    /// What played before, for Previous (the latest [`PREVIOUS_KEPT`]).
    #[serde(default)]
    previous: Vec<(String, String)>,
    /// The whole list Repeat All plays again; empty in sessions saved before it was kept.
    #[serde(default)]
    cycle: Vec<(String, String)>,
    /// Shuffle stays on (see [`Command::SetShuffle`]).
    #[serde(default)]
    shuffle: bool,
    /// The catalogue items in it as they were (a song or a video of a source that is not a
    /// library row has nothing else to come back from): with their pair, page and ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    catalogue: Vec<Track>,
    /// What a [`Place`] calls this session by.
    #[serde(default)]
    number: String,
}
/// How far the queue has played on since its session, which names every song in it, was saved.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Place {
    session: String,
    /// How many songs of the session's queue are played or playing.
    taken: usize,
    current: Option<(String, String)>,
    position: f64,
    previous: Vec<(String, String)>,
    repeat: Repeat,
    shuffle: bool,
}
/// The session saved last, as far as it takes to tell whether it still holds.
#[derive(Default)]
struct Kept {
    number: String,
    /// A hash of each song that waited, in order, and one of the whole list Repeat All plays.
    queue: Vec<u64>,
    cycle: u64,
    /// Held, so a change to one of them is made in a copy of its own (see [`SharedTrack`]).
    catalogue: Vec<SharedTrack>,
}
/// Where a play open at the quit is kept until the next start.
const PLAY_KEPT: &str = "playback_listen";
/// How many played songs a saved session keeps for Previous.
const PREVIOUS_KEPT: usize = 500;
/// How many catalogue items a saved session keeps whole.
const CATALOGUE_KEPT: usize = 1000;
/// A session's songs, found in the library.
struct Restored {
    /// The current song, then the ones after it.
    items: Vec<QueueItem>,
    previous: Vec<QueueItem>,
    cycle: Vec<QueueItem>,
}
impl Session {
    /// Goes on to where the queue had played to, when `place` is this session's.
    fn play_on(&mut self, place: Place) {
        if self.number.is_empty() || self.number != place.session {
            return;
        }
        self.queue.drain(..place.taken.min(self.queue.len()));
        self.current = place.current;
        self.position = place.position;
        self.previous = place.previous;
        self.repeat = place.repeat;
        self.shuffle = place.shuffle;
    }
    fn resolve(&self, library: &Library) -> Restored {
        let mut unique = std::collections::HashSet::new();
        let mut ids = Vec::new();
        for (id, _) in self
            .current
            .iter()
            .chain(self.queue.iter())
            .chain(self.previous.iter())
            .chain(self.cycle.iter())
        {
            if unique.insert(id.as_str()) {
                ids.push(id.clone());
            }
        }
        let Ok(tracks) = library.tracks_by_ids(&ids) else {
            // One unreadable row must not discard the rest of the saved queue.
            return self.resolve_with(|id| library.track(id).ok().flatten());
        };
        let fetched: HashMap<String, Track> =
            tracks.into_iter().map(|t| (t.id.clone(), t)).collect();
        self.resolve_with(|id| fetched.get(id).cloned())
    }
    fn resolve_with(&self, lookup: impl Fn(&str) -> Option<Track>) -> Restored {
        let kept: HashMap<&str, &Track> =
            self.catalogue.iter().map(|t| (t.id.as_str(), t)).collect();
        // The library's row when there is one (its ratings, its plays), with what the kept
        // item knew of its source put under it; else the kept catalogue item.
        let restore = |id: &str| -> Option<Track> {
            let saved = kept.get(id);
            match lookup(id) {
                Some(mut row) => {
                    if let Some(saved) = saved {
                        row.catalogue = crate::model::CatalogueIds::merged(
                            saved.catalogue.as_ref(),
                            row.catalogue.as_ref(),
                        );
                    }
                    Some(row)
                }
                None => saved.map(|t| (*t).clone()),
            }
        };
        let find = |list: &mut dyn Iterator<Item = &(String, String)>| -> Vec<QueueItem> {
            list.filter_map(|(id, reason)| {
                restore(id).filter(|t| !t.missing).map(|track| QueueItem {
                    track: track.into(),
                    reason: reason.clone(),
                })
            })
            .collect()
        };
        Restored {
            items: find(&mut self.current.iter().chain(self.queue.iter())),
            previous: find(&mut self.previous.iter()),
            cycle: find(&mut self.cycle.iter()),
        }
    }
}
/// Written every few seconds; the full session is rewritten only when the queue changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct PositionMark {
    track_id: String,
    position: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}
/// What the sleep timer waits for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SleepKind {
    /// This many seconds.
    After(f64),
    /// The song playing to end.
    EndOfSong,
    /// The album playing to end: the next song is from another album, or nothing is next.
    EndOfAlbum,
}

/// A sleep timer to start: what it waits for, and whether the music fades out over its last
/// minute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleepTimer {
    pub kind: SleepKind,
    pub fade: bool,
}

/// A sleep timer that runs: what it waits for, and the seconds left (for the end of a song or
/// an album, at the speed it plays).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleepState {
    pub kind: SleepKind,
    pub fade: bool,
    pub remaining: f64,
}

/// The sleep timer's fade out, in seconds.
pub const SLEEP_FADE: f64 = 60.;

#[derive(Clone, Debug, Default)]
pub struct PlaybackState {
    pub current: Option<QueueItem>,
    /// Shared snapshot; cloning the state does not copy the queue.
    pub queue: Arc<Vec<QueueItem>>,
    /// Changes whenever `queue` changes.
    pub queue_version: u64,
    /// Estimated seconds left in one pass, including the current song, at playback speed.
    pub queue_remaining_seconds: f64,
    pub playing: bool,
    pub position: f64,
    pub volume: f32,
    pub output: String,
    /// The output device the player is set to now (it drops a failed speaker).
    pub output_device: Option<String>,
    pub output_rate: u32,
    pub output_channels: u16,
    pub error: Option<String>,
    /// Non-fatal output events, e.g. a missing configured device or a reconnect.
    pub output_notice: Option<String>,
    pub repeat: Repeat,
    /// Shuffle stays on: new lists play in a random order (see [`Command::SetShuffle`]).
    pub shuffle: bool,
    pub exclusive: bool,
    pub replay_gain: bool,
    pub album_gain: bool,
    pub loop_range: Option<(f64, f64)>,
    /// The track currently playing from its separated stems.
    pub stems: Option<String>,
    /// `current` is a song from a server that is still connecting (its time is not moving
    /// yet).
    pub loading: bool,
    /// The music plays to speakers on the network (Chromecast, DLNA, AirPlay), which need the
    /// network kept awake (a phone's Wi-Fi lock) as a song from a server does.
    pub network_output: bool,
    /// The sleep timer, while it runs.
    pub sleep: Option<SleepState>,
    /// How many times the sleep timer has stopped the music (the desktop then puts the
    /// computer to sleep, when asked to).
    pub sleep_ended: u64,
    /// The speed and pitch songs play at.
    pub tempo: crate::tempo::Tempo,
    /// The speed and pitch are for the song playing only.
    pub tempo_song_only: bool,
    /// Speed and pitch can change: not on bit-perfect or exclusive output.
    pub tempo_available: bool,
    /// The Record look's record can be scratched now (see `crate::deck`): a song Needle's own
    /// engine plays on the shared output. Not a video, not an outside player's song, and not on
    /// bit-perfect, exclusive, or the app's own (USB) output, which stay untouched.
    pub scratch: bool,
    /// The playing song plays in an outside player (see `crate::outside`).
    pub outside: Option<OutsideNow>,
    /// What the playing song can do: the tools that cannot work for it rest for it.
    pub abilities: crate::outside::Abilities,
    /// What kind `error` is: a catalogue source's own sentence is shown as it is.
    pub error_kind: ErrorKind,
    /// The clock a video's picture follows (see `crate::video::Clock`).
    pub clock: crate::video::Clock,
    /// Where a switch between a song and its video is (see `crate::switch`).
    pub switch: SwitchState,
    /// The version a switch is getting ready or blending to.
    pub switch_other: Option<Track>,
    /// The playing song waits for the network (DESIGN part 18): its stream asks again after a
    /// dropped, stalled or refused connection, or it stopped until the network is back
    /// (`error` then says so). The apps show it.
    pub waiting_for_network: bool,
    /// Seconds to ADD to `position` to get the time on the lyrics' clock (DESIGN part 20): the
    /// lyric line (and word) lit is the one at `position + lyrics_shift`. 0 for a song. On a
    /// music video, the pair's shift at this place (it changes from part to part of the video,
    /// and in a scene the song does not have it changes with each moment, to hold the line).
    pub lyrics_shift: f64,
    /// False while the playing item is a video whose shift at this place is not known yet:
    /// show its lyrics with no lit line (DESIGN part 20 rule 4). True in every other case.
    pub lyrics_timed: bool,
    /// The playing item's sound is being downloaded now (DESIGN part 22: the seek bar's loading
    /// wave): a request in flight or bytes in the last half second. False when it is whole, held
    /// (Low data mode's few parts ahead), stopped, on the device, or waiting for the network.
    pub sound_loading: bool,
    /// The playing song's bitrate in kbps, to show beside its format (see [`playing_bitrate`]).
    /// None when it is not known (an outside player's song, such as Apple Music's).
    pub bitrate: Option<u32>,
}

/// The bitrate in kbps of `track` as it plays, for the player's chip: for a song from a source,
/// what its stream link said (a plugin's answer; a music video's sound part), else what the
/// song says (a Subsonic server's `bitRate`, or what the player kept on it when it opened: an
/// earlier link's, or its cached stream's size over its length, see `note_chip`); for a file, what its header said when it was read (lossless
/// too: FLAC, ALAC and WAV give one; DSD is its rate times its channels), else its size over
/// its length. None for a song an outside player plays, and when nothing is known.
pub fn playing_bitrate(track: &Track, outside: bool) -> Option<u32> {
    if outside {
        return None;
    }
    let said = u32::try_from(track.bitrate).ok().filter(|k| *k > 0);
    if track.source().is_some() {
        return crate::sources::link_bitrate(&track.id).or(said);
    }
    said.or_else(|| {
        // A CUE track's size is the whole file's: no guess from it.
        (track.cue.is_none() && track.file_size > 0 && track.duration > 0.)
            .then(|| (track.file_size as f64 * 8. / track.duration / 1000.).round() as u32)
            .filter(|k| *k > 0)
    })
}

/// An outside player's song, as it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct OutsideNow {
    /// The player's name (such as a built-in source's player).
    pub player: String,
    /// What the listener calls it.
    pub name: String,
    pub state: crate::outside::PlayerState,
}

#[path = "audio_outside.rs"]
mod outside_run;

#[path = "audio_links.rs"]
mod links;

#[path = "audio_video.rs"]
mod video_run;

#[path = "audio_switch.rs"]
mod switch_run;

#[path = "audio_rows.rs"]
mod rows_run;

#[path = "audio_lyrics.rs"]
mod lyrics_run;

#[path = "audio_deck.rs"]
mod deck_run;
#[path = "audio_idle.rs"]
mod idle;
#[path = "audio_queue_recovery.rs"]
mod queue_recovery;
#[cfg(test)]
#[path = "audio_queue_tests.rs"]
mod queue_tests;
#[path = "queue.rs"]
mod queue_time;
pub use links::ErrorKind;
pub use switch_run::SwitchState;

/// A song from a server that a helper thread is opening, for the output of `epoch`.
struct Opening {
    epoch: u64,
    id: String,
    /// Where to start it, when a seek came while it opened.
    seek: Option<f64>,
}

/// What the helper thread found.
struct Opened {
    epoch: u64,
    id: String,
    source: Result<Box<dyn Source + Send>>,
}

pub enum Command {
    Play(Vec<QueueItem>),
    /// Play the list starting at the given index; earlier items are not queued.
    PlayAt(Vec<QueueItem>, usize),
    /// Restore the replacement claimed by [`Player::undo_queue`], if it is still current.
    UndoQueue(u64),
    Enqueue(Vec<QueueItem>),
    /// Insert at the front of the upcoming queue.
    PlayNext(Vec<QueueItem>),
    /// Skip directly to an index of the upcoming queue.
    Jump(usize),
    /// Put the songs up next in a random order. The very next one, already being prepared,
    /// stays, and the playing song is not interrupted.
    Shuffle,
    /// Shuffle on or off, and it stays so, as in Spotify. On: the songs up next play in a
    /// random order (the very next one, already being prepared, stays), and so does each list
    /// played after. Off: up next is the list again in its own order, from the song playing.
    /// The playing song is not interrupted either way.
    SetShuffle(bool),
    /// Skip to this song in the upcoming queue: the one at the index if it is still there,
    /// else its first place. Nothing happens when it is no longer up next.
    JumpTo(String, usize),
    Toggle,
    Next,
    Previous,
    Seek(f64),
    /// The seek bar is held (`true`) or let go (`false`): silent while it is held, and playing
    /// again (if it was) once it is let go.
    Scrub(bool),
    Volume(f32),
    Configure(Box<Settings>),
    Stop,
    ClearQueue,
    Remove(usize),
    Move(usize, usize),
    Repeat(Repeat),
    Loop(Option<(f64, f64)>),
    /// Change the equalizer and sound tools; applies to the playing track without a restart.
    Dsp(crate::dsp::Dsp),
    /// Line up the speakers of a group again, in milliseconds by address, without a restart.
    SpeakerDelays(std::collections::BTreeMap<String, i32>),
    /// Play this track from its stem folder (with the live mix), or `None` to go back to the file.
    Stems(Option<(String, std::path::PathBuf)>),
    Shutdown,
    /// Keeps what plays now, as at a shutdown, and plays on.
    Persist,
    /// Songs were rated (by their ids): their copies in the queue, the playing one too, show the
    /// new rating at once, not only after the song is queued again.
    Rated(Vec<String>, i64),
    /// Start the sleep timer (again, from now), or stop it with `None`.
    Sleep(Option<SleepTimer>),
    /// Play the other version of the playing item in its place: a song's music video, or a
    /// video's song (see `video_run`).
    SwitchVersion,
    /// Get the playing item's other version's link ready (see `sources::ready_link`).
    ReadyOther,
    /// Give the sleep timer this many more seconds. A timer for the end of a song or an album
    /// becomes one for the time it had left, plus these.
    SleepLonger(f64),
    /// Fade out over the timer's last minute, or not (kept for next time).
    SleepFade(bool),
    /// The speed and pitch, at once; `true` for the song playing only (the next one plays as
    /// before). Off on bit-perfect and exclusive output.
    Tempo(crate::tempo::Tempo, bool),
    /// The system's sound was reset under the app (iOS's media services, after a Bluetooth or
    /// CarPlay crash): open the output again now and play on from the same place, playing or
    /// paused. With no output open, or the queue played to its end, nothing happens (the next
    /// Play opens a new one).
    ReopenOutput,
    /// Go to this time of the lyrics' clock (DESIGN part 20 rule 5: a tap on a lyric line): on a
    /// video, the line's place in the video (the line's time moved back by the shift there); on
    /// a song, a plain seek.
    SeekLyrics(f64),
    /// The Record look's record is taken by the hand (`true`) or let go (see `crate::deck`):
    /// the place follows [`Player::scratch_to`] while it is held. Paused, the record still
    /// sounds under the hand and comes to rest again when let go.
    Scratch(bool),
    /// The Record look's arm: put on the record (`true`) the song plays, spinning up; lifted,
    /// the record slows to a stop with the pitch falling, then pauses. Where the record cannot
    /// be scratched, plain play and pause.
    Arm(bool),
}

#[derive(Clone)]
pub struct Player {
    /// Who is told of each change of the clock (see [`Player::on_clock`]).
    clock: video_run::ClockSlot,
    stem_mix: Arc<crate::stems::StemMix>,
    effects: Arc<crate::effects::Registry>,
    deck: Arc<crate::deck::DeckControl>,
    tx: Sender<Command>,
    state: Arc<Mutex<PlaybackState>>,
    recovery: Arc<Mutex<queue_recovery::Recovery>>,
    worker: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}
impl Player {
    pub fn new(library: Library) -> Self {
        crate::video_quality::load(&library);
        let (tx, rx) = crossbeam_channel::unbounded();
        let settings = library.settings().unwrap_or_default();
        let state = Arc::new(Mutex::new(PlaybackState {
            volume: settings.volume,
            ..Default::default()
        }));
        let worker_state = state.clone();
        let recovery = Arc::default();
        let worker_recovery = Arc::clone(&recovery);
        let stem_mix = Arc::new(crate::stems::StemMix::default());
        let mix = stem_mix.clone();
        let effects = Arc::new(crate::effects::Registry::default());
        let registry = effects.clone();
        let clock: video_run::ClockSlot = Arc::default();
        let told = clock.clone();
        let deck = crate::deck::DeckControl::new();
        let hand = deck.clone();
        let worker = std::thread::Builder::new()
            .name("needle-playback".into())
            .spawn(move || {
                let mut worker =
                    Worker::new(library, worker_state, settings, Box::new(SystemOutput));
                worker.recovery = worker_recovery;
                worker.stem_mix = mix;
                worker.deck.control = hand;
                worker.clock.listener = told;
                worker.dsp = crate::dsp::DspControl::new(worker.settings.dsp.clone(), registry);
                worker.run(rx)
            })
            .expect("start audio worker");
        Self {
            clock,
            stem_mix,
            effects,
            deck,
            tx,
            state,
            recovery,
            worker: Arc::new(Mutex::new(Some(worker))),
        }
    }
    pub fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
    /// Be told the playback clock at once on each change (play, pause, seek, rate, a stall and
    /// its end, a new item), from the playback thread: return quickly. `None` stops it.
    pub fn on_clock(&self, listener: Option<Arc<dyn Fn(crate::video::Clock) + Send + Sync>>) {
        *self.clock.lock().unwrap_or_else(|e| e.into_inner()) = listener;
    }
    /// The Record look's hand moved the record `seconds` of sound from where it was taken (one
    /// turn is [`crate::deck::TURN_SECONDS`]; back is below 0), between `Command::Scratch(true)`
    /// and `Command::Scratch(false)`. Straight to the output, not through the worker.
    pub fn scratch_to(&self, seconds: f64) {
        self.deck.hand(seconds);
    }
    /// The effects plugins offer; the plugin host fills it.
    pub fn effects(&self) -> &Arc<crate::effects::Registry> {
        &self.effects
    }
    /// Live stem volumes for the track playing from stems.
    pub fn stem_mix(&self) -> &Arc<crate::stems::StemMix> {
        &self.stem_mix
    }
    pub fn state(&self) -> PlaybackState {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
    /// Stops the worker. It gets a few seconds to save the session and close the output; one
    /// that is stuck (for example on a music server that does not answer) is left behind, so
    /// Needle still closes at once, and an update never waits on it.
    pub fn shutdown(&self) {
        self.send(Command::Shutdown);
        if let Some(worker) = self.worker.lock().unwrap().take() {
            let until = Instant::now() + SHUTDOWN_WAIT;
            while !worker.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

/// A sample rate and format the system output must open at, for a phone's bit-perfect USB
/// mixer: it takes only music in exactly its own format. `None` lets the system choose.
static STREAM_FORMAT: Mutex<Option<StreamFormat>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamFormat {
    pub rate: u32,
    pub sample: StreamSample,
}

/// How each sample of a [`StreamFormat`] is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamSample {
    /// 16-bit whole numbers.
    Int16,
    /// 32-bit whole numbers, which many USB DACs ask for (they carry 16- and 24-bit music
    /// exactly).
    Int32,
    /// 32-bit float.
    Float32,
}

/// Sets the format the system output opens at (it applies when the output next opens).
pub fn set_stream_format(format: Option<StreamFormat>) {
    let mut current = STREAM_FORMAT.lock().unwrap_or_else(|e| e.into_inner());
    if *current != format {
        // The output open now has the old format: it opens again at the next Configure.
        FORMAT_CHANGED.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    *current = format;
}

/// The stream format changed since the output last opened (see [`set_stream_format`]).
static FORMAT_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Names of the connected output devices, enumerated afresh on each call.
pub fn devices() -> Result<Vec<String>> {
    let mut names: Vec<String> = vec![];
    for name in rodio::cpal::default_host()
        .output_devices()?
        .filter_map(|d| d.name().ok())
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}
/// The current system default output, if any.
pub fn default_device() -> Option<String> {
    rodio::cpal::default_host()
        .default_output_device()?
        .name()
        .ok()
}

/// Linear gain applied before volume. Album gain is used when enabled and
/// measured, otherwise track gain; the matching peak limits the gain so the
/// result does not clip, and the boost is capped at +24 dB.
pub fn replay_gain_factor(track: &Track, settings: &Settings) -> f64 {
    if !settings.replay_gain || (cfg!(windows) && settings.exclusive) {
        return 1.0;
    }
    let (db, peak) = match (settings.album_gain, track.album_replay_gain) {
        (true, Some(db)) => (db, track.album_peak),
        _ => match track.replay_gain {
            Some(db) => (db, track.replay_peak),
            None => return 1.0,
        },
    };
    let mut gain = 10f64.powf(db / 20.0);
    if let Some(peak) = peak.filter(|p| *p > 0.0) {
        gain = gain.min(1.0 / peak);
    }
    gain.min(16.0)
}
/// Local listening qualification: half the track or four minutes.
/// How a speaker should describe a song.
fn speaker_meta(track: &Track) -> crate::cast::Meta {
    crate::cast::Meta {
        title: track.title.clone(),
        artist: track.display_artist().to_string(),
        album: track.album.clone(),
        cover: track.artwork.clone(),
    }
}

/// A song whose length is still not known (0) counts after four minutes heard.
fn qualifies(listened: f64, duration: f64) -> bool {
    if duration <= 0.0 {
        return listened >= 240.0;
    }
    listened >= (duration * 0.5).min(240.0)
}
fn validate_loop(range: Option<(f64, f64)>, duration: f64) -> Result<Option<(f64, f64)>> {
    if let Some((a, b)) = range
        && (a < 0.0 || b <= a || b > duration)
    {
        bail!("Loop end must follow its start and stay within the track")
    }
    Ok(range)
}
/// Where to jump back to when an A–B loop reaches its end.
fn loop_restart(range: Option<(f64, f64)>, position: f64) -> Option<f64> {
    range.filter(|(_, b)| position >= *b).map(|(a, _)| a)
}
/// Previous restarts the current track after this many seconds.
const RESTART_AFTER: f64 = 3.0;
/// A tap in Up next on a song that is not up next any more (the list shown was read before
/// the queue changed): said, never a tap that does nothing.
const NOT_UP_NEXT: &str = "That song is no longer up next.";
/// The most seeks or volume changes merged into one before the worker ticks again.
const COALESCE: usize = 256;
/// How long closing waits for the audio worker to finish.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(3);

/// The play queue, independent of any output device. `staged` items are
/// already appended to the output; `pending` items are not. Items held aside
/// while repeating one track live in `repeat_tail`.
#[derive(Clone, Default)]
struct Queue {
    active: Option<QueueItem>,
    pending: VecDeque<QueueItem>,
    staged: VecDeque<QueueItem>,
    previous: Vec<QueueItem>,
    cycle: Vec<QueueItem>,
    repeat_tail: Vec<QueueItem>,
    repeat: Repeat,
    /// Shuffle stays on.
    shuffle: bool,
    /// With shuffle on, the list in its own order, for turning shuffle off and for Repeat All.
    order: Vec<QueueItem>,
    version: u64,
}
enum Edit {
    Unchanged,
    Done,
    /// Items already sent to the output changed; rebuild with this tail.
    Rebuild(Vec<QueueItem>),
}
impl Queue {
    fn restore(session: &Session, restored: Restored) -> (Self, f64) {
        let Restored {
            items,
            previous,
            mut cycle,
        } = restored;
        // Sessions saved before the cycle was kept: repeat what is known of it. A saved cycle
        // whose songs are all gone now stays empty.
        if session.cycle.is_empty() {
            cycle = previous.iter().chain(items.iter()).cloned().collect();
        }
        let mut items = items.into_iter();
        let active = items.next();
        let mut pending: VecDeque<_> = items.collect();
        let repeat_tail = if session.repeat == Repeat::One {
            pending.drain(..).collect()
        } else {
            vec![]
        };
        let position = if active
            .as_ref()
            .is_some_and(|i| session.position >= i.track.duration)
        {
            0.
        } else {
            session.position.max(0.)
        };
        let queue = Self {
            active,
            pending,
            repeat_tail,
            previous,
            cycle,
            repeat: session.repeat,
            shuffle: session.shuffle,
            version: 1,
            ..Default::default()
        };
        (queue, position)
    }
    fn session(&self, position: f64) -> Session {
        let place = self.place(position);
        Session {
            current: place.current,
            queue: self.waiting().map(identity).collect(),
            position: place.position,
            repeat: place.repeat,
            previous: place.previous,
            cycle: self.cycle.iter().map(identity).collect(),
            shuffle: place.shuffle,
            catalogue: self
                .catalogue_items()
                .into_iter()
                .map(|t| (**t).clone())
                .collect(),
            number: String::new(),
        }
    }
    /// The part of the session that changes as the queue plays on.
    fn place(&self, position: f64) -> Place {
        Place {
            current: self.active.as_ref().map(identity),
            position,
            previous: self.previous[self.previous.len().saturating_sub(PREVIOUS_KEPT)..]
                .iter()
                .map(identity)
                .collect(),
            repeat: self.repeat,
            shuffle: self.shuffle,
            ..Default::default()
        }
    }
    /// The songs after the one playing.
    fn waiting(&self) -> impl Iterator<Item = &QueueItem> {
        self.staged
            .iter()
            .chain(self.pending.iter())
            .chain(self.repeat_tail.iter())
    }
    /// What to keep of this queue as it is saved whole, as `number`.
    fn kept(&self, number: String) -> Kept {
        Kept {
            number,
            queue: self.waiting().map(hash_of).collect(),
            cycle: self.cycle_hash(),
            catalogue: self.catalogue_items().into_iter().cloned().collect(),
        }
    }
    /// How many songs of the session saved last have played on, when that is all that changed.
    fn played_on(&self, kept: &Kept) -> Option<usize> {
        if kept.number.is_empty() {
            return None;
        }
        let waiting: Vec<u64> = self.waiting().map(hash_of).collect();
        let taken = kept.queue.len().checked_sub(waiting.len())?;
        let known = |track: &SharedTrack| {
            let same = |kept: &SharedTrack| std::ptr::eq::<Track>(&**kept, &**track);
            kept.catalogue.iter().any(same)
        };
        (kept.queue[taken..] == waiting
            && kept.cycle == self.cycle_hash()
            && self.catalogue_items().into_iter().all(known))
        .then_some(taken)
    }
    fn cycle_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        for item in &self.cycle {
            hash_of(item).hash(&mut hasher);
        }
        hasher.finish()
    }
    /// The catalogue items in the queue, once each (see `Session::catalogue`).
    fn catalogue_items(&self) -> Vec<&SharedTrack> {
        let mut seen = std::collections::HashSet::new();
        self.active
            .iter()
            .chain(self.staged.iter())
            .chain(self.pending.iter())
            .chain(self.repeat_tail.iter())
            .chain(self.previous.iter().rev().take(PREVIOUS_KEPT))
            .chain(self.cycle.iter())
            .map(|i| &i.track)
            .filter(|t| crate::catalogue::is_catalogue_track(t) && seen.insert(t.id.as_str()))
            .take(CATALOGUE_KEPT)
            .collect()
    }
    fn touch(&mut self) {
        self.version += 1;
    }
    /// Give every copy of these songs in the queue this rating.
    fn rate(&mut self, ids: &[String], stars: i64) {
        let rated: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut changed = false;
        for item in self
            .active
            .iter_mut()
            .chain(self.pending.iter_mut())
            .chain(self.staged.iter_mut())
            .chain(self.previous.iter_mut())
            .chain(self.cycle.iter_mut())
            .chain(self.repeat_tail.iter_mut())
            .filter(|item| item.track.rating != stars && rated.contains(item.track.id.as_str()))
        {
            item.track.rating = stars;
            changed = true;
        }
        // A song that is not in the queue changes nothing in it: no new copy for the apps.
        if changed {
            self.touch();
        }
    }
    /// Items after the current one, in playing order.
    fn tail(&self) -> Vec<QueueItem> {
        self.staged
            .iter()
            .chain(self.pending.iter())
            .cloned()
            .collect()
    }
    /// What the listener sees as "up next", including items held by Repeat One.
    fn upcoming(&self) -> Vec<QueueItem> {
        self.staged
            .iter()
            .chain(self.pending.iter())
            .chain(self.repeat_tail.iter())
            .cloned()
            .collect()
    }
    fn load(&mut self, items: Vec<QueueItem>) {
        self.cycle = items.clone();
        self.pending = items.into();
        self.touch();
    }
    fn clear_playing(&mut self) {
        self.pending.clear();
        self.staged.clear();
        self.active = None;
        self.touch();
    }
    /// Holds a stopped queue: `items[0]` becomes current, the rest wait.
    fn hold(&mut self, items: Vec<QueueItem>) {
        let mut items = items.into_iter();
        self.active = items.next();
        self.staged.clear();
        self.pending = items.collect();
        self.touch();
    }
    /// Splits a play request; Repeat One plays the first item and holds the rest.
    fn play_request(&mut self, items: Vec<QueueItem>) -> Vec<QueueItem> {
        self.repeat_tail.clear();
        self.touch();
        if self.repeat == Repeat::One {
            let mut items = items.into_iter();
            let first = items.next().into_iter().collect();
            self.repeat_tail = items.collect();
            first
        } else {
            items
        }
    }
    fn append(&mut self, items: Vec<QueueItem>) {
        if self.repeat == Repeat::One && self.active.is_some() {
            self.repeat_tail.extend(items);
        } else {
            self.pending.extend(items);
        }
        self.touch();
    }
    fn insert_next(&mut self, items: Vec<QueueItem>) -> Edit {
        self.touch();
        if self.repeat == Repeat::One && self.active.is_some() {
            self.repeat_tail.splice(0..0, items);
            Edit::Done
        } else if self.staged.is_empty() {
            for item in items.into_iter().rev() {
                self.pending.push_front(item);
            }
            Edit::Done
        } else {
            let mut tail = items;
            tail.extend(self.tail());
            Edit::Rebuild(tail)
        }
    }
    fn remove(&mut self, index: usize) -> Edit {
        if self.repeat == Repeat::One {
            if index < self.repeat_tail.len() {
                self.repeat_tail.remove(index);
                self.touch();
                return Edit::Done;
            }
            return Edit::Unchanged;
        }
        if index < self.staged.len() {
            let mut queue = self.tail();
            queue.remove(index);
            Edit::Rebuild(queue)
        } else if self.pending.remove(index - self.staged.len()).is_some() {
            self.touch();
            Edit::Done
        } else {
            Edit::Unchanged
        }
    }
    fn move_item(&mut self, from: usize, to: usize) -> Edit {
        if self.repeat == Repeat::One {
            if from < self.repeat_tail.len() && to < self.repeat_tail.len() {
                let item = self.repeat_tail.remove(from);
                self.repeat_tail.insert(to, item);
                self.touch();
                return Edit::Done;
            }
            return Edit::Unchanged;
        }
        let staged = self.staged.len();
        let len = staged + self.pending.len();
        if from >= len || to >= len {
            Edit::Unchanged
        } else if from >= staged && to >= staged {
            let item = self.pending.remove(from - staged).unwrap();
            self.pending.insert(to - staged, item);
            self.touch();
            Edit::Done
        } else {
            let mut queue = self.tail();
            let item = queue.remove(from);
            queue.insert(to, item);
            Edit::Rebuild(queue)
        }
    }
    /// Changes repeat mode; entering or leaving Repeat One moves the queue.
    fn set_repeat(&mut self, repeat: Repeat) -> Option<Vec<QueueItem>> {
        let previous = self.repeat;
        self.repeat = repeat;
        self.touch();
        if repeat == Repeat::One && previous != Repeat::One {
            self.repeat_tail = self.tail();
            Some(vec![])
        } else if previous == Repeat::One && repeat != Repeat::One {
            Some(std::mem::take(&mut self.repeat_tail))
        } else {
            None
        }
    }
    /// Next under Repeat One takes the first held item. The song left (and one still on its
    /// way to the output) goes to `previous`, as with any other Next.
    fn next_held(&mut self) -> Option<QueueItem> {
        if self.repeat != Repeat::One || self.repeat_tail.is_empty() {
            return None;
        }
        self.previous.extend(self.active.take());
        self.previous.extend(self.staged.drain(..));
        self.previous.extend(self.pending.drain(..));
        self.touch();
        Some(self.repeat_tail.remove(0))
    }
    /// Removes and returns upcoming item `index` and what follows it, to play. The songs
    /// before it are not lost: they go to `previous` in playing order after the playing one,
    /// so Previous walks back through them one by one (and Repeat All's `cycle` is kept by
    /// the caller).
    fn jump(&mut self, index: usize) -> Option<Vec<QueueItem>> {
        let (skipped, items) = if self.repeat == Repeat::One {
            if index >= self.repeat_tail.len() {
                return None;
            }
            let mut skipped: Vec<QueueItem> = self.repeat_tail.drain(..=index).collect();
            let item = skipped.pop();
            (skipped, item.into_iter().collect())
        } else {
            let mut skipped = self.tail();
            if index >= skipped.len() {
                return None;
            }
            let items = skipped.split_off(index);
            (skipped, items)
        };
        self.previous.extend(self.active.take());
        self.previous.extend(skipped);
        self.touch();
        Some(items)
    }
    /// The list to play for Previous: the last played item, then everything after. Under
    /// Repeat One only that item: the song left and the rest are held up next (`repeat_tail`),
    /// where Next, a tap in Up next (`jump`) and the end of the song look for them.
    fn back(&mut self) -> Option<Vec<QueueItem>> {
        let previous = self.previous.pop()?;
        let after: Vec<QueueItem> = self
            .active
            .iter()
            .chain(self.staged.iter())
            .chain(self.pending.iter())
            .cloned()
            .collect();
        if self.repeat == Repeat::One {
            self.repeat_tail.splice(0..0, after);
            self.touch();
            return Some(vec![previous]);
        }
        let mut items = vec![previous];
        items.extend(after);
        Some(items)
    }
    /// Records that the output started `item`.
    fn started(&mut self, item: QueueItem) {
        if let Some(active) = self.active.take() {
            self.previous.push(active);
        }
        // Songs put on the output before it and skipped before their first sample (Next
        // pressed again before the output reached them) never say they started: they are
        // left, as any song skipped, and not kept up next.
        if let Some(at) = self.staged.iter().position(|s| s.track.id == item.track.id) {
            self.previous.extend(self.staged.drain(..at));
            self.staged.pop_front();
        }
        self.active = Some(item);
        self.touch();
    }
    /// What to play when everything has finished.
    fn after_end(&self) -> Vec<QueueItem> {
        match self.repeat {
            Repeat::One => self.active.clone().into_iter().collect(),
            // With shuffle on, the list again in a new random order.
            Repeat::All if self.shuffle => {
                let mut all = self.list().to_vec();
                shuffled(&mut all);
                all
            }
            Repeat::All => self.cycle.clone(),
            Repeat::Off => vec![],
        }
    }
    /// The list in its own order (with shuffle on, as it was before it was shuffled).
    fn list(&self) -> &[QueueItem] {
        if self.order.is_empty() {
            &self.cycle
        } else {
            &self.order
        }
    }
    /// Up next with shuffle turned off: the list's songs after the playing one, in the list's
    /// own order, then the songs queued from elsewhere as they were. The list's songs before
    /// the playing one are left out: in the list's order they have played.
    fn unshuffled(&self) -> Vec<QueueItem> {
        type Key = (String, String);
        let key = |i: &QueueItem| (i.track.id.clone(), i.reason.clone());
        let count = |items: &mut dyn Iterator<Item = &QueueItem>| {
            let mut counts: HashMap<Key, usize> = HashMap::new();
            for item in items {
                *counts.entry(key(item)).or_default() += 1;
            }
            counts
        };
        let take =
            |counts: &mut HashMap<Key, usize>, item: &QueueItem| match counts.get_mut(&key(item)) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    true
                }
                _ => false,
            };
        let list = self.list();
        let upcoming = self.upcoming();
        let start = self
            .active
            .as_ref()
            .and_then(|a| list.iter().position(|o| key(o) == key(a)))
            .map_or(0, |i| i + 1);
        let mut queued = count(&mut upcoming.iter());
        let mut tail: Vec<QueueItem> = list[start..]
            .iter()
            .filter(|item| take(&mut queued, item))
            .cloned()
            .collect();
        let mut in_list = count(&mut list.iter());
        for item in upcoming {
            if !take(&mut in_list, &item) {
                tail.push(item);
            }
        }
        tail
    }
}

/// How a saved session names a song in the queue.
fn identity(item: &QueueItem) -> (String, String) {
    (item.track.id.clone(), item.reason.clone())
}
fn hash_of(item: &QueueItem) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (&item.track.id, &item.reason).hash(&mut hasher);
    hasher.finish()
}

/// Puts songs in a random order.
fn shuffled(items: &mut [QueueItem]) {
    use rand::seq::SliceRandom;
    items.shuffle(&mut rand::thread_rng());
}

/// Holds back the song after the one playing, for a sleep timer that ends with a song or an
/// album: that song gives silence instead of starting, and says so.
#[derive(Default)]
struct Gate {
    /// The song held (its number from `Worker::append`); 0 for none.
    hold: std::sync::atomic::AtomicU64,
    hit: std::sync::atomic::AtomicBool,
    /// Songs queued on the output and taken back (numbers `drop_from..=drop_to`, 0 for none):
    /// each ends before its first sample. `waiting` counts those the output has not reached.
    drop_from: std::sync::atomic::AtomicU64,
    drop_to: std::sync::atomic::AtomicU64,
    waiting: std::sync::atomic::AtomicUsize,
}
impl Gate {
    fn dropped(&self, serial: u64) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        let from = self.drop_from.load(SeqCst);
        from != 0 && serial >= from && serial <= self.drop_to.load(SeqCst)
    }
    fn clear_dropped(&self) {
        use std::sync::atomic::Ordering::SeqCst;
        self.drop_from.store(0, SeqCst);
        self.drop_to.store(0, SeqCst);
        self.waiting.store(0, SeqCst);
    }
}

struct Marked<S> {
    inner: S,
    item: QueueItem,
    started: bool,
    epoch: u64,
    tx: Sender<(u64, QueueItem, u64)>,
    gate: Arc<Gate>,
    serial: u64,
    /// Taken back before it started (see [`Gate`]), and counted as passed.
    skipped: bool,
    /// For the visualizer: mono samples gathered since the last hand-over, the frame being
    /// summed, and how many samples until it is asked again whether anyone is looking.
    scope: Vec<f32>,
    frame: f32,
    channel: u16,
    look_in: u32,
    looking: bool,
    /// Samples given since the last whole frame (its silence while held too): a hold or an
    /// end is always a whole frame, else every later frame would come one side off (left as
    /// right: the owner's "the track is wrong").
    side: u16,
}
impl<S: Source> Marked<S> {
    fn new(
        inner: S,
        item: QueueItem,
        epoch: u64,
        tx: Sender<(u64, QueueItem, u64)>,
        gate: Arc<Gate>,
        serial: u64,
    ) -> Self {
        Self {
            inner,
            item,
            started: false,
            epoch,
            tx,
            gate,
            serial,
            skipped: false,
            scope: Vec::with_capacity(512),
            frame: 0.,
            channel: 0,
            look_in: 0,
            looking: false,
            side: 0,
        }
    }

    /// One more sample given out.
    fn gave(&mut self) {
        self.side += 1;
        if self.side >= self.inner.channels().max(1) {
            self.side = 0;
        }
    }
}
impl<S: Source> Iterator for Marked<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        use std::sync::atomic::Ordering::Relaxed;
        if !self.started && self.gate.dropped(self.serial) {
            if !self.skipped {
                self.skipped = true;
                // One fewer waiting, never below 0. A plain compare-exchange loop: newer Rust
                // deprecates `fetch_update` for `try_update`, which older toolchains lack.
                let waiting = &self.gate.waiting;
                let mut n = waiting.load(Relaxed);
                while n > 0 {
                    match waiting.compare_exchange_weak(n, n - 1, Relaxed, Relaxed) {
                        Ok(_) => break,
                        Err(now) => n = now,
                    }
                }
            }
            return None;
        }
        if !self.started && self.gate.hold.load(Relaxed) == self.serial {
            self.gate.hit.store(true, Relaxed);
            self.gave();
            return Some(0.);
        }
        // Held to the middle of a frame: silence to its end first.
        if !self.started && self.side != 0 {
            self.gave();
            return Some(0.);
        }
        let sample = self.inner.next();
        if sample.is_none() && self.side != 0 {
            // Ended in the middle of a frame: the next item starts on a whole one.
            self.gave();
            return Some(0.);
        }
        if sample.is_some() {
            self.gave();
        }
        if sample.is_some() && !self.started {
            self.started = true;
            let _ = self.tx.send((self.epoch, self.item.clone(), self.serial));
        }
        if let Some(value) = sample {
            if self.look_in == 0 {
                self.looking = crate::scope::wanted();
                self.look_in = 4096;
            }
            self.look_in -= 1;
            if self.looking {
                let channels = self.inner.channels().max(1);
                self.frame += value;
                self.channel += 1;
                if self.channel >= channels {
                    self.scope.push(self.frame / channels as f32);
                    self.frame = 0.;
                    self.channel = 0;
                    if self.scope.len() >= 512 {
                        crate::scope::push(&self.scope, self.inner.sample_rate());
                        self.scope.clear();
                    }
                }
            }
        }
        sample
    }
}
impl<S: Source> Source for Marked<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }
    fn channels(&self) -> u16 {
        self.inner.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> std::result::Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)
    }
}

/// A shared-mode output: a sink the device pulls from, and a slot the device
/// fills when it fails. `stream` controls the device lifetime.
struct OpenOutput {
    sink: Arc<Sink>,
    name: String,
    rate: u32,
    channels: u16,
    failure: Arc<Mutex<Option<String>>>,
    stream: Box<dyn idle::OutputGuard>,
    /// For a speaker on the network.
    network: Option<Arc<crate::cast::output::Control>>,
    /// Seconds the device plays behind what it is given, as far as the output knows (0: not
    /// known).
    latency: f64,
}
trait OutputOpener {
    /// Opens the named device, or the default for `None`. `Ok(None)` means the
    /// named device is not connected.
    fn open(&mut self, device: Option<&str>) -> Result<Option<OpenOutput>>;
    fn default_name(&mut self) -> Option<String>;
}
struct SystemOutput;
impl OutputOpener for SystemOutput {
    fn open(&mut self, device: Option<&str>) -> Result<Option<OpenOutput>> {
        // Whatever opens now (a speaker on the network takes no format), the change is met.
        FORMAT_CHANGED.store(false, std::sync::atomic::Ordering::SeqCst);
        let group = device.and_then(crate::cast::Group::from_device_name);
        let speaker = device.and_then(crate::cast::Speaker::from_device_name);
        if group.is_some() || speaker.is_some() {
            let network = match (group, speaker) {
                (Some(group), _) => crate::cast::output::open_group(&group)?,
                (_, Some(speaker)) => crate::cast::output::open(&speaker)?,
                _ => unreachable!(),
            };
            return Ok(Some(OpenOutput {
                sink: network.sink,
                name: network.name,
                rate: network.rate,
                channels: network.channels,
                failure: network.failure,
                stream: Box::new(network.guard),
                network: Some(network.control),
                // The speaker's delay is taken off the position already (its lag).
                latency: 0.,
            }));
        }
        let host = rodio::cpal::default_host();
        let device = match device {
            Some(name) => match host
                .output_devices()?
                .find(|d| d.name().is_ok_and(|n| n == name))
            {
                Some(device) => device,
                None => return Ok(None),
            },
            None => host
                .default_output_device()
                .context("No audio output device is available")?,
        };
        let name = device.name().unwrap_or_else(|_| "System output".into());
        let failure = Arc::new(Mutex::new(None));
        let format = *STREAM_FORMAT.lock().unwrap_or_else(|e| e.into_inner());
        let errors = failure.clone();
        let open = move || -> Result<rodio::OutputStream> {
            let slot = errors.clone();
            let mut builder = OutputStreamBuilder::from_device(device.clone())?;
            if let Some(format) = format {
                builder = builder
                    .with_channels(2)
                    .with_sample_rate(format.rate)
                    .with_sample_format(match format.sample {
                        StreamSample::Int16 => rodio::cpal::SampleFormat::I16,
                        StreamSample::Int32 => rodio::cpal::SampleFormat::I32,
                        StreamSample::Float32 => rodio::cpal::SampleFormat::F32,
                    });
            }
            let mut stream = builder
                .with_error_callback(move |error| {
                    if let Ok(mut slot) = slot.lock() {
                        slot.get_or_insert_with(|| format!("Audio device error: {error}"));
                    }
                })
                .open_stream()?;
            stream.log_on_drop(false);
            Ok(stream)
        };
        let stream = open()?;
        let (sink, source) = Sink::new();
        // What the system tells of the shared output's delay: WASAPI's device period on
        // Windows; elsewhere the output layer does not say (the app may: `video`).
        #[cfg(windows)]
        let latency = crate::exclusive::shared_latency(Some(&name)).unwrap_or(0.);
        #[cfg(not(windows))]
        let latency = 0.;
        Ok(Some(OpenOutput {
            sink: Arc::new(sink),
            name,
            rate: stream.config().sample_rate(),
            channels: stream.config().channel_count(),
            failure,
            stream: Box::new(idle::LocalStream::new(stream, source, open)),
            network: None,
            latency,
        }))
    }
    fn default_name(&mut self) -> Option<String> {
        default_device()
    }
}

struct Worker {
    library: Library,
    state: Arc<Mutex<PlaybackState>>,
    settings: Settings,
    opener: Box<dyn OutputOpener + Send>,
    output: Option<OpenOutput>,
    // The final hardware or speaker buffer can outlive the final decoded sample.
    draining: Option<(Instant, OpenOutput)>,
    sink: Option<Arc<Sink>>,
    queue: Queue,
    recovery: Arc<Mutex<queue_recovery::Recovery>>,
    queue_time: queue_time::QueueTime,
    #[cfg(windows)]
    exclusive: Option<crate::exclusive::Output>,
    /// An output the app brought (see `platform_output`), while it plays.
    platform: Option<crate::platform_output::Running>,
    started_tx: Sender<(u64, QueueItem, u64)>,
    started_rx: Receiver<(u64, QueueItem, u64)>,
    /// A song from a server being opened on a helper thread (see `fill`).
    opening: Option<Opening>,
    opened_tx: Sender<Opened>,
    opened_rx: Receiver<Opened>,
    epoch: u64,
    listen: Option<Listen>,
    last_tick: Instant,
    last_audible: Instant,
    // Keep the final song on screen after dropping its device. Play restarts it.
    ended_at: Option<f64>,
    saved_position: Option<PositionMark>,
    playing: bool,
    loop_range: Option<(f64, f64)>,
    /// The song the A–B loop belongs to: another song playing ends it.
    loop_track: Option<String>,
    resume_position: f64,
    /// A seek that waits for its part of a stream, and when the stream last waited: the
    /// song's time shows (and is saved as) that place until it gets there.
    pending_seek: Option<(f64, Instant)>,
    last_session_save: Instant,
    saved_version: u64,
    kept: Kept,
    published_version: u64,
    lost: Option<String>,
    progress: (Duration, Instant),
    stall_timeout: Duration,
    seek_timeout: Duration,
    default_check: Duration,
    last_default_check: Instant,
    dsp: Arc<crate::dsp::DspControl>,
    stem_mix: Arc<crate::stems::StemMix>,
    stems: Option<(String, std::path::PathBuf)>,
    /// The last queued song's ending, which the next song may crossfade over.
    ending: Option<(Track, Arc<crate::crossfade::Ending>)>,
    /// The endings of queued songs that have not started yet, in playing order, by track id;
    /// each moves to `active_ending` as its song starts.
    endings: Vec<(String, Arc<crate::crossfade::Ending>)>,
    /// The playing song's ending, so Next can keep a skipped song from fading under the next.
    active_ending: Option<Arc<crate::crossfade::Ending>>,
    /// Playback is held silent while the seek bar is held, and goes on when it is let go.
    scrub_resume: bool,
    /// A song from a music server that is connecting: shown as playing (at 0:00) until its
    /// first samples arrive, so the old song does not stay on screen meanwhile.
    loading: Option<QueueItem>,
    /// The speed and pitch every song follows, and the song's own time.
    tempo: Arc<crate::tempo::TempoControl>,
    /// "Only for this song": the song (by id) the speed and pitch are for.
    tempo_song: Option<String>,
    /// The Record look's record under the hand, and its arm (see `deck_run`).
    deck: deck_run::DeckRun,
    sleep: Option<Sleep>,
    sleep_ended: u64,
    /// The song and its place at the last tick, for what was heard (see `tick`).
    heard_at: Option<(String, f64)>,
    /// The sleep timer's fade: 1 is the full volume.
    fade: f32,
    gate: Arc<Gate>,
    /// Each song put on the output gets a number; the ones not started yet, with their
    /// albums, in order.
    serial: u64,
    staged_serials: VecDeque<(u64, String)>,
    /// A song an outside player plays, or one waiting for the song before it to end.
    outside: outside_run::Outside,
    /// Catalogue link songs that failed, and the kind of the error shown.
    links: links::Links,
    /// The clock for a video's picture, and who is told of its changes.
    clock: video_run::ClockState,
    /// The smooth switch between a song and its video.
    switch: switch_run::SwitchRun,
    /// A song's pair, found for a row that did not keep one.
    rows: rows_run::RowsRun,
    /// A video's lyrics' clock: its background check (DESIGN part 20).
    lyrics: lyrics_run::LyricsRun,
    /// Tests open streamed songs their own way (their own cache and links).
    #[cfg(test)]
    stream_opener: Option<StreamOpener>,
}

#[cfg(test)]
type StreamOpener = Arc<dyn Fn(&Track) -> Result<Box<dyn Source + Send>> + Send + Sync>;

/// The sleep timer as it runs.
struct Sleep {
    kind: SleepKind,
    fade: bool,
    /// When a timer for a time ends.
    deadline: Option<Instant>,
}

/// Which album a song is on, to tell when an album ends; a song with no album is an album of
/// its own.
fn album_key(track: &Track) -> String {
    if track.album.is_empty() {
        format!("\u{1}{}", track.id)
    } else {
        let artist = if track.album_artist.is_empty() {
            &track.artist
        } else {
            &track.album_artist
        };
        format!(
            "{}\u{1}{}",
            track.album.to_lowercase(),
            artist.to_lowercase()
        )
    }
}
impl Worker {
    fn persist_audio_settings(&self) -> Result<()> {
        self.library.update_settings(|s| {
            s.volume = self.settings.volume;
            s.output_device = self.settings.output_device.clone();
            s.exclusive = self.settings.exclusive;
            s.replay_gain = self.settings.replay_gain;
            s.album_gain = self.settings.album_gain;
            s.autoplay_query = self.settings.autoplay_query.clone();
            s.crossfade = self.settings.crossfade;
            s.dsp = self.settings.dsp.clone();
        })?;
        Ok(())
    }
    /// Whether new settings change how the sound is opened: the output, its gain, the overlap
    /// of songs, or the equalizer turning on or off (songs queued without it would not hear
    /// it). Then the song is opened again where it was.
    fn needs_reopen(&self, new: &Settings) -> bool {
        let off = |d: &crate::dsp::Dsp| d.is_transparent() && !d.eq;
        new.output_device != self.settings.output_device
            || new.exclusive != self.settings.exclusive
            || new.replay_gain != self.settings.replay_gain
            || new.album_gain != self.settings.album_gain
            || new.crossfade != self.settings.crossfade
            || off(&new.dsp) != off(&self.settings.dsp)
            // A bit-perfect USB mixer takes only its own format; a speaker on the network
            // takes none, so a change made while casting does not open it again.
            || (FORMAT_CHANGED.load(std::sync::atomic::Ordering::SeqCst)
                && !new.output_device.as_deref().is_some_and(crate::cast::is_network))
    }
    /// Whether output is exclusive. That is WASAPI's, so elsewhere the setting (kept as it is,
    /// for when the library is opened on Windows again) is ignored.
    fn exclusive(&self) -> bool {
        cfg!(windows) && self.settings.exclusive || self.platform_output().is_some()
    }
    /// The output the app brought, when it is set, has not failed, and no speaker on the
    /// network is chosen.
    fn platform_output(&self) -> Option<Arc<dyn crate::platform_output::PlatformOutput>> {
        if self.speaker() {
            return None;
        }
        crate::platform_output::active()
    }
    fn new(
        library: Library,
        state: Arc<Mutex<PlaybackState>>,
        settings: Settings,
        opener: Box<dyn OutputOpener + Send>,
    ) -> Self {
        let (started_tx, started_rx) = crossbeam_channel::unbounded();
        let (opened_tx, opened_rx) = crossbeam_channel::unbounded();
        let mut session = library
            .get_json::<Session>("playback_session")
            .ok()
            .flatten()
            .unwrap_or_default();
        if let Ok(Some(place)) = library.get_json::<Place>("playback_place") {
            session.play_on(place);
        }
        if let Some(mark) = library
            .get_json::<PositionMark>("playback_position")
            .ok()
            .flatten()
            && session
                .current
                .as_ref()
                .is_some_and(|(id, _)| *id == mark.track_id)
        {
            session.position = mark.position;
        }
        let restored = session.resolve(&library);
        let (queue, resume_position) = Queue::restore(&session, restored);
        let saved_version = queue.version;
        let dsp = crate::dsp::DspControl::new(settings.dsp.clone(), Default::default());
        let tempo = crate::tempo::TempoControl::new(settings.tempo());
        let mut worker = Self {
            dsp,
            tempo,
            tempo_song: None,
            deck: deck_run::DeckRun::default(),
            sleep: None,
            sleep_ended: 0,
            fade: 1.,
            gate: Arc::default(),
            serial: 0,
            staged_serials: VecDeque::new(),
            outside: outside_run::Outside::default(),
            links: links::Links::default(),
            clock: video_run::ClockState::default(),
            switch: switch_run::SwitchRun::default(),
            rows: rows_run::RowsRun::default(),
            lyrics: lyrics_run::LyricsRun::default(),
            #[cfg(test)]
            stream_opener: None,
            stem_mix: Arc::default(),
            stems: None,
            ending: None,
            endings: Vec::new(),
            active_ending: None,
            scrub_resume: false,
            library,
            state,
            settings,
            opener,
            output: None,
            draining: None,
            sink: None,
            queue,
            recovery: Arc::default(),
            queue_time: Default::default(),
            started_tx,
            started_rx,
            opening: None,
            opened_tx,
            opened_rx,
            epoch: 0,
            listen: None,
            loading: None,
            last_tick: Instant::now(),
            last_audible: Instant::now(),
            ended_at: None,
            saved_position: None,
            playing: false,
            loop_range: None,
            loop_track: None,
            resume_position,
            pending_seek: None,
            last_session_save: Instant::now(),
            saved_version,
            kept: Kept::default(),
            published_version: 0,
            lost: None,
            progress: (Duration::ZERO, Instant::now()),
            stall_timeout: Duration::from_secs(3),
            seek_timeout: Duration::from_secs(2),
            default_check: Duration::from_secs(2),
            last_default_check: Instant::now(),
            #[cfg(windows)]
            exclusive: None,
            platform: None,
            heard_at: None,
        };
        worker.restore_play();
        worker
    }
    /// A play kept at the last quit: it goes on when its song is the one waiting to resume;
    /// else it is recorded now (by what was heard), as it would have been at the quit.
    fn restore_play(&mut self) {
        let Ok(Some(listen)) = self.library.get_json::<Listen>(PLAY_KEPT) else {
            return;
        };
        let _ = self.library.set_json(PLAY_KEPT, &Option::<Listen>::None);
        let waiting = self
            .queue
            .active
            .as_ref()
            .map(|i| crate::video::listen_key(&i.track));
        if waiting.as_deref() == Some(listen.track_id.as_str()) {
            self.listen = Some(listen);
        } else {
            self.listen = Some(listen);
            self.finish_listen();
        }
    }
    /// Where the playing song is on the output, in the song's own time (which runs faster or
    /// slower than the clock at another speed).
    fn sink_position(&self, sink: &Sink) -> f64 {
        if let Some(position) = self.switched_position(sink) {
            return position;
        }
        self.queue
            .active
            .as_ref()
            .and_then(|item| self.tempo.position(&item.track.id))
            .unwrap_or_else(|| sink.get_pos().as_secs_f64())
    }
    fn position(&self) -> f64 {
        if let Some(at) = self.ended_at {
            return at;
        }
        if let Some(position) = self.outside_position() {
            return position;
        }
        let now = self
            .sink
            .as_ref()
            .map(|s| self.sink_position(s))
            .unwrap_or(self.resume_position);
        match self.pending_seek {
            Some((target, _)) if self.sink.is_some() && now + 0.5 < target => target,
            _ => now,
        }
    }
    fn save_session(&mut self) -> Result<()> {
        let position = match (self.pending_seek, &self.sink) {
            _ if self.outside.run.is_some() => self.position(),
            (Some(_), Some(_)) => self.position(),
            (None, Some(s)) if !s.empty() => self.sink_position(s),
            (None, Some(_)) => 0.,
            (_, None) => self.resume_position,
        };
        if self.saved_version != self.queue.version {
            if let Some(taken) = self.queue.played_on(&self.kept) {
                let place = Place {
                    session: self.kept.number.clone(),
                    taken,
                    ..self.queue.place(position)
                };
                self.library.set_json("playback_place", &place)?;
            } else {
                let number = uuid::Uuid::new_v4().to_string();
                let session = Session {
                    number: number.clone(),
                    ..self.queue.session(position)
                };
                self.library.set_json("playback_session", &session)?;
                self.kept = self.queue.kept(number);
            }
            self.saved_version = self.queue.version;
        }
        let mark = PositionMark {
            track_id: self
                .queue
                .active
                .as_ref()
                .map(|i| i.track.id.clone())
                .unwrap_or_default(),
            position,
        };
        if self.saved_position.as_ref() != Some(&mark) {
            self.library.set_json("playback_position", &mark)?;
            self.saved_position = Some(mark);
        }
        Ok(())
    }
    fn fail(&mut self, error: anyhow::Error) {
        crate::logfile::error(format!("Playback: {error:#}"));
        self.state.lock().unwrap().error = Some(crate::logfile::hide_links(&format!("{error:#}")));
    }
    fn finish_listen(&mut self) {
        if let Some(mut listen) = self.listen.take() {
            listen.qualified = qualifies(listen.listened_seconds, listen.duration);
            if listen.listened_seconds > 0.5
                && let Err(e) = self.library.record_listen(&listen)
            {
                self.fail(e);
            }
        }
    }
    /// Drops the output device without touching the queue.
    fn release(&mut self) {
        self.ended_at = None;
        self.draining = None;
        // The output's queued songs go with it, and their endings too.
        self.endings.clear();
        self.active_ending = None;
        self.pending_seek = None;
        self.epoch += 1;
        // A song still opening for the old output is not wanted any more.
        self.opening = None;
        self.ending = None;
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.staged_serials.clear();
        self.gate
            .hold
            .store(0, std::sync::atomic::Ordering::Relaxed);
        self.gate
            .hit
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.gate.clear_dropped();
        self.tempo.clear_position();
        self.switch.reset();
        #[cfg(windows)]
        {
            self.exclusive = None;
        }
        self.platform = None;
        self.output = None;
    }
    /// Act on the songs the output has started since last time: the listen, the speaker's
    /// details, the queue, and which ending is the playing song's.
    fn take_started(&mut self) {
        while let Ok((epoch, item, serial)) = self.started_rx.try_recv() {
            if epoch != self.epoch {
                continue;
            }
            while self
                .staged_serials
                .front()
                .is_some_and(|(s, _)| *s <= serial)
            {
                self.staged_serials.pop_front();
            }
            // This song's ending (the first one queued for it) is now the playing one's.
            self.active_ending = self
                .endings
                .iter()
                .position(|(id, _)| *id == item.track.id)
                .map(|i| self.endings.remove(i).1);
            // A song that plays ends a run of outside songs that failed.
            self.outside.failures = 0;
            self.switch_started(serial, &item);
            self.song_started(item);
        }
    }
    /// A song has started (on the output, or in an outside player): the speed, the listen, the
    /// speaker's details, and the queue.
    fn song_started(&mut self, item: QueueItem) {
        crate::plugin_calls::switch_step("an item started playing");
        // A video plays with its picture shown: what it offers is known, also when no answer of
        // its source came in this run (its stream already here, a start of the app with it).
        if crate::video::shows_picture(&item.track)
            && let Some(key) = crate::video::video_of(&item.track)
        {
            crate::video_quality::know_offers(&key);
        }
        // A song plays: the network is there.
        self.links.network_since = None;
        {
            // "Only for this song": the next song plays at the kept speed again.
            if self
                .tempo_song
                .as_ref()
                .is_some_and(|id| *id != item.track.id)
            {
                self.tempo_song = None;
                self.tempo
                    .set(self.library.settings().unwrap_or_default().tempo());
            }
            // A video of a song is a play of the song: a switch between the two goes on in the
            // same play.
            let key = crate::video::listen_key(&item.track);
            let continuing = self
                .listen
                .as_ref()
                .is_some_and(|listen| listen.track_id == key)
                && self.queue.active.is_none();
            if continuing && let Some(listen) = self.listen.as_mut() {
                listen.duration = item.track.duration;
            }
            if !continuing {
                self.finish_listen();
                // A video's play is its own; it goes out under its song's names.
                let (title, artist, album) = crate::video::told_names(&item.track);
                self.listen = Some(Listen {
                    id: uuid::Uuid::new_v4().to_string(),
                    track_id: key,
                    title,
                    artist,
                    album,
                    album_artist: item.track.album_artist.clone(),
                    cover: crate::video::small_cover_link(&item.track).unwrap_or_default(),
                    started_at: chrono::Utc::now().timestamp(),
                    listened_seconds: 0.0,
                    duration: item.track.duration,
                    qualified: false,
                });
            }
            if let Some(control) = self.network() {
                control.set_meta(speaker_meta(&item.track));
            }
            if self
                .loading
                .as_ref()
                .is_some_and(|l| l.track.id == item.track.id)
            {
                self.loading = None;
            }
            let track = item.track.clone();
            self.queue.started(item);
            self.find_pair(&track);
            // Only go beyond the next song once it is staged. Recheck the candidate
            // after a settled start, so a series of skips costs no extra downloads.
            if !self.queue.staged.is_empty()
                && let Some(after) = self.queue.pending.front().filter(|i| {
                    i.track.is_streamed()
                        && crate::outside::kind_of(&i.track) == crate::outside::StreamKind::Link
                        && !crate::catalogue::is_catalogue_track(&i.track)
                })
            {
                self.rows.prefetch = Some(after.track.id.clone());
            }
        }
    }
    fn close(&mut self) {
        self.finish_listen();
        self.stop_outside();
        self.release();
        self.queue.clear_playing();
        self.playing = false;
        self.scrub_resume = false;
        self.loading = None;
    }
    /// Keeps `items` as a paused queue at `position` with no output open.
    /// Toggle resumes from there.
    fn suspend(&mut self, items: Vec<QueueItem>, position: f64) {
        self.stop_outside();
        self.release();
        self.queue.hold(items);
        self.resume_position = position;
        self.playing = false;
    }
    /// Whether the output is a speaker on the network.
    fn speaker(&self) -> bool {
        self.settings
            .output_device
            .as_deref()
            .is_some_and(crate::cast::is_network)
    }
    fn network(&self) -> Option<Arc<crate::cast::output::Control>> {
        self.output.as_ref().and_then(|o| o.network.clone())
    }
    fn open(&mut self) -> Result<()> {
        self.last_audible = Instant::now();
        // An output the app brought (Needle's own USB driver on Android) plays everything
        // while it is set, bit-perfect, as exclusive output does.
        if let Some(output) = self.platform_output() {
            if self.platform.is_some() {
                return Ok(());
            }
            crate::platform_output::CHANGED.store(false, std::sync::atomic::Ordering::SeqCst);
            let (sink, source) = Sink::new();
            let sink = Arc::new(sink);
            output.set_volume(self.settings.volume * self.fade);
            self.platform = Some(crate::platform_output::Running::start(
                output,
                source,
                Arc::downgrade(&sink),
                self.state.clone(),
            ));
            self.sink = Some(sink);
            self.progress = (Duration::ZERO, Instant::now());
            return Ok(());
        }
        // Exclusive output is WASAPI's; elsewhere the setting (synced from Windows, say) is
        // ignored and Needle plays through the shared output.
        #[cfg(windows)]
        if self.exclusive() && !self.speaker() {
            if self.exclusive.is_some() {
                return Ok(());
            }
            let (sink, source) = Sink::new();
            let sink = Arc::new(sink);
            self.exclusive = Some(crate::exclusive::Output::start(
                source,
                Arc::downgrade(&sink),
                self.settings.output_device.clone(),
                self.state.clone(),
            ));
            self.sink = Some(sink);
            return Ok(());
        }
        if self.output.is_some() {
            return Ok(());
        }
        let requested = self.settings.output_device.clone();
        let mut notice = None;
        let output = match self.opener.open(requested.as_deref())? {
            Some(output) => output,
            None => {
                let output = self
                    .opener
                    .open(None)?
                    .context("No audio output device is available")?;
                notice = Some(format!(
                    "{} is not connected. Playing through {} instead.",
                    requested.unwrap_or_default(),
                    output.name
                ));
                output
            }
        };
        output.sink.set_volume(self.settings.volume * self.fade);
        {
            let mut state = self.state.lock().unwrap();
            state.output = output.name.clone();
            state.output_rate = output.rate;
            state.output_channels = output.channels;
            state.exclusive = false;
            state.output_notice = notice;
        }
        self.sink = Some(output.sink.clone());
        self.progress = (Duration::ZERO, Instant::now());
        if let (Some(control), Some(item)) = (&output.network, self.queue.pending.front()) {
            control.set_meta(speaker_meta(&item.track));
        }
        self.output = Some(output);
        Ok(())
    }
    fn play(&mut self, items: Vec<QueueItem>) -> Result<()> {
        self.start_queue(items, false)
    }
    fn start_queue(&mut self, items: Vec<QueueItem>, restoring: bool) -> Result<()> {
        crate::video::clear_picture_state_of(items.iter().map(|i| i.track.id.as_str()));
        self.close();
        self.loading = None;
        self.queue.load(items);
        if self.queue.pending.is_empty() {
            return Ok(());
        }
        // A song an outside player plays: no output of Needle's own is opened for it.
        if let Some(item) = self.queue.pending.front().cloned()
            && let Some(stream) = crate::outside::direct(&item.track)
        {
            self.playing = true;
            self.state.lock().unwrap().error = None;
            self.start_outside(item, stream, None);
            return Ok(());
        }
        if let Err(error) = self.open() {
            // Keep the request as a paused queue so Toggle can retry it.
            let items = self.queue.pending.drain(..).collect();
            self.queue.hold(items);
            return Err(error);
        }
        // During a route handoff let Feed::idle service the seek before the
        // DAC takes its first packet. A driver that fails on opening must not
        // strand the seek waiting for a callback that can no longer run.
        if restoring && self.platform.is_some() {
            self.sink.as_ref().unwrap().pause();
        }
        self.playing = true;
        self.state.lock().unwrap().error = None;
        self.fill()?;
        Ok(())
    }
    /// Plays `items` of the list playing now (Previous, Next under Repeat One, a tap in Up
    /// next): Repeat All's list stays the whole list, not the songs from here on.
    fn play_keeping_list(&mut self, items: Vec<QueueItem>) -> Result<()> {
        let cycle = self.queue.cycle.clone();
        let played = self.play(items);
        if !cycle.is_empty() {
            self.queue.cycle = cycle;
        }
        played
    }
    /// Plays song `index` of Up next (a tap there).
    fn jump(&mut self, index: usize) -> Result<()> {
        let Some(items) = self.queue.jump(index) else {
            bail!(NOT_UP_NEXT)
        };
        self.invalidate_queue_undo();
        self.loop_range = None;
        self.play_keeping_list(items)
    }
    /// Plays `items` from `position` in the given play/pause state, keeping the
    /// current listening session. If no output opens, the queue is kept paused.
    fn restart(&mut self, items: Vec<QueueItem>, position: f64, playing: bool) -> Result<()> {
        let listen = self.listen.take();
        // An outside song that starts at once starts there, playing or paused.
        self.outside.resume = Some((position, playing));
        let played = self.start_queue(items.clone(), true);
        self.outside.resume = None;
        if let Err(error) = played {
            self.listen = listen;
            self.suspend(items, position);
            return Err(error);
        }
        self.listen = listen;
        if let Some(sink) = self.sink.clone() {
            if !playing {
                sink.pause();
                self.playing = false;
            }
            if position > 0.0 {
                let _ = self.seek(position);
            }
            self.resume_platform_after_seek();
        }
        Ok(())
    }
    fn resume_platform_after_seek(&self) {
        if self.playing
            && self.platform.is_some()
            && self.clock.hold.is_none()
            && let Some(sink) = &self.sink
        {
            sink.play();
            self.wake_renderer();
        }
    }
    /// Seeks without trusting the device: a dead stream never acknowledges
    /// Rodio's seek, so give up after a timeout and treat the output as lost.
    fn seek(&mut self, position: f64) -> Result<()> {
        // A seek is no listening.
        self.heard_at = None;
        self.lyrics.sought = true;
        // A switched-to version of a length not known before keeps the place only when it fits.
        let position = self.placed(position);
        self.clock.dirty = true;
        self.switch_seek(position);
        let Some(sink) = self.sink.clone() else {
            return Ok(());
        };
        self.pending_seek = None;
        // The song to play is still opening: it starts from there once it is in.
        if sink.empty()
            && let Some(opening) = &mut self.opening
        {
            opening.seek = Some(position);
            self.pending_seek = Some((position, Instant::now()));
            return Ok(());
        }
        // A paused seek is acknowledged by the device callback.
        self.wake_renderer();
        if let Err(e) = self.wake_output() {
            self.lost = Some(format!("Could not resume audio output: {e}"));
            return Err(e);
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(sink.try_seek(Duration::from_secs_f64(position.max(0.0))));
        });
        match rx.recv_timeout(self.seek_timeout) {
            Ok(result) => {
                // A speaker holds seconds of audio; start it fresh from the new place.
                if result.is_ok()
                    && let Some(control) = self.network()
                {
                    control.flush();
                }
                result.map_err(|e| anyhow::anyhow!("Seek failed: {e}"))
            }
            // The song waits for that part of its stream: the seek ends when it comes.
            Err(_) if self.stream_waiting() => {
                self.pending_seek = Some((position, Instant::now()));
                Ok(())
            }
            Err(_) => {
                self.lost = Some("Audio output stopped responding".into());
                bail!("Audio output stopped responding")
            }
        }
    }
    fn fill(&mut self) -> Result<()> {
        if self.sink.is_none() {
            return Ok(());
        }
        // Songs taken back still count in the sink until the output passes them.
        let taken_back = self.gate.waiting.load(std::sync::atomic::Ordering::Relaxed);
        while self.sink.as_ref().unwrap().len() < 2 + taken_back {
            // One song at a time: the next waits for the one opening.
            if self.opening.is_some() {
                break;
            }
            let Some(front) = self.queue.pending.front() else {
                break;
            };
            // An outside song waits for the song before it to end; nothing is queued after it.
            if self.outside.waiting.is_some() {
                break;
            }
            if let Some(stream) = crate::outside::direct(&front.track) {
                let item = front.clone();
                self.outside_ready(item, stream, None);
                break;
            }
            // Opened ahead of its turn and failed: it waits for its turn.
            if self.waits_for_its_turn(front) {
                break;
            }
            // A song on a server and not kept here yet: connecting can take a while (half a
            // minute, when the server does not answer), so it opens on a helper thread, and
            // the worker goes on answering Play, Pause, and Next. It stays first in line
            // until it is in, so the queue shows it and any change to the queue drops it.
            if front.track.is_streamed() && !crate::sources::is_cached(&front.track) {
                let item = front.clone();
                // Nothing plays: the listener waits for it. Else it opens ahead of its turn.
                let why = if self.sink.as_ref().unwrap().empty() {
                    self.show_loading(&item);
                    // Its stream's link is the listener's call: it goes first.
                    if crate::catalogue::is_catalogue_track(&item.track) {
                        crate::plugin_calls::listener_soon();
                    }
                    crate::plugin_calls::Why::Listener
                } else {
                    crate::plugin_calls::Why::Ahead
                };
                self.opening = Some(Opening {
                    epoch: self.epoch,
                    id: item.track.id.clone(),
                    seek: None,
                });
                let (epoch, tx) = (self.epoch, self.opened_tx.clone());
                #[cfg(test)]
                let opener = self.stream_opener.clone();
                std::thread::spawn(move || {
                    crate::plugin_calls::set_why(why);
                    #[cfg(test)]
                    if let Some(open) = opener {
                        let source = open(&item.track);
                        let _ = tx.send(Opened {
                            epoch,
                            id: item.track.id.clone(),
                            source,
                        });
                        return;
                    }
                    let source = crate::audio_file::decode_track(&item.track);
                    let _ = tx.send(Opened {
                        epoch,
                        id: item.track.id.clone(),
                        source,
                    });
                });
                break;
            }
            let item = self.queue.pending.pop_front().unwrap();
            let stems = self
                .stems
                .as_ref()
                .filter(|(id, _)| *id == item.track.id && !self.exclusive())
                .and_then(|(_, dir)| {
                    crate::stems::StemSource::open(dir, self.stem_mix.clone()).ok()
                });
            let decoded = match stems {
                Some(stems) => Ok(Box::new(stems) as Box<dyn Source + Send>),
                // The whole file is here, so reading ahead never waits for a download.
                None => crate::audio_file::decode_track(&item.track).map(crate::ahead::read),
            };
            match decoded {
                Ok(source) => self.append(item, source),
                Err(error) => {
                    self.open_failed(item, error, true, None);
                    // The playback stopped at that song.
                    if self.sink.is_none() {
                        break;
                    }
                }
            }
        }
        #[cfg(windows)]
        if let Some(output) = &self.exclusive {
            output
                .ready
                .store(true, std::sync::atomic::Ordering::Release);
        }
        Ok(())
    }
    /// Shows `item` as playing while it connects.
    fn show_loading(&mut self, item: &QueueItem) {
        self.loading = Some(item.clone());
        let mut state = self.state.lock().unwrap();
        state.current = Some(item.clone());
        state.position = 0.;
        // A run of songs that fail keeps its one message.
        if self.outside.failures == 0 {
            state.error = None;
        }
        state.loading = true;
    }
    fn cannot_decode(&mut self, item: &QueueItem, error: anyhow::Error) {
        self.loading = None;
        self.queue.touch();
        let text = format!("Cannot decode {}: {error:#}", item.track.title);
        crate::logfile::error(format!("Playback: {text}"));
        let kind = if item.track.is_streamed() {
            ErrorKind::Playback
        } else {
            ErrorKind::File
        };
        self.set_error(text, kind);
    }
    /// Takes in a song opened on a helper thread, if it is still the one wanted: the same
    /// output, and still first in line. Then the queue fills on.
    fn take_opened(&mut self) -> Result<()> {
        while let Ok(opened) = self.opened_rx.try_recv() {
            let Some(opening) = self
                .opening
                .take_if(|o| o.epoch == opened.epoch && o.id == opened.id)
            else {
                continue;
            };
            let first = self.queue.pending.front().map(|i| i.track.id.as_str());
            if self.sink.is_none() || first != Some(opened.id.as_str()) {
                // The queue changed meanwhile.
                if self
                    .loading
                    .as_ref()
                    .is_some_and(|l| l.track.id == opened.id)
                {
                    self.loading = None;
                }
                continue;
            }
            // Its source says an outside player plays it.
            if let Err(error) = &opened.source
                && let Some(stream) = crate::sources::outside_player(error).cloned()
            {
                let item = self.queue.pending.front().cloned().unwrap();
                self.outside_ready(item, stream, opening.seek);
                continue;
            }
            match opened.source {
                Ok(source) => {
                    let item = self.queue.pending.pop_front().unwrap();
                    // A stream may have opened asynchronously after restart.
                    if opening.seek.is_some() && self.platform.is_some() {
                        self.sink.as_ref().unwrap().pause();
                    }
                    self.append(item, source);
                    if let Some(position) = opening.seek {
                        let result = self.seek(position);
                        self.resume_platform_after_seek();
                        result?;
                    }
                }
                Err(error) => {
                    let item = self.queue.pending.front().cloned().unwrap();
                    self.open_failed(item, error, false, opening.seek);
                }
            }
        }
        self.fill()
    }
    /// Puts a decoded song on the output, with its gain, sound tools, and crossfade.
    fn append(&mut self, item: QueueItem, source: Box<dyn Source + Send>) {
        let mut item = item;
        self.note_chip(&mut item);
        self.note_length(&mut item, &*source);
        // The app's own output stays bit-exact: no ReplayGain (DoP would be broken by it).
        let gain = if self.platform.is_some() {
            1.0
        } else {
            replay_gain_factor(&item.track, &self.settings)
        };
        // A song with another version can switch to it smoothly (see `switch_run`).
        let (amplified, switch) = self.switchable(&item, Box::new(source.amplify(gain as f32)));
        // Exclusive output stays bit-exact; the sound tools only apply to shared output.
        let processed: Box<dyn Source + Send> =
            if self.exclusive() || self.settings.dsp.is_transparent() && !self.settings.dsp.eq {
                amplified
            } else {
                Box::new(crate::dsp::Processed::new(amplified, self.dsp.clone()))
            };
        let processed = self.crossfade(&item.track, processed);
        // Speed and pitch, after the crossfade (which works in the songs' own time).
        // Last, the record under the hand (DJ mode), which tells the song's place.
        let processed: Box<dyn Source + Send> = if self.exclusive() {
            processed
        } else {
            Box::new(crate::deck::Deck::new(
                crate::tempo::Stretched::new(processed, self.tempo.clone(), &item.track.id).quiet(),
                self.deck.control.clone(),
                self.tempo.clone(),
                &item.track.id,
            ))
        };
        self.serial += 1;
        let serial = self.serial;
        // Held at once when the sleep timer ends before it, so not a moment of it plays.
        let album = album_key(&item.track);
        if self.staged_serials.is_empty() && self.sleep_holds(&album) {
            self.gate
                .hold
                .store(serial, std::sync::atomic::Ordering::Relaxed);
        }
        self.staged_serials.push_back((serial, album));
        if let Some(control) = switch {
            self.switch.staged(serial, &item.track.id, control);
        }
        let marked = Marked::new(
            processed,
            item.clone(),
            self.epoch,
            self.started_tx.clone(),
            self.gate.clone(),
            serial,
        );
        // A video's start may wait for its picture's first frame (see `video_run`).
        if self.begins_held(&item) {
            self.sink.as_ref().unwrap().pause();
        }
        self.queue.staged.push_back(item);
        self.sink.as_ref().unwrap().append(marked);
        self.wake_renderer();
    }
    /// Blend the start of `track` over the previous song's ending, and set up its own ending
    /// for the next song. Off on exclusive output, which stays bit-exact, and between
    /// consecutive tracks of one album, which are often meant to run into each other.
    fn crossfade(
        &mut self,
        track: &Track,
        source: Box<dyn Source + Send>,
    ) -> Box<dyn Source + Send> {
        let fade = self.settings.crossfade as f64;
        if fade <= 0. || self.exclusive() {
            self.ending = None;
            return source;
        }
        let mut source = source;
        if let Some((previous, ending)) = self.ending.take() {
            let same_album = previous.album == track.album
                && previous.album_artist == track.album_artist
                && !track.album.is_empty()
                && track.track_number == previous.track_number + 1;
            if !same_album && ending.claim() {
                source = Box::new(crate::crossfade::blend(ending, source));
            }
        }
        // Smart mixes: end where the music ends and fade for whole bars. The shape comes from
        // the seek bar's measuring; the next song's is measured now, ahead of its turn.
        let (end, fade) = if self.settings.smart_mix {
            let shape = self.library.waveform(&track.id).ok().flatten();
            let bpm = track.bpm.or_else(|| {
                self.library
                    .features(&track.id)
                    .ok()
                    .flatten()
                    .map(|f| f.tempo as f64)
                    .filter(|t| *t > 0.)
            });
            if let Some(next) = self.queue.pending.front().map(|i| i.track.clone())
                && !next.is_streamed()
                && self.library.waveform(&next.id).ok().flatten().is_none()
            {
                let library = self.library.clone();
                std::thread::spawn(move || {
                    let _ = library.waveform_now(&next);
                });
            }
            crate::crossfade::smart_ending(fade, track.duration, shape.as_ref(), bpm)
        } else {
            (track.duration, fade)
        };
        if end > fade * 3. {
            let (head, ending) = crate::crossfade::split(source, end, fade);
            if self.endings.len() >= 32 {
                self.endings.remove(0);
            }
            self.endings.push((track.id.clone(), ending.clone()));
            self.ending = Some((track.clone(), ending));
            Box::new(head)
        } else {
            source
        }
    }
    /// Whether the sleep timer ends before the song on `album` (see [`album_key`]) that would
    /// follow the one playing.
    fn sleep_holds(&self, album: &str) -> bool {
        let (Some(sleep), Some(active)) = (&self.sleep, &self.queue.active) else {
            return false;
        };
        match sleep.kind {
            SleepKind::After(_) => false,
            SleepKind::EndOfSong => true,
            SleepKind::EndOfAlbum => album != album_key(&active.track),
        }
    }
    /// The sleep timer's seconds left: for the end of a song or an album, what is left of them
    /// at the speed they play.
    fn sleep_remaining(&self, sleep: &Sleep) -> f64 {
        if let Some(deadline) = sleep.deadline {
            return deadline
                .saturating_duration_since(Instant::now())
                .as_secs_f64();
        }
        let Some(active) = self.queue.active.as_ref().or(self.loading.as_ref()) else {
            return 0.;
        };
        let mut left = (active.track.duration - self.position()).max(0.);
        if sleep.kind == SleepKind::EndOfAlbum {
            let album = album_key(&active.track);
            for item in self.queue.staged.iter().chain(self.queue.pending.iter()) {
                if album_key(&item.track) != album {
                    break;
                }
                left += item.track.duration;
            }
        }
        let speed = if self.exclusive() {
            1.
        } else {
            self.tempo.get().speed as f64
        };
        left / speed
    }
    /// The volume, with the sleep timer's fade.
    fn apply_volume(&self) {
        let volume = self.settings.volume * self.fade;
        if let Some(sink) = &self.sink {
            sink.set_volume(if self.exclusive() { 1.0 } else { volume });
        }
        if let Some(output) = self.platform_output() {
            output.set_volume(volume);
        }
        self.outside_apply_volume();
    }
    /// The sleep timer has stopped the music (or found it stopped).
    fn sleep_done(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        self.invalidate_queue_undo();
        self.sleep = None;
        self.sleep_ended += 1;
        self.gate.hold.store(0, Relaxed);
        self.gate.hit.store(false, Relaxed);
        self.fade = 1.;
        self.apply_volume();
    }
    /// The sleep timer: hold back the song after its end, stop the music when the time is up,
    /// and fade out over the last minute.
    fn sleep_tick(&mut self) {
        use std::sync::atomic::Ordering::Relaxed;
        let boundary = self.sleep.as_ref().is_some_and(|s| s.deadline.is_none());
        if self.gate.hit.swap(false, Relaxed) && boundary && self.gate.hold.load(Relaxed) != 0 {
            // The song (or the album) ended: the next song waits at its start, paused.
            self.finish_listen();
            if let Some(active) = self.queue.active.take() {
                self.queue.previous.push(active);
            }
            let next = self.queue.tail();
            self.suspend(next, 0.);
            self.sleep_done();
            return;
        }
        let hold = match self.staged_serials.front() {
            Some((serial, album)) if self.sleep_holds(album) => *serial,
            _ => 0,
        };
        self.gate.hold.store(hold, Relaxed);
        let Some(sleep) = &self.sleep else {
            if self.fade != 1. {
                self.fade = 1.;
                self.apply_volume();
            }
            return;
        };
        let remaining = self.sleep_remaining(sleep);
        if sleep.deadline.is_some() && remaining <= 0. {
            if self.playing {
                if let Some(sink) = &self.sink {
                    sink.pause();
                }
                self.pause_outside();
                self.playing = false;
            }
            self.sleep_done();
            return;
        }
        // A song whose length is not known has no "time left" to fade over.
        let known = sleep.deadline.is_some()
            || self
                .queue
                .active
                .as_ref()
                .or(self.loading.as_ref())
                .is_some_and(|i| i.track.duration > 0.);
        let fade = if sleep.fade && known && remaining < SLEEP_FADE {
            ((remaining / SLEEP_FADE).clamp(0., 1.) as f32).powi(2)
        } else {
            1.
        };
        if (fade - self.fade).abs() > 0.001 {
            self.fade = fade;
            self.apply_volume();
        }
    }
    fn handle(&mut self, command: Command) -> Result<bool> {
        // A time of the lyrics' clock is a place of the playing item (DESIGN part 20).
        let command = match command {
            Command::SeekLyrics(seconds) => Command::Seek(self.lyrics_place(seconds)),
            command => command,
        };
        self.check_queue_edit(&command);
        self.check_network_command(&command);
        // While an outside player plays, it takes what is its to do.
        let command = if self.outside.run.is_some() {
            match self.outside_command(command)? {
                Some(command) => command,
                None => return Ok(true),
            }
        } else {
            command
        };
        match command {
            Command::Persist => {
                // Paused: what was heard counts now (the app may not come back to finish it).
                if !self.playing {
                    self.finish_listen();
                }
                self.saved_version = self.queue.version.wrapping_add(1);
                self.save_session()?;
            }
            Command::Shutdown => {
                crate::sources::set_playing(Arc::as_ptr(&self.state) as usize, None);
                self.save_session()?;
                // The play goes on after a restart when the same song resumes (one play, one
                // scrobble): kept, not recorded yet.
                if let (Some(listen), Some(_)) = (self.listen.take(), &self.queue.active) {
                    let _ = self.library.set_json(PLAY_KEPT, &listen);
                }
                self.close();
                return Ok(false);
            }
            Command::Play(items) => {
                self.before_replacement(&items);
                // A song chosen anew, even the one playing, starts without the old loop.
                self.loop_range = None;
                let order = items.clone();
                let mut items = items;
                if self.queue.shuffle {
                    shuffled(&mut items);
                }
                let items = self.queue.play_request(items);
                self.play(items)?;
                if self.queue.shuffle {
                    self.queue.cycle = order.clone();
                    self.queue.order = order;
                }
            }
            Command::PlayAt(items, index) => {
                if index >= items.len() {
                    bail!("Nothing to play at position {}", index + 1)
                }
                self.before_replacement(&items);
                self.loop_range = None;
                // With shuffle on, the song chosen first, then all the others in a random order.
                let start = if self.queue.shuffle {
                    let mut rest = items.clone();
                    let first = rest.remove(index);
                    shuffled(&mut rest);
                    std::iter::once(first).chain(rest).collect()
                } else {
                    items[index..].to_vec()
                };
                let start = self.queue.play_request(start);
                self.play(start)?;
                if self.queue.shuffle {
                    self.queue.order = items.clone();
                }
                self.queue.cycle = items;
            }
            Command::UndoQueue(version) => self.restore_queue(version)?,
            Command::Enqueue(items) => {
                if self.sink.is_none() && self.queue.active.is_none() {
                    self.play(items)?
                } else {
                    self.queue.append(items);
                    self.fill()?
                }
            }
            Command::PlayNext(items) => {
                if self.sink.is_none() && self.queue.active.is_none() {
                    self.play(items)?
                } else if let Edit::Rebuild(tail) = self.queue.insert_next(items) {
                    self.replace_tail(tail)?
                } else {
                    self.fill()?
                }
            }
            Command::JumpTo(id, hint) => {
                let upcoming = self.queue.upcoming();
                let at = if upcoming.get(hint).is_some_and(|q| q.track.id == id) {
                    Some(hint)
                } else {
                    upcoming.iter().position(|q| q.track.id == id)
                };
                let Some(index) = at else { bail!(NOT_UP_NEXT) };
                self.jump(index)?;
            }
            Command::Jump(index) => self.jump(index)?,
            // Paused while the seek bar is held: it stays paused when the bar is let go.
            Command::Toggle if std::mem::take(&mut self.scrub_resume) => {}
            Command::Toggle => {
                if self.sink.is_none() {
                    if let Some(active) = self.queue.active.clone() {
                        let mut items = vec![active];
                        items.extend(self.queue.pending.iter().cloned());
                        // The Repeat list stays the whole list, not the songs from here on.
                        let cycle = self.queue.cycle.clone();
                        let result = self.restart(items, self.resume_position, true);
                        if !cycle.is_empty() {
                            self.queue.cycle = cycle;
                        }
                        result?;
                    }
                } else if self.opening.is_none()
                    && self.sink.as_ref().is_some_and(|sink| sink.empty())
                {
                    if let Some(active) = self.queue.active.clone() {
                        self.play(vec![active])?;
                    }
                } else if self.sink.is_some() {
                    self.playing = !self.playing;
                    if self.playing {
                        self.deck_resumed();
                    }
                    let sink = self.sink.as_ref().unwrap();
                    if self.playing {
                        sink.play()
                    } else {
                        sink.pause()
                    }
                }
            }
            Command::Stop => {
                self.close();
                self.resume_position = 0.;
                self.queue.repeat_tail.clear();
                self.save_session()?;
            }
            Command::Next => {
                self.loop_range = None;
                if self.take_back_network_open() && self.playing {
                    if self.queue.pending.is_empty() && self.queue.repeat_tail.is_empty() {
                        self.played_to_end()?;
                    } else {
                        self.jump(0)?;
                    }
                    return Ok(true);
                }
                // A skipped song does not fade out under the next one. Only the playing one: a
                // later copy of the same song in the queue keeps its crossfade. A song that has
                // just started counts, so its start is taken in first.
                self.take_started();
                if let Some(ending) = self.active_ending.take() {
                    ending.skip();
                }
                let finished = self.sink.as_ref().is_some_and(|sink| sink.empty());
                if !self.playing && !finished {
                    // Paused, the output would only move on once it plays, so the old song
                    // would still show. The next one waits for Play instead, and shows now.
                    let next = match self.queue.next_held() {
                        Some(item) => vec![item],
                        None if self.queue.tail().is_empty() => self.queue.after_end(),
                        None => self.queue.tail(),
                    };
                    if !next.is_empty() {
                        self.finish_listen();
                        if let Some(active) = self.queue.active.take() {
                            self.queue.previous.push(active);
                        }
                        self.suspend(next, 0.);
                    }
                } else if let Some(next) = self.queue.next_held() {
                    self.play_keeping_list(vec![next])?;
                } else if let Some(sink) = &self.sink {
                    // A song held for the sleep timer is let through: Next asked for it.
                    self.gate
                        .hold
                        .store(0, std::sync::atomic::Ordering::Relaxed);
                    self.gate
                        .hit
                        .store(false, std::sync::atomic::Ordering::Relaxed);
                    sink.skip_one();
                }
            }
            Command::Previous => {
                // After the queue has finished, the sink is empty and seeking cannot restart
                // anything. An empty sink still opening a stream can accept a seek.
                let finished = self.ended_at.is_some()
                    || (self.opening.is_none()
                        && self.sink.as_ref().is_some_and(|sink| sink.empty()));
                if !self.playing && !finished {
                    // Paused (or waiting for Play): it stays paused, as Next does.
                    if self.position() > RESTART_AFTER {
                        if self.sink.is_some() {
                            self.seek(0.0)?;
                        } else {
                            self.resume_position = 0.;
                        }
                    } else if let Some(items) = self.queue.back() {
                        self.finish_listen();
                        self.suspend(items, 0.);
                    }
                } else if finished && self.position() > RESTART_AFTER {
                    if let Some(active) = self.queue.active.clone() {
                        self.play(vec![active])?;
                    }
                } else if self.sink.is_some() && !finished && self.position() > RESTART_AFTER {
                    self.seek(0.0)?;
                } else if let Some(items) = self.queue.back() {
                    self.play_keeping_list(items)?;
                }
            }
            Command::Scrub(held) => {
                if held && self.playing {
                    if let Some(sink) = &self.sink {
                        sink.pause();
                    }
                    self.playing = false;
                    self.scrub_resume = true;
                } else if !held && std::mem::take(&mut self.scrub_resume) && self.sink.is_some() {
                    self.playing = true;
                    if let Some(sink) = &self.sink {
                        sink.play();
                    }
                }
            }
            Command::Seek(seconds) => {
                // The song the seek is for: playing, or (just after a change that opened it
                // again, or while it connects) about to start. A length not known yet (0)
                // does not hold the seek back.
                let duration = self
                    .queue
                    .active
                    .as_ref()
                    .or(self.loading.as_ref())
                    .or(self.queue.staged.front())
                    .or(self.queue.pending.front())
                    .map(|i| i.track.duration)
                    .unwrap_or(0.0);
                let seconds = if duration > 0. {
                    seconds.max(0.0).min(duration)
                } else {
                    seconds.max(0.0)
                };
                if self.sink.is_some() {
                    self.seek(seconds)?;
                } else {
                    self.ended_at = None;
                    self.resume_position = seconds;
                }
            }
            Command::Volume(volume) => {
                self.settings.volume = volume.clamp(0.0, 1.0);
                self.apply_volume();
                self.library
                    .update_settings(|s| s.volume = self.settings.volume)?;
            }
            // Nothing open yet (the session from last time, waiting for Play): the new settings
            // apply when it opens, and the waiting song stays as it is.
            Command::Configure(settings) if self.sink.is_none() => {
                self.settings = *settings;
                self.dsp.set(self.settings.dsp.clone());
                self.persist_audio_settings()?;
            }
            // Nothing that changes how the sound is opened (a setting of the app, the equalizer's
            // bands, the volume, autoplay): kept, and the song plays on without a break.
            Command::Configure(settings) if !self.needs_reopen(&settings) => {
                let volume = settings.volume != self.settings.volume;
                self.settings = *settings;
                self.dsp.set(self.settings.dsp.clone());
                if volume {
                    self.apply_volume();
                }
                self.persist_audio_settings()?;
            }
            Command::Configure(settings) => {
                let current = self.queue.active.clone();
                let position = self.position();
                let was_playing = self.playing;
                let queue = self.queue.tail();
                let listen = self.listen.take();
                self.close();
                self.settings = *settings;
                self.dsp.set(self.settings.dsp.clone());
                self.persist_audio_settings()?;
                if let Some(current) = current {
                    let mut items = vec![current];
                    items.extend(queue);
                    self.listen = listen;
                    self.restart(items, position, was_playing)?;
                }
            }
            Command::SpeakerDelays(delays) => {
                if let Some(control) = self.network() {
                    control.set_delays(delays.clone());
                }
                if let Some(mut group) = self
                    .settings
                    .output_device
                    .as_deref()
                    .and_then(crate::cast::Group::from_device_name)
                {
                    group.delays = delays;
                    self.settings.output_device = Some(group.device_name());
                    self.library.update_settings(|s| {
                        s.output_device = self.settings.output_device.clone()
                    })?;
                }
            }
            Command::Dsp(dsp) => {
                // Tracks already queued without processing pick it up from the next one onwards.
                let was_off = self.settings.dsp.is_transparent() && !self.settings.dsp.eq;
                self.dsp.set(dsp.clone());
                self.settings.dsp = dsp;
                self.library
                    .update_settings(|s| s.dsp = self.settings.dsp.clone())?;
                if was_off
                    && !self.exclusive()
                    && self.queue.active.is_some()
                    && self.sink.is_some()
                {
                    let current = self.queue.active.clone();
                    let position = self.position();
                    let was_playing = self.playing;
                    let queue = self.queue.tail();
                    let listen = self.listen.take();
                    self.close();
                    if let Some(current) = current {
                        let mut items = vec![current];
                        items.extend(queue);
                        self.listen = listen;
                        self.restart(items, position, was_playing)?;
                    }
                }
            }
            Command::Stems(stems) if self.sink.is_none() => self.stems = stems,
            Command::Stems(stems) => {
                // Restart the current track at the same place from the new source.
                self.stems = stems;
                let current = self.queue.active.clone();
                let position = self.position();
                let was_playing = self.playing;
                let queue = self.queue.tail();
                let listen = self.listen.take();
                self.close();
                if let Some(current) = current {
                    let mut items = vec![current];
                    items.extend(queue);
                    self.listen = listen;
                    self.restart(items, position, was_playing)?;
                }
            }
            Command::Sleep(timer) => {
                self.sleep = timer.map(|t| Sleep {
                    kind: t.kind,
                    fade: t.fade,
                    deadline: match t.kind {
                        SleepKind::After(seconds) => Some(
                            Instant::now() + Duration::from_secs_f64(seconds.clamp(0., 172_800.)),
                        ),
                        _ => None,
                    },
                });
                if let Some(timer) = timer {
                    self.library
                        .update_settings(|s| s.sleep_fade = timer.fade)?;
                }
                self.sleep_tick();
            }
            Command::SleepLonger(seconds) => {
                if let Some(sleep) = &self.sleep {
                    let seconds = seconds.clamp(0., 86_400.);
                    let left = self.sleep_remaining(sleep) + seconds;
                    let kind = match sleep.kind {
                        SleepKind::After(total) => SleepKind::After(total + seconds),
                        _ => SleepKind::After(left),
                    };
                    self.sleep = Some(Sleep {
                        kind,
                        fade: sleep.fade,
                        deadline: Some(Instant::now() + Duration::from_secs_f64(left)),
                    });
                    self.sleep_tick();
                }
            }
            Command::SleepFade(fade) => {
                if let Some(sleep) = &mut self.sleep {
                    sleep.fade = fade;
                }
                self.library.update_settings(|s| s.sleep_fade = fade)?;
                self.sleep_tick();
            }
            Command::Tempo(tempo, song_only) => {
                let tempo = tempo.clamped();
                self.tempo.set(tempo);
                if song_only {
                    self.tempo_song = self
                        .queue
                        .active
                        .as_ref()
                        .or(self.loading.as_ref())
                        .or(self.queue.pending.front())
                        .map(|i| i.track.id.clone());
                } else {
                    self.tempo_song = None;
                    self.settings.speed = tempo.speed;
                    self.settings.pitch = tempo.semitones;
                    self.settings.keep_pitch = tempo.keep_pitch;
                    self.library.update_settings(|s| {
                        s.speed = tempo.speed;
                        s.pitch = tempo.semitones;
                        s.keep_pitch = tempo.keep_pitch;
                    })?;
                }
            }
            // Made a `Seek` above.
            Command::SeekLyrics(_) => {}
            Command::Scratch(held) => self.scratch(held),
            Command::Arm(down) => self.arm(down)?,
            Command::ReopenOutput => {
                // Played to the end: Play starts the song again on a new output anyway.
                let finished = self.sink.as_ref().is_some_and(|sink| sink.empty())
                    && self.opening.is_none()
                    && self.queue.pending.is_empty()
                    && self.queue.staged.is_empty();
                if self.sink.is_none() || finished {
                } else if self.playing {
                    self.reopen()?;
                } else {
                    // Paused: a song put on a paused output does not start, so it would not
                    // show. Let the old output go and keep the song paused at its place, as a
                    // paused Next does; Play opens the new output there.
                    let position = self.position();
                    let mut items = vec![];
                    items.extend(self.queue.active.clone());
                    items.extend(self.queue.tail());
                    self.suspend(items, position);
                }
            }
            Command::SwitchVersion => {
                crate::plugin_calls::switch_pressed();
                self.switch_version()?
            }
            Command::ReadyOther => self.ready_other(),
            Command::Rated(ids, stars) => {
                if let Some(item) = self.loading.as_mut().filter(|i| ids.contains(&i.track.id)) {
                    item.track.rating = stars;
                }
                self.queue.rate(&ids, stars);
            }
            Command::ClearQueue => {
                self.queue.repeat_tail.clear();
                self.queue.pending.clear();
                self.queue.touch();
                self.replace_tail(vec![])?;
            }
            Command::Remove(index) => {
                if let Edit::Rebuild(queue) = self.queue.remove(index) {
                    self.replace_tail(queue)?;
                }
            }
            Command::Move(from, to) => {
                if let Edit::Rebuild(queue) = self.queue.move_item(from, to) {
                    self.replace_tail(queue)?;
                }
            }
            Command::Shuffle => {
                use rand::seq::SliceRandom;
                let mut pending: Vec<QueueItem> = self.queue.pending.drain(..).collect();
                pending.shuffle(&mut rand::thread_rng());
                self.queue.pending = pending.into();
                // With Repeat One on, Up next waits here instead.
                self.queue.repeat_tail.shuffle(&mut rand::thread_rng());
                self.queue.touch();
            }
            Command::SetShuffle(on) if on == self.queue.shuffle => {}
            Command::SetShuffle(true) => {
                self.queue.order = self.queue.cycle.clone();
                self.queue.shuffle = true;
                let mut pending: Vec<QueueItem> = self.queue.pending.drain(..).collect();
                shuffled(&mut pending);
                self.queue.pending = pending.into();
                shuffled(&mut self.queue.repeat_tail);
                self.queue.touch();
            }
            Command::SetShuffle(false) => {
                let tail = self.queue.unshuffled();
                let list = std::mem::take(&mut self.queue.order);
                self.queue.shuffle = false;
                if self.queue.repeat == Repeat::One {
                    self.queue.repeat_tail = tail;
                    self.queue.touch();
                } else if self.sink.is_none() {
                    // Nothing on the output yet (a song waiting from last time, paused): only
                    // the queue changes; the song and its place stay.
                    self.queue.staged.clear();
                    self.queue.pending = tail.into();
                    self.queue.touch();
                } else {
                    self.replace_tail(tail)?;
                }
                // Repeat All plays the whole list in its own order again.
                if !list.is_empty() {
                    self.queue.cycle = list;
                }
            }
            Command::Repeat(repeat) => {
                if let Some(queue) = self.queue.set_repeat(repeat) {
                    self.replace_tail(queue)?;
                }
            }
            Command::Loop(range) => {
                let duration = self
                    .queue
                    .active
                    .as_ref()
                    .map(|i| i.track.duration)
                    .unwrap_or(0.0);
                self.loop_range = validate_loop(range, duration)?;
                self.loop_track = self.queue.active.as_ref().map(|i| i.track.id.clone());
            }
        }
        self.wake_renderer();
        Ok(true)
    }
    /// Up next becomes `queue`, and the song playing goes on as it is: the songs queued on the
    /// output after it are taken back (Play next, a move, a removal, a shuffle, Repeat). The
    /// output is not opened again and the playing song is not decoded again, so the music
    /// does not stop for a moment. With crossfade, the next song gives the playing song's
    /// last seconds back to it, and the new next song may take them. Rebuilds the output as
    /// before only when nothing plays yet, or in the last moment of a crossfade, when the
    /// next song already plays the end of this one.
    fn replace_tail(&mut self, queue: Vec<QueueItem>) -> Result<()> {
        // An edit to what follows a waiting song must neither reopen it nor lose its place.
        if self.links.network_wait.is_some() && self.sink.is_none() {
            self.queue.pending = queue.into();
            self.queue.touch();
            return Ok(());
        }
        let Some(active) = self.queue.active.clone() else {
            return self.rebuild_tail(queue);
        };
        if self.sink.is_none() {
            return self.rebuild_tail(queue);
        }
        if !self.staged_serials.is_empty()
            && self.active_ending.as_ref().is_some_and(|e| !e.give_back())
        {
            return self.rebuild_tail(queue);
        }
        // The endings of the songs taken back go with them; the next one may blend over the
        // playing song's.
        self.endings.clear();
        self.ending = self
            .active_ending
            .clone()
            .map(|ending| ((*active.track).clone(), ending));
        if let Some(&(first, _)) = self.staged_serials.front() {
            use std::sync::atomic::Ordering::SeqCst;
            // The end first, so the output never sees a start without it. Songs taken back
            // earlier and not yet passed keep the old start.
            self.gate.drop_to.store(self.serial, SeqCst);
            let _ = self
                .gate
                .drop_from
                .compare_exchange(0, first, SeqCst, SeqCst);
            self.gate
                .waiting
                .fetch_add(self.staged_serials.len(), SeqCst);
            self.staged_serials.clear();
        }
        self.queue.staged.clear();
        self.queue.cycle = std::iter::once(active)
            .chain(queue.iter().cloned())
            .collect();
        self.queue.pending = queue.into();
        self.queue.touch();
        self.fill()
    }
    fn rebuild_tail(&mut self, queue: Vec<QueueItem>) -> Result<()> {
        // An outside song plays on; only what comes after it changes.
        if self.outside.run.is_some() {
            self.queue.staged.clear();
            self.queue.pending = queue.into();
            self.queue.touch();
            return Ok(());
        }
        let position = self.sink.as_ref().map_or(0., |s| self.sink_position(s));
        let mut items = vec![];
        items.extend(self.queue.active.clone());
        items.extend(queue);
        if items.is_empty() {
            let listen = self.listen.take();
            self.play(items)?;
            self.listen = listen;
            return Ok(());
        }
        // Preserve a listening session when only its future queue changes.
        let playing = self.playing;
        self.restart(items, position, playing)
    }
    /// Opens the output again (whichever is right now) and plays on from the same place, with
    /// the same queue and Repeat list, playing or paused as before. If no output opens, the
    /// queue is kept paused and the error returned.
    fn reopen(&mut self) -> Result<()> {
        let (position, playing) = (self.position(), self.playing);
        let mut items = vec![];
        items.extend(self.queue.active.clone());
        items.extend(self.queue.tail());
        // A paused route change must not start a second device even briefly.
        // In particular a newly attached USB driver may pull its first packet
        // before restart() can pause the sink. Resolve the route on Play.
        if !playing && !self.scrub_resume && self.loading.is_none() && self.queue.active.is_some() {
            self.suspend(items, position);
            return Ok(());
        }
        let cycle = self.queue.cycle.clone();
        self.release();
        let result = self.restart(items, position, playing);
        self.queue.cycle = cycle;
        result
    }
    /// Reopens the output after it failed and continues at the same position.
    fn recover(&mut self, reason: String) {
        let mut items = vec![];
        items.extend(self.queue.active.clone());
        items.extend(self.queue.tail());
        if items.is_empty() {
            self.release();
            self.queue.clear_playing();
            self.playing = false;
            return;
        }
        if self.queue.active.is_none() {
            self.suspend(items, 0.0);
            return;
        }
        match self.reopen() {
            Ok(()) if self.sink.is_none() => {
                // A deferred route change has no open attempt to report a lost device.
                if self.platform_output().is_none() && self.opener.default_name().is_none() {
                    self.state.lock().unwrap().error = Some(format!("{reason}. Playback paused."));
                } else {
                    self.state.lock().unwrap().output_notice = Some(reason);
                }
            }
            Ok(()) => {
                let mut state = self.state.lock().unwrap();
                let name = state.output.clone();
                state.output_notice = Some(match state.output_notice.take() {
                    Some(notice) => format!("{reason}. {notice}"),
                    None => format!("{reason}. Continuing on {name}."),
                });
            }
            Err(error) => {
                self.state.lock().unwrap().error =
                    Some(format!("{reason}. Playback paused: {error:#}"));
            }
        }
    }
    /// A seek that waited for its stream is over once the song reaches its place, or when
    /// the stream has not been waiting for a few seconds (the seek ended some other way).
    fn settle_pending_seek(&mut self) {
        let Some((target, since)) = self.pending_seek else {
            return;
        };
        let now = self.sink.as_ref().map_or(0., |s| self.sink_position(s));
        if now + 0.5 >= target {
            self.pending_seek = None;
        } else if self.stream_waiting() || self.opening.is_some() {
            self.pending_seek = Some((target, Instant::now()));
        } else if since.elapsed() > Duration::from_secs(3) {
            self.pending_seek = None;
        }
    }
    /// A song from a server that stopped answering for good (its stream gave up after
    /// minutes of asking again) ends short of its end: pause at that place, with the song
    /// still there, rather than go on to the next songs, which would fail the same way. Play
    /// asks the server again from there.
    fn pause_cut_short(&mut self) {
        let Some(active) = self
            .queue
            .active
            .clone()
            .filter(|item| item.track.is_streamed())
        else {
            return;
        };
        if !crate::sources::cut_short(&active.track) {
            return;
        }
        self.stream_interrupted(active);
    }
    fn stream_interrupted(&mut self, active: QueueItem) {
        // The place the song had reached at the last look (the output may have gone on to the
        // next song since).
        let position = self
            .pending_seek
            .map_or_else(|| self.state.lock().unwrap().position, |(target, _)| target);
        let catalogue = crate::catalogue::is_catalogue_track(&active.track);
        let line = Self::cut_short_line(&active.track);
        let mut items = vec![active];
        items.extend(self.queue.tail());
        // The network is away (DESIGN part 18): the song waits at its second, and goes on by
        // itself when the network is back.
        if self.network_away() {
            self.suspend_for_network(items, position);
            return;
        }
        self.finish_listen();
        self.suspend(items, position);
        // A catalogue source's song names its source, as the listener knows it.
        if catalogue {
            self.set_error(line, ErrorKind::Source);
            return;
        }
        self.state.lock().unwrap().error = Some(
            "The music server stopped answering, so the song paused here. Press Play to try again."
                .into(),
        );
    }
    /// A playing, unpaused output whose position does not move has stopped.
    fn stalled(&mut self) -> Option<String> {
        let sink = self.sink.as_ref()?;
        self.output.as_ref()?;
        let position = sink.get_pos();
        if !self.playing || sink.empty() || sink.is_paused() || position != self.progress.0 {
            self.progress = (position, Instant::now());
            return None;
        }
        if self.progress.1.elapsed() <= self.stall_timeout {
            return None;
        }
        self.progress.1 = Instant::now();
        // A song waiting for its stream (a slow server, a dropped connection that is asked
        // again) holds the output still: that is not a stuck device, and opening the output
        // again would only wait on the stream too.
        (!self.stream_waiting()).then(|| "Audio output stopped responding".into())
    }
    /// The playing song waits for a part of its stream that has not come yet. That may also
    /// be the song just put on the output and not started yet (Play after a pause opens it
    /// again, and its first seek waits for the stream).
    /// Also the other version a switch blends in (its sound is what the output reads then): a
    /// late part of it is a wait, not a stuck device (which would load the item anew).
    fn stream_waiting(&self) -> bool {
        self.queue
            .active
            .iter()
            .chain(self.queue.staged.front())
            .chain(self.switch.switching.as_ref().map(|s| &s.other))
            .any(|item| item.track.is_streamed() && crate::sources::waiting(&item.track))
    }
    fn default_changed(&mut self) -> Option<String> {
        if self.settings.output_device.is_some()
            || self.last_default_check.elapsed() < self.default_check
        {
            return None;
        }
        let current = self.output.as_ref()?.name.clone();
        self.last_default_check = Instant::now();
        let default = self.opener.default_name()?;
        (default != current).then(|| format!("System default output changed to {default}"))
    }
    fn watch_output(&mut self) {
        // The app's own output failed, or was set or taken away: play on from here through
        // whichever output is right now.
        let failed = self
            .platform
            .as_ref()
            .is_some_and(|p| p.failed.load(std::sync::atomic::Ordering::SeqCst));
        // Both read every time: a failure also marks the output changed, and that mark left
        // standing would restart the output again a moment later (and clear the notice).
        let changed =
            crate::platform_output::CHANGED.swap(false, std::sync::atomic::Ordering::SeqCst);
        if (failed || changed) && self.sink.is_some() {
            let notice = self
                .platform
                .as_ref()
                .and_then(|p| p.failure.lock().ok()?.take());
            match self.reopen() {
                // Said after the system's output opened, which clears the notice.
                Ok(()) if notice.is_some() => self.state.lock().unwrap().output_notice = notice,
                Ok(()) => {}
                Err(error) => self.state.lock().unwrap().error = Some(format!("{error:#}")),
            }
            return;
        }
        #[cfg(windows)]
        if self
            .exclusive
            .as_ref()
            .is_some_and(|output| output.failed.load(std::sync::atomic::Ordering::Relaxed))
        {
            // The exclusive thread reports its own error. Keep the queue, paused.
            let position = self.position();
            let mut items = vec![];
            items.extend(self.queue.active.clone());
            items.extend(self.queue.tail());
            self.finish_listen();
            self.suspend(items, position);
            return;
        }
        let device = self
            .output
            .as_ref()
            .and_then(|o| o.failure.lock().ok()?.take());
        if let Some(reason) = device.as_ref()
            && self.speaker()
        {
            // A speaker that fails is left for this computer's own output; retrying would
            // only fail again.
            let name = self
                .output
                .as_ref()
                .map(|o| o.name.clone())
                .unwrap_or_default();
            self.settings.output_device = None;
            let _ = self.library.update_settings(|s| s.output_device = None);
            self.recover(format!(
                "{name} stopped playing ({reason}). Playing on this computer"
            ));
            return;
        }
        let failure = self
            .lost
            .take()
            .or(device)
            .or_else(|| self.stalled())
            .or_else(|| self.default_changed());
        if let Some(reason) = failure {
            self.recover(reason);
        }
    }
    fn tick(&mut self) -> Result<()> {
        if self
            .draining
            .as_ref()
            .is_some_and(|(until, _)| Instant::now() >= *until)
        {
            self.draining = None;
        }
        self.expire_queue_undo();
        let elapsed = self.last_tick.elapsed().as_secs_f64();
        if elapsed > 1.0 {
            // The process was suspended; don't mistake that for a stalled device.
            self.progress.1 = Instant::now();
        }
        self.watch_output();
        self.pause_cut_short();
        self.network_tick();
        // The stream of the item that plays downloads whole (with "Low data mode" off): its
        // shape is whole at once (see `sources::set_playing`).
        let playing = self
            .queue
            .active
            .as_ref()
            .or(self.loading.as_ref())
            .map(|i| &*i.track)
            .filter(|t| t.is_streamed());
        crate::sources::set_playing(Arc::as_ptr(&self.state) as usize, playing);
        self.settle_pending_seek();
        self.note_nothing_playing();
        let elapsed = elapsed.min(0.25);
        self.last_tick = Instant::now();
        let speed = if self.exclusive() {
            1.
        } else {
            self.tempo.get().speed as f64
        };
        // What was heard is how far the song's place moved while it played (not the clock: a
        // stream waiting for data, a picture's first frame, a stall count nothing; a seek
        // counts nothing). An outside song counts what its player reports (see `outside_run`).
        if self.outside.run.is_none() {
            let now = self
                .queue
                .active
                .as_ref()
                .map(|i| (i.track.id.clone(), self.position()));
            if self.playing
                && self.loading.is_none()
                && let (Some((id, at)), Some((was, then))) = (&now, &self.heard_at)
                && id == was
                && let Some(listen) = &mut self.listen
            {
                let moved = at - then;
                if moved > 0. {
                    // Never more than the clock allows (a jump is not listening). The tests'
                    // fake output plays 20 times as fast as the clock.
                    #[cfg(test)]
                    const PACE: f64 = 40.;
                    #[cfg(not(test))]
                    const PACE: f64 = 1.;
                    listen.listened_seconds += moved.min(elapsed * speed.max(1.) * PACE + 0.5);
                }
            }
            self.heard_at = now;
        }
        self.take_started();
        self.sleep_tick();
        self.deck_tick();
        // Another song is playing (chosen, Previous, the queue begun again): its loop is not this one's.
        if self.loop_range.is_some()
            && let Some(active) = &self.queue.active
            && Some(active.track.id.as_str()) != self.loop_track.as_deref()
        {
            self.loop_range = None;
            self.loop_track = None;
        }
        if self.sink.is_some() {
            if self.playing
                && let Some(a) = loop_restart(self.loop_range, self.position())
            {
                self.seek(a)?;
            }
            let sink = self.sink.as_ref().unwrap();
            if sink.empty() && self.queue.pending.is_empty() && self.queue.staged.is_empty() {
                self.played_to_end()?;
            }
        }
        self.take_opened()?;
        self.take_pairs();
        self.switch_tick();
        self.lyrics_tick();
        self.outside_tick()?;
        self.idle_output();
        if self.last_session_save.elapsed() > Duration::from_secs(10) {
            self.save_session()?;
            self.last_session_save = Instant::now();
        }
        let queue =
            (self.published_version != self.queue.version).then(|| Arc::new(self.queue.upcoming()));
        if let Some(items) = &queue {
            self.queue_time = queue_time::QueueTime::from_upcoming(items);
        }
        self.published_version = self.queue.version;
        // A speaker plays a little behind; show where it is.
        let lag = self.network().map_or(0., |c| c.lag());
        let position = if self.loading.is_some() {
            // A song connecting starts at its start, or at the place a seek waits to reach
            // (Play after a pause opens it again there).
            self.pending_seek.map_or(0., |(target, _)| target)
        } else {
            (self.position() - lag).max(0.)
        };
        // Never a clock past the total: a song that plays on past every length known grows its
        // length with it (and its listen's, which counts by it).
        // (Only as it plays on: a place that jumped past the end never changes the total.)
        if self.loading.is_none()
            && let Some(active) = self.queue.active.as_mut()
            && active.track.duration > 0.
            && position > active.track.duration
            && position < active.track.duration + 1.
        {
            active.track.duration = position;
            let key = crate::video::listen_key(&active.track);
            if let Some(listen) = self.listen.as_mut().filter(|l| l.track_id == key) {
                listen.duration = position;
            }
        }
        let switch = self.switch_now();
        let remaining = self.remaining_seconds(position);
        let mut state = self.state.lock().unwrap();
        state.output_device = self.settings.output_device.clone();
        // Always the item on its way while nothing has started yet: one opening, else one put on
        // the output and not started (a stream already here opens at once; a video's start may
        // wait for its picture). Never none in between: an app would take the player away.
        state.current = self
            .loading
            .clone()
            .or_else(|| self.queue.active.clone())
            .or_else(|| self.queue.staged.front().cloned());
        state.loading = self.loading.is_some() || self.outside_loading();
        state.outside = self.outside_now();
        state.bitrate = state
            .current
            .as_ref()
            .and_then(|c| playing_bitrate(&c.track, state.outside.is_some()));
        state.error_kind = self.error_kind(state.error.as_deref());
        state.abilities = state
            .current
            .as_ref()
            .map(|c| crate::outside::abilities(&c.track))
            .unwrap_or_default();
        if let Some(queue) = queue {
            state.queue = queue;
            state.queue_version = self.queue.version;
        }
        // Held silent under the seek bar still counts as playing.
        state.playing = self.playing || self.scrub_resume;
        state.position = position;
        state.queue_remaining_seconds = remaining;
        state.volume = self.settings.volume;
        state.repeat = self.queue.repeat;
        state.shuffle = self.queue.shuffle;
        state.replay_gain = self.settings.replay_gain && !self.exclusive();
        state.album_gain = state.replay_gain && self.settings.album_gain;
        state.loop_range = self.loop_range;
        state.exclusive = self.exclusive();
        state.network_output = self.network().is_some();
        let lyrics = self.lyrics_now(state.current.as_ref(), position);
        (state.lyrics_shift, state.lyrics_timed) = lyrics;
        state.waiting_for_network = self.links.network_wait.is_some()
            || state
                .current
                .as_ref()
                .is_some_and(|c| c.track.is_streamed() && crate::sources::retrying(&c.track));
        state.sound_loading = !state.waiting_for_network
            && state
                .current
                .as_ref()
                .is_some_and(|c| c.track.is_streamed() && crate::sources::sound_loading(&c.track));
        state.stems = self.stems.as_ref().map(|(id, _)| id.clone());
        state.sleep = self.sleep.as_ref().map(|s| SleepState {
            kind: s.kind,
            fade: s.fade,
            remaining: self.sleep_remaining(s),
        });
        state.sleep_ended = self.sleep_ended;
        state.tempo = self.tempo.get();
        state.tempo_song_only = self.tempo_song.is_some();
        state.tempo_available = !self.exclusive();
        state.scratch = self.can_scratch();
        state.switch = switch.0;
        state.switch_other = switch.1;
        drop(state);
        self.publish_clock(position);
        Ok(())
    }
    /// Everything has played: Repeat, the sleep timer that waited for this end, or Autoplay.
    fn played_to_end(&mut self) -> Result<()> {
        self.finish_listen();
        let next = self.queue.after_end();
        // There is no decoder left to resume. Close every kind of endpoint,
        // including a network speaker or DAC, without clearing the song or history.
        if next.is_empty() && self.sink.is_some() {
            let end = self.position();
            let delay = self
                .network()
                .map_or_else(|| self.output_latency(), |c| c.lag());
            let grace = Duration::from_secs_f64(if delay.is_finite() {
                delay.clamp(0.3, 10.) + 0.1
            } else {
                0.4
            });
            let draining = self.output.take().map(|out| (Instant::now() + grace, out));
            self.release();
            self.draining = draining;
            self.resume_position = 0.;
            self.ended_at = Some(end);
        }
        if self.playing && self.sleep.as_ref().is_some_and(|s| s.deadline.is_none()) {
            // The sleep timer was waiting for this end: no Repeat, no Autoplay.
            self.playing = false;
            if !next.is_empty() {
                self.suspend(next, 0.);
            }
            self.sleep_done();
        } else if !next.is_empty() {
            self.play(next)?;
        } else if self.playing {
            self.playing = false;
            if !self.settings.autoplay_query.trim().is_empty() {
                let tracks = self.library.search(&self.settings.autoplay_query)?;
                let items = tracks
                    .into_iter()
                    .filter(|t| !t.missing)
                    .take(100)
                    .map(|track| QueueItem {
                        track: track.into(),
                        reason: format!("Autoplay: {}", self.settings.autoplay_query),
                    })
                    .collect::<Vec<_>>();
                if !items.is_empty() {
                    self.play(items)?;
                }
            }
        }
        Ok(())
    }
    fn run(mut self, rx: Receiver<Command>) {
        loop {
            match rx.recv_timeout(self.tick_delay()) {
                Ok(command) => {
                    // Dragging the seek bar or the volume sends a command for every step; only
                    // the last of a run matters, and doing each one in turn made the audio stutter
                    // and the bar trail behind the pointer.
                    let (command, next) = coalesce(command, &rx);
                    let mut running = true;
                    for command in std::iter::once(command).chain(next) {
                        match self.handle(command) {
                            Ok(true) => {}
                            Ok(false) => {
                                running = false;
                                break;
                            }
                            Err(e) => self.fail(e),
                        }
                    }
                    if !running {
                        break;
                    }
                }
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                    let _ = self.save_session();
                    self.close();
                    break;
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            }
            if let Err(e) = self.tick() {
                self.fail(e);
            }
        }
    }
}

/// `command`, or the last of the same kind (a seek, or a volume) waiting right behind it, and
/// the first different command taken from the channel on the way, which still has to run.
/// At most `COALESCE` commands are taken, so a steady stream still lets the worker tick.
fn coalesce(mut command: Command, rx: &Receiver<Command>) -> (Command, Option<Command>) {
    for _ in 0..COALESCE {
        if !matches!(command, Command::Seek(_) | Command::Volume(_)) {
            return (command, None);
        }
        match rx.try_recv() {
            Ok(next @ Command::Seek(_)) if matches!(command, Command::Seek(_)) => command = next,
            Ok(next @ Command::Volume(_)) if matches!(command, Command::Volume(_)) => {
                command = next
            }
            Ok(other) => return (command, Some(other)),
            Err(_) => return (command, None),
        }
    }
    (command, None)
}

/// Exclusive WASAPI path at the file's native rate. No volume or DSP processing.
#[cfg(windows)]
pub fn play_exclusive(path: &std::path::Path) -> Result<()> {
    use wasapi::*;
    initialize_mta().ok().context("Initialize Windows audio")?;
    let mut decoder = crate::audio_file::decode(path)?;
    let rate = decoder.sample_rate();
    let channels = decoder.channels() as usize;
    let enumerator = DeviceEnumerator::new()?;
    let device = enumerator.get_default_device(&Direction::Render)?;
    let mut client = device.get_iaudioclient()?;
    let format = crate::exclusive::native_format(&client, rate, channels as u16)?;
    let (_, min_period) = client.get_device_period()?;
    let period =
        client.calculate_aligned_period_near(min_period.max(100_000), Some(128), &format)?;
    client.initialize_client(
        &format,
        &Direction::Render,
        &StreamMode::EventsExclusive { period_hns: period },
    )?;
    let event = client.set_get_eventhandle()?;
    let renderer = client.get_audiorenderclient()?;
    let frame_count = client.get_buffer_size()? as usize;
    let bytes_per_sample = format.get_blockalign() as usize / channels;
    let mut buffer = vec![0u8; frame_count * format.get_blockalign() as usize];
    let mut ended = false;
    let mut fill = |buffer: &mut [u8]| {
        for bytes in buffer.chunks_exact_mut(bytes_per_sample) {
            let sample = decoder.next().unwrap_or_else(|| {
                ended = true;
                0.0
            });
            let value = (sample as f64 * 2147483648.0)
                .round()
                .clamp(i32::MIN as f64, i32::MAX as f64) as i32;
            let raw = value.to_le_bytes();
            if bytes_per_sample == 4 {
                bytes.copy_from_slice(&raw);
            } else if bytes_per_sample == 3 {
                bytes.copy_from_slice(&raw[1..]);
            } else if bytes_per_sample == 2 {
                bytes.copy_from_slice(&raw[2..]);
            }
        }
        ended
    };
    let mut final_buffer = fill(&mut buffer);
    renderer.write_to_device(frame_count, &buffer, None)?;
    client.start_stream()?;
    loop {
        if let Err(e) = event.wait_for_event(2000) {
            let _ = client.stop_stream();
            return Err(e.into());
        }
        if final_buffer {
            break;
        }
        final_buffer = fill(&mut buffer);
        renderer.write_to_device(frame_count, &buffer, None)?;
    }
    client.stop_stream()?;
    Ok(())
}
#[cfg(not(windows))]
pub fn play_exclusive(_path: &std::path::Path) -> Result<()> {
    bail!("Exclusive CLI playback is currently implemented for Windows WASAPI")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
    };

    pub(super) fn item(id: &str) -> QueueItem {
        QueueItem {
            track: Track {
                id: id.into(),
                title: id.into(),
                duration: 60.0,
                ..Default::default()
            }
            .into(),
            reason: "test".into(),
        }
    }
    fn items(ids: &[&str]) -> Vec<QueueItem> {
        ids.iter().map(|id| item(id)).collect()
    }
    pub(super) fn ids<'a>(items: impl IntoIterator<Item = &'a QueueItem>) -> Vec<String> {
        items.into_iter().map(|i| i.track.id.clone()).collect()
    }
    fn queue(active: &str, staged: &[&str], pending: &[&str]) -> Queue {
        Queue {
            active: Some(item(active)),
            staged: items(staged).into(),
            pending: items(pending).into(),
            ..Default::default()
        }
    }

    #[test]
    fn replay_gain_uses_track_or_album_gain_with_peak_protection() {
        let mut settings = Settings::default();
        let track = Track {
            replay_gain: Some(-6.0),
            replay_peak: Some(0.5),
            album_replay_gain: Some(-3.0),
            album_peak: Some(0.9),
            ..Default::default()
        };
        assert_eq!(replay_gain_factor(&track, &settings), 1.0);
        settings.replay_gain = true;
        let track_gain = replay_gain_factor(&track, &settings);
        assert!((track_gain - 10f64.powf(-6.0 / 20.0)).abs() < 1e-12);
        settings.album_gain = true;
        let album = replay_gain_factor(&track, &settings);
        assert!((album - 10f64.powf(-3.0 / 20.0)).abs() < 1e-12);
        // Without album measurements, album mode falls back to track gain.
        let track_only = Track {
            album_replay_gain: None,
            ..track.clone()
        };
        assert_eq!(replay_gain_factor(&track_only, &settings), track_gain);
        // Positive gain is limited by the peak so the result stays below full scale.
        let loud = Track {
            album_replay_gain: Some(12.0),
            album_peak: Some(0.8),
            ..track.clone()
        };
        assert!((replay_gain_factor(&loud, &settings) - 1.25).abs() < 1e-12);
        // Missing or zero peaks don't protect; the boost is capped at +24 dB.
        let quiet = Track {
            replay_gain: Some(40.0),
            replay_peak: Some(0.0),
            ..Default::default()
        };
        assert_eq!(replay_gain_factor(&quiet, &settings), 16.0);
        assert_eq!(replay_gain_factor(&Track::default(), &settings), 1.0);
        // Exclusive output (Windows only) plays bit for bit, so without ReplayGain.
        settings.exclusive = true;
        if cfg!(windows) {
            assert_eq!(replay_gain_factor(&track, &settings), 1.0);
        } else {
            assert_ne!(replay_gain_factor(&track, &settings), 1.0);
        }
    }

    #[test]
    fn listens_qualify_at_half_or_four_minutes() {
        assert!(!qualifies(10.0, 0.0));
        assert!(!qualifies(29.9, 60.0));
        assert!(qualifies(30.0, 60.0));
        assert!(qualifies(240.0, 3600.0));
        assert!(!qualifies(239.0, 3600.0));
    }

    #[test]
    fn loop_bounds_are_validated_and_wrap_at_the_end() {
        assert!(validate_loop(Some((1.0, 2.0)), 60.0).is_ok());
        assert!(validate_loop(None, 0.0).unwrap().is_none());
        for range in [(-1.0, 2.0), (2.0, 2.0), (3.0, 2.0), (1.0, 61.0)] {
            assert!(validate_loop(Some(range), 60.0).is_err(), "{range:?}");
        }
        assert!(validate_loop(Some((0.0, 60.0)), 60.0).is_ok());
        assert_eq!(loop_restart(Some((1.0, 2.0)), 1.5), None);
        assert_eq!(loop_restart(Some((1.0, 2.0)), 2.0), Some(1.0));
        assert_eq!(loop_restart(None, 100.0), None);
    }

    #[test]
    fn session_skips_only_the_unreadable_row() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut session = Session::default();
        for id in ["a", "b", "bad", "c", "d"] {
            library
                .upsert(&Track {
                    id: id.into(),
                    path: format!("/{id}.wav"),
                    ..Default::default()
                })
                .unwrap();
            session.queue.push((id.into(), String::new()));
        }
        library
            .connection()
            .unwrap()
            .execute("UPDATE tracks SET data='42' WHERE id='bad'", [])
            .unwrap();
        let restored = session.resolve(&library);
        let ids: Vec<_> = restored.items.iter().map(|i| i.track.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
    }

    #[test]
    fn session_restores_queue_position_and_repeat() {
        let session = Session {
            current: Some(("a".into(), "r".into())),
            queue: vec![
                ("b".into(), "r".into()),
                ("gone".into(), "r".into()),
                ("missing".into(), "r".into()),
                ("c".into(), "r".into()),
            ],
            position: 12.5,
            repeat: Repeat::Off,
            ..Default::default()
        };
        let lookup = |id: &str| {
            (id != "gone").then(|| Track {
                id: id.into(),
                duration: 60.0,
                missing: id == "missing",
                ..Default::default()
            })
        };
        let resolved = session.resolve_with(lookup);
        assert_eq!(ids(&resolved.items), ["a", "b", "c"]);
        let (queue, position) = Queue::restore(&session, session.resolve_with(lookup));
        assert_eq!(ids(&queue.active), ["a"]);
        assert_eq!(ids(&queue.pending), ["b", "c"]);
        assert_eq!(position, 12.5);
        let saved = queue.session(3.0);
        assert_eq!(saved.current, Some(("a".into(), "r".into())));
        assert_eq!(saved.queue.len(), 2);
        assert_eq!(saved.position, 3.0);
        // A finished track restarts; Repeat One holds the rest aside.
        let ended = Session {
            position: 60.0,
            repeat: Repeat::One,
            ..session.clone()
        };
        let (queue, position) = Queue::restore(&ended, ended.resolve_with(lookup));
        assert_eq!(position, 0.0);
        assert!(queue.pending.is_empty());
        assert_eq!(ids(&queue.repeat_tail), ["b", "c"]);
        assert_eq!(ids(&queue.upcoming()), ["b", "c"]);
        assert_eq!(queue.session(0.0).queue.len(), 2);
        assert_eq!(
            Queue::restore(&Session::default(), Session::default().resolve_with(lookup)).1,
            0.0
        );
    }

    #[test]
    fn a_run_of_seeks_or_volumes_becomes_its_last() {
        let (tx, rx) = crossbeam_channel::unbounded();
        for s in [2.0, 3.0, 4.0] {
            tx.send(Command::Seek(s)).unwrap();
        }
        tx.send(Command::Next).unwrap();
        tx.send(Command::Volume(0.2)).unwrap();
        tx.send(Command::Volume(0.4)).unwrap();
        let (last, next) = coalesce(Command::Seek(1.0), &rx);
        assert!(matches!(last, Command::Seek(s) if s == 4.0));
        assert!(matches!(next, Some(Command::Next)));
        let first = rx.try_recv().unwrap();
        let (last, next) = coalesce(first, &rx);
        assert!(matches!(last, Command::Volume(v) if v == 0.4));
        assert!(next.is_none());
        // Other commands pass through as they are.
        assert!(matches!(
            coalesce(Command::Next, &rx),
            (Command::Next, None)
        ));
        // A steady stream is merged in bounded runs, so the worker still gets to tick.
        for s in 0..COALESCE * 2 {
            tx.send(Command::Seek(s as f64)).unwrap();
        }
        let (last, next) = coalesce(Command::Seek(-1.0), &rx);
        assert!(matches!(last, Command::Seek(s) if s == (COALESCE - 1) as f64));
        assert!(next.is_none());
        assert_eq!(rx.len(), COALESCE);
    }

    #[test]
    fn session_keeps_what_played_and_the_repeat_cycle() {
        let lookup = |id: &str| {
            Some(Track {
                id: id.into(),
                duration: 60.0,
                ..Default::default()
            })
        };
        let pair = |id: &str| (id.to_string(), "album".to_string());
        // An album of five, now on the fourth song.
        let session = Session {
            current: Some(pair("d")),
            queue: vec![pair("e")],
            previous: vec![pair("a"), pair("b"), pair("c")],
            cycle: ["a", "b", "c", "d", "e"].map(pair).to_vec(),
            repeat: Repeat::All,
            ..Default::default()
        };
        let (queue, _) = Queue::restore(&session, session.resolve_with(lookup));
        assert_eq!(ids(&queue.previous), ["a", "b", "c"]);
        assert_eq!(ids(&queue.after_end()), ["a", "b", "c", "d", "e"]);
        let saved = queue.session(0.0);
        assert_eq!(saved.previous.len(), 3);
        assert_eq!(saved.cycle.len(), 5);
        // A session from before: the cycle is what is known.
        let old = Session {
            cycle: vec![],
            ..session
        };
        let (queue, _) = Queue::restore(&old, old.resolve_with(lookup));
        assert_eq!(ids(&queue.after_end()), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn queue_edits_touch_only_what_changed() {
        let mut q = queue("a", &["b"], &["c", "d", "e"]);
        let version = q.version;
        assert_eq!(ids(&q.upcoming()), ["b", "c", "d", "e"]);
        // Pending items change in place; staged ones need the output rebuilt.
        assert!(matches!(q.remove(2), Edit::Done));
        assert_eq!(ids(&q.upcoming()), ["b", "c", "e"]);
        assert!(q.version > version);
        match q.remove(0) {
            Edit::Rebuild(tail) => assert_eq!(ids(&tail), ["c", "e"]),
            _ => panic!("staged removal must rebuild"),
        }
        assert!(matches!(q.remove(9), Edit::Unchanged));
        assert!(matches!(q.move_item(2, 1), Edit::Done));
        assert_eq!(ids(&q.upcoming()), ["b", "e", "c"]);
        match q.move_item(2, 0) {
            Edit::Rebuild(tail) => assert_eq!(ids(&tail), ["c", "b", "e"]),
            _ => panic!("moving before a staged item must rebuild"),
        }
        assert!(matches!(q.move_item(0, 3), Edit::Unchanged));
        // Play next goes before pending items, or rebuilds when one is staged.
        match q.insert_next(items(&["x", "y"])) {
            Edit::Rebuild(tail) => assert_eq!(ids(&tail), ["x", "y", "b", "e", "c"]),
            _ => panic!("staged items require a rebuild"),
        }
        let mut q = queue("a", &[], &["c"]);
        assert!(matches!(q.insert_next(items(&["x", "y"])), Edit::Done));
        assert_eq!(ids(&q.pending), ["x", "y", "c"]);
        q.append(items(&["z"]));
        assert_eq!(ids(&q.pending), ["x", "y", "c", "z"]);
    }

    #[test]
    fn repeat_one_holds_the_queue_aside() {
        let mut q = queue("a", &["b"], &["c"]);
        assert!(q.set_repeat(Repeat::One).unwrap().is_empty());
        assert_eq!(ids(&q.repeat_tail), ["b", "c"]);
        q.append(items(&["d"]));
        assert!(matches!(q.insert_next(items(&["x"])), Edit::Done));
        assert_eq!(ids(&q.repeat_tail), ["x", "b", "c", "d"]);
        assert!(matches!(q.remove(0), Edit::Done));
        assert!(matches!(q.move_item(2, 0), Edit::Done));
        assert_eq!(ids(&q.repeat_tail), ["d", "b", "c"]);
        assert!(matches!(q.remove(5), Edit::Unchanged));
        assert_eq!(ids(&q.after_end()), ["a"]);
        assert_eq!(q.next_held().unwrap().track.id, "d");
        assert_eq!(ids(&q.set_repeat(Repeat::All).unwrap()), ["b", "c"]);
        assert!(q.repeat_tail.is_empty());
        assert!(q.set_repeat(Repeat::Off).is_none());
        assert!(q.next_held().is_none());
        // Play under Repeat One starts only the first item.
        q.repeat = Repeat::One;
        assert_eq!(ids(&q.play_request(items(&["p", "q", "r"]))), ["p"]);
        assert_eq!(ids(&q.repeat_tail), ["q", "r"]);
        q.repeat = Repeat::Off;
        assert_eq!(ids(&q.play_request(items(&["p", "q"]))), ["p", "q"]);
        assert!(q.repeat_tail.is_empty());
    }

    #[test]
    fn queue_follows_started_items_previous_jump_and_end() {
        let mut q = Queue::default();
        q.load(items(&["a", "b", "c", "d"]));
        let a = q.pending.pop_front().unwrap();
        q.staged.push_back(a.clone());
        q.started(a);
        assert!(q.staged.is_empty());
        let b = q.pending.pop_front().unwrap();
        q.staged.push_back(b.clone());
        q.started(b);
        assert_eq!(ids(&q.active), ["b"]);
        assert_eq!(ids(&q.previous), ["a"]);
        assert_eq!(ids(&q.back().unwrap()), ["a", "b", "c", "d"]);
        assert!(q.back().is_none());
        q.repeat = Repeat::All;
        assert_eq!(ids(&q.after_end()), ["a", "b", "c", "d"]);
        q.repeat = Repeat::Off;
        assert!(q.after_end().is_empty());
        let mut q = queue("a", &["b"], &["c", "d"]);
        assert!(q.jump(3).is_none());
        assert_eq!(ids(&q.jump(1).unwrap()), ["c", "d"]);
        // The skipped song is kept, after the one that played.
        assert_eq!(ids(&q.previous), ["a", "b"]);
        assert!(q.active.is_none());
        let mut q = queue("a", &[], &[]);
        q.repeat = Repeat::One;
        q.repeat_tail = items(&["b", "c", "d"]);
        assert_eq!(ids(&q.jump(1).unwrap()), ["c"]);
        assert_eq!(ids(&q.repeat_tail), ["d"]);
        assert_eq!(ids(&q.previous), ["a", "b"]);
    }

    #[test]
    fn a_jump_keeps_the_skipped_songs_for_previous_in_order() {
        let mut q = queue("a", &["b"], &["c", "d", "e", "f"]);
        // Up next is b c d e f; tap e.
        assert_eq!(ids(&q.jump(3).unwrap()), ["e", "f"]);
        assert_eq!(ids(&q.previous), ["a", "b", "c", "d"]);
        // As the player does: the output closes, and the tapped song plays with what follows.
        q.clear_playing();
        q.load(items(&["e", "f"]));
        let e = q.pending.pop_front().unwrap();
        q.started(e);
        // Previous, again and again: d, c, b, a, each with the rest after it.
        let mut heard = vec![];
        while let Some(back) = q.back() {
            heard.push(back[0].track.id.clone());
            assert_eq!(ids(&back[1..]).last().map(String::as_str), Some("f"));
            q.clear_playing();
            q.hold(back);
        }
        assert_eq!(heard, ["d", "c", "b", "a"]);
        // The way back gave the whole list again, in its order.
        assert_eq!(ids(&q.active), ["a"]);
        assert_eq!(ids(&q.tail()), ["b", "c", "d", "e", "f"]);
    }

    #[test]
    fn the_playing_bitrate_comes_from_the_header_the_size_or_the_source() {
        let file = |bitrate: i64, size: i64, duration: f64| Track {
            id: "f".into(),
            path: "/music/a.flac".into(),
            bitrate,
            file_size: size,
            duration,
            ..Default::default()
        };
        // The header's (lossless too), else size over length, else nothing.
        assert_eq!(playing_bitrate(&file(1411, 0, 0.), false), Some(1411));
        assert_eq!(
            playing_bitrate(&file(0, 40_000_000, 200.), false),
            Some(1600)
        );
        assert_eq!(playing_bitrate(&file(0, 0, 200.), false), None);
        assert_eq!(playing_bitrate(&file(0, 40_000_000, 0.), false), None);
        // DSD64 stereo as the scan sets it: its rate times its channels.
        assert_eq!(playing_bitrate(&file(5644, 0, 0.), false), Some(5644));
        // A Subsonic server's `bitRate`, on the song.
        let mut served = file(320, 0, 0.);
        served.id = "served".into();
        served.path = crate::sources::path_for("subsonic", "7");
        assert_eq!(playing_bitrate(&served, false), Some(320));
        // A source's song says nothing and its file size is no guide: nothing.
        served.bitrate = 0;
        served.file_size = 9_000_000;
        served.duration = 100.;
        assert_eq!(playing_bitrate(&served, false), None);
        // An outside player's song (Apple Music): never one.
        assert_eq!(playing_bitrate(&file(256, 0, 0.), true), None);
    }

    #[test]
    fn a_jump_under_repeat_one_keeps_the_skipped_songs() {
        let mut q = queue("a", &[], &[]);
        q.repeat = Repeat::One;
        q.repeat_tail = items(&["b", "c", "d", "e"]);
        assert_eq!(ids(&q.jump(2).unwrap()), ["d"]);
        assert_eq!(ids(&q.repeat_tail), ["e"]);
        assert_eq!(ids(&q.previous), ["a", "b", "c"]);
        // The last one held: nothing is left held, and nothing is lost.
        assert_eq!(ids(&q.jump(0).unwrap()), ["e"]);
        assert!(q.repeat_tail.is_empty());
        assert_eq!(ids(&q.previous), ["a", "b", "c"]);
        assert!(q.jump(0).is_none());
    }

    // A fake output device: a thread pulls samples from a Rodio sink at 20x
    // real time until the device is dropped or "unplugged".
    struct FakeDevice {
        pulling: Arc<AtomicBool>,
        failure: Arc<Mutex<Option<String>>>,
    }
    #[derive(Default)]
    struct Hardware {
        names: Vec<String>,
        default: Option<String>,
        opened: Vec<String>,
        devices: Vec<FakeDevice>,
    }
    #[derive(Clone, Default)]
    pub(super) struct FakeOpener(Arc<Mutex<Hardware>>);
    struct Running(Arc<AtomicBool>);
    impl idle::OutputGuard for Running {}
    impl Drop for Running {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Relaxed);
        }
    }
    impl OutputOpener for FakeOpener {
        fn open(&mut self, device: Option<&str>) -> Result<Option<OpenOutput>> {
            let mut hardware = self.0.lock().unwrap();
            let name = match device {
                Some(name) if hardware.names.iter().any(|n| n == name) => name.to_string(),
                Some(_) => return Ok(None),
                None => hardware
                    .default
                    .clone()
                    .context("No audio output device is available")?,
            };
            let (sink, mut source) = Sink::new();
            let running = Arc::new(AtomicBool::new(true));
            let pulling = Arc::new(AtomicBool::new(true));
            let failure = Arc::new(Mutex::new(None));
            let (alive, pull) = (running.clone(), pulling.clone());
            std::thread::spawn(move || {
                while alive.load(Ordering::Relaxed) {
                    if pull.load(Ordering::Relaxed) {
                        let n = source.sample_rate() as usize * source.channels() as usize / 50;
                        for _ in 0..n {
                            source.next();
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            hardware.opened.push(name.clone());
            hardware.devices.push(FakeDevice {
                pulling,
                failure: failure.clone(),
            });
            Ok(Some(OpenOutput {
                sink: Arc::new(sink),
                name,
                rate: 48000,
                channels: 2,
                failure,
                stream: Box::new(Running(running)),
                network: None,
                latency: 0.,
            }))
        }
        fn default_name(&mut self) -> Option<String> {
            self.0.lock().unwrap().default.clone()
        }
    }
    impl FakeOpener {
        /// The stress rig needs only the current simulated device. Keeping every
        /// fake endpoint alive would measure our test log instead of the player.
        pub(super) fn drain_open_history(&self) -> usize {
            let mut hw = self.0.lock().unwrap();
            let opens = hw.opened.len();
            hw.opened.clear();
            let obsolete = hw.devices.len().saturating_sub(1);
            hw.devices.drain(..obsolete);
            opens
        }

        pub(super) fn with(names: &[&str], default: Option<&str>) -> Self {
            let opener = Self::default();
            opener.set(names, default);
            opener
        }
        fn opened(&self) -> Vec<String> {
            self.0.lock().unwrap().opened.clone()
        }
        /// Stops the latest device, optionally reporting an error as a removed endpoint does.
        fn kill(&self, error: Option<&str>) {
            let hardware = self.0.lock().unwrap();
            let device = hardware.devices.last().unwrap();
            device.pulling.store(false, Ordering::Relaxed);
            *device.failure.lock().unwrap() = error.map(String::from);
        }
        fn set(&self, names: &[&str], default: Option<&str>) {
            let mut hardware = self.0.lock().unwrap();
            hardware.names = names.iter().map(|n| n.to_string()).collect();
            hardware.default = default.map(String::from);
        }
    }

    #[test]
    fn dsp_commands_preserve_new_presets_and_unrelated_preferences() {
        let mut rig = rig(FakeOpener::default(), Settings::default());
        let library = rig.worker.library.clone();
        let mut saved = library.settings().unwrap();
        saved
            .eq_presets
            .push(crate::dsp::UserPreset::from_dsp("New preset", &saved.dsp));
        saved.theme = "light".into();
        library.save_settings(&saved).unwrap();
        rig.run(Command::Dsp(saved.dsp.clone()));
        let persisted = library.settings().unwrap();
        assert_eq!(persisted.eq_presets.len(), 1);
        assert_eq!(persisted.theme, "light");
        let mut saved = persisted;
        saved.eq_presets.clear();
        library.save_settings(&saved).unwrap();
        rig.run(Command::Dsp(saved.dsp));
        assert!(library.settings().unwrap().eq_presets.is_empty());
    }

    pub(super) struct Rig {
        pub(super) worker: Worker,
        _dir: tempfile::TempDir,
        fixture: String,
    }
    pub(super) fn rig(opener: FakeOpener, settings: Settings) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        let fixture = dir.path().join("tone.wav");
        let mut writer = hound::WavWriter::create(
            &fixture,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..8000 * 60 {
            writer
                .write_sample(((i as f32 * 0.1).sin() * 3000.0) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
        let mut worker = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            settings,
            Box::new(opener),
        );
        worker.stall_timeout = Duration::from_millis(150);
        worker.seek_timeout = Duration::from_millis(300);
        worker.default_check = Duration::ZERO;
        Rig {
            worker,
            _dir: dir,
            fixture: fixture.to_string_lossy().into(),
        }
    }
    impl Rig {
        pub(super) fn items(&self, ids: &[&str]) -> Vec<QueueItem> {
            items(ids)
                .into_iter()
                .map(|mut i| {
                    i.track.path = self.fixture.clone();
                    i
                })
                .collect()
        }
        pub(super) fn run(&mut self, command: Command) {
            self.worker.handle(command).unwrap();
            self.worker.tick().unwrap();
        }
        pub(super) fn until(&mut self, what: &str, done: impl Fn(&Worker) -> bool) {
            let start = Instant::now();
            while !done(&self.worker) {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "timed out: {what}"
                );
                self.worker.tick().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        pub(super) fn until_active(&mut self, id: &str) {
            self.until(id, |w| {
                w.queue.active.as_ref().is_some_and(|i| i.track.id == id)
            });
        }
        pub(super) fn state(&self) -> PlaybackState {
            self.worker.state.lock().unwrap().clone()
        }
        pub(super) fn active(&self) -> Option<String> {
            self.worker
                .queue
                .active
                .as_ref()
                .map(|i| i.track.id.clone())
        }
    }

    #[test]
    fn next_and_previous_while_paused_show_the_new_song_and_stay_paused() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let list = rig.items(&["a", "b", "c"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        rig.run(Command::Toggle);
        assert!(!rig.state().playing);
        rig.run(Command::Next);
        let current = |rig: &Rig| rig.state().current.map(|item| item.track.id.clone());
        assert_eq!(current(&rig).as_deref(), Some("b"));
        assert!(!rig.state().playing);
        assert_eq!(ids(rig.state().queue.iter()), ["c"]);
        rig.run(Command::Next);
        assert_eq!(current(&rig).as_deref(), Some("c"));
        rig.run(Command::Previous);
        assert_eq!(current(&rig).as_deref(), Some("b"));
        assert!(!rig.state().playing);
        assert_eq!(ids(rig.state().queue.iter()), ["c"]);
        rig.run(Command::Toggle);
        rig.until_active("b");
        rig.until("playing", |w| w.playing);
        rig.run(Command::Next);
        rig.until_active("c");
    }

    #[test]
    fn plays_skips_jumps_and_inserts_through_an_output() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let list = rig.items(&["a", "b", "c", "d", "e"]);
        rig.run(Command::PlayAt(list, 1));
        rig.until_active("b");
        assert_eq!(ids(rig.state().queue.iter()), ["c", "d", "e"]);
        assert!(rig.worker.queue.previous.is_empty());
        assert_eq!(rig.worker.queue.cycle.len(), 5);
        rig.run(Command::Next);
        rig.until_active("c");
        assert_eq!(ids(&rig.worker.queue.previous), ["b"]);
        let next = rig.items(&["x"]);
        rig.run(Command::PlayNext(next));
        assert_eq!(rig.active().as_deref(), Some("c"));
        assert_eq!(ids(rig.state().queue.iter()), ["x", "d", "e"]);
        rig.run(Command::Jump(2));
        rig.until_active("e");
        assert!(rig.state().queue.is_empty());
        // The songs jumped over are kept, in order, for Previous.
        assert_eq!(ids(&rig.worker.queue.previous), ["b", "c", "x", "d"]);
        rig.run(Command::Previous);
        rig.until_active("d");
        assert_eq!(ids(rig.state().queue.iter()), ["e"]);
        rig.run(Command::Previous);
        rig.until_active("x");
        assert_eq!(ids(rig.state().queue.iter()), ["d", "e"]);
        assert!(rig.worker.handle(Command::PlayAt(vec![], 0)).is_err());
    }

    #[test]
    fn a_jump_keeps_repeat_all_s_list_and_the_shuffled_order() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let list = rig.items(&["a", "b", "c", "d", "e"]);
        rig.run(Command::Repeat(Repeat::All));
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        rig.run(Command::Jump(2));
        rig.until_active("d");
        assert_eq!(ids(&rig.worker.queue.previous), ["a", "b", "c"]);
        assert_eq!(ids(&rig.worker.queue.cycle), ["a", "b", "c", "d", "e"]);
        assert_eq!(
            ids(&rig.worker.queue.after_end()),
            ["a", "b", "c", "d", "e"]
        );
        // With shuffle on: the skipped songs go back in the order they were shuffled into.
        let names: Vec<String> = (0..12).map(|n| format!("s{n:02}")).collect();
        let list = rig.items(&names.iter().map(String::as_str).collect::<Vec<_>>());
        rig.run(Command::Repeat(Repeat::Off));
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("s00");
        rig.run(Command::Shuffle);
        let shuffled = ids(rig.state().queue.iter());
        rig.run(Command::Jump(3));
        rig.until_active(&shuffled[3]);
        let previous = ids(&rig.worker.queue.previous);
        let mut expected = vec!["s00".to_string()];
        expected.extend_from_slice(&shuffled[..3]);
        assert_eq!(previous[previous.len() - 4..], expected[..]);
        assert_eq!(ids(rig.state().queue.iter()), shuffled[4..]);
        assert_eq!(rig.worker.queue.list().len(), 12);
        rig.run(Command::Previous);
        rig.until_active(&shuffled[2]);
    }

    #[test]
    fn jumping_to_a_song_follows_it_when_the_queue_changed() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let list = rig.items(&["a", "b", "c", "d"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        // A phone saw "d" at place 2, but "x" was put first since.
        let next = rig.items(&["x"]);
        rig.run(Command::PlayNext(next));
        assert_eq!(ids(rig.state().queue.iter()), ["x", "b", "c", "d"]);
        rig.run(Command::JumpTo("d".into(), 2));
        rig.until_active("d");
        // A song no longer up next says so, and the song playing goes on.
        assert!(
            rig.worker
                .handle(Command::JumpTo("gone".into(), 0))
                .is_err()
        );
        assert_eq!(rig.active().as_deref(), Some("d"));
    }

    #[test]
    fn shuffling_keeps_the_song_and_the_same_songs_up_next() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let names: Vec<String> = (0..30).map(|n| format!("s{n:02}")).collect();
        let list = rig.items(&names.iter().map(String::as_str).collect::<Vec<_>>());
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("s00");
        let before = ids(rig.state().queue.iter());
        rig.run(Command::Shuffle);
        let after = ids(rig.state().queue.iter());
        assert_eq!(rig.active().as_deref(), Some("s00"));
        assert_ne!(before, after, "30 songs should not stay in order");
        let (mut a, mut b) = (before.clone(), after.clone());
        a.sort();
        b.sort();
        assert_eq!(a, b);
        // With Repeat One on, Up next is kept elsewhere; shuffling reorders it too.
        rig.run(Command::Repeat(Repeat::One));
        let held = ids(rig.state().queue.iter());
        rig.run(Command::Shuffle);
        let shuffled = ids(rig.state().queue.iter());
        assert_ne!(
            held, shuffled,
            "Up next should change order under Repeat One"
        );
        let (mut a, mut b) = (held, shuffled);
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    #[test]
    fn shuffle_stays_on_and_turns_off_to_the_lists_order() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let names: Vec<String> = (0..30).map(|n| format!("s{n:02}")).collect();
        let list = rig.items(&names.iter().map(String::as_str).collect::<Vec<_>>());
        rig.run(Command::PlayAt(list.clone(), 0));
        rig.until_active("s00");
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        // On: the song goes on, up next is the same songs in another order.
        let before = ids(rig.state().queue.iter());
        rig.run(Command::SetShuffle(true));
        assert!(rig.state().shuffle);
        assert_eq!(rig.active().as_deref(), Some("s00"));
        let after = ids(rig.state().queue.iter());
        assert_ne!(before, after, "30 songs should not stay in order");
        assert_eq!(sorted(before.clone()), sorted(after));
        // A song chosen with shuffle on plays first; every other song of the list follows.
        rig.run(Command::PlayAt(list.clone(), 10));
        rig.until_active("s10");
        let up = ids(rig.state().queue.iter());
        assert_eq!(up.len(), 29);
        assert!(
            up.contains(&"s03".to_string()),
            "songs before it are queued too"
        );
        // A song queued from elsewhere keeps its place in up next.
        let extra = rig.items(&["x"]);
        rig.run(Command::Enqueue(extra));
        // Off: the song goes on, then the list from after it, in its own order, then "x".
        rig.run(Command::SetShuffle(false));
        assert!(!rig.state().shuffle);
        assert_eq!(rig.active().as_deref(), Some("s10"));
        let mut expected: Vec<String> = names[11..].to_vec();
        expected.push("x".into());
        assert_eq!(ids(rig.state().queue.iter()), expected);
    }

    #[test]
    fn paused_route_change_waits_for_play_before_opening_the_new_device() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        rig.run(Command::Play(rig.items(&["one", "two"])));
        rig.until_active("one");
        rig.run(Command::Toggle);
        std::thread::sleep(Duration::from_millis(20));
        let position = rig.worker.position();
        opener.set(&["USB DAC"], Some("USB DAC"));
        rig.worker.tick().unwrap();
        assert!(rig.worker.sink.is_none() && !rig.worker.playing);
        assert_eq!(opener.opened(), ["Speakers"]);
        assert_eq!(rig.worker.position(), position);
        assert_eq!(ids(rig.state().queue.iter()), ["two"]);
        rig.run(Command::Toggle);
        rig.until_active("one");
        assert_eq!(opener.opened(), ["Speakers", "USB DAC"]);
        assert!(rig.worker.playing);
    }

    #[test]
    fn previous_after_the_queue_ends_plays_the_last_track_again() {
        let mut rig = rig(
            FakeOpener::with(&["Speakers"], Some("Speakers")),
            Settings::default(),
        );
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Seek(59.5));
        rig.until("the queue to finish", |w| !w.playing);
        rig.run(Command::Previous);
        rig.until_active("a");
        assert!(rig.worker.playing);
        assert!(rig.worker.position() < 5.0);
    }

    #[test]
    fn crossfade_starts_the_next_song_before_the_last_one_ends() {
        // Time from a seek to 55 s in a 60 s song until the next one starts. The fake output
        // is not real time, so compare against the same run without crossfade.
        let wait = |crossfade: f32| {
            let settings = Settings {
                crossfade,
                ..Settings::default()
            };
            let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), settings);
            let list = rig.items(&["a", "b"]);
            rig.run(Command::Play(list));
            rig.until_active("a");
            rig.run(Command::Seek(55.));
            let seeked = Instant::now();
            rig.until_active("b");
            assert!(rig.state().error.is_none());
            seeked.elapsed().as_secs_f64()
        };
        let (plain, faded) = (wait(0.), wait(4.));
        // Five seconds of song without crossfade, one with a four-second fade.
        assert!(
            faded < plain * 0.5,
            "b started after {faded:.3} s with crossfade, {plain:.3} s without"
        );
    }

    #[test]
    fn opus_tracks_play_back_to_back() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let testdata = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
        let list: Vec<_> = ["tone.opus", "mono44.opus"]
            .into_iter()
            .map(|name| {
                let mut item = item(name);
                item.track.path = testdata.join(name).to_string_lossy().into();
                item
            })
            .collect();
        rig.run(Command::Play(list));
        rig.until_active("tone.opus");
        rig.until_active("mono44.opus");
        assert!(rig.state().error.is_none());
        rig.until("finished", |w| !w.playing);
    }

    /// A rating shows on the playing song and on its copies up next at once.
    #[test]
    fn a_rating_reaches_the_songs_in_the_queue() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["first", "second", "first"]);
        rig.run(Command::Play(list));
        rig.until_active("first");
        rig.run(Command::Rated(vec!["first".into(), "elsewhere".into()], 4));
        rig.worker.tick().unwrap();
        let state = rig.state();
        // The same rating again, or a song that is not in the queue: the queue shown stays.
        rig.run(Command::Rated(vec!["first".into()], 4));
        rig.run(Command::Rated(vec!["elsewhere".into()], 1));
        rig.worker.tick().unwrap();
        assert!(Arc::ptr_eq(&state.queue, &rig.state().queue));
        assert_eq!(state.current.map(|c| c.track.rating), Some(4));
        let ratings: Vec<(String, i64)> = state
            .queue
            .iter()
            .map(|i| (i.track.id.clone(), i.track.rating))
            .collect();
        assert_eq!(ratings, [("second".into(), 0), ("first".into(), 4)]);
    }

    #[test]
    fn large_queues_are_published_once_per_change() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let mut list = rig.items(&["first"]);
        list.extend((0..50_000).map(|i| {
            QueueItem {
                track: Track {
                    id: format!("t{i}"),
                    path: rig.fixture.clone(),
                    duration: 60.0,
                    ..Default::default()
                }
                .into(),
                reason: "library".into(),
            }
        }));
        rig.run(Command::Play(list));
        rig.until_active("first");
        rig.worker.tick().unwrap();
        let before = rig.state();
        assert_eq!(before.queue.len(), 50_000);
        let start = Instant::now();
        for _ in 0..20 {
            rig.worker.tick().unwrap();
        }
        let after = rig.state();
        assert!(
            Arc::ptr_eq(&before.queue, &after.queue),
            "tick copied the queue"
        );
        assert_eq!(before.queue_version, after.queue_version);
        assert!(start.elapsed() < Duration::from_secs(1));
        rig.run(Command::Remove(10));
        let removed = rig.state();
        assert_eq!(removed.queue.len(), 49_999);
        assert!(removed.queue_version > after.queue_version);
        assert_eq!(removed.queue[10].track.id, "t11");
        rig.run(Command::Move(20, 5));
        assert_eq!(rig.state().queue[5].track.id, "t21");
        assert_eq!(rig.active().as_deref(), Some("first"));
    }

    #[test]
    fn repeat_all_restarts_the_list_and_repeat_one_the_track() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Repeat(Repeat::All));
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Next);
        rig.until_active("b");
        rig.run(Command::Next);
        rig.until_active("a");
        rig.run(Command::Repeat(Repeat::One));
        assert_eq!(ids(rig.state().queue.iter()), ["b"]);
        rig.run(Command::Next);
        rig.until_active("b");
        assert!(rig.state().queue.is_empty());
    }

    #[test]
    fn a_repeat_change_leaves_the_output_and_the_song_alone() {
        let opener = FakeOpener::with(&[], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        let list = rig.items(&["a", "b", "c"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.until("b on the output", |w| !w.queue.staged.is_empty());
        rig.run(Command::Repeat(Repeat::One));
        assert_eq!(ids(rig.state().queue.iter()), ["b", "c"]);
        rig.run(Command::Repeat(Repeat::Off));
        assert_eq!(ids(rig.state().queue.iter()), ["b", "c"]);
        assert_eq!(rig.active().as_deref(), Some("a"));
        assert_eq!(opener.opened().len(), 1, "a repeat change opens nothing");
        // The next song follows on the same output, once.
        rig.until_active("b");
        assert_eq!(opener.opened().len(), 1);
        assert_eq!(ids(rig.state().queue.iter()), ["c"]);
        // Repeat One with c already on the output: c is taken back and b plays again.
        rig.until("c on the output", |w| !w.queue.staged.is_empty());
        rig.run(Command::Repeat(Repeat::One));
        assert_eq!(opener.opened().len(), 1);
        let reopened = opener.clone();
        rig.until("b again", move |_| reopened.opened().len() > 1);
        rig.until_active("b");
        assert!(!rig.worker.queue.previous.iter().any(|i| i.track.id == "c"));
        assert_eq!(ids(rig.state().queue.iter()), ["c"]);
    }

    #[test]
    fn unplugged_device_reconnects_at_the_same_position() {
        let opener = FakeOpener::with(&["Speakers", "Headphones"], Some("Speakers"));
        let settings = Settings {
            output_device: Some("Headphones".into()),
            ..Default::default()
        };
        let mut rig = rig(opener.clone(), settings);
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Play(list));
        rig.until("3 s played", |w| w.position() > 3.0);
        opener.set(&["Speakers"], Some("Speakers"));
        opener.kill(Some("Audio device error: device removed"));
        std::thread::sleep(Duration::from_millis(20));
        let position = rig.worker.position();
        rig.worker.tick().unwrap();
        assert_eq!(opener.opened(), ["Headphones", "Speakers"]);
        let state = rig.state();
        assert_eq!(state.output, "Speakers");
        assert!(state.playing);
        assert!(state.error.is_none());
        let notice = state.output_notice.unwrap();
        assert!(
            notice.contains("device removed") && notice.contains("Headphones"),
            "{notice}"
        );
        assert_eq!(rig.active().as_deref(), Some("a"));
        assert_eq!(ids(state.queue.iter()), ["b"]);
        assert!(rig.worker.position() >= position - 0.01, "{position}");
        assert!(rig.worker.position() < position + 3.0);
    }

    #[test]
    fn lost_output_without_replacement_pauses_and_resumes_later() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Play(list));
        rig.until("2 s played", |w| w.position() > 2.0);
        rig.run(Command::Toggle);
        std::thread::sleep(Duration::from_millis(20));
        let position = rig.worker.position();
        opener.set(&[], None);
        opener.kill(Some(
            "Audio device error: The requested device is no longer available",
        ));
        rig.worker.tick().unwrap();
        let state = rig.state();
        assert!(!state.playing);
        let error = state.error.unwrap();
        assert!(
            error.contains("no longer available") && error.contains("paused"),
            "{error}"
        );
        assert_eq!(state.current.unwrap().track.id, "a");
        assert_eq!(ids(state.queue.iter()), ["b"]);
        assert!(rig.worker.sink.is_none());
        assert!((rig.worker.resume_position - position).abs() < 0.01);
        // Retrying without a device keeps everything in place.
        assert!(rig.worker.handle(Command::Toggle).is_err());
        assert_eq!(rig.active().as_deref(), Some("a"));
        opener.set(&["USB DAC"], Some("USB DAC"));
        rig.run(Command::Toggle);
        assert!(rig.worker.playing);
        assert_eq!(rig.state().output, "USB DAC");
        assert!(rig.worker.position() >= position - 0.01);
        rig.until_active("a");
    }

    /// The output cannot open again at a song change (Android said no device, or gave no format:
    /// the patched sound library's answer for what used to crash): an error, never a crash; the
    /// request is kept paused, and Play tries again once an output is there.
    #[test]
    fn an_output_that_cannot_open_at_a_song_change_is_an_error_and_play_tries_again() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Play(list));
        rig.until("playing", |w| w.position() > 0.5);
        // The next song opens a new output, and none can open.
        opener.set(&[], None);
        let next = rig.items(&["c"]);
        let error = rig
            .worker
            .handle(Command::PlayAt(next, 0))
            .expect_err("no output can open");
        assert!(error.to_string().contains("No audio output"), "{error}");
        assert!(!rig.worker.playing, "not playing with no output");
        assert!(rig.worker.sink.is_none());
        // Back: Play tries the kept request again and it plays.
        opener.set(&["Speakers"], Some("Speakers"));
        rig.run(Command::Toggle);
        assert!(rig.worker.playing);
        rig.until_active("c");
    }

    #[test]
    fn a_server_that_does_not_answer_does_not_hold_up_the_worker() {
        // The server of `slow-test` takes 1.5 s and then fails, as one that does not answer
        // does after the connect timeout.
        let cache = std::env::temp_dir().join(format!("needle-slow-{}", std::process::id()));
        crate::sources::set_cache_dir(cache.clone());
        crate::sources::set_resolver(|plugin, _| {
            if plugin == "slow-test" {
                std::thread::sleep(Duration::from_millis(1500));
            }
            anyhow::bail!("The server did not answer")
        });
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let mut list = rig.items(&["slow", "b"]);
        list[0].track.path = format!("{}slow-test/1", crate::sources::SCHEME);
        let started = Instant::now();
        rig.run(Command::Play(list));
        rig.run(Command::Volume(0.5));
        rig.run(Command::Toggle);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "the worker waited on the server: {:?}",
            started.elapsed()
        );
        let state = rig.state();
        assert_eq!(state.volume, 0.5);
        // The song waiting for its server shows as the one playing, still first in line.
        assert_eq!(
            state.current.map(|c| c.track.id.clone()).as_deref(),
            Some("slow")
        );
        // Once the server gives up, the next song plays.
        rig.run(Command::Toggle);
        rig.until_active("b");
        let _ = std::fs::remove_dir_all(cache);
    }

    #[test]
    fn a_held_seek_bar_pauses_and_letting_go_resumes_only_what_it_paused() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Play(list.clone()));
        rig.run(Command::Scrub(true));
        assert!(!rig.worker.playing);
        assert!(rig.state().playing, "shows as playing while held");
        rig.run(Command::Scrub(false));
        assert!(rig.worker.playing);
        // Pausing while held stays paused after the bar is let go.
        rig.run(Command::Scrub(true));
        rig.run(Command::Toggle);
        rig.run(Command::Scrub(false));
        assert!(!rig.worker.playing);
        assert!(!rig.state().playing);
        // Stopping while held does not come back to life on release.
        rig.run(Command::Toggle);
        rig.run(Command::Scrub(true));
        rig.run(Command::Stop);
        rig.run(Command::Scrub(false));
        assert!(!rig.worker.playing);
        assert!(rig.worker.sink.is_none());
    }

    #[test]
    fn missing_configured_device_falls_back_to_default() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let settings = Settings {
            output_device: Some("Old DAC".into()),
            ..Default::default()
        };
        let mut rig = rig(opener, settings);
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        let state = rig.state();
        assert_eq!(state.output, "Speakers");
        assert!(
            state
                .output_notice
                .unwrap()
                .contains("Old DAC is not connected")
        );
        assert!(state.error.is_none());
        let mut none = self::rig(FakeOpener::with(&[], None), Settings::default());
        let list = none.items(&["a"]);
        assert!(none.worker.handle(Command::Play(list)).is_err());
        assert_eq!(none.active().as_deref(), Some("a"));
        assert!(!none.worker.playing);
    }

    #[test]
    fn stalled_output_and_default_changes_reopen_the_device() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        rig.until("started", |w| w.position() > 0.5);
        opener.kill(None);
        rig.until("stall detected", |_| opener.opened().len() == 2);
        assert!(
            rig.state()
                .output_notice
                .unwrap()
                .contains("stopped responding")
        );
        assert!(rig.worker.playing);
        opener.set(&["Speakers", "USB DAC"], Some("USB DAC"));
        rig.worker.tick().unwrap();
        assert_eq!(opener.opened(), ["Speakers", "Speakers", "USB DAC"]);
        assert_eq!(rig.state().output, "USB DAC");
        assert_eq!(rig.active().as_deref(), Some("a"));
    }

    #[test]
    fn reopen_output_keeps_the_song_its_place_the_queue_and_pause() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        // Nothing played yet: nothing to open, and no error.
        rig.run(Command::ReopenOutput);
        assert!(opener.opened().is_empty());
        assert!(rig.worker.sink.is_none());
        assert!(rig.state().error.is_none());

        let list = rig.items(&["a", "b", "c"]);
        rig.run(Command::Repeat(Repeat::All));
        rig.run(Command::Play(list));
        rig.until_active("a");
        // The second song, so the Repeat list (a, b, c) is more than the songs from here on.
        rig.run(Command::Next);
        rig.until_active("b");
        rig.run(Command::Seek(20.0));
        rig.run(Command::Toggle);
        assert!(!rig.worker.playing);
        let current = |rig: &Rig| rig.state().current.map(|item| item.track.id.clone());
        let check = |rig: &mut Rig, opened: usize, playing: bool| {
            assert_eq!(opener.opened().len(), opened);
            assert_eq!(rig.worker.playing, playing);
            assert_eq!(rig.state().playing, playing);
            assert_eq!(current(rig).as_deref(), Some("b"), "after {opened} opened");
            assert!(
                (rig.worker.position() - 20.0).abs() < 2.0,
                "{}",
                rig.worker.position()
            );
            assert!(
                (rig.state().position - 20.0).abs() < 2.0,
                "{}",
                rig.state().position
            );
            assert_eq!(ids(rig.state().queue.iter()), ["c"]);
            assert_eq!(rig.worker.queue.cycle.len(), 3);
            assert!(rig.state().error.is_none());
        };
        check(&mut rig, 1, false);
        // Paused, twice in a row: the old output goes, the song stays paused at its place.
        rig.run(Command::ReopenOutput);
        assert!(rig.worker.sink.is_none());
        check(&mut rig, 1, false);
        rig.run(Command::ReopenOutput);
        check(&mut rig, 1, false);
        // Play opens the new output there, with the whole Repeat list kept.
        rig.run(Command::Toggle);
        rig.until_active("b");
        check(&mut rig, 2, true);
        // Playing, twice in a row: the output opens again each time and plays on from there.
        rig.run(Command::ReopenOutput);
        rig.run(Command::ReopenOutput);
        rig.until_active("b");
        check(&mut rig, 4, true);
        rig.until("plays on", |w| w.position() > 20.5);
        assert!(rig.worker.position() < 23.0);
        assert!(rig.worker.playing);
        // Stopped: nothing to open again.
        rig.run(Command::Stop);
        rig.run(Command::ReopenOutput);
        assert_eq!(opener.opened().len(), 4);
        assert!(rig.worker.sink.is_none());
    }

    #[test]
    fn seeking_a_dead_output_does_not_hang() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener.clone(), Settings::default());
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Seek(20.0));
        assert!((rig.worker.position() - 20.0).abs() < 2.0);
        opener.kill(None);
        let start = Instant::now();
        assert!(rig.worker.handle(Command::Seek(5.0)).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        rig.worker.tick().unwrap();
        assert_eq!(opener.opened().len(), 2);
        assert!(rig.worker.playing);
    }

    #[test]
    fn playing_on_saves_the_place_and_an_edit_the_whole_queue() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b", "c", "d", "e"]);
        for item in &list {
            let track = Track {
                path: item.track.id.clone(),
                ..(*item.track).clone()
            };
            rig.worker.library.upsert(&track).unwrap();
        }
        let library = rig.worker.library.clone();
        let session = || library.get_json::<Session>("playback_session").unwrap();
        let restart = || {
            let state = Arc::new(Mutex::new(PlaybackState::default()));
            let opener = Box::new(FakeOpener::default());
            let queue = Worker::new(library.clone(), state, Settings::default(), opener).queue;
            (
                ids(&queue.previous),
                ids(&queue.active),
                ids(&queue.pending),
                queue.repeat,
            )
        };
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Toggle);
        rig.run(Command::Persist);
        let whole = session().unwrap();
        assert_eq!(whole.queue.len(), 4);
        assert_eq!(restart().1, ["a"]);
        // Two songs on, and another repeat: the session as it was, and the place in it.
        for song in ["b", "c"] {
            rig.run(Command::Next);
            rig.until_active(song);
        }
        rig.run(Command::Repeat(Repeat::All));
        rig.run(Command::Persist);
        assert_eq!(session().unwrap().number, whole.number);
        let place = library.get_json::<Place>("playback_place").unwrap();
        assert_eq!(place.unwrap().taken, 2);
        let now = |previous: &[&str], active: &str, pending: &[&str]| {
            let list = |songs: &[&str]| songs.iter().map(|id| id.to_string()).collect::<Vec<_>>();
            (list(previous), list(&[active]), list(pending), Repeat::All)
        };
        assert_eq!(restart(), now(&["a", "b"], "c", &["d", "e"]));
        // Another order: all of it is saved, and the old place says nothing about it.
        rig.run(Command::Move(0, 1));
        rig.run(Command::Persist);
        let edited = session().unwrap();
        assert!(!edited.number.is_empty() && edited.number != whole.number);
        assert_eq!(restart(), now(&["a", "b"], "c", &["e", "d"]));
        // A session of an older Needle has no number.
        let old = Session {
            number: String::new(),
            ..edited
        };
        library.set_json("playback_session", &old).unwrap();
        assert_eq!(restart(), now(&["a", "b"], "c", &["e", "d"]));
    }

    #[test]
    fn session_survives_a_restart_of_the_worker() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b", "c"]);
        for item in &list {
            let track = Track {
                path: item.track.id.clone(),
                ..(*item.track).clone()
            };
            rig.worker.library.upsert(&track).unwrap();
        }
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Toggle);
        rig.run(Command::Seek(30.0));
        rig.run(Command::Shutdown);
        let worker = Worker::new(
            rig.worker.library.clone(),
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(FakeOpener::default()),
        );
        assert_eq!(ids(&worker.queue.active), ["a"]);
        assert_eq!(ids(&worker.queue.pending), ["b", "c"]);
        assert!((worker.resume_position - 30.0).abs() < 0.5);
    }

    /// A song waiting from last time, paused, stays when shuffle goes on and off.
    #[test]
    fn shuffle_off_keeps_the_waiting_song() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let names: Vec<String> = (0..12).map(|n| format!("s{n:02}")).collect();
        let list = rig.items(&names.iter().map(String::as_str).collect::<Vec<_>>());
        for item in &list {
            let track = Track {
                path: item.track.id.clone(),
                ..(*item.track).clone()
            };
            rig.worker.library.upsert(&track).unwrap();
        }
        rig.run(Command::Play(list));
        rig.until_active("s00");
        rig.run(Command::Toggle);
        rig.run(Command::Seek(30.0));
        rig.run(Command::Shutdown);
        let mut worker = Worker::new(
            rig.worker.library.clone(),
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(FakeOpener::default()),
        );
        worker.handle(Command::SetShuffle(true)).unwrap();
        worker.handle(Command::SetShuffle(false)).unwrap();
        assert_eq!(ids(&worker.queue.active), ["s00"]);
        assert_eq!(ids(&worker.queue.pending), names[1..].to_vec());
        assert!((worker.resume_position - 30.0).abs() < 0.5);
        assert!(!worker.playing);
    }

    /// A session waiting from last time keeps its song and place when the equalizer or the
    /// settings change before anything plays.
    #[test]
    fn settings_changed_before_play_keep_the_waiting_song() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b"]);
        for item in &list {
            let track = Track {
                path: item.track.id.clone(),
                ..(*item.track).clone()
            };
            rig.worker.library.upsert(&track).unwrap();
        }
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Toggle);
        rig.run(Command::Seek(30.0));
        rig.run(Command::Shutdown);
        let mut worker = Worker::new(
            rig.worker.library.clone(),
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(FakeOpener::default()),
        );
        let mut bands = [0.; 10];
        bands[0] = 6.;
        let dsp = crate::dsp::Dsp {
            eq: true,
            bands,
            ..Default::default()
        };
        worker.handle(Command::Dsp(dsp)).unwrap();
        let settings = Settings {
            crossfade: 3.,
            ..worker.settings.clone()
        };
        worker
            .handle(Command::Configure(Box::new(settings)))
            .unwrap();
        assert_eq!(ids(&worker.queue.active), ["a"]);
        assert_eq!(ids(&worker.queue.pending), ["b"]);
        assert!((worker.resume_position - 30.0).abs() < 0.5);
        assert!(worker.settings.dsp.eq);
        assert_eq!(worker.settings.crossfade, 3.);
    }

    #[test]
    fn the_sleep_timer_stops_at_the_end_of_the_song_with_the_next_one_waiting() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b", "c"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::EndOfSong,
            fade: false,
        })));
        let left = rig.state().sleep.unwrap().remaining;
        assert!(left > 50. && left <= 60., "{left} s left");
        rig.run(Command::Seek(58.));
        rig.until("the timer", |w| w.sleep.is_none());
        assert!(!rig.worker.playing);
        assert_eq!(rig.active().as_deref(), Some("b"));
        assert_eq!(rig.worker.position(), 0.);
        assert_eq!(rig.worker.sleep_ended, 1);
        // Play goes on with the next song.
        rig.run(Command::Toggle);
        rig.until("b plays", |w| w.playing && w.listen.is_some());
        assert_eq!(rig.active().as_deref(), Some("b"));
    }

    #[test]
    fn the_sleep_timer_waits_for_the_album_to_end() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let mut list = rig.items(&["a", "b", "c"]);
        for (item, album) in list.iter_mut().zip(["One", "One", "Two"]) {
            item.track.album = album.into();
            item.track.album_artist = "Band".into();
        }
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::EndOfAlbum,
            fade: true,
        })));
        // The rest of a, and all of b.
        let left = rig.state().sleep.unwrap().remaining;
        assert!(left > 110. && left <= 120., "{left} s left");
        rig.run(Command::Seek(58.));
        rig.until_active("b");
        assert!(rig.worker.sleep.is_some());
        rig.run(Command::Seek(58.));
        rig.until("the timer", |w| w.sleep.is_none());
        assert_eq!(rig.active().as_deref(), Some("c"));
        assert!(!rig.worker.playing);
        // The fade is over: the volume is whole again for the next Play.
        assert_eq!(rig.worker.fade, 1.);
    }

    #[test]
    fn the_sleep_timer_pauses_when_its_time_is_up_and_fades_before() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::After(30.),
            fade: true,
        })));
        // Half the fade left: a quarter of the volume.
        assert!((rig.worker.fade - 0.25).abs() < 0.02, "{}", rig.worker.fade);
        rig.run(Command::SleepLonger(60.));
        assert_eq!(rig.worker.fade, 1.);
        assert_eq!(rig.state().sleep.unwrap().kind, SleepKind::After(90.));
        rig.run(Command::SleepFade(false));
        assert!(!rig.worker.library.settings().unwrap().sleep_fade);
        rig.run(Command::Sleep(None));
        assert!(rig.state().sleep.is_none());
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::After(0.2),
            fade: false,
        })));
        rig.until("the timer", |w| w.sleep.is_none());
        assert!(!rig.worker.playing);
        assert_eq!(rig.active().as_deref(), Some("a"));
        rig.worker.tick().unwrap();
        assert_eq!(rig.state().sleep_ended, 1);
        assert!(rig.state().sleep.is_none());
    }

    #[test]
    fn a_faster_song_moves_through_its_own_time_faster_and_the_next_plays_as_before() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        let tempo = crate::tempo::Tempo {
            speed: 1.5,
            ..Default::default()
        };
        rig.run(Command::Tempo(tempo, true));
        rig.run(Command::Seek(10.));
        let state = rig.state();
        assert_eq!(state.tempo.speed, 1.5);
        assert!(state.tempo_song_only && state.tempo_available);
        rig.until("played a while", |w| {
            w.sink
                .as_ref()
                .is_some_and(|s| s.get_pos().as_secs_f64() > 16.)
        });
        // The output has played 6 s past the seek; the song has moved on 9 s.
        let (song, output) = (
            rig.worker.position(),
            rig.worker.sink.as_ref().unwrap().get_pos().as_secs_f64(),
        );
        let ratio = (song - 10.) / (output - 10.);
        assert!((ratio - 1.5).abs() < 0.15, "{song} s of song in {output} s");
        assert_eq!(rig.worker.library.settings().unwrap().speed, 1.);
        rig.run(Command::Seek(59.));
        rig.until_active("b");
        assert_eq!(rig.state().tempo.speed, 1.);
        // Kept for every song.
        rig.run(Command::Tempo(
            crate::tempo::Tempo {
                speed: 1.25,
                semitones: -2.,
                keep_pitch: false,
            },
            false,
        ));
        let saved = rig.worker.library.settings().unwrap();
        assert_eq!(
            (saved.speed, saved.pitch, saved.keep_pitch),
            (1.25, -2., false)
        );
        assert!(!rig.state().tempo_song_only);
    }

    #[test]
    #[ignore = "needs a real audio output device"]
    fn system_output_opens_and_plays_a_short_tone() {
        let dir = tempfile::tempdir().unwrap();
        crate::demo::create(dir.path()).unwrap();
        let path = std::fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(!devices().unwrap().is_empty());
        let output = SystemOutput.open(None).unwrap().unwrap();
        assert_eq!(Some(output.name.clone()), default_device());
        output.sink.set_volume(0.05);
        let tone = crate::audio_file::decode(&path).unwrap();
        output
            .sink
            .append(tone.take_duration(Duration::from_millis(300)));
        output.sink.sleep_until_end();
        assert!(output.failure.lock().unwrap().is_none());
    }

    /// What a clocked output heard: 10 ms blocks pulled on time, as a sound card does.
    #[derive(Default)]
    pub(super) struct Heard {
        /// Counting starts once the song plays.
        pub(super) counting: bool,
        pub(super) blocks: u64,
        /// Blocks with no sound in them (the output had nothing to play).
        pub(super) silent: u64,
        /// Blocks that took longer to make than they last.
        pub(super) late: u64,
        /// Blocks never asked for: the output was closed and opened again.
        pub(super) missed: u64,
        last: Option<Instant>,
        /// With `stamping`: each block's first frame (both sides, `None` for silence) and when
        /// it left (the newest 400).
        pub(super) stamping: bool,
        pub(super) stamps: std::collections::VecDeque<(Instant, f32, Option<f32>)>,
    }
    /// Tests with a real-time output share a few places (all of them at once starve the
    /// outputs' threads); a test that measures the output takes every place.
    pub(super) struct RealTime(usize);
    const REAL_TIME_PLACES: usize = 2;
    static PLACES: (Mutex<usize>, std::sync::Condvar) =
        (Mutex::new(REAL_TIME_PLACES), std::sync::Condvar::new());
    fn take_places(n: usize) -> RealTime {
        let mut free = PLACES.0.lock().unwrap_or_else(|e| e.into_inner());
        while *free < n {
            free = PLACES.1.wait(free).unwrap_or_else(|e| e.into_inner());
        }
        *free -= n;
        RealTime(n)
    }
    impl Drop for RealTime {
        fn drop(&mut self) {
            *PLACES.0.lock().unwrap_or_else(|e| e.into_inner()) += self.0;
            PLACES.1.notify_all();
        }
    }
    /// One place, for a test with a real-time output.
    pub(super) fn real_time_place() -> RealTime {
        take_places(1)
    }
    /// Every place: a test that measures a real-time output runs alone among them.
    pub(super) fn real_time_turn() -> RealTime {
        take_places(REAL_TIME_PLACES)
    }
    /// A fake output that pulls in real time, 10 ms at a time, and opens in 30 ms as a real
    /// device about does. No sound goes anywhere.
    #[derive(Clone, Default)]
    pub(super) struct ClockedOpener {
        pub(super) heard: Arc<Mutex<Heard>>,
        pub(super) opened: Arc<std::sync::atomic::AtomicUsize>,
    }
    impl OutputOpener for ClockedOpener {
        fn open(&mut self, _device: Option<&str>) -> Result<Option<OpenOutput>> {
            std::thread::sleep(Duration::from_millis(30));
            self.opened.fetch_add(1, Ordering::SeqCst);
            let (sink, queue) = Sink::new();
            // As a device's mixer reads it: whole frames, at the device's rate.
            let mut source = rodio::source::UniformSourceIterator::new(queue, 2, 48000);
            let running = Arc::new(AtomicBool::new(true));
            let (alive, heard) = (running.clone(), self.heard.clone());
            std::thread::spawn(move || {
                const BLOCK: Duration = Duration::from_millis(10);
                let mut due = Instant::now();
                while alive.load(Ordering::Relaxed) {
                    let start = Instant::now();
                    let n = source.sample_rate() as usize * source.channels() as usize / 100;
                    let mut sound = false;
                    let (mut first, mut second) = (None, None);
                    for i in 0..n {
                        let sample = source.next();
                        if i == 0 {
                            first = sample;
                        } else if i == 1 {
                            second = sample;
                        }
                        sound |= sample.is_some_and(|x| x.abs() > 1e-4);
                    }
                    let took = start.elapsed();
                    {
                        let mut heard = heard.lock().unwrap();
                        if heard.counting {
                            if let Some(last) = heard.last {
                                let gap = start.saturating_duration_since(last);
                                heard.missed += (gap.as_millis() as u64 / 10).saturating_sub(1);
                            }
                            heard.blocks += 1;
                            heard.silent += u64::from(!sound);
                            heard.late += u64::from(took > BLOCK);
                        }
                        if heard.stamping
                            && let Some(first) = first
                        {
                            if heard.stamps.len() >= 400 {
                                heard.stamps.pop_front();
                            }
                            heard.stamps.push_back((start, first, second));
                        }
                        heard.last = Some(Instant::now());
                    }
                    due += BLOCK;
                    match due.checked_duration_since(Instant::now()) {
                        Some(wait) => std::thread::sleep(wait),
                        None => due = Instant::now(),
                    }
                }
            });
            Ok(Some(OpenOutput {
                sink: Arc::new(sink),
                name: "Clocked".into(),
                rate: 48000,
                channels: 2,
                failure: Arc::new(Mutex::new(None)),
                stream: Box::new(Running(running)),
                network: None,
                latency: 0.,
            }))
        }
        fn default_name(&mut self) -> Option<String> {
            Some("Clocked".into())
        }
    }

    /// The tester's report: adding a large album as Play next, or moving a song to be the
    /// very next one, made the music stutter. Twenty times: a 300-song album as Play next,
    /// then a song moved to be next, with the worker ticking as it does in the app. The
    /// playing song must not miss a block, and the output must not be opened again.
    fn stutter_count(crossfade: f32) -> (u64, u64, u64, usize) {
        let _turn = real_time_turn();
        let clocked = ClockedOpener::default();
        let settings = Settings {
            volume: 1.0,
            crossfade,
            ..Settings::default()
        };
        let mut rig = rig(FakeOpener::default(), settings);
        rig.worker.opener = Box::new(clocked.clone());
        let list = rig.items(&["a", "b", "c", "d", "e"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        rig.until("the next song prepared", |w| !w.queue.staged.is_empty());
        let tick = |rig: &mut Rig, ms: u64| {
            let until = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < until {
                rig.worker.tick().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        tick(&mut rig, 100);
        let opened = clocked.opened.load(Ordering::SeqCst);
        clocked.heard.lock().unwrap().counting = true;
        for round in 0..20 {
            let album: Vec<String> = (0..300).map(|n| format!("r{round}-{n:03}")).collect();
            let album = rig.items(&album.iter().map(String::as_str).collect::<Vec<_>>());
            rig.worker.handle(Command::PlayNext(album)).unwrap();
            tick(&mut rig, 60);
            rig.worker.handle(Command::Move(10, 0)).unwrap();
            tick(&mut rig, 60);
        }
        let heard = std::mem::take(&mut *clocked.heard.lock().unwrap());
        assert_eq!(rig.active().as_deref(), Some("a"), "the song kept playing");
        assert!(heard.blocks > 100, "{} blocks", heard.blocks);
        if crossfade > 0. {
            // The new next song blends over the playing song's ending, as before the changes.
            assert!(
                rig.worker
                    .active_ending
                    .as_ref()
                    .is_some_and(|e| e.claimed())
            );
        }
        let reopened = clocked.opened.load(Ordering::SeqCst) - opened;
        eprintln!(
            "crossfade {crossfade}: {} blocks, {} silent, {} late, {} missed, output opened again {reopened} times",
            heard.blocks, heard.silent, heard.late, heard.missed
        );
        (heard.silent, heard.late, heard.missed, reopened)
    }

    #[test]
    fn play_next_and_moves_never_stutter_the_playing_song() {
        assert_eq!(stutter_count(0.), (0, 0, 0, 0));
    }

    #[test]
    fn play_next_and_moves_never_stutter_the_playing_song_with_crossfade() {
        assert_eq!(stutter_count(5.), (0, 0, 0, 0));
    }
}

#[cfg(test)]
mod seek_race_tests {
    use super::tests::{FakeOpener, rig};
    use super::*;

    /// A seek and a setting that rebuilds the playing song, sent together: the song goes on
    /// from the seek, not from where it was before.
    #[test]
    fn a_seek_sent_with_a_rebuild_is_kept() {
        for order in [true, false] {
            let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
            let mut rig = rig(opener, Settings::default());
            let list = rig.items(&["a", "b"]);
            rig.run(Command::PlayAt(list, 0));
            rig.until_active("a");
            rig.until("playing a little", |w| w.position() > 0.5);
            let mut crossfade = rig.worker.settings.clone();
            crossfade.crossfade = 4.;
            let commands = if order {
                vec![Command::Seek(40.), Command::Configure(Box::new(crossfade))]
            } else {
                vec![Command::Configure(Box::new(crossfade)), Command::Seek(40.)]
            };
            for command in commands {
                rig.worker.handle(command).unwrap();
            }
            for _ in 0..20 {
                rig.worker.tick().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            let at = rig.state().position;
            assert!(at >= 39.5, "seek first: {order}; at {at}");
        }
    }
}

#[cfg(test)]
mod length_tests {
    use super::tests::{FakeOpener, ids, rig};
    use super::*;

    /// Songs that come with no length (0): the opened stream's length goes on the song, its
    /// queue copy and an empty library row; the listen counts by it, the scrobble is queued,
    /// and crossfade runs into the next song.
    #[test]
    fn a_song_with_no_length_gets_its_real_one() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let settings = Settings {
            crossfade: 3.,
            lastfm_enabled: true,
            ..Default::default()
        };
        let mut rig = rig(opener, settings);
        let library = rig.worker.library.clone();
        let mut settings = library.settings().unwrap();
        settings.lastfm_enabled = true;
        library.save_settings(&settings).unwrap();
        let mut list = rig.items(&["a", "b"]);
        for item in &mut list {
            item.track.duration = 0.;
        }
        library.upsert(&list[0].track).unwrap();
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        rig.worker.tick().unwrap();
        let length = rig.state().current.unwrap().track.duration;
        assert!((length - 60.).abs() < 0.1, "{length}");
        let row = library.track("a").unwrap().unwrap();
        assert!((row.duration - 60.).abs() < 0.1, "an empty row gets it");
        let listen = rig.worker.listen.as_mut().unwrap();
        assert!(
            (listen.duration - 60.).abs() < 0.1,
            "the listen has the length"
        );
        // The fake device plays 20 times faster than real time: count 40 s as heard.
        listen.listened_seconds = 40.;
        // The song plays to its end (60 s at the fake device's 20 times speed) into the next.
        rig.until_active("b");
        rig.worker.tick().unwrap();
        assert!(ids(&rig.worker.queue.previous).contains(&"a".to_string()));
        let (qualified, duration): (bool, f64) = library
            .connection()
            .unwrap()
            .query_row(
                "SELECT qualified, json_extract(data, '$.duration') FROM listens WHERE track_id='a'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(qualified, "counted as played");
        assert!((duration - 60.).abs() < 0.1);
        let scrobbles: i64 = library
            .connection()
            .unwrap()
            .query_row("SELECT count(*) FROM scrobbles", [], |r| r.get(0))
            .unwrap();
        assert!(scrobbles >= 1, "the scrobble is queued");
    }

    /// When even the stream does not know the length: the listen counts after four minutes
    /// only, and the sleep timer "at the end of the song" does not fade the music to nothing.
    #[test]
    fn an_unknown_length_upsets_nothing() {
        assert!(!qualifies(100., 0.));
        assert!(qualifies(240., 0.));
        assert!(qualifies(30., 60.));
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        let list = rig.items(&["a", "b"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        if let Some(active) = &mut rig.worker.queue.active {
            active.track.duration = 0.;
        }
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::EndOfSong,
            fade: true,
        })));
        for _ in 0..10 {
            rig.worker.tick().unwrap();
        }
        assert_eq!(rig.worker.fade, 1., "no fade without a time left");
        // A seek is not held at 0 by the unknown length.
        rig.run(Command::Seek(20.));
        rig.until("the seek", |w| w.position() > 19.);
    }
}
