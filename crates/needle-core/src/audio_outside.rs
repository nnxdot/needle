//! The playback worker's part for songs an outside player plays (see `crate::outside`).
//!
//! For such a song the worker's own output is closed and nothing is decoded: the worker tells
//! the app's player what to do and keeps the rest its own (the queue, next and previous, repeat
//! and shuffle, the position, pause, seek, the volume, the sleep timer, the listen). It moves
//! from a song of its own engine to an outside song and back by itself:
//!
//! - A file or link song followed by an outside song: the outside song waits until the song
//!   before it has ended (nothing is queued after it). With crossfade on, the song before it
//!   goes down softly over its last seconds (the crossfade time, at most two seconds) in place
//!   of a crossfade.
//! - An outside song followed by a file or link song: the same soft change on the outside
//!   player's volume, then the next song opens Needle's own output again, with every sound tool
//!   on from its first sample.
//! - Two outside songs in a row are left to the outside player.
//!
//! A song that fails says why in plain words, and the next one plays after a short wait; after
//! [`MAX_FAILURES`] in a row the playback stops, so a queue of songs that cannot play is never
//! skipped through without end.
use super::*;
use crate::outside::{self, Event, LoadRequest, PlayerState, Reason, Slot};
use crate::sources::OutsideStream;
use std::cell::Cell;

/// How long a failed outside song's reason shows before the next song plays.
pub(super) const FAILED_WAIT: Duration = Duration::from_secs(2);
/// Outside songs that fail in a row before the playback stops.
pub(super) const MAX_FAILURES: u32 = 3;
/// Reported time that moves on by more than this at once was a jump, not listening.
const MOST_HEARD_AT_ONCE: f64 = 3.0;

pub(super) struct Outside {
    /// The outside song playing.
    pub(super) run: Option<Run>,
    /// An outside song first in line, waiting for the song playing to end.
    pub(super) waiting: Option<Waiting>,
    /// Outside songs that failed in a row.
    pub(super) failures: u32,
    /// How long a failure shows before the next song (shorter in tests).
    pub(super) wait: Duration,
    /// Set by `restart`: where (and whether playing) an outside song that starts at once
    /// starts.
    pub(super) resume: Option<(f64, bool)>,
}

impl Default for Outside {
    fn default() -> Self {
        Self {
            run: None,
            waiting: None,
            failures: 0,
            wait: FAILED_WAIT,
            resume: None,
        }
    }
}

pub(super) struct Waiting {
    /// The song's library id.
    id: String,
    stream: OutsideStream,
    start: Option<f64>,
}

pub(super) struct Run {
    item: QueueItem,
    player: String,
    slot: Option<Arc<Slot>>,
    load: LoadRequest,
    state: PlayerState,
    /// The last place the player reported, and when.
    position: f64,
    at: Instant,
    /// What the player says (0 while unknown).
    duration: f64,
    /// The place the listen was counted to.
    counted: f64,
    failed_at: Option<Instant>,
    /// The volume and speed last sent.
    volume: Cell<Option<f32>>,
    rate: Option<f32>,
    capabilities: Cell<Option<outside::PlayerCan>>,
}

impl Run {
    /// The speed last sent to the player (1 when none was).
    pub(super) fn rate(&self) -> f64 {
        self.rate.unwrap_or(1.) as f64
    }
    fn duration(&self) -> f64 {
        if self.duration > 0. {
            self.duration
        } else {
            self.item.track.duration
        }
    }
    fn can(&self) -> outside::PlayerCan {
        if let Some(can) = self.capabilities.get() {
            return can;
        }
        let can = self
            .slot
            .as_ref()
            .map(|s| s.player.can())
            .unwrap_or_default();
        self.capabilities.set(Some(can));
        can
    }
}

impl Worker {
    /// A player can gain or lose controls without being reloaded.
    pub(super) fn refresh_capabilities(&self) {
        if let Some(run) = &self.outside.run {
            run.capabilities.set(None);
        }
    }

    pub(super) fn current_abilities(&self, track: &crate::model::Track) -> outside::Abilities {
        let kind = outside::kind_of(track);
        if let outside::StreamKind::Outside(player) = &kind
            && let Some(run) = &self.outside.run
            && player == &run.player
        {
            return outside::player_abilities(run.can());
        }
        outside::abilities_for(track, &kind)
    }

    /// The outside song's place now: what the player reported, moved on by the time since.
    pub(super) fn outside_position(&self) -> Option<f64> {
        let run = self.outside.run.as_ref()?;
        let mut position = run.position;
        if run.state == PlayerState::Playing && self.playing {
            let rate = run.rate.unwrap_or(1.) as f64;
            position += run.at.elapsed().as_secs_f64().min(1.) * rate;
        }
        let duration = run.duration();
        Some(if duration > 0. {
            position.min(duration)
        } else {
            position
        })
    }

    pub(super) fn outside_loading(&self) -> bool {
        self.outside
            .run
            .as_ref()
            .is_some_and(|r| r.state == PlayerState::Loading)
    }

    pub(super) fn outside_now(&self) -> Option<OutsideNow> {
        let run = self.outside.run.as_ref()?;
        Some(OutsideNow {
            player: run.player.clone(),
            name: outside::player_name(&run.player),
            state: run.state.clone(),
        })
    }

    /// The soft change's length: the crossfade time, at most [`outside::SOFT_CHANGE_MAX`]; 0
    /// with crossfade off.
    fn soft_seconds(&self) -> f64 {
        let crossfade = self.settings.crossfade as f64;
        if crossfade <= 0. {
            0.
        } else {
            crossfade.min(outside::SOFT_CHANGE_MAX)
        }
    }

    /// The soft change at the end of an outside song before one of Needle's own engine.
    fn outside_ramp(&self, run: &Run) -> f64 {
        let soft = self.soft_seconds();
        let Some(next) = self.queue.pending.front() else {
            return 1.;
        };
        if soft <= 0.
            || matches!(
                outside::kind_of(&next.track),
                outside::StreamKind::Outside(_)
            )
        {
            return 1.;
        }
        let left = run.duration() - self.outside_position().unwrap_or(0.);
        (left / soft).clamp(0., 1.)
    }

    /// The outside player's volume: the listener's, the sleep timer's fade, even loudness, and
    /// the soft change.
    fn outside_volume(&self, run: &Run) -> f32 {
        let gain = outside::loudness_gain(&run.item.track, &self.settings);
        let volume = self.settings.volume as f64 * self.fade as f64 * gain * self.outside_ramp(run);
        volume.clamp(0., 1.) as f32
    }

