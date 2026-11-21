//! The playback worker's part for music videos: the switch between a song and its video, and
//! the clock a video's picture follows (see `crate::video`).
//!
//! **The switch** keeps the place in the queue: the other version takes the playing item's
//! place; it starts at the same position when the two lengths are within 2 seconds of each
//! other, else at its start; playing or paused as before. A song in the library plays as its
//! own row. The switch is not kept as a setting: a song starts as a song.
//!
//! **History and plays:** the song and its video are two recordings. What was heard of the one
//! that played counts for that one, by the usual rule (half of it or 4 minutes); at a switch the
//! version left behind ends its listen there. So a video's play counts for the video, and the
//! song gets a play only when the listener heard enough of the song itself.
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
}

/// How far the time may wander from the last clock told before the app is told again.
const DRIFT: f64 = 0.25;

impl Worker {
    /// The speed the sound plays at now.
    fn clock_rate(&self) -> f64 {
        if self.outside.run.is_some() {
            return 1.;
        }
        if self.exclusive() {
            1.
        } else {
            self.tempo.get().speed as f64
        }
    }

    /// Make the clock at `position`, keep it for the plain read, and tell the app when it
    /// changed.
    pub(super) fn publish_clock(&mut self, position: f64) {
        let item = self
            .loading
            .as_ref()
            .or(self.queue.active.as_ref())
            .map(|i| i.track.id.clone());
        let waiting = self.loading.is_some()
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
            output_latency: video::output_latency(),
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
        let Some(active) = self.queue.active.clone().or_else(|| self.loading.clone()) else {
            return Ok(());
        };
        let Some(mut other) = video::other_version(&active.track) else {
            return Ok(());
        };
        // A song that is in the library plays as its own row (its ratings, its plays).
        if !video::is_video(&other)
            && let Ok(Some(row)) = self.library.track(&other.id)
            && !row.missing
        {
            let ids = other.catalogue.take();
            other = Track {
                catalogue: row.catalogue.clone().or(ids),
                ..row
            };
        }
        let start = if video::same_length(active.track.duration, other.duration) {
            self.position()
        } else {
            0.
        };
        let playing = self.playing || self.loading.is_some();
        // The version left behind ends its listen here; the other starts its own.
        self.finish_listen();
        let mut items = vec![QueueItem {
            track: other,
            reason: active.reason.clone(),
        }];
        items.extend(self.queue.tail());
        let cycle = self.queue.cycle.clone();
        self.restart(items, start, playing)?;
        // Repeat All plays the list as it was chosen (a song as a song).
        self.queue.cycle = cycle;
        self.clock.dirty = true;
        Ok(())
    }
}
