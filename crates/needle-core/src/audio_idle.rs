//! Idle audio devices. Stopping Rodio's sink alone still sends silence to the
//! platform mixer. Lend the decoder queue to the device only while it is needed.
use super::*;
use rodio::queue::SourcesQueueOutput;

pub(super) trait OutputGuard {
    // Cast destinations have their own remote pause and resume protocol.
    fn running(&mut self, _wanted: bool) -> Result<()> {
        Ok(())
    }
}
impl OutputGuard for crate::cast::output::Guard {}

/// Return the original queue when the device drops its mixer. No extra locking,
/// copying or allocation in the per-sample path. Even non-seekable decoders
/// and the next track of a gapless pair stay exactly where they were.
struct Loan {
    queue: Option<SourcesQueueOutput>,
    returned: Sender<SourcesQueueOutput>,
}
impl Drop for Loan {
    fn drop(&mut self) {
        if let Some(queue) = self.queue.take() {
            let _ = self.returned.try_send(queue);
        }
    }
}
impl Iterator for Loan {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        self.queue.as_mut()?.next()
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.queue.as_ref().unwrap().size_hint()
    }
}
impl Source for Loan {
    fn current_span_len(&self) -> Option<usize> {
        self.queue.as_ref()?.current_span_len()
    }
    fn channels(&self) -> u16 {
        self.queue.as_ref().unwrap().channels()
    }
    fn sample_rate(&self) -> u32 {
        self.queue.as_ref().unwrap().sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.queue.as_ref()?.total_duration()
    }
}

pub(super) struct LocalStream {
    device: Option<rodio::OutputStream>,
    open: Box<dyn Fn() -> Result<rodio::OutputStream>>,
    send: Sender<SourcesQueueOutput>,
    receive: Receiver<SourcesQueueOutput>,
}
impl LocalStream {
    pub(super) fn new(
        device: rodio::OutputStream,
        queue: SourcesQueueOutput,
        open: impl Fn() -> Result<rodio::OutputStream> + 'static,
    ) -> Self {
        let (send, receive) = crossbeam_channel::bounded(1);
        device.mixer().add(Loan {
            queue: Some(queue),
            returned: send.clone(),
        });
        Self {
            device: Some(device),
            open: Box::new(open),
            send,
            receive,
        }
    }
}
impl OutputGuard for LocalStream {
    fn running(&mut self, wanted: bool) -> Result<()> {
        if !wanted {
            self.device = None;
        } else if self.device.is_none() {
            // Some backends finish destroying their callback asynchronously.
            let device = (self.open)()?;
            let queue = self
                .receive
                .recv_timeout(Duration::from_millis(250))
                .context("The old audio output did not finish closing")?;
            device.mixer().add(Loan {
                queue: Some(queue),
                returned: self.send.clone(),
            });
            self.device = Some(device);
        }
        Ok(())
    }
}

const QUIET: Duration = Duration::from_millis(400);
const ACTIVE: Duration = Duration::from_millis(25);
const IDLE: Duration = Duration::from_millis(500);

impl Worker {
    fn needs_clock(&self) -> bool {
        self.playing
            || self.scrub_resume
            || self.deck.control.held()
            || self.deck.pause_at.is_some()
            || self.clock.hold.is_some()
            || self.switch.switching.is_some()
            || self.pending_seek.is_some()
            || self.opening.is_some()
            || self.sleep.is_some()
            || self.links.network_wait.is_some()
    }

    pub(super) fn tick_delay(&self) -> Duration {
        if self.needs_clock() || self.last_audible.elapsed() < QUIET {
            ACTIVE
        } else {
            IDLE
        }
    }

    pub(super) fn wake_renderer(&self) {
        if let Some(platform) = &self.platform {
            platform.wake();
        }
        #[cfg(windows)]
        if let Some(exclusive) = &self.exclusive {
            exclusive.wake();
        }
    }

    pub(super) fn wake_output(&mut self) -> Result<()> {
        self.last_audible = Instant::now();
        if let Some(out) = &mut self.output {
            out.stream.running(true)?;
        }
        Ok(())
    }