    /// Send the outside player its volume, when it changed (never to one that cannot set it).
    pub(super) fn outside_apply_volume(&self) {
        let Some(run) = &self.outside.run else {
            return;
        };
        let Some(slot) = run.slot.as_ref().filter(|_| run.can().volume) else {
            return;
        };
        let volume = self.outside_volume(run);
        if run.volume.get().is_none_or(|v| (v - volume).abs() > 0.001) {
            run.volume.set(Some(volume));
            slot.player.set_volume(volume);
        }
    }

    pub(super) fn pause_outside(&self) {
        if let Some(slot) = self.outside.run.as_ref().and_then(|r| r.slot.as_ref()) {
            slot.player.pause();
        }
    }

    /// The outside player stops and forgets its song; a song waiting for one is let go.
    pub(super) fn stop_outside(&mut self) {
        self.outside.waiting = None;
        if let Some(run) = self.outside.run.take()
            && let Some(slot) = run.slot
        {
            slot.player.stop();
        }
    }

    /// The outside song is over (it ended, was skipped, or failed): its listen counts, and the
    /// player stops.
    fn leave_outside(&mut self) {
        self.finish_listen();
        self.stop_outside();
        self.resume_position = 0.;
    }

    /// An outside song is first in line: it starts now when nothing of Needle's own plays,
    /// else it waits for that song to end.
    pub(super) fn outside_ready(
        &mut self,
        item: QueueItem,
        stream: OutsideStream,
        start: Option<f64>,
    ) {
        outside::remember(&item.track.id, &stream.player);
        if self.sink.as_ref().is_none_or(|s| s.empty()) {
            self.start_outside(item, stream, start);
        } else {
            self.outside.waiting = Some(Waiting {
                id: item.track.id.clone(),
                stream,
                start,
            });
        }
    }

    /// Start `item` in its outside player: Needle's own output closes; the player loads the
    /// song and plays it (or keeps it paused).
    pub(super) fn start_outside(
        &mut self,
        item: QueueItem,
        stream: OutsideStream,
        start: Option<f64>,
    ) {
        let (start, play) = match self.outside.resume.take() {
            Some((position, playing)) => (position, playing),
            None => (start.unwrap_or(0.), self.playing),
        };
        self.outside.waiting = None;
        self.release();
        if self
            .queue
            .pending
            .front()
            .is_some_and(|f| f.track.id == item.track.id)
        {
            self.queue.pending.pop_front();
        }
        self.loading = None;
        self.song_started(item.clone());
        self.playing = play;
        let slot = outside::slot(&stream.player);
        let load = LoadRequest::new(&stream.id, start);
        let mut run = Run {
            item,
            player: stream.player,
            slot: slot.clone(),
            load: load.clone(),
            state: PlayerState::Loading,
            position: load.start_at,
            at: Instant::now(),
            duration: 0.,
            counted: load.start_at,
            failed_at: None,
            volume: Cell::new(None),
            rate: None,
            capabilities: Cell::new(None),
        };
        match &slot {
            Some(slot) => {
                // Events of an earlier song are not this one's.
                slot.take_events();
                slot.player.load(load);
                if run.can().rate {
                    let rate = self.tempo.get().speed;
                    slot.player.set_rate(rate);
                    run.rate = Some(rate);
                }
                if run.can().volume {
                    let volume = self.outside_volume(&run);
                    run.volume.set(Some(volume));
                    slot.player.set_volume(volume);
                }
                if play {
                    slot.player.play();
                }
            }
            None => run.state = PlayerState::Failed(Reason::NoPlayer),
        }
        self.outside.run = Some(run);
    }

