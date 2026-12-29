//! A queued source belongs to the worker until the output first needs its samples.
//! Canceling detaches the entire chain (including the deck and read-ahead channel).
//! Rodio may already have cached the format, so only matching formats reuse a marker.
use super::{Gate, Marked};
use rodio::{Source, source::SeekError};
use std::sync::{Arc, Mutex, Weak, atomic::Ordering};
use std::time::Duration;

type Song = Box<Marked<Box<dyn Source + Send>>>;

enum State {
    Pending(Song),
    Vacant,
    Claimed,
}

pub(super) struct Slot {
    state: Mutex<State>,
    gate: Arc<Gate>,
    rate: u32,
    channels: u16,
}

impl Slot {
    pub(super) fn cancel(&self) -> bool {
        let song = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(*state, State::Pending(_)) {
                return false;
            }
            self.gate.waiting.fetch_add(1, Ordering::Relaxed);
            std::mem::replace(&mut *state, State::Vacant)
        };
        // Never hold the handoff lock during decoder teardown.
        drop(song);
        true
    }

    fn take(&self) -> Option<Song> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match std::mem::replace(&mut *state, State::Claimed) {
            State::Pending(song) => Some(song),
            State::Vacant => {
                self.gate.waiting.fetch_sub(1, Ordering::Relaxed);
                None
            }
            State::Claimed => None,
        }
    }
}

pub(super) struct Marker {
    slot: Arc<Slot>,
    playing: Option<Song>,
}

impl Marker {
    pub(super) fn stage(
        marked: Marked<Box<dyn Source + Send>>,
        vacant: Option<Weak<Slot>>,
    ) -> (Arc<Slot>, Option<Self>) {
        let channels = marked.channels();
        let rate = marked.sample_rate();
        if let Some(slot) = vacant.and_then(|s| s.upgrade())
            && slot.channels == channels
            && slot.rate == rate
        {
            let mut state = slot.state.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(*state, State::Vacant) {
                *state = State::Pending(Box::new(marked));
                slot.gate.waiting.fetch_sub(1, Ordering::Relaxed);
                drop(state);
                return (slot, None);
            }
        }
        let slot = Arc::new(Slot {
            gate: marked.gate.clone(),
            channels,
            rate,
            state: Mutex::new(State::Pending(Box::new(marked))),
        });
        (
            slot.clone(),
            Some(Self {
                slot,
                playing: None,
            }),
        )
    }

    fn claim(&mut self) -> Option<&mut Song> {
        if self.playing.is_none() {
            self.playing = self.slot.take();
        }
        self.playing.as_mut()
    }
}

impl Drop for Marker {
    fn drop(&mut self) {
        // Rodio can skip a source without calling next on it.
        if self.playing.is_none() {
            self.slot.take();
        }
    }
}

impl Iterator for Marker {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.claim()?.next()
    }
}

impl Source for Marker {
    fn current_span_len(&self) -> Option<usize> {
        self.playing.as_ref().and_then(|s| s.current_span_len())
    }
    fn channels(&self) -> u16 {
        self.playing
            .as_ref()
            .map_or(self.slot.channels, |s| s.channels())
    }
    fn sample_rate(&self) -> u32 {
        self.playing
            .as_ref()
            .map_or(self.slot.rate, |s| s.sample_rate())
    }
    fn total_duration(&self) -> Option<Duration> {
        self.playing.as_ref().and_then(|s| s.total_duration())
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.claim()
            .ok_or(SeekError::NotSupported {
                underlying_source: "canceled song",
            })?
            .try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        tests::{FakeOpener, item, rig},
        *,
    };
    use std::sync::atomic::Ordering::SeqCst;

