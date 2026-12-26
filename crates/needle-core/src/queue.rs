//! Time left in a single pass through the visible queue. The first item is kept
//! separate because a connecting or staged song can also be the current song.

use super::{Player, QueueItem, Worker};
use crate::outside::{self, StreamKind};
use std::collections::HashMap;

impl Player {
    /// Seconds of known music left, including the rest of the current song. Counts
    /// each queued occurrence once, without future repeats, autoplay or overlaps.
    pub fn queue_remaining_seconds(&self) -> f64 {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .queue_remaining_seconds
    }
}

fn duration(item: &QueueItem) -> f64 {
    let seconds = item.track.duration;
    if seconds.is_finite() && seconds > 0. {
        seconds
    } else {
        0.
    }
}

#[derive(Default)]
pub(super) struct QueueTime {
    first: Rate,
    needle: f64,
    outside: f64,
    fixed: f64,
}

#[derive(Default)]
enum Rate {
    #[default]
    Needle,
    Outside,
    Fixed,
}

impl QueueTime {
    // Only called when a new queue is published. Read the head live below, as
    // decoding can also give it a previously unknown length.
    pub(super) fn from_upcoming(items: &[QueueItem]) -> Self {
        let mut time = Self::default();
        // Asking an outside player can cross the mobile bridge. Ask at most
        // once per player per publication, never on a position update.
        let mut rates = HashMap::new();
        for (index, item) in items.iter().enumerate() {
            let rate = match outside::kind_of(&item.track) {
                StreamKind::Outside(player) => {
                    let adjustable = rates.entry(player).or_insert_with_key(|name| {
                        outside::slot(name).is_some_and(|slot| slot.player.can().rate)
                    });
                    if *adjustable {
                        Rate::Outside
                    } else {
                        Rate::Fixed
                    }
                }
                _ => Rate::Needle,
            };
            if index == 0 {
                time.first = rate;
            } else {
                match rate {
                    Rate::Needle => time.needle += duration(item),
                    Rate::Outside => time.outside += duration(item),
                    Rate::Fixed => time.fixed += duration(item),
                }
            }
        }
        time
    }

    fn seconds(&self, first: Option<&QueueItem>, speed: f64, exclusive: bool) -> f64 {
        let needle_speed = if exclusive { 1. } else { speed };
        let first_speed = match self.first {
            Rate::Needle => needle_speed,
            Rate::Outside => speed,
            Rate::Fixed => 1.,
        };
        first.map_or(0., duration) / first_speed
            + self.fixed
            + self.outside / speed
            + self.needle / needle_speed
    }
}

impl Worker {
    pub(super) fn remaining_seconds(&self, position: f64) -> f64 {
        let exclusive = self.exclusive();
        let tempo = self.tempo.get().speed as f64;
        let later = if self.tempo_song.is_some() {
            self.settings.tempo().speed as f64
        } else {
            tempo
        };
        let q = &self.queue;
        let first = q
            .staged
            .front()
            .or(q.pending.front())
            .or(q.repeat_tail.first());
        let head_is_current =
            self.loading.is_some() || (q.active.is_none() && !q.staged.is_empty());
        let mut left =
            self.queue_time
                .seconds(first.filter(|_| !head_is_current), later, exclusive);
        let current = self
            .loading
            .as_ref()
            .or(q.active.as_ref())
            .or(q.staged.front());
        if let Some(item) = current {
            // A drained output keeps the last song selected for Play.
            let finished = first.is_none() && self.sink.as_ref().is_some_and(|s| s.empty());
            if !finished {
                let speed = self
                    .outside
                    .run
                    .as_ref()
                    .map_or(if exclusive { 1. } else { tempo }, |run| run.rate());
                left += (duration(item) - position.max(0.)).max(0.) / speed;
            }
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio::{
            Command, Repeat,
            tests::{FakeOpener, item, rig},
        },
        tempo::Tempo,
    };
    use std::sync::Arc;

    #[test]
    fn remaining_uses_the_live_position_and_both_speeds_without_republishing() {
        let mut rig = rig(FakeOpener::default(), Default::default());
        let items = rig.items(&["a", "a", "b"]);
        rig.worker.queue.hold(items);
        rig.run(Command::Seek(10.));
        let state = rig.state();
        assert_eq!(state.queue_remaining_seconds, 170.);
        let tempo = |speed| Tempo {
            speed,
            ..Default::default()
        };
        rig.run(Command::Tempo(tempo(1.25), false));
        assert_eq!(rig.state().queue_remaining_seconds, 136.);
        rig.run(Command::Tempo(tempo(2.), true));
        assert_eq!(rig.state().queue_remaining_seconds, 25. + 96.);
        rig.run(Command::Seek(30.));
        assert_eq!(rig.state().queue_remaining_seconds, 15. + 96.);
        assert!(Arc::ptr_eq(&state.queue, &rig.state().queue));
        rig.run(Command::Remove(1));
        assert_eq!(rig.state().queue_remaining_seconds, 15. + 48.);
        rig.run(Command::Stop);
        assert_eq!(rig.state().queue_remaining_seconds, 0.);
    }

    #[test]
    fn starting_or_connecting_head_is_counted_once_but_its_duplicate_stays() {
        let mut rig = rig(FakeOpener::default(), Default::default());
        let items = rig.items(&["a", "a", "b"]);
        let worker = &mut rig.worker;
        worker.queue.load(items);
        worker.loading = worker.queue.pending.front().cloned();
        worker.queue_time = QueueTime::from_upcoming(&worker.queue.upcoming());
        assert_eq!(worker.remaining_seconds(15.), 165.);
        worker.loading = None;
        let current = worker.queue.pending.pop_front().unwrap();
        worker.queue.staged.push_back(current);
        assert_eq!(worker.remaining_seconds(15.), 165.);
        worker.queue.started(item("a"));
        worker.queue_time = QueueTime::from_upcoming(&worker.queue.upcoming());
        assert_eq!(worker.remaining_seconds(15.), 165.);
    }

    #[test]
    fn repeat_one_counts_held_songs_once_and_skips_unknown_or_bad_lengths() {
        let mut rig = rig(FakeOpener::default(), Default::default());
        let q = &mut rig.worker.queue;
        q.active = Some(item("current"));
        q.repeat = Repeat::One;
        for seconds in [0., -1., f64::NAN, 20., f64::INFINITY, 25.] {
            let mut held = item("held");
            held.track.duration = seconds;
            q.repeat_tail.push(held);
        }
        q.touch();
        rig.worker.tick().unwrap();
        assert_eq!(rig.state().queue_remaining_seconds, 105.);
        assert_eq!(rig.worker.remaining_seconds(90.), 45.);
        let time = QueueTime {
            needle: 20.,
            outside: 10.,
            fixed: 5.,
            ..Default::default()
        };
        assert_eq!(time.seconds(None, 2., false), 20.);
        assert_eq!(time.seconds(None, 2., true), 30.);
    }
}