    pub(super) fn idle_output(&mut self) {
        let Some(sink) = &self.sink else { return };
        // Scratch and the platter's slow stop can sound while the UI says paused.
        // A held seek, queued video start and pending device seek need callbacks.
        if self.playing || self.scrub_resume || !sink.is_paused() || self.pending_seek.is_some() {
            if let Err(e) = self.wake_output() {
                self.recover(format!("Could not resume audio output: {e}"));
            }
        } else if self.last_audible.elapsed() >= QUIET
            && let Some(out) = &mut self.output
        {
            let _ = out.stream.running(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOpener, rig};
    use super::*;

    #[test]
    fn idle_wait_keeps_control_responsive_and_closes_the_last_output() {
        let mut r = rig(
            FakeOpener::with(&["Speakers"], Some("Speakers")),
            Settings::default(),
        );
        r.worker.last_audible -= Duration::from_secs(2);
        assert_eq!(r.worker.tick_delay(), IDLE);
        r.run(Command::Play(r.items(&["one"])));
        r.until_active("one");
        assert_eq!(r.worker.tick_delay(), ACTIVE);
        r.run(Command::Scrub(true));
        r.worker.last_audible -= Duration::from_secs(2);
        assert_eq!(r.worker.tick_delay(), ACTIVE);
        r.run(Command::Scrub(false));
        r.run(Command::Toggle);
        r.worker.last_audible -= Duration::from_secs(2);
        r.worker.tick().unwrap();
        assert_eq!(r.worker.tick_delay(), IDLE);
        r.run(Command::Seek(59.5));
        r.run(Command::Toggle);
        r.until("end of song", |w| !w.playing);
        assert!(r.worker.output.is_none() && r.worker.sink.is_none());
        assert_eq!(r.state().current.unwrap().track.id, "one");
        r.worker.draining.as_mut().unwrap().0 = Instant::now();
        r.worker.tick().unwrap();
        assert!(r.worker.draining.is_none());
        r.run(Command::Toggle);
        r.until_active("one");
        assert!(r.worker.playing && r.worker.position() < 5.);
        r.run(Command::Stop);
        assert!(r.worker.ended_at.is_none());
    }

    #[test]
    fn dropping_a_mixer_returns_the_same_source_and_the_gapless_tail() {
        use rodio::buffer::SamplesBuffer;
        let (sink, source) = Sink::new();
        let (send, recv) = crossbeam_channel::bounded(1);
        sink.append(SamplesBuffer::new(1, 48000, vec![0.25; 48000]));
        sink.append(SamplesBuffer::new(1, 48000, vec![0.75; 48000]));
        let mut source = source;
        for _ in 0..3 {
            let (mixer, mut out) = rodio::mixer::mixer(1, 48000);
            mixer.add(Loan {
                queue: Some(source),
                returned: send.clone(),
            });
            sink.play();
            assert!(out.by_ref().take(2048).any(|s| s == 0.25));
            sink.pause();
            out.by_ref().take(2048).for_each(drop);
            drop(out);
            drop(mixer);
            source = recv.try_recv().unwrap();
            assert_eq!(sink.len(), 2);
        }
        sink.play();
        assert!(source.take(60000).any(|s| s == 0.75));
    }

    #[test]
    #[ignore = "requires a real output, plays only digital silence"]
    fn device_suspends_and_wakes_without_restarting_the_decoder() {
        let mut out = SystemOutput.open(None).unwrap().unwrap();
        out.sink.append(rodio::buffer::SamplesBuffer::new(
            1,
            48000,
            vec![0.; 48000 * 15],
        ));
        for _ in 0..3 {
            let at = out.sink.get_pos();
            out.sink.play();
            out.stream.running(true).unwrap();
            let since = Instant::now();
            while out.sink.get_pos() <= at + Duration::from_millis(80) {
                assert!(since.elapsed() < Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(10));
            }
            out.sink.pause();
            std::thread::sleep(Duration::from_millis(100));
            out.stream.running(false).unwrap();
            let parked = out.sink.get_pos();
            std::thread::sleep(Duration::from_millis(150));
            assert_eq!(parked, out.sink.get_pos());
        }
        assert!(out.failure.lock().unwrap().is_none());
    }
}