    /// The commands an outside song answers itself; the others come back.
    pub(super) fn outside_command(&mut self, command: Command) -> Result<Option<Command>> {
        match command {
            // Paused while the seek bar is held: it stays paused when the bar is let go.
            Command::Toggle if std::mem::take(&mut self.scrub_resume) => {}
            Command::Toggle => {
                self.playing = !self.playing;
                if let Some(run) = &mut self.outside.run {
                    run.at = Instant::now();
                    if let Some(slot) = &run.slot {
                        if self.playing {
                            slot.player.play()
                        } else {
                            slot.player.pause()
                        }
                    }
                }
            }
            Command::Next => {
                self.loop_range = None;
                self.outside_next()?;
            }
            Command::Previous => self.outside_previous()?,
            Command::Seek(seconds) => self.outside_seek(seconds),
            Command::Scrub(held) => {
                if held && self.playing {
                    self.pause_outside();
                    self.playing = false;
                    self.scrub_resume = true;
                } else if !held && std::mem::take(&mut self.scrub_resume) {
                    self.playing = true;
                    if let Some(slot) = self.outside.run.as_ref().and_then(|r| r.slot.as_ref()) {
                        slot.player.play();
                    }
                }
            }
            Command::Loop(Some(_))
                if !self
                    .outside
                    .run
                    .as_ref()
                    .is_some_and(|r| r.can().seek && r.can().exact_time) =>
            {
                bail!("An A-B loop needs a player that jumps exactly; this song's player cannot")
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn outside_seek(&mut self, seconds: f64) {
        let Some(run) = &mut self.outside.run else {
            return;
        };
        let duration = run.duration();
        let seconds = if duration > 0. {
            seconds.clamp(0., duration)
        } else {
            seconds.max(0.)
        };
        if !run.can().seek {
            return;
        }
        if let Some(slot) = &run.slot {
            slot.player.seek(seconds);
        }
        self.clock.dirty = true;
        run.position = seconds;
        run.counted = seconds;
        run.at = Instant::now();
    }

    fn outside_next(&mut self) -> Result<()> {
        if !self.playing {
            // Paused: the next song shows now and waits for Play, as with Needle's own songs.
            let next = match self.queue.next_held() {
                Some(item) => vec![item],
                None if self.queue.tail().is_empty() => self.queue.after_end(),
                None => self.queue.tail(),
            };
            if !next.is_empty() {
                self.leave_outside();
                if let Some(active) = self.queue.active.take() {
                    self.queue.previous.push(active);
                }
                self.suspend(next, 0.);
            }
            return Ok(());
        }
        if let Some(next) = self.queue.next_held() {
            return self.play_keeping_list(vec![next]);
        }
        self.leave_outside();
        self.go_on()
    }

    fn outside_previous(&mut self) -> Result<()> {
        if self.position() > RESTART_AFTER {
            let can_seek = self
                .outside
                .run
                .as_ref()
                .is_some_and(|r| r.can().seek && r.slot.is_some());
            if can_seek {
                self.outside_seek(0.);
            } else {
                // Load it again from its start.
                let mut items: Vec<QueueItem> = self.queue.active.clone().into_iter().collect();
                items.extend(self.queue.tail());
                let cycle = self.queue.cycle.clone();
                let playing = self.playing;
                self.restart(items, 0., playing)?;
                self.queue.cycle = cycle;
            }
        } else if let Some(items) = self.queue.back() {
            if self.playing {
                self.play_keeping_list(items)?;
            } else {
                self.finish_listen();
                self.suspend(items, 0.);
            }
        }
        Ok(())
    }

    /// After an outside song: the next song plays (the sleep timer may hold it), or the queue
    /// has played to its end.
    fn go_on(&mut self) -> Result<()> {
        self.resume_position = 0.;
        let Some(next) = self.queue.pending.front().cloned() else {
            return self.played_to_end();
        };
        if self.sleep.as_ref().is_some_and(|s| s.deadline.is_none())
            && self.sleep_holds(&album_key(&next.track))
        {
            // The sleep timer waited for this end: the next song waits at its start, paused.
            self.finish_listen();
            if let Some(active) = self.queue.active.take() {
                self.queue.previous.push(active);
            }
            let next = self.queue.tail();
            self.suspend(next, 0.);
            self.sleep_done();
            return Ok(());
        }
        if let Some(active) = self.queue.active.take() {
            self.queue.previous.push(active);
        }
        let items = self.queue.tail();
        let cycle = self.queue.cycle.clone();
        self.play(items)?;
        self.queue.cycle = cycle;
        Ok(())
    }

    /// An outside song waiting for the song before it: the soft change, then its start.
    fn outside_wait_tick(&mut self) -> Result<()> {
        let Some(waiting) = &self.outside.waiting else {
            return Ok(());
        };
        if self
            .queue
            .pending
            .front()
            .is_none_or(|f| f.track.id != waiting.id)
        {
            // The queue changed: whatever is first in line now is opened as usual.
            self.outside.waiting = None;
            self.apply_volume();
            return self.fill();
        }
        if let Some(sink) = &self.sink
            && !sink.empty()
        {
            let soft = self.soft_seconds();
            if soft > 0.
                && !self.exclusive()
                && let Some(active) = &self.queue.active
            {
                let left = active.track.duration - self.position();
                let ramp = (left / soft).clamp(0., 1.) as f32;
                sink.set_volume(self.settings.volume * self.fade * ramp);
            }
            return Ok(());
        }
        let waiting = self.outside.waiting.take().unwrap();
        let item = self.queue.pending.front().cloned().unwrap();
        if self.sleep.as_ref().is_some_and(|s| s.deadline.is_none())
            && self.queue.active.is_some()
            && self.sleep_holds(&album_key(&item.track))
        {
            self.finish_listen();
            if let Some(active) = self.queue.active.take() {
                self.queue.previous.push(active);
            }
            let next = self.queue.tail();
            self.suspend(next, 0.);
            self.sleep_done();
            return Ok(());
        }
        self.start_outside(item, waiting.stream, waiting.start);
        Ok(())
    }

    /// Read what the outside player said and act on it: the time, the listen, the end, a
    /// failure, the volume and the speed, the A-B loop.
    pub(super) fn outside_tick(&mut self) -> Result<()> {
        self.outside_wait_tick()?;
        let playing = self.playing;
        let Some(run) = &mut self.outside.run else {
            return Ok(());
        };
        // The app registered its player again (its page loaded again) or took it away.
        let now = outside::slot(&run.player);
        match (&run.slot, &now) {
            (Some(old), Some(new)) if !Arc::ptr_eq(old, new) => {
                let at = run.position;
                run.slot = now.clone();
                run.capabilities.set(None);
                run.rate = None;
                run.load.start_at = at;
                run.state = PlayerState::Loading;
                run.volume.set(None);
                new.player.load(run.load.clone());
                if playing {
                    new.player.play();
                }
            }
            (Some(_), None) => {
                run.slot = None;
                run.capabilities.set(None);
                if !matches!(run.state, PlayerState::Failed(_)) {
                    run.state = PlayerState::Failed(Reason::NoPlayer);
                }
            }
            _ => {}
        }
        let events = run
            .slot
            .as_ref()
            .map(|s| s.take_events())
            .unwrap_or_default();
        let mut heard = 0.;
        let mut played = false;
        for event in events {
            match event {
                Event::State { id, .. } if id.as_ref().is_some_and(|id| *id != run.load.id) => {}
                Event::State { state, .. } => {
                    if matches!(run.state, PlayerState::Ended | PlayerState::Failed(_)) {
                        continue;
                    }
                    played |= state == PlayerState::Playing;
                    run.at = Instant::now();
                    run.state = state;
                }
                Event::Time { position, duration } => {
                    if matches!(run.state, PlayerState::Ended | PlayerState::Failed(_)) {
                        continue;
                    }
                    if duration > 0. {
                        run.duration = duration;
                    }
                    let moved = position - run.counted;
                    if moved > 0. && moved <= MOST_HEARD_AT_ONCE {
                        heard += moved;
                    }
                    run.counted = position;
                    run.position = position;
                    run.at = Instant::now();
                }
            }
        }
        let duration = run.duration();
        if played {
            self.outside.failures = 0;
            self.state.lock().unwrap().error = None;
        }
        if let Some(listen) = &mut self.listen {
            listen.listened_seconds += heard;
            if listen.duration <= 0. {
                listen.duration = duration;
            }
        }
        // A song that came with no length gets the one its player reports (the seek bar, the
        // sleep timer), and so does an empty library row.
        if duration > 0.
            && let Some(active) = self.queue.active.as_mut()
            && active.track.duration <= 0.
        {
            active.track.duration = duration;
            if let Some(run) = self.outside.run.as_mut() {
                run.item.track.duration = duration;
            }
            if let Ok(Some(mut row)) = self.library.track(&active.track.id)
                && row.duration <= 0.
            {
                row.duration = duration;
                let _ = self.library.upsert(&row);
            }
        }
        self.outside_apply_volume();
        // The speed follows Needle's (when the player can change it).
        let speed = self.tempo.get().speed;
        if let Some(run) = &mut self.outside.run
            && run.can().rate
            && run.rate != Some(speed)
            && let Some(slot) = &run.slot
        {
            slot.player.set_rate(speed);
            run.rate = Some(speed);
        }
        if self.playing
            && let Some(position) = self.outside_position()
            && let Some(start) = loop_restart(self.loop_range, position)
        {
            self.outside_seek(start);
        }
        let Some(run) = &mut self.outside.run else {
            return Ok(());
        };
        match run.state.clone() {
            PlayerState::Ended => {
                self.leave_outside();
                self.go_on()?;
            }
            PlayerState::Failed(reason) => match run.failed_at {
                None => {
                    run.failed_at = Some(Instant::now());
                    let name = outside::player_name(&run.player);
                    let plain = reason.plain(&name);
                    crate::logfile::warn(format!(
                        "An outside song did not play ({}): {}",
                        reason.code(),
                        run.item.track.title
                    ));
                    self.outside.failures += 1;
                    if self.outside.failures >= MAX_FAILURES {
                        // Never an endless run of skips: stop here, with the song shown.
                        self.leave_outside();
                        self.playing = false;
                        self.outside.failures = 0;
                        self.state.lock().unwrap().error = Some(format!(
                            "{plain} {MAX_FAILURES} songs in a row could not play, so Needle stopped."
                        ));
                    } else {
                        self.state.lock().unwrap().error = Some(plain);
                    }
                }
                Some(at) if self.playing && at.elapsed() >= self.outside.wait => {
                    self.leave_outside();
                    match self.queue.next_held() {
                        Some(next) => self.play(vec![next])?,
                        None => self.go_on()?,
                    }
                }
                Some(_) => {}
            },
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FakeOpener, Rig, ids, rig};
    use super::*;
    use crate::outside::{Abilities, PlayerCan};

    /// A pretend outside player: it "plays" by a clock the test moves on, and tells the core
    /// what it does as an app's player would.
    struct FakePlayer {
        name: String,
        can: PlayerCan,
        inner: Mutex<FakeInner>,
    }
    #[derive(Default)]
    struct FakeInner {
        calls: Vec<String>,
        loaded: Option<LoadRequest>,
        playing: bool,
        position: f64,
        volumes: Vec<f32>,
        capabilities_read: usize,
        capabilities: Option<PlayerCan>,
        /// Load fails with this code.
        fail: Option<&'static str>,
    }
    impl FakePlayer {
        fn new(name: &str) -> Arc<Self> {
            Arc::new(Self {
                name: name.into(),
                can: PlayerCan {
                    seek: true,
                    exact_time: true,
                    rate: true,
                    pitch: false,
                    volume: true,
                },
                inner: Mutex::default(),
            })
        }
        fn say(&self, event: Event) {
            outside::event(&self.name, event);
        }
        fn state(&self, id: &str, state: PlayerState) {
            self.say(Event::State {
                id: Some(id.into()),
                state,
            });
        }
        fn inner(&self) -> std::sync::MutexGuard<'_, FakeInner> {
            self.inner.lock().unwrap()
        }
        fn calls(&self) -> Vec<String> {
            self.inner().calls.clone()
        }
        fn loaded(&self) -> Option<LoadRequest> {
            self.inner().loaded.clone()
        }
        /// The fake clock: `seconds` pass for a song that plays; past its end it ends.
        fn advance(&self, seconds: f64, duration: f64) {
            let (id, ended, position) = {
                let mut inner = self.inner();
                let Some(load) = inner.loaded.clone() else {
                    return;
                };
                if !inner.playing {
                    return;
                }
                inner.position = (inner.position + seconds).min(duration);
                let ended = inner.position >= duration;
                if ended {
                    inner.playing = false;
                }
                (load.id, ended, inner.position)
            };
            self.say(Event::Time { position, duration });
            if ended {
                self.state(&id, PlayerState::Ended);
            }
        }
    }
    impl outside::OutsidePlayer for FakePlayer {
        fn load(&self, request: LoadRequest) {
            let fail = {
                let mut inner = self.inner();
                inner
                    .calls
                    .push(format!("load {} {}", request.id, request.start_at));
                inner.position = request.start_at;
                inner.playing = false;
                inner.loaded = Some(request.clone());
                inner.fail
            };
            self.state(&request.id, PlayerState::Loading);
            match fail {
                Some(code) => self.state(
                    &request.id,
                    PlayerState::Failed(Reason::from_code(code, None)),
                ),
                None => self.state(&request.id, PlayerState::Paused),
            }
        }
        fn play(&self) {
            let id = {
                let mut inner = self.inner();
                inner.calls.push("play".into());
                if inner.fail.is_some() {
                    return;
                }
                inner.playing = true;
                inner.loaded.as_ref().map(|l| l.id.clone())
            };
            if let Some(id) = id {
                self.state(&id, PlayerState::Playing);
            }
        }
        fn pause(&self) {
            let id = {
                let mut inner = self.inner();
                inner.calls.push("pause".into());
                inner.playing = false;
                inner.loaded.as_ref().map(|l| l.id.clone())
            };
            if let Some(id) = id {
                self.state(&id, PlayerState::Paused);
            }
        }
        fn seek(&self, seconds: f64) {
            let mut inner = self.inner();
            inner.calls.push(format!("seek {seconds}"));
            inner.position = seconds;
        }
        fn set_volume(&self, volume: f32) {
            self.inner().volumes.push(volume);
        }
        fn set_rate(&self, rate: f32) {
            self.inner().calls.push(format!("rate {rate}"));
        }
        fn stop(&self) {
            let mut inner = self.inner();
            inner.calls.push("stop".into());
            inner.loaded = None;
            inner.playing = false;
        }
        fn can(&self) -> PlayerCan {
            let mut inner = self.inner();
            inner.capabilities_read += 1;
            inner.capabilities.unwrap_or(self.can)
        }
    }

    /// A rig whose source `src` plays every song in the fake player `player`.
    fn outside_rig(name: &str, settings: Settings) -> (Rig, Arc<FakePlayer>, String) {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, settings);
        rig.worker.outside.wait = Duration::from_millis(30);
        let source = format!("{name}-source");
        let player = format!("{name}-player");
        outside::set_source_player(&source, &player, |id| Some(format!("song:{id}")));
        outside::set_player_name(&player, "Pretend Music");
        let fake = FakePlayer::new(&player);
        outside::register(&player, fake.clone());
        (rig, fake, source)
    }

    impl Rig {
        /// A song of `source` (duration 60 s).
        fn outside_item(&self, source: &str, id: &str) -> QueueItem {
            let mut item = super::super::tests::item(id);
            item.track.path = crate::sources::path_for(source, id);
            item
        }
        fn mixed(&self, source: &str, list: &[&str]) -> Vec<QueueItem> {
            list.iter()
                .map(|id| match id.strip_prefix("o-") {
                    Some(_) => self.outside_item(source, id),
                    None => self.items(&[id]).remove(0),
                })
                .collect()
        }
        fn current(&self) -> Option<String> {
            self.state().current.map(|c| c.track.id.clone())
        }
        /// Tick until the fake player plays `id`, moving its clock on meanwhile.
        fn until_outside(&mut self, fake: &FakePlayer, id: &str) {
            let want = id.to_string();
            let start = Instant::now();
            while !(self.active().as_deref() == Some(id)
                && fake.loaded().is_some_and(|l| l.id == want))
            {
                assert!(start.elapsed() < Duration::from_secs(10), "timed out: {id}");
                self.worker.tick().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            self.worker.tick().unwrap();
        }
        /// Play the fake song to its end and tick the core through it.
        fn finish_outside(&mut self, fake: &FakePlayer) {
            fake.advance(1000., 60.);
            self.worker.tick().unwrap();
        }
    }

    #[test]
    fn one_capability_callback_per_tick_and_changes_are_visible() {
        let (mut rig, fake, src) = outside_rig(
            "changing-controls",
            Settings {
                online_media: false,
                ..Default::default()
            },
        );
        let list = rig.mixed(&src, &["o-1"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_outside(&fake, "o-1");
        for can in [PlayerCan::default(), fake.can] {
            let before = fake.inner().capabilities_read;
            fake.inner().capabilities = Some(can);
            rig.worker.tick().unwrap();
            assert_eq!(fake.inner().capabilities_read - before, 1);
            assert_eq!(rig.state().abilities.speed, can.rate);
            assert_eq!(rig.state().abilities.needle_volume, can.volume);
        }
    }

    #[test]
    fn a_mixed_queue_plays_through_both_engines() {
        let (mut rig, fake, src) = outside_rig("mixed", Settings::default());
        let list = rig.mixed(&src, &["a", "o-1", "b"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        assert!(rig.worker.sink.is_some());
        assert!(rig.state().abilities.eq_and_effects);
        // The file song ends; the outside one starts in its player with no listener action.
        rig.until_outside(&fake, "o-1");
        assert!(rig.worker.sink.is_none(), "Needle's own output is closed");
        assert_eq!(fake.loaded().unwrap().kind, "song");
        assert!(fake.calls().contains(&"play".to_string()));
        let state = rig.state();
        assert_eq!(state.current.unwrap().track.id, "o-1");
        assert_eq!(state.outside.as_ref().unwrap().name, "Pretend Music");
        assert_eq!(state.outside.unwrap().state, PlayerState::Playing);
        assert!(!state.abilities.eq_and_effects && state.abilities.speed);
        // Position comes from the player.
        fake.advance(10., 60.);
        rig.worker.tick().unwrap();
        assert!((rig.state().position - 10.).abs() < 0.5);
        // Pause and play again go to the player.
        rig.run(Command::Toggle);
        assert!(!rig.state().playing);
        assert_eq!(fake.calls().last().unwrap(), "pause");
        rig.run(Command::Toggle);
        assert!(rig.state().playing);
        assert_eq!(fake.calls().last().unwrap(), "play");
        // Seek.
        rig.run(Command::Seek(30.));
        assert!(fake.calls().contains(&"seek 30".to_string()));
        assert!((rig.state().position - 30.).abs() < 0.5);
        // It ends, and the file song after it plays on Needle's own output again.
        rig.finish_outside(&fake);
        rig.until_active("b");
        assert!(rig.worker.sink.is_some());
        assert!(rig.state().outside.is_none());
        assert!(rig.state().abilities.eq_and_effects);
        assert!(fake.calls().contains(&"stop".to_string()));
        assert_eq!(ids(&rig.worker.queue.previous), ["a", "o-1"]);
    }

    #[test]
    fn next_and_previous_across_engines() {
        let (mut rig, fake, src) = outside_rig("nextprev", Settings::default());
        let list = rig.mixed(&src, &["a", "o-1", "b"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        rig.run(Command::Next);
        rig.until_outside(&fake, "o-1");
        // Next from the outside song: the file song.
        rig.run(Command::Next);
        rig.until_active("b");
        assert!(rig.worker.outside.run.is_none());
        // Previous from the start of a file song: the outside song again.
        rig.run(Command::Previous);
        rig.until_outside(&fake, "o-1");
        // Past 3 s, Previous starts it again with a seek.
        fake.advance(10., 60.);
        rig.worker.tick().unwrap();
        rig.run(Command::Previous);
        assert_eq!(fake.calls().last().unwrap(), "seek 0");
        assert_eq!(rig.active().as_deref(), Some("o-1"));
        // At its start, Previous goes back to the file song before.
        rig.run(Command::Previous);
        rig.until_active("a");
        assert!(rig.worker.sink.is_some());
        // Paused Next onto the outside song shows it and waits for Play.
        rig.run(Command::Toggle);
        rig.run(Command::Next);
        assert_eq!(rig.current().as_deref(), Some("o-1"));
        assert!(!rig.state().playing);
        rig.run(Command::Toggle);
        rig.until_outside(&fake, "o-1");
        assert!(rig.state().playing);
    }

    #[test]
    fn repeat_one_and_shuffle_with_outside_songs() {
        let (mut rig, fake, src) = outside_rig("repeat", Settings::default());
        let list = rig.mixed(&src, &["o-1", "a"]);
        rig.run(Command::Repeat(Repeat::One));
        rig.run(Command::PlayAt(list, 0));
        rig.until_outside(&fake, "o-1");
        // Repeat One: the outside song plays again from its start.
        rig.finish_outside(&fake);
        rig.until_outside(&fake, "o-1");
        assert_eq!(
            fake.calls()
                .iter()
                .filter(|c| c.starts_with("load"))
                .count(),
            2
        );
        assert_eq!(ids(&rig.worker.queue.upcoming()), ["a"]);
        rig.run(Command::Repeat(Repeat::Off));
        assert_eq!(ids(rig.state().queue.iter()), ["a"]);

        // Shuffle: every song plays once, whichever engine.
        let (mut rig, fake, src) = outside_rig("shuffle", Settings::default());
        rig.run(Command::SetShuffle(true));
        let list = rig.mixed(&src, &["a", "o-1", "b", "o-2"]);
        rig.run(Command::PlayAt(list, 0));
        let mut heard = vec![];
        let start = Instant::now();
        while heard.len() < 4 {
            assert!(start.elapsed() < Duration::from_secs(20), "{heard:?}");
            rig.worker.tick().unwrap();
            if let Some(id) = rig.active()
                && heard.last() != Some(&id)
            {
                heard.push(id);
            }
            if rig.worker.outside.run.is_some() {
                fake.advance(1000., 60.);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        heard.sort();
        assert_eq!(heard, ["a", "b", "o-1", "o-2"]);
    }

    /// A player that cannot set its own volume gets none: no volume at the start, none for
    /// a change, none for the soft change or the careful loudness; the song says Needle's
    /// volume does not work for it, and the next song of Needle's own says it does again.
    #[test]
    fn a_player_without_volume_gets_none() {
        let settings = Settings {
            crossfade: 6.,
            replay_gain: true,
            ..Default::default()
        };
        let (mut rig, _, src) = outside_rig("novolume", settings);
        let player = "novolume-player-fixed";
        let fixed = Arc::new(FakePlayer {
            name: player.into(),
            can: PlayerCan {
                seek: true,
                exact_time: true,
                rate: false,
                pitch: false,
                volume: false,
            },
            inner: Mutex::default(),
        });
        outside::register(player, fixed.clone());
        outside::set_source_player(&src, player, |id| Some(id.to_string()));
        let mut list = vec![rig.outside_item(&src, "o-1")];
        list.extend(rig.items(&["a"]));
        rig.run(Command::PlayAt(list, 0));
        rig.until_outside(&fixed, "o-1");
        assert!(!rig.state().abilities.needle_volume);
        rig.run(Command::Volume(0.3));
        fixed.advance(59., 60.);
        rig.worker.tick().unwrap();
        assert!(fixed.inner().volumes.is_empty(), "no volume was sent");
        fixed.advance(5., 60.);
        rig.worker.tick().unwrap();
        rig.until_active("a");
        assert!(rig.state().abilities.needle_volume);
    }

    /// An outside song that came with no length gets the one its player reports.
    #[test]
    fn an_outside_song_with_no_length_gets_the_players() {
        let (mut rig, fake, src) = outside_rig("nolength", Settings::default());
        let mut item = rig.outside_item(&src, "o-1");
        item.track.duration = 0.;
        rig.run(Command::PlayAt(vec![item], 0));
        rig.until_outside(&fake, "o-1");
        fake.advance(1., 200.);
        rig.worker.tick().unwrap();
        assert_eq!(rig.state().current.unwrap().track.duration, 200.);
    }

    /// What the outside player really played counts, not the clock: a pause, a buffer wait,
    /// Apple's 30 s preview of a 4-minute song, a song it refuses, a sign-out in the middle:
    /// no false play that counts.
    /// "Now playing" for an outside player's song (Apple Music), by the one rule: nothing while
    /// its page loads, once when it plays, nothing for a song the player refuses.
    #[test]
    fn an_outside_song_says_now_playing_once() {
        let (mut rig, fake, src) = outside_rig("nowplaying", Settings::default());
        let settings = Settings {
            lastfm_enabled: true,
            ..Default::default()
        };
        let mut turn = crate::integrations::NowPlayingTurn::default();
        let mut told = vec![];
        let mut watch = |rig: &Rig, told: &mut Vec<String>| {
            if let Some(song) = turn.next(&rig.state(), &settings) {
                told.push(song.title);
            }
        };
        let item = rig.outside_item(&src, "o-1");
        rig.run(Command::PlayAt(vec![item], 0));
        rig.until_outside(&fake, "o-1");
        for _ in 0..10 {
            fake.advance(1., 60.);
            rig.worker.tick().unwrap();
            watch(&rig, &mut told);
        }
        assert_eq!(told, ["o-1"], "once when it plays");
        // Its page waits for data, then plays on: the same play, nothing again.
        fake.state("o-1", PlayerState::Loading);
        rig.worker.tick().unwrap();
        assert!(rig.state().loading);
        watch(&rig, &mut told);
        fake.state("o-1", PlayerState::Playing);
        for _ in 0..5 {
            fake.advance(1., 60.);
            rig.worker.tick().unwrap();
            watch(&rig, &mut told);
        }
        assert_eq!(told, ["o-1"], "a wait for data sends nothing again");
        // A song the player refuses: nothing for it.
        told.clear();
        fake.inner().fail = Some("no-plan");
        let refused = rig.outside_item(&src, "o-2");
        rig.run(Command::PlayAt(vec![refused], 0));
        for _ in 0..50 {
            rig.worker.tick().unwrap();
            watch(&rig, &mut told);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(told.is_empty(), "{told:?}");
    }

    #[test]
    fn an_outside_play_counts_only_what_played() {
        let (mut rig, fake, src) = outside_rig("heard", Settings::default());
        let heard = |rig: &Rig| {
            rig.worker
                .listen
                .as_ref()
                .map_or(0., |l| l.listened_seconds)
        };
        let mut item = rig.outside_item(&src, "o-1");
        item.track.duration = 240.;
        rig.run(Command::PlayAt(vec![item.clone()], 0));
        rig.until_outside(&fake, "o-1");
        for _ in 0..10 {
            fake.advance(1., 240.);
            rig.worker.tick().unwrap();
        }
        let before = heard(&rig);
        // Paused, and a buffer wait: time passes, nothing plays.
        rig.run(Command::Toggle);
        std::thread::sleep(Duration::from_millis(50));
        rig.worker.tick().unwrap();
        rig.run(Command::Toggle);
        fake.state("o-1", PlayerState::Loading);
        std::thread::sleep(Duration::from_millis(50));
        rig.worker.tick().unwrap();
        assert!(
            (heard(&rig) - before).abs() < 0.01,
            "nothing heard meanwhile"
        );
        // Apple's preview: it stops at 30 s of the 240.
        fake.state("o-1", PlayerState::Playing);
        for _ in 0..20 {
            fake.advance(1., 30.);
            rig.worker.tick().unwrap();
        }
        rig.worker.tick().unwrap();
        let qualified: i64 = rig
            .worker
            .library
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM listens WHERE track_id=?1 AND qualified=1",
                [&item.track.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            qualified, 0,
            "a 30 s preview of a 4-minute song: no scrobble"
        );
        // A song it refuses (or a sign-out in the middle): it fails; no play that counts.
        let refused = rig.outside_item(&src, "o-2");
        rig.run(Command::PlayAt(vec![refused.clone()], 0));
        rig.until_outside(&fake, "o-2");
        fake.advance(2., 60.);
        rig.worker.tick().unwrap();
        fake.state(
            "o-2",
            PlayerState::Failed(crate::outside::Reason::NotSignedIn),
        );
        for _ in 0..5 {
            rig.worker.tick().unwrap();
        }
        rig.run(Command::Stop);
        let counted: i64 = rig
            .worker
            .library
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM listens WHERE track_id=?1 AND qualified=1",
                [&refused.track.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(counted, 0);
    }

    #[test]
    fn a_play_is_counted_once_from_what_the_player_reports() {
        let (mut rig, fake, src) = outside_rig("count", Settings::default());
        let list = vec![rig.outside_item(&src, "o-1")];
        rig.run(Command::PlayAt(list, 0));
        rig.until_outside(&fake, "o-1");
        // A jump forward is not listening.
        rig.run(Command::Seek(20.));
        for _ in 0..30 {
            fake.advance(1., 60.);
            rig.worker.tick().unwrap();
        }
        assert!((rig.worker.listen.as_ref().unwrap().listened_seconds - 30.).abs() < 0.01);
        rig.finish_outside(&fake);
        rig.worker.tick().unwrap();
        let library = rig.worker.library.clone();
        let listens: i64 = library
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM listens WHERE track_id='o-1' AND qualified=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // 30 s heard of a 60 s song (the jumps not counted): half of it, so it counts, once.
        assert_eq!(listens, 1);
        // Nothing more is counted after the end.
        for _ in 0..5 {
            rig.worker.tick().unwrap();
        }
        let all: i64 = library
            .connection()
            .unwrap()
            .query_row("SELECT count(*) FROM listens", [], |r| r.get(0))
            .unwrap();
        assert_eq!(all, 1);
    }

    #[test]
    fn the_sleep_timer_ends_with_an_outside_song() {
        let (mut rig, fake, src) = outside_rig("sleep", Settings::default());
        let list = rig.mixed(&src, &["o-1", "a"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_outside(&fake, "o-1");
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::EndOfSong,
            fade: false,
        })));
        fake.advance(50., 60.);
        rig.worker.tick().unwrap();
        let left = rig.state().sleep.unwrap().remaining;
        assert!((left - 10.).abs() < 1., "{left}");
        rig.finish_outside(&fake);
        rig.worker.tick().unwrap();
        // The next song waits at its start, paused; the timer is done.
        let state = rig.state();
        assert!(!state.playing);
        assert!(state.sleep.is_none());
        assert_eq!(state.sleep_ended, 1);
        assert_eq!(rig.current().as_deref(), Some("a"));
        assert!(rig.worker.sink.is_none());

        // A timer for a time pauses the outside player.
        let (mut rig, fake, src) = outside_rig("sleep-time", Settings::default());
        rig.run(Command::PlayAt(vec![rig.outside_item(&src, "o-1")], 0));
        rig.until_outside(&fake, "o-1");
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::After(0.),
            fade: false,
        })));
        assert!(!rig.state().playing);
        assert_eq!(fake.calls().last().unwrap(), "pause");

        // A file song ending before an outside one holds it too.
        let (mut rig, fake, src) = outside_rig("sleep-file", Settings::default());
        let list = rig.mixed(&src, &["a", "o-1"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::EndOfSong,
            fade: false,
        })));
        rig.until("the timer ends", |w| w.sleep.is_none());
        assert!(!rig.state().playing);
        assert_eq!(rig.current().as_deref(), Some("o-1"));
        assert!(fake.loaded().is_none(), "the outside song did not start");
    }

    #[test]
    fn failures_say_why_skip_and_stop_after_three() {
        let (mut rig, fake, src) = outside_rig("fail", Settings::default());
        fake.inner().fail = Some("no-plan");
        let list = rig.mixed(&src, &["o-1", "o-2", "o-3", "o-4", "a"]);
        rig.run(Command::PlayAt(list, 0));
        rig.worker.tick().unwrap();
        assert_eq!(
            rig.state().error.as_deref(),
            Some("This Pretend Music account has no plan that plays full songs.")
        );
        assert_eq!(rig.active().as_deref(), Some("o-1"));
        // After the short wait, the next.
        rig.until("o-2", |w| {
            w.queue.active.as_ref().is_some_and(|i| i.track.id == "o-2")
        });
        // The third failure in a row stops, with that song shown and the reason said.
        rig.until("stopped", |w| !w.playing);
        let state = rig.state();
        assert_eq!(rig.active().as_deref(), Some("o-3"));
        assert!(
            state
                .error
                .as_deref()
                .unwrap()
                .ends_with("3 songs in a row could not play, so Needle stopped."),
            "{:?}",
            state.error
        );
        for _ in 0..20 {
            rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(rig.active().as_deref(), Some("o-3"), "no endless skips");
        // A song that plays ends the run.
        fake.inner().fail = None;
        rig.run(Command::Toggle);
        rig.until_outside(&fake, "o-3");
        assert!(rig.state().playing);
        assert!(rig.state().error.is_none());
        assert_eq!(rig.worker.outside.failures, 0);
    }

    #[test]
    fn no_player_on_this_system_skips_to_the_next_song() {
        let opener = FakeOpener::with(&["Speakers"], Some("Speakers"));
        let mut rig = rig(opener, Settings::default());
        rig.worker.outside.wait = Duration::from_millis(20);
        outside::set_source_player("noplayer-source", "noplayer-player", |id| {
            Some(id.to_string())
        });
        outside::set_player_name("noplayer-player", "Pretend Music");
        let list = vec![
            rig.outside_item("noplayer-source", "o-1"),
            rig.items(&["a"]).remove(0),
        ];
        rig.run(Command::PlayAt(list, 0));
        rig.worker.tick().unwrap();
        assert_eq!(
            rig.state().error.as_deref(),
            Some("Pretend Music is not on this system.")
        );
        assert_eq!(rig.state().abilities, Abilities::default());
        rig.until_active("a");
        assert!(rig.worker.sink.is_some());
        assert!(rig.state().abilities.eq_and_effects);
    }

    #[test]
    fn tools_rest_for_an_outside_song_and_come_back_without_a_setting_changing() {
        let settings = Settings {
            crossfade: 0.,
            replay_gain: true,
            dsp: crate::dsp::Dsp {
                eq: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let (mut rig, fake, src) = outside_rig("rest", settings);
        let library = rig.worker.library.clone();
        let before = serde_json::to_value(library.settings().unwrap()).unwrap();
        let list = rig.mixed(&src, &["a", "o-1", "b"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        let file = rig.state().abilities;
        assert_eq!(
            file,
            outside::abilities(&rig.worker.queue.active.clone().unwrap().track)
        );
        assert!(file.eq_and_effects && file.crossfade && file.gapless && file.real_visualizer);
        assert!(file.stems && file.ab_loop && file.needle_speakers && file.lyrics_timing_editor);
        rig.run(Command::Next);
        rig.until_outside(&fake, "o-1");
        let resting = rig.state().abilities;
        assert!(!resting.eq_and_effects && !resting.crossfade && !resting.gapless);
        assert!(!resting.stems && !resting.real_visualizer && !resting.needle_speakers);
        assert!(!resting.save && !resting.keep && !resting.pitch);
        // What the player says it can: speed, an exact A-B loop, the lyrics timing editor.
        assert!(resting.speed && resting.ab_loop && resting.lyrics_timing_editor);
        rig.run(Command::Loop(Some((5., 10.))));
        assert_eq!(rig.state().loop_range, Some((5., 10.)));
        // The speed follows Needle's.
        rig.run(Command::Tempo(
            crate::tempo::Tempo {
                speed: 1.25,
                ..Default::default()
            },
            true,
        ));
        rig.worker.tick().unwrap();
        assert!(fake.calls().contains(&"rate 1.25".to_string()));
        // Even loudness with no loudness given: the careful level.
        let sent = *fake.inner().volumes.last().unwrap();
        let careful = 10f32.powf(outside::CAREFUL_LEVEL_DB as f32 / 20.);
        assert!(
            (sent - careful * rig.worker.settings.volume).abs() < 0.01,
            "{sent}"
        );
        rig.run(Command::Next);
        rig.until_active("b");
        // Back: every tool works again from the first sample (the equalizer is on the song).
        assert_eq!(rig.state().abilities, file);
        assert!(rig.worker.sink.is_some());
        // No setting changed because of a song.
        let after = serde_json::to_value(library.settings().unwrap()).unwrap();
        let strip = |mut v: serde_json::Value| {
            // The speed was asked for by the listener above.
            for key in ["speed", "pitch", "keep_pitch"] {
                v.as_object_mut().unwrap().remove(key);
            }
            v
        };
        assert_eq!(strip(before), strip(after));
        assert!(rig.worker.settings.dsp.eq);
    }

    #[test]
    fn an_ab_loop_is_refused_by_a_player_that_cannot_jump_exactly() {
        let (mut rig, _, src) = outside_rig("noloop", Settings::default());
        let player = "noloop-player-rough";
        let rough = Arc::new(FakePlayer {
            name: player.into(),
            can: PlayerCan {
                seek: true,
                exact_time: false,
                rate: false,
                pitch: false,
                volume: true,
            },
            inner: Mutex::default(),
        });
        outside::register(player, rough.clone());
        outside::set_source_player(&src, player, |id| Some(id.to_string()));
        rig.run(Command::PlayAt(vec![rig.outside_item(&src, "o-1")], 0));
        rig.until_outside(&rough, "o-1");
        assert!(!rig.state().abilities.ab_loop);
        assert!(rig.worker.handle(Command::Loop(Some((1., 2.)))).is_err());
        assert!(!rough.calls().iter().any(|c| c.starts_with("rate")));
    }

    #[test]
    fn the_soft_change_between_engines() {
        let settings = Settings {
            crossfade: 6.,
            ..Default::default()
        };
        let (mut rig, fake, src) = outside_rig("soft", settings);
        let full = rig.worker.settings.volume;
        let list = rig.mixed(&src, &["a", "o-1", "o-2", "b"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_active("a");
        // The file song goes down over its last 2 s (not the 6 s of crossfade), then the
        // outside song starts.
        let mut lowest = full;
        let start = Instant::now();
        while rig.worker.outside.run.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10));
            rig.worker.tick().unwrap();
            if let Some(sink) = &rig.worker.sink {
                let left = 60. - rig.worker.position();
                if left > 2.5 {
                    assert!(
                        (sink.volume() - full).abs() < 0.01,
                        "full until the last 2 s"
                    );
                }
                lowest = lowest.min(sink.volume());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(lowest < full * 0.5, "{lowest}");
        assert_eq!(rig.active().as_deref(), Some("o-1"));
        // Two outside songs in a row: left to the player, no soft change.
        fake.advance(59., 60.);
        rig.worker.tick().unwrap();
        assert!((fake.inner().volumes.last().unwrap() - full).abs() < 0.01);
        rig.finish_outside(&fake);
        rig.until_outside(&fake, "o-2");
        // Outside, then a file song: the player's volume goes down over the last 2 s.
        fake.advance(57., 60.);
        rig.worker.tick().unwrap();
        assert!((fake.inner().volumes.last().unwrap() - full).abs() < 0.01);
        fake.advance(2., 60.);
        rig.worker.tick().unwrap();
        let soft = *fake.inner().volumes.last().unwrap();
        assert!(soft < full * 0.6 && soft > 0., "{soft}");
        rig.finish_outside(&fake);
        rig.until_active("b");
        // The next song is at full volume again.
        assert!((rig.worker.sink.as_ref().unwrap().volume() - full).abs() < 0.01);
    }

    #[test]
    fn queue_edits_and_volume_while_an_outside_song_plays() {
        let (mut rig, fake, src) = outside_rig("edits", Settings::default());
        let list = rig.mixed(&src, &["o-1", "a", "b"]);
        rig.run(Command::PlayAt(list, 0));
        rig.until_outside(&fake, "o-1");
        let loads = || {
            fake.calls()
                .iter()
                .filter(|c| c.starts_with("load"))
                .count()
        };
        rig.run(Command::Move(1, 0));
        rig.run(Command::Enqueue(rig.items(&["c"])));
        rig.run(Command::Remove(0));
        assert_eq!(ids(rig.state().queue.iter()), ["a", "c"]);
        rig.run(Command::ClearQueue);
        assert!(rig.state().queue.is_empty());
        assert_eq!(loads(), 1, "the outside song played on");
        rig.run(Command::Volume(0.5));
        assert!((fake.inner().volumes.last().unwrap() - 0.5).abs() < 0.01);
        // The app's page loaded again: the song goes on in the new player from its place.
        fake.advance(12., 60.);
        rig.worker.tick().unwrap();
        let again = FakePlayer::new("edits-player");
        outside::register("edits-player", again.clone());
        rig.worker.tick().unwrap();
        let load = again.loaded().unwrap();
        assert!((load.start_at - 12.).abs() < 0.5);
        // Stop lets the player go.
        rig.run(Command::Stop);
        assert!(again.calls().contains(&"stop".to_string()));
        assert!(rig.worker.outside.run.is_none());
    }

    #[test]
    fn a_session_with_an_outside_song_comes_back_at_its_place() {
        let (mut rig, fake, src) = outside_rig("session", Settings::default());
        let item = rig.outside_item(&src, "o-1");
        rig.worker.library.upsert(&item.track).unwrap();
        rig.run(Command::PlayAt(vec![item], 0));
        rig.until_outside(&fake, "o-1");
        fake.advance(25., 60.);
        rig.worker.tick().unwrap();
        rig.run(Command::Toggle);
        rig.run(Command::Persist);
        let library = rig.worker.library.clone();
        let mark: PositionMark = library.get_json("playback_position").unwrap().unwrap();
        assert_eq!(mark.track_id, "o-1");
        assert!((mark.position - 25.).abs() < 0.5);
        // Next time: Play loads it there.
        let mut worker = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(FakeOpener::with(&["Speakers"], Some("Speakers"))),
        );
        worker.handle(Command::Toggle).unwrap();
        worker.tick().unwrap();
        let load = fake.loaded().unwrap();
        assert!((load.start_at - 25.).abs() < 0.5, "{load:?}");
        assert!(worker.playing);
    }
}
