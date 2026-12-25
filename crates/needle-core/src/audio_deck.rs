//! The Record look's record under the hand, and its arm (DJ mode; the sound is `crate::deck`'s).
//!
//! Only a song Needle's own engine plays on the shared output can be scratched. Exclusive and
//! bit-perfect output, and the app's own output (the USB driver), stay untouched: the deck is not
//! on their way at all, so there the record only turns, and the arm is plain play and pause. The
//! same for a video (its picture would leave its sound) and an outside player's song.
use super::*;
use crate::deck::{DeckControl, RELEASE_SECONDS, START_SECONDS, STOP_SECONDS};

pub(super) struct DeckRun {
    pub(super) control: Arc<DeckControl>,
    /// The output pauses then: the record has come to rest (the arm lifted, or let go while
    /// paused).
    pub(super) pause_at: Option<Instant>,
}

impl Default for DeckRun {
    fn default() -> Self {
        Self {
            control: DeckControl::new(),
            pause_at: None,
        }
    }
}

/// A little past a ramp's end, so the output pauses on silence.
const SETTLE: f64 = 0.05;

impl Worker {
    /// The record can be scratched now (see the module).
    pub(super) fn can_scratch(&self) -> bool {
        self.sink.is_some()
            && !self.exclusive()
            && self.outside.run.is_none()
            && self.loading.is_none()
            && self
                .queue
                .active
                .as_ref()
                .is_some_and(|item| !crate::video::is_video(&item.track))
    }

    /// The hand takes the record (`true`) or lets it go.
    pub(super) fn scratch(&mut self, held: bool) {
        let control = self.deck.control.clone();
        if held {
            if !self.can_scratch() {
                return;
            }
            control.begin();
            if !self.playing {
                // At rest, the record still sounds under the hand.
                self.deck.pause_at = None;
                control.motor(0., 0., Some(0.));
                if let Some(sink) = &self.sink {
                    sink.play();
                }
            }
        } else if control.held() {
            control.end(if self.playing { 1. } else { 0. });
            if !self.playing {
                self.deck.pause_at = Some(Instant::now() + secs(RELEASE_SECONDS + SETTLE));
            }
        }
        self.clock.dirty = true;
    }

    /// The arm put on the record (`true`) or lifted.
    pub(super) fn arm(&mut self, down: bool) -> Result<()> {
        if !self.can_scratch() {
            // Plain play and pause where the record cannot be scratched.
            if down != self.playing {
                self.handle(Command::Toggle)?;
            }
            return Ok(());
        }
        if down == self.playing {
            return Ok(());
        }
        let control = self.deck.control.clone();
        if down {
            // Spins up from rest, or from where it was slowing.
            let slowing = self.deck.pause_at.take().is_some();
            control.motor(1., START_SECONDS, (!slowing).then_some(0.));
            self.playing = true;
            if let Some(sink) = &self.sink {
                sink.play();
            }
        } else {
            control.motor(0., STOP_SECONDS, None);
            self.playing = false;
            self.deck.pause_at = Some(Instant::now() + secs(STOP_SECONDS + SETTLE));
        }
        self.clock.dirty = true;
        Ok(())
    }

    /// Play from another control: a record slowed or stopped by the arm turns again.
    pub(super) fn deck_resumed(&mut self) {
        let slowing = self.deck.pause_at.take().is_some();
        let control = &self.deck.control;
        if !control.held() && (slowing || (control.velocity() - 1.).abs() > 1e-9) {
            control.motor(1., START_SECONDS, None);
        }
    }

    /// Each tick: the output pauses once the record has come to rest.
    pub(super) fn deck_tick(&mut self) {
        if self.deck.pause_at.is_some_and(|at| Instant::now() >= at) {
            self.deck.pause_at = None;
            if !self.playing
                && !self.deck.control.held()
                && let Some(sink) = &self.sink
            {
                sink.pause();
            }
        }
    }
}

fn secs(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOpener, rig};
    use super::*;

    fn wait(rig: &mut super::super::tests::Rig, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_arm_stops_the_record_and_starts_it_again() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        assert!(rig.state().scratch, "a song on the shared output");
        rig.run(Command::Arm(false));
        // Paused at once for the player; the sound slows to a stop, then the output pauses.
        assert!(!rig.state().playing);
        assert!(!rig.worker.sink.as_ref().unwrap().is_paused());
        rig.until("at rest", |w| w.sink.as_ref().unwrap().is_paused());
        assert_eq!(rig.worker.deck.control.velocity(), 0.);
        let rested = rig.worker.position();
        wait(&mut rig, 100);
        assert_eq!(rig.worker.position(), rested, "at rest");
        rig.run(Command::Arm(true));
        assert!(rig.state().playing);
        rig.until("spun up", |w| w.deck.control.velocity() == 1.);
        rig.until("plays on", |w| w.position() > rested + 0.5);
        // Lifted and played from the play button: it turns again.
        rig.run(Command::Arm(false));
        rig.until("at rest", |w| w.sink.as_ref().unwrap().is_paused());
        rig.run(Command::Toggle);
        rig.until("turns again", |w| w.deck.control.velocity() == 1.);
    }

    #[test]
    fn the_hand_takes_the_place_back_and_lets_it_go_on() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Seek(20.));
        // Some seconds kept to go back into.
        rig.until("played on", |w| w.position() > 23.);
        rig.run(Command::Scratch(true));
        let taken = rig.worker.position();
        // Most of a turn back.
        rig.worker.deck.control.hand(-1.5);
        // (The fake output runs ahead while the hold is taken: a tenth of a second or so.)
        rig.until("back under the hand", |w| {
            (w.position() - (taken - 1.5)).abs() < 0.15
        });
        let held = rig.worker.position();
        assert_eq!(
            rig.worker.clock_rate(),
            0.,
            "the place stands under the hand"
        );
        rig.run(Command::Scratch(false));
        rig.until("let go", |w| w.deck.control.velocity() == 1.);
        rig.until("plays on from there", |w| w.position() > held + 0.5);
        assert!(rig.state().playing);
    }

    #[test]
    fn paused_the_record_sounds_under_the_hand_and_rests_again() {
        let mut rig = rig(FakeOpener::with(&[], Some("Speakers")), Settings::default());
        let list = rig.items(&["a"]);
        rig.run(Command::Play(list));
        rig.until_active("a");
        rig.run(Command::Toggle);
        assert!(rig.worker.sink.as_ref().unwrap().is_paused());
        rig.run(Command::Scratch(true));
        assert!(
            !rig.worker.sink.as_ref().unwrap().is_paused(),
            "the output plays under the hand"
        );
        let taken = rig.worker.position();
        rig.worker.deck.control.hand(0.9);
        rig.until("on under the hand", |w| {
            (w.position() - (taken + 0.9)).abs() < 0.05
        });
        assert!(!rig.state().playing, "paused all the while");
        rig.run(Command::Scratch(false));
        assert!(!rig.state().playing, "still paused");
        rig.until("at rest", |w| w.sink.as_ref().unwrap().is_paused());
    }
}