    #[test]
    fn replacements_release_decoders_and_preserve_order() {
        let live = || crate::ahead::DECODERS.with(|n| n.load(SeqCst));
        for paused in [true, false] {
            for crossfade in [0., 1.] {
                let mut r = rig(
                    FakeOpener::with(&["discard"], Some("discard")),
                    Settings {
                        online_media: false,
                        exclusive: false,
                        crossfade,
                        ..Default::default()
                    },
                );
                let tracks = r.items(&["current", "next"]);
                r.run(Command::PlayAt(tracks, 0));
                r.until_active("current");
                r.until("staged", |w| !w.queue.staged.is_empty() && live() == 2);
                if paused {
                    r.run(Command::Toggle);
                }
                for i in 1..=100 {
                    let next = r.items(&[&format!("n-{i}")]);
                    r.worker.handle(Command::PlayNext(next)).unwrap();
                    if i == 50 {
                        r.run(Command::Seek(10.));
                    }
                    assert_eq!(r.active().as_deref(), Some("current"));
                    assert_eq!(r.worker.sink.as_ref().unwrap().is_paused(), paused);
                    if [1, 8, 32, 100].contains(&i) {
                        r.until("replaced decoder released", |_| live() == 2);
                        assert_eq!(r.worker.sink.as_ref().unwrap().len(), 2);
                        assert_eq!(r.worker.gate.waiting.load(SeqCst), 0);
                        println!(
                            "paused={paused} fade={crossfade} edits={i} sink=2 decoders={}",
                            live()
                        );
                    }
                }
                let order: Vec<_> = r
                    .worker
                    .queue
                    .waiting()
                    .map(|q| q.track.id.clone())
                    .collect();
                let expected: Vec<_> = (1..=100)
                    .rev()
                    .map(|i| format!("n-{i}"))
                    .chain(["next".into()])
                    .collect();
                assert_eq!(order, expected);
                if paused {
                    r.run(Command::Toggle);
                }
                r.run(Command::Seek(59.));
                r.until_active("n-100");
                r.run(Command::Stop);
                r.until("decoder shutdown", |_| live() == 0);
            }
        }
    }

    #[test]
    fn unchanged_catalogue_advance_can_reuse_its_session() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let plugin = "session-catalogue";
        crate::catalogue::describe_sources([crate::catalogue::ItemSource {
            kind: crate::catalogue::SourceKind::Catalogue,
            ..crate::catalogue::ItemSource::plain(plugin)
        }]);
        let mut song = item("same");
        song.track.path = crate::sources::path_for(plugin, "same");
        let mut q = Queue {
            pending: vec![song].into(),
            ..Default::default()
        };
        let saved = q.kept("session".into());
        q.active = q.pending.pop_front();
        assert!(!crate::shift_map::fill_shared(
            &db,
            &mut q.active.as_mut().unwrap().track
        ));
        assert_eq!(q.played_on(&saved), Some(1));
        q.active.as_mut().unwrap().track.title = "Changed".into();
        assert_eq!(q.played_on(&saved), None);
    }
    #[test]
    fn restoring_duplicates_preserves_sharing_and_reasons() {
        let dir = tempfile::tempdir().unwrap();
        let db = Library::open(dir.path()).unwrap();
        let mut entry = item("same");
        entry.track.path = "/fixture/song".into();
        db.upsert(&entry.track).unwrap();
        let session = Session {
            queue: vec![identity(&entry), ("same".into(), "second".into())],
            cycle: vec![identity(&entry)],
            ..Default::default()
        };
        let mut restored = session.resolve(&db);
        assert_eq!(restored.items[1].reason, "second");
        let row = &mut restored.items[0].track;
        let copy = &restored.cycle[0].track;
        assert!(std::ptr::eq::<Track>(&**row, &**copy));
        assert!(!crate::shift_map::fill_shared(&db, row));
        assert!(std::ptr::eq::<Track>(&**row, &**copy));
        row.rating = 3;
        assert_ne!(row.rating, copy.rating);
    }
    #[test]
    #[ignore = "compares 200 individual commands with a batch"]
    fn review_queue_ratings() {
        let rows: Vec<QueueItem> = (0..50000u64)
            .map(|i| item(&format!("t-{:016x}", i.wrapping_mul(0x9e3779b97f4a7c15))))
            .collect();
        let ids = rows
            .iter()
            .step_by(250)
            .map(|q| q.track.id.clone())
            .collect::<Vec<_>>();
        let mut singles = Vec::new();
        let mut batch = Vec::new();
        for _ in 0..4 {
            let make = || Queue {
                pending: rows.clone().into(),
                cycle: rows.clone(),
                ..Default::default()
            };
            let mut one = make();
            let mut many = make();
            let start = Instant::now();
            for id in &ids {
                one.rate(std::slice::from_ref(id), 5);
            }
            singles.push(start.elapsed());
            let start = Instant::now();
            many.rate(&ids, 5);
            batch.push(start.elapsed());
            assert!(
                one.waiting()
                    .chain(&one.cycle)
                    .zip(many.waiting().chain(&many.cycle))
                    .all(|(a, b)| a.track == b.track)
            );
        }
        println!("200 Queue::rate calls, pending 50k + cycle 50k: {singles:?}");
        println!("1 Queue::rate batch, same rows: {batch:?}");
    }
}
