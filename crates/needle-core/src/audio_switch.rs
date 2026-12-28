//! The playback worker's part for a smooth switch between a song and its music video (the
//! engine's part is `crate::switch`).
//!
//! **At a press** (playing, in Needle's own engine) the version heard goes on. A helper opens
//! the other version (its link, its first parts) at its start place: the same second when the
//! two lengths are within 2 s, else its beginning, and decodes ahead. When it is ready (and, into
//! a video with the app's picture hold on, when the app says the picture has its first frame or
//! after `video::HOLD_MAX`), the worker hands it to the output, which blends the two in
//! `switch::BLEND` seconds (also with crossfade off; the crossfade setting is not used or
//! changed). Then the other version is the playing item: the place in the queue is kept, the
//! play goes on (a song and its video are one play, of the song), and the old stream closes.
//! The output is never restarted.
//!
//! **A second press** while it gets ready lets the other version go (nothing restarts); in the
//! blend it blends back. **If the other version cannot start** (refused, no network: the sound
//! decides, not the picture), the playing version goes on untouched and one plain sentence shows
//! (the source's own, or "<Source> could not start the video." / "… the song."), with the error
//! kind "source"; it does not count toward the stop after failures in a row.
//!
//! **Paused**, connecting, in an outside player, or a song put on the output before it could
//! switch: the switch changes the version as before (no sound while paused).
//!
//! **Ready before the press:** `Command::ReadyOther` asks, for the playing item only, its other
//! version's link of the source once (kept until it expires; nothing is downloaded); not while
//! the source said to try again later.
use super::*;
use crate::switch::{Phase, Prepared, Readiness, Start, SwitchControl};
use crate::video;

/// Where a switch is, for the apps' control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwitchState {
    #[default]
    None,
    /// The other version is being opened (or waits for its picture's first frame).
    GettingReady,
    /// The two sounds blend.
    Blending,
}

impl SwitchState {
    pub fn name(self) -> &'static str {
        match self {
            SwitchState::None => "none",
            SwitchState::GettingReady => "getting_ready",
            SwitchState::Blending => "blending",
        }
    }
}

/// The playing song's switch on the output.
pub(super) struct Switchable {
    control: Arc<SwitchControl>,
    /// The id the speed part marks the place under (the version the song started as).
    stretch_id: String,
    /// The version heard now.
    heard: String,
}

/// A switch on its way.
pub(super) struct Switching {
    number: u64,
    /// The version heard when it began.
    from: String,
    pub(super) other: QueueItem,
    /// Where it was asked to start (kept for a seek before the blend).
    start: Start,
    /// It lines up with the heard version's place (settled once it is open).
    same_place: bool,
    prepared: Prepared,
    ready_at: Option<Instant>,
    handed: bool,
    /// The blend goes to the other version (else back).
    toward: bool,
}

/// A paused switch waiting for the place found by sound.
pub(super) struct PausedSearch {
    active: QueueItem,
    other: QueueItem,
    prepared: Prepared,
    rate: u32,
}

/// The last switch that landed in this play: from which version to which, the shift it was
/// lined up by (the other's place = the heard's + this), and where the other started.
pub(super) struct LastSwitch {
    from: String,
    to: String,
    shift: f64,
    landed: f64,
}

/// A switch back within this much play of the landing is exact by the same mapping.
const EXACT_BACK: f64 = 8.;

/// What a refused press says (DESIGN part 21 rule 2): the song, or the video, ends before this
/// place.
const REFUSALS: [&str; 2] = [
    "The song ends before this place. The video plays on.",
    "The video ends before this place. The song plays on.",
];

fn refusal(other: &Track) -> &'static str {
    if video::is_video(other) {
        REFUSALS[1]
    } else {
        REFUSALS[0]
    }
}

#[derive(Default)]
pub(super) struct SwitchRun {
    /// The last switch that landed (see [`LastSwitch`]).
    last: Option<LastSwitch>,
    /// The switches of the songs put on the output, by their number, until they start.
    staged: Vec<(u64, String, Arc<SwitchControl>)>,
    playing: Option<Switchable>,
    pub(super) switching: Option<Switching>,
    count: u64,
    /// The playing item whose other version's link was asked for.
    readied: Option<String>,
    /// A single ReadyOther received before the playing item settled.
    ready_pending: Option<String>,
    /// A switch outside the engine's own blend (paused, connecting) to a version whose length
    /// was not known: its id and the heard version's length. Its first seek, once it is open,
    /// keeps the place only when the two are within 2 s (else it starts at 0).
    pub(super) place: Option<(String, f64)>,
    /// A paused switch whose place is being looked for by sound first.
    paused: Option<PausedSearch>,
    /// Tests: their own source's links, and a longer blend.
    #[cfg(test)]
    pub(super) links: Option<Arc<crate::sources::LinkResolver>>,
    #[cfg(test)]
    pub(super) blend: Option<f64>,
}

impl SwitchRun {
    /// The output is gone: so are its switches.
    pub(super) fn reset(&mut self) {
        if let (Some(switching), Some(playing)) = (&self.switching, &self.playing)
            && switching.handed
        {
            playing.control.cancel();
        }
        self.staged.clear();
        self.ready_pending = None;
        self.playing = None;
        self.switching = None;
        self.paused = None;
    }

    pub(super) fn staged(&mut self, serial: u64, id: &str, control: Arc<SwitchControl>) {
        if self.staged.len() >= 8 {
            self.staged.remove(0);
        }
        self.staged.push((serial, id.to_string(), control));
    }
}

impl Worker {
    /// A song with another version plays through a switch (see `crate::switch`).
    pub(super) fn switchable(
        &mut self,
        item: &QueueItem,
        source: Box<dyn Source + Send>,
    ) -> (Box<dyn Source + Send>, Option<Arc<SwitchControl>>) {
        // Every source's song: its pair may be found while it plays (see `rows_run`).
        if video::other_version(&item.track).is_none()
            && !crate::catalogue::is_catalogue_track(&item.track)
        {
            return (source, None);
        }
        let control = SwitchControl::new(source.channels(), source.sample_rate());
        #[cfg(test)]
        if let Some(seconds) = self.switch.blend {
            control.set_blend(seconds);
        }
        (
            Box::new(crate::switch::Switch::new(source, control.clone())),
            Some(control),
        )
    }

    /// A song started on the output: its switch, if it has one, is the playing one.
    pub(super) fn switch_started(&mut self, serial: u64, item: &QueueItem) {
        let run = &mut self.switch;
        let found = run.staged.iter().position(|(s, _, _)| *s == serial);
        run.playing = found.map(|i| {
            let (_, id, control) = run.staged.remove(i);
            // It plays: keep a copy of what it plays (the place found by sound).
            control.listen();
            Switchable {
                control,
                stretch_id: id.clone(),
                heard: id,
            }
        });
        run.staged.retain(|(s, _, _)| *s > serial);
        run.readied = None;
        run.ready_pending = None;
        if run
            .place
            .as_ref()
            .is_some_and(|(id, _)| *id != item.track.id)
        {
            run.place = None;
        }
        if run
            .switching
            .as_ref()
            .is_some_and(|s| s.from != item.track.id)
        {
            run.switching = None;
        }
    }

    /// For a switch from `from` to `to` at `at` (`from`'s place): the last switch's mapping
    /// turned round, when it was the other way round, and whether it is exact (played on from
    /// its landing for less than [`EXACT_BACK`]).
    pub(super) fn last_switch_back(&self, from: &str, to: &str, at: f64) -> Option<(f64, bool)> {
        let last = self.switch.last.as_ref()?;
        (last.to == from && last.from == to).then(|| {
            let played = at - last.landed;
            (-last.shift, (0. ..EXACT_BACK).contains(&played))
        })
    }

    /// A switch landed: its mapping is the next switch's best guess.
    fn note_landed(&mut self, from: &str, to: &str, prepared: &crate::switch::Prepared, rate: u32) {
        self.switch.last = (prepared.same_place() && !prepared.past_end()).then(|| LastSwitch {
            from: from.to_string(),
            to: to.to_string(),
            shift: prepared.shift().unwrap_or(0.),
            landed: prepared.start(rate),
        });
    }

    /// No switch on its way (it landed, turned round, failed, was refused, or went in place):
    /// its list of steps ends; what comes after (the next item's work) is not its step.
    fn switch_steps_end(&self) {
        if self.switch.switching.is_none() && self.switch.paused.is_none() {
            crate::plugin_calls::switch_done();
        }
    }

    /// The version heard now in Needle's engine (its id), and the copy of what it played (the
    /// place by sound: also the lyrics' check, see `lyrics_run`).
    pub(super) fn heard_now(&self) -> Option<(&str, Arc<crate::sound_place::HeardRing>)> {
        let playing = self.switch.playing.as_ref()?;
        Some((playing.heard.as_str(), playing.control.listen()))
    }

    /// The playing version's place, after a switch to a version of another length.
    pub(super) fn switched_position(&self, sink: &Sink) -> Option<f64> {
        let playing = self.switch.playing.as_ref()?;
        let active = self.queue.active.as_ref()?;
        // Back on the version the song started as, the offset is not always 0: one switch may be
        // lined up by sound and the other not (DESIGN part 20), so it is always added.
        if active.track.id != playing.heard {
            return None;
        }
        let counted = self
            .tempo
            .position(&playing.stretch_id)
            .unwrap_or_else(|| sink.get_pos().as_secs_f64());
        Some((counted + playing.control.offset()).max(0.))
    }

    /// Start a smooth switch to `other`, at `start` (`None`: its beginning). False when this
    /// playback cannot (the caller switches as before).
    pub(super) fn smooth_switch(
        &mut self,
        active: &QueueItem,
        other: QueueItem,
        start: Start,
    ) -> bool {
        let can = self.playing
            && !self.scrub_resume
            && self.loading.is_none()
            && self.outside.run.is_none()
            && self.sink.is_some()
            && self
                .switch
                .playing
                .as_ref()
                .is_some_and(|p| p.heard == active.track.id);
        if !can {
            return false;
        }
        self.prepare_other(active.track.id.clone(), other, start);
        true
    }

    fn prepare_other(&mut self, from: String, other: QueueItem, start: Start) {
        let Some(control) = self.switch.playing.as_ref().map(|p| p.control.clone()) else {
            return;
        };
        self.switch.count += 1;
        let number = self.switch.count;
        let gain = if self.platform.is_some() {
            1.0
        } else {
            replay_gain_factor(&other.track, &self.settings) as f32
        };
        let track = other.track.clone();
        #[cfg(test)]
        let opener = self.stream_opener.clone();
        let open = Box::new(move || {
            #[cfg(test)]
            if let Some(open) = opener {
                return open(&track);
            }
            crate::audio_file::decode_track(&track)
        });
        // What was just heard goes along: the place may be found by sound (DESIGN part 16);
        // and the playing version itself, for when too little was heard yet.
        let heard_own = self.own_opener(&from);
        let prepared = crate::switch::prepare_listening(
            number,
            open,
            start,
            control.channels,
            control.rate,
            gain,
            crate::switch::Listened {
                ring: Some(control.listen()),
                own: heard_own,
            },
        );
        self.switch.switching = Some(Switching {
            number,
            from,
            other,
            start,
            same_place: matches!(start, Start::Same(_)),
            prepared,
            ready_at: None,
            handed: false,
            toward: true,
        });
    }

    /// An opener of the version heard now (its id `from`): its stream (joined, so no request)
    /// or its file, read on the switch's helper thread.
    pub(super) fn own_opener(&self, from: &str) -> Option<crate::switch::Opener> {
        let track = self
            .queue
            .active
            .as_ref()
            .map(|i| &*i.track)
            .filter(|t| t.id == from)
            .or_else(|| self.clock.left_behind.get(from))?
            .clone();
        #[cfg(test)]
        let opener = self.stream_opener.clone();
        Some(Box::new(move || {
            #[cfg(test)]
            if let Some(open) = opener {
                return open(&track);
            }
            crate::audio_file::decode_track(&track)
        }))
    }

    /// A press during a switch: before the blend the other version is let go; in the blend it
    /// turns round. False when no switch is on its way.
    pub(super) fn switch_turn(&mut self) -> bool {
        // Paused, the place still looked for: let it go.
        if self.switch.paused.take().is_some() {
            return true;
        }
        let Some(switching) = self.switch.switching.as_mut() else {
            return false;
        };
        let Some(control) = self.switch.playing.as_ref().map(|p| p.control.clone()) else {
            self.switch.switching = None;
            return false;
        };
        if switching.handed && control.phase() == Phase::Blending {
            switching.toward = !switching.toward;
            control.set_toward(switching.toward);
        } else {
            if switching.handed {
                control.cancel();
            }
            self.switch.switching = None;
        }
        true
    }

    /// A seek before the blend: the other version is got ready again at the new place (a seek
    /// in the blend ends the blend where it was going).
    pub(super) fn switch_seek(&mut self, position: f64) {
        let Some(control) = self.switch.playing.as_ref().map(|p| p.control.clone()) else {
            return;
        };
        let Some(switching) = self.switch.switching.as_ref() else {
            return;
        };
        if switching.handed && control.phase() == Phase::Blending {
            return;
        }
        let switching = self.switch.switching.take().unwrap();
        if switching.handed {
            control.cancel();
        }
        let from = self
            .clock
            .left_behind
            .get(&switching.from)
            .cloned()
            .or_else(|| self.queue.active.as_ref().map(|i| (*i.track).clone()));
        let start = match (switching.start, from) {
            (Start::Same(_), _) => Start::Same(position),
            (Start::Beginning, _) => Start::Beginning,
            // The guesses for the NEW place (the map's part there).
            (Start::Decide { guess, .. } | Start::Kept { guess, .. }, Some(from)) => {
                let last = self
                    .last_switch_back(&from.id, &switching.other.track.id, position)
                    .map(|(shift, _)| (shift, false));
                super::video_run::switch_start(&from, position, guess, last)
            }
            (Start::Decide { length, guess, .. } | Start::Kept { length, guess, .. }, None) => {
                Start::Decide {
                    at: position,
                    length,
                    guess,
                }
            }
        };
        self.prepare_other(switching.from, switching.other, start);
    }

    /// Paused: look for the place by sound before the version changes (the switch shows it
    /// is getting ready). False when nothing was heard to look with (the caller switches by
    /// the first-guess rule).
    pub(super) fn search_while_paused(
        &mut self,
        active: &QueueItem,
        other: QueueItem,
        start: Start,
    ) -> bool {
        let Some(control) = self.switch.playing.as_ref().map(|p| p.control.clone()) else {
            return false;
        };
        // What was heard, or the playing version's own sound before the place.
        let heard_own = self.own_opener(&active.track.id);
        let heard = control
            .listen()
            .last(crate::sound_place::LISTEN)
            .map_or(0., |(_, s)| {
                s.len() as f64 / crate::sound_place::RATE as f64
            });
        if heard < crate::sound_place::LISTEN_LEAST && heard_own.is_none() {
            return false;
        }
        self.switch.count += 1;
        let track = other.track.clone();
        #[cfg(test)]
        let opener = self.stream_opener.clone();
        let open = Box::new(move || {
            #[cfg(test)]
            if let Some(open) = opener {
                return open(&track);
            }
            crate::audio_file::decode_track(&track)
        });
        let prepared = crate::switch::prepare_listening(
            self.switch.count,
            open,
            start,
            control.channels,
            control.rate,
            1.,
            crate::switch::Listened {
                ring: Some(control.listen()),
                own: heard_own,
            },
        );
        self.switch.paused = Some(PausedSearch {
            active: active.clone(),
            other,
            prepared,
            rate: control.rate,
        });
        true
    }

    /// A paused switch's search came to an end: the version changes at the place found (its
    /// beginning when not sure).
    fn paused_tick(&mut self) {
        let Some(paused) = self.switch.paused.as_ref() else {
            return;
        };
        match paused.prepared.ready_within(self.switch_open_limit()) {
            Readiness::Opening => {}
            Readiness::Failed(error) => {
                let other = paused.other.track.clone();
                self.switch.paused = None;
                self.switch_failed(&other, &error);
            }
            Readiness::Ready => {
                let paused = self.switch.paused.take().unwrap();
                if paused.prepared.past_end() {
                    // No such place in the other version: no switch (DESIGN part 21).
                    self.switch_refused(&paused.other.track);
                    return;
                }
                let start = if paused.prepared.same_place() {
                    paused.prepared.start(paused.rate)
                } else {
                    0.
                };
                let mut other = paused.other.track;
                if let Some(length) = paused.prepared.length() {
                    other.duration = length;
                }
                self.learn_shift(&paused.active.track, &mut other, &paused.prepared, false);
                self.note_landed(
                    &paused.active.track.id,
                    &other.id,
                    &paused.prepared,
                    paused.rate,
                );
                let _ = self.switch_in_place(&paused.active, other.into_track(), start, None);
            }
        }
    }

    /// What a switch's check by sound found goes into the pair's map (DESIGN part 20): a clear
    /// place grows the map (and cuts away a kept part that said otherwise there); kept shifts
    /// that did not fit the opened stream are thrown away. `played_on`: the heard version played
    /// on from the place found until the other took over, lined up with it by that shift: the
    /// part covers those seconds too (at most 30 s), so the lyrics are timed where it lands.
    pub(super) fn learn_shift(
        &mut self,
        this: &Track,
        other: &mut Track,
        prepared: &crate::switch::Prepared,
        played_on: bool,
    ) {
        let checked = prepared.checked();
        if checked.is_none() {
            if prepared.kept_wrong() {
                self.keep_shift(this, other, None, vec![]);
            }
            return;
        }
        let (from, to, shift) = checked.unwrap();
        let to = if played_on {
            to + prepared.checked_ago().min(30.)
        } else {
            to
        };
        // The map kept so far, while it fits the lengths of now.
        let mut parts = this
            .catalogue
            .as_ref()
            .filter(|_| !prepared.kept_wrong())
            .filter(|ids| {
                ids.shift_lengths
                    .is_some_and(|(a, _)| (a - this.duration).abs() <= 0.5)
            })
            .map(|ids| ids.shift_parts.clone())
            .unwrap_or_default();
        let before = super::video_run::kept_guesses(this, (from + to) / 2.);
        crate::shift_map::note(&mut parts, video::is_video(this), from, to, shift);
        if let Some((guess, ..)) = before
            && (guess - shift).abs() > 0.1
        {
            crate::logfile::info(format!(
                "The kept shift {guess:+.2} s was wrong at {to:.0} s ({shift:+.2} s by sound)"
            ));
        }
        self.keep_shift(this, other, Some(shift), parts);
    }

    /// Keep (or, `None`, throw away) the shift between `this` and `other`, and the pair's map
    /// of parts (in the song's time), on both, their copies in the queue, and the song's library
    /// row (DESIGN parts 16 and 20).
    pub(super) fn keep_shift(
        &mut self,
        this: &Track,
        other: &mut Track,
        shift: Option<f64>,
        parts: Vec<crate::model::ShiftPart>,
    ) {
        let set = |track: &mut Track, shift: Option<f64>, lengths: Option<(f64, f64)>| {
            let ids = track.catalogue.get_or_insert_with(Default::default);
            ids.other_shift = shift;
            ids.shift_lengths = lengths;
            ids.shift_parts.clone_from(&parts);
        };
        let (a, b) = (this.duration, other.duration);
        let ours = (shift, shift.map(|_| (a, b)));
        let theirs = (shift.map(|s| -s), shift.map(|_| (b, a)));
        set(other, theirs.0, theirs.1);
        for (id, (s, l)) in [(this.id.clone(), ours), (other.id.clone(), theirs)] {
            let fill = |item: &mut QueueItem| {
                if item.track.id == id {
                    set(&mut item.track, s, l);
                }
            };
            self.queue.active.iter_mut().for_each(fill);
            self.loading.iter_mut().for_each(fill);
            self.queue.staged.iter_mut().for_each(fill);
            self.queue.pending.iter_mut().for_each(fill);
            self.queue.previous.iter_mut().for_each(fill);
            self.queue.cycle.iter_mut().for_each(fill);
            self.queue.repeat_tail.iter_mut().for_each(fill);
            if let Some(kept) = self.clock.left_behind.get_mut(&id) {
                set(kept, s, l);
            }
            if let Ok(Some(mut row)) = self.library.track(&id) {
                set(&mut row, s, l);
                let _ = self.library.upsert(&row);
            }
        }
        // For good, beside the library too (a source's video only in the queue).
        crate::shift_map::keep(&self.library, other);
        self.queue.touch();
    }

    /// Move a switch on: ready, held for the picture, handed over, ended.
    pub(super) fn switch_tick(&mut self) {
        if self.switch.ready_pending.is_some() {
            self.ready_other();
        }
        self.switch_steps_end();
        self.paused_tick();
        let Some(control) = self.switch.playing.as_ref().map(|p| p.control.clone()) else {
            self.switch.switching = None;
            return;
        };
        let active = self.queue.active.as_ref().map(|i| i.track.id.clone());
        let open_limit = self.switch_open_limit();
        let Some(switching) = self.switch.switching.as_mut() else {
            return;
        };
        // The song changed under it (it ended, Next): nothing to switch.
        if active.as_deref() != Some(switching.from.as_str()) {
            if switching.handed {
                control.cancel();
            }
            self.switch.switching = None;
            return;
        }
        if switching.handed {
            if control.completed(switching.number) {
                self.switch_completed();
            } else if control.returned(switching.number) {
                self.switch.switching = None;
            }
            return;
        }
        match switching.prepared.ready_within(open_limit) {
            Readiness::Opening => {}
            Readiness::Failed(error) => {
                let other = switching.other.track.clone();
                self.switch.switching = None;
                self.switch_failed(&other, &error);
            }
            Readiness::Ready if switching.prepared.past_end() => self.switched_past_end(),
            Readiness::Ready => {
                switching.ready_at.get_or_insert_with(Instant::now);
                // The sound goes in as soon as it is ready: the app shows the video's still at
                // the press, so a switch never waits for the first live frame (DESIGN part 17;
                // the hold is only for a video that starts as a video).
                crate::switch::mark("handed to the output");
                crate::plugin_calls::switch_step("the other version's sound handed to the output");
                switching.same_place = switching.prepared.same_place();
                control.hand(&mut switching.prepared);
                switching.handed = true;
            }
        }
    }

    /// The place mapped to the other version is past its real end (the video's last scene has no
    /// place in its song): no switch; the playing version goes on, untouched (it was never
    /// handed the other), and the player says why (DESIGN part 21 rule 2).
    fn switched_past_end(&mut self) {
        let Some(switching) = self.switch.switching.take() else {
            return;
        };
        self.switch_refused(&switching.other.track);
    }

    /// No switch: `other` has no such place at its end. The playing version goes on; one
    /// sentence says so, as for a version that cannot start (DESIGN part 21 rule 2).
    pub(super) fn switch_refused(&mut self, other: &Track) {
        let sentence = refusal(other);
        crate::logfile::info(format!(
            "No switch to {}: it has no such place at its end",
            other.title
        ));
        self.set_error(sentence.into(), ErrorKind::Source);
    }

    /// The sentence of a refused press goes at the next press (DESIGN part 21 rule 5).
    pub(super) fn clear_refusal(&mut self) {
        let mut state = self.state.lock().unwrap();
        if state
            .error
            .as_deref()
            .is_some_and(|e| REFUSALS.contains(&e))
        {
            state.error = None;
        }
    }

    /// The other version is heard alone: it is the playing item now.
    fn switch_completed(&mut self) {
        let Some(switching) = self.switch.switching.take() else {
            return;
        };
        let mut other = switching.other;
        self.note_chip(&mut other);
        // Its real length (a listed one is a guess), so every bar shows the true total.
        if let Some(length) = switching.prepared.length()
            && (other.track.duration <= 0. || (length - other.track.duration).abs() > 0.5)
        {
            other.track.duration = length;
        }
        // The shift found by sound (or a kept one that fitted) stays with the pair; a kept one
        // that did not fit is thrown away.
        let left = self
            .clock
            .left_behind
            .get(&switching.from)
            .cloned()
            .or_else(|| self.queue.active.as_ref().map(|i| (*i.track).clone()));
        if let Some(left) = &left {
            // Never a 0 total: an unknown length is the heard version's until the stream says.
            if other.track.duration <= 0. && left.duration > 0. {
                other.track.duration = left.duration;
            }
            // The pair's real lengths, written back on both (the queue's copy, the library's
            // rows), so data kept from a source that gave none heals by itself.
            self.keep_pair_lengths(left, &mut other.track);
        }
        if let Some(left) = left {
            self.learn_shift(&left, &mut other.track, &switching.prepared, true);
            let rate = self.switch.playing.as_ref().map_or(1, |p| p.control.rate);
            self.note_landed(&left.id, &other.track.id, &switching.prepared, rate);
        }
        // A song and its video are one play (of the song): it goes on. Anything else: the one
        // left behind ends its play here.
        let key = video::listen_key(&other.track);
        let continuing = self.listen.as_ref().is_some_and(|l| l.track_id == key);
        if !continuing {
            self.finish_listen();
        }
        // Another length: the song's ending (for a crossfade into the next) was measured for
        // the old one; the next song starts after this one's real end instead.
        if !switching.same_place
            && let Some(ending) = &self.active_ending
        {
            ending.skip();
        }
        if let Some(playing) = self.switch.playing.as_mut() {
            playing.heard = other.track.id.clone();
        }
        if continuing {
            if let Some(listen) = self.listen.as_mut() {
                listen.duration = other.track.duration;
            }
        } else {
            let (title, artist, album) = video::told_names(&other.track);
            self.listen = Some(Listen {
                id: uuid::Uuid::new_v4().to_string(),
                track_id: key,
                title,
                artist,
                album,
                album_artist: other.track.album_artist.clone(),
                cover: video::small_cover_link(&other.track).unwrap_or_default(),
                started_at: chrono::Utc::now().timestamp(),
                listened_seconds: 0.0,
                duration: other.track.duration,
                qualified: false,
            });
        }
        if let Some(control) = self.network() {
            control.set_meta(speaker_meta(&other.track));
        }
        self.switch.readied = None;
        self.queue.active = Some(other);
        self.queue.touch();
        self.clock.dirty = true;
    }

    /// How long a switch waits for the other version's stream to open (`switch::OPEN_LIMIT`).
    fn switch_open_limit(&self) -> Duration {
        #[cfg(test)]
        if let Some(limit) = self.clock.open_limit {
            return limit;
        }
        crate::switch::OPEN_LIMIT
    }

    /// After a switch: each of the pair knows the other's real length (on the playing copy and
    /// on the library's rows of either).
    fn keep_pair_lengths(&mut self, left: &crate::model::Track, other: &mut crate::model::Track) {
        if left.duration > 0.
            && let Some(ids) = other.catalogue.as_mut()
            && (ids.other_length - left.duration).abs() > 0.5
        {
            ids.other_length = left.duration;
            let ids = ids.clone();
            self.keep_on_row(&other.id, &ids);
        }
        if other.duration > 0.
            && let Some(mut ids) = left.catalogue.clone()
            && (ids.other_length - other.duration).abs() > 0.5
        {
            ids.other_length = other.duration;
            self.keep_on_row(&left.id, &ids);
            // Its copies in the queue (the list, played before) know it too.
            let (id, length) = (left.id.clone(), other.duration);
            for item in self
                .queue
                .previous
                .iter_mut()
                .chain(self.queue.cycle.iter_mut())
                .chain(self.queue.pending.iter_mut())
            {
                if item.track.id == id
                    && let Some(ids) = item.track.catalogue.as_mut()
                {
                    ids.other_length = length;
                }
            }
            if let Some(kept) = self.clock.left_behind.get_mut(&id)
                && let Some(ids) = kept.catalogue.as_mut()
            {
                ids.other_length = length;
            }
        }
    }

    /// The other version could not start: the playing one goes on, and one plain line says so.
    fn switch_failed(&mut self, other: &Track, error: &anyhow::Error) {
        let name = links::source_name(other);
        crate::logfile::warn(format!("The switch to {} failed: {error:#}", other.title));
        let sentence = crate::sources::source_error(error).map_or_else(
            || {
                if video::is_video(other) {
                    format!("{name} could not start the video.")
                } else {
                    format!("{name} could not start the song.")
                }
            },
            |e| e.message.clone(),
        );
        self.set_error(sentence, ErrorKind::Source);
    }

    /// A seek to the version a switch outside the blend went to, whose length was not known:
    /// once it is open (its real length known), the place stays only when the two lengths are
    /// within 2 s, else it starts at 0.
    pub(super) fn placed(&mut self, position: f64) -> f64 {
        let Some((id, heard)) = self.switch.place.clone() else {
            return position;
        };
        let real = self
            .loading
            .iter()
            .chain(self.queue.active.iter())
            .chain(self.queue.staged.iter())
            .filter(|i| i.track.id == id)
            .map(|i| i.track.duration)
            .find(|l| *l > 0.);
        let Some(real) = real else {
            return position;
        };
        self.switch.place = None;
        let _ = heard;
        // The same second when the other version has it; past its end, just before its end (it
        // has ended there: the item ends as any item; a place at its very end would give no
        // sound at all, so the item would never start, and never end).
        if position < real - 0.5 {
            position
        } else {
            (real - END_TAIL).max(0.)
        }
    }

    /// The switch's state and the version it goes to, for the apps.
    pub(super) fn switch_now(&self) -> (SwitchState, Option<Track>) {
        if let Some(paused) = &self.switch.paused {
            return (
                SwitchState::GettingReady,
                Some((*paused.other.track).clone()),
            );
        }
        let Some(switching) = &self.switch.switching else {
            return (SwitchState::None, None);
        };
        let blending = switching.handed
            && self
                .switch
                .playing
                .as_ref()
                .is_some_and(|p| p.control.phase() == Phase::Blending);
        let state = if blending {
            SwitchState::Blending
        } else {
            SwitchState::GettingReady
        };
        (state, Some((*switching.other.track).clone()))
    }

    /// Get the playing item's other version's link ready (one request per playing item).
    pub(super) fn ready_other(&mut self) {
        let pending = self.switch.ready_pending.take();
        if !self.playing || self.switch.switching.is_some() {
            return;
        }
        let Some(active) = self.queue.active.as_ref() else {
            return;
        };
        if self.switch.readied.as_deref() == Some(active.track.id.as_str())
            || pending.as_ref().is_some_and(|id| id != &active.track.id)
        {
            return;
        }
        if self.opening.is_some() || !self.settled_for(super::links::PRELOAD_AFTER_START) {
            self.switch.ready_pending = Some(active.track.id.clone());
            return;
        }
        let Some(other) = video::other_version(&active.track) else {
            return;
        };
        let Some((source, _)) = other.source() else {
            return;
        };
        if crate::sources::resting(source).is_some() {
            return;
        }
        self.switch.readied = Some(active.track.id.clone());
        #[cfg(test)]
        let links = self.switch.links.clone();
        #[cfg(not(test))]
        let links = None;
        // Ahead of a press: after what the listener asks for.
        std::thread::spawn(move || {
            crate::plugin_calls::as_why(crate::plugin_calls::Why::Ahead, || {
                crate::sources::ready_link(&other, links)
            });
        });
    }
}

/// How far before its end a place past the end of a version is put: it then starts and ends
/// as any item (at its very end it would give no sound, and so never start).
pub(super) const END_TAIL: f64 = 0.05;

#[cfg(test)]
mod tests {
    use super::super::tests::{ClockedOpener, real_time_place, real_time_turn};
    use super::super::video_run::tests::{
        Setup, pair_items, pair_items_as, setup, setup_with, told_time, told_wav, videos_last,
        videos_sound, wav,
    };
    use super::*;
    use crate::sources::link_tests::Serve;
    use std::sync::atomic::Ordering;

    /// `setup` with a real-time output (the fake one plays 20 times as fast: a song could end
    /// before its switch is ready on a busy machine).
    fn real_time(s: Setup) -> (Setup, ClockedOpener) {
        let place = real_time_place();
        clocked(s, place)
    }

    /// `real_time`, alone among the real-time tests (it measures the output).
    fn real_time_alone(s: Setup) -> (Setup, ClockedOpener) {
        let turn = real_time_turn();
        clocked(s, turn)
    }

    fn clocked(mut s: Setup, place: super::super::tests::RealTime) -> (Setup, ClockedOpener) {
        s.place = Some(place);
        let clocked = ClockedOpener::default();
        s.rig.worker.opener = Box::new(clocked.clone());
        // A busy machine (all the tests at once) is not a stalled output.
        s.rig.worker.stall_timeout = Duration::from_secs(3);
        s.rig.worker.seek_timeout = Duration::from_secs(3);
        (s, clocked)
    }

    fn tick_for(s: &mut Setup, ms: u64) {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn active(s: &Setup) -> String {
        s.rig.active().unwrap_or_default()
    }

    fn until_active(s: &mut Setup, id: &str) {
        let wanted = id.to_string();
        s.rig.until(id, move |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == wanted)
        });
    }

    /// A real-time output and a slow server (the video's link takes 0.4 s, its parts come at
    /// 200 KB/s): the song plays on while the video gets ready, the two blend, and the output
    /// never had a block with no sound, a late block, or a reopen. Same length: the same place.
    #[test]
    fn a_switch_has_no_silence_and_keeps_the_place() {
        let (mut s, clocked) = real_time_alone(setup_with(Serve {
            speed: Some(200_000),
            ..Serve::new(wav(30), "audio/wav")
        }));
        *s.pair.slow.lock().unwrap() = Duration::from_millis(400);
        let (song, video) = pair_items_as("20", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        tick_for(&mut s, 300);
        let opened = clocked.opened.load(Ordering::SeqCst);
        clocked.heard.lock().unwrap().counting = true;
        let (before, pressed) = (s.rig.state().position, Instant::now());
        s.rig.run(Command::SwitchVersion);
        assert_eq!(s.rig.state().switch, SwitchState::GettingReady);
        assert_eq!(
            s.rig.state().switch_other.map(|t| t.id).as_deref(),
            Some(video.track.id.as_str())
        );
        assert_eq!(active(&s), song.track.id, "the song plays on meanwhile");
        let mut blended = false;
        while active(&s) != video.track.id {
            assert!(
                pressed.elapsed() < Duration::from_secs(10),
                "never switched"
            );
            blended |= s.rig.state().switch == SwitchState::Blending;
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        let took = pressed.elapsed().as_secs_f64();
        s.rig.worker.tick().unwrap();
        let after = s.rig.state().position;
        assert!(took > 0.4, "it waited for the link: {took}");
        assert!(blended, "the state said it blends");
        assert_eq!(s.rig.state().switch, SwitchState::None);
        // The same place: the video went on from where the song was (no jump back, none
        // ahead: its own place is the place the output counts).
        assert!(
            after > before + 0.3,
            "on from the place: {before} -> {after}"
        );
        let offset = s
            .rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset();
        assert_eq!(offset, 0., "at the song's place");
        tick_for(&mut s, 300);
        let heard = std::mem::take(&mut *clocked.heard.lock().unwrap());
        assert!(heard.blocks > 50, "{} blocks", heard.blocks);
        assert_eq!(
            (heard.silent, heard.late, heard.missed),
            (0, 0, 0),
            "no silence, no late block, no gap"
        );
        assert_eq!(clocked.opened.load(Ordering::SeqCst), opened, "no reopen");
        assert!(s.rig.state().playing);
        // One play, of the song, going on in the video.
        assert_eq!(
            s.rig.worker.listen.as_ref().unwrap().track_id,
            song.track.id
        );
        assert_ne!(song.track.id, video.track.id);
    }

    /// Another length, and too little heard to find the place by sound: the other version
    /// starts at the same second (with the blend), not at its beginning.
    #[test]
    fn another_length_not_sure_keeps_the_same_second() {
        let (mut s, _output) = real_time(setup());
        // The video's sound is really 45 s (the song's 30 s).
        videos_last(&s, 45);
        let (song, video) = pair_items(45.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.);
        let pressed = Instant::now();
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        s.rig.worker.tick().unwrap();
        // Not sure where (too little heard): the same second (DESIGN part 16, changed
        // 2026-11-23), not its beginning.
        let at = s.rig.state().position;
        let _ = pressed;
        assert!(at > 0.9, "the same second: {at}");
        let offset = s
            .rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset();
        assert!(offset.abs() < 0.6, "{offset}");
        assert_eq!(
            s.rig.worker.queue.active.as_ref().unwrap().track.duration,
            45.
        );
    }

    /// From the press to the end of the blend (or of the failure) the state always holds an
    /// item: the playing version, then the other; never none, never a third, never an output
    /// opened anew (an app takes its player away for a moment then). Six kinds of switch: ready,
    /// slow to get ready, refused, a second press, a told network change in the middle, and a
    /// press while the song still connects with its video already here.
    #[test]
    fn a_switch_always_holds_an_item() {
        // Tick and read the state each time until `done`, at most `secs` seconds.
        fn watch(
            s: &mut Setup,
            pair: (&str, &str),
            opened: usize,
            clocked: &ClockedOpener,
            secs: u64,
            mut also: impl FnMut(&mut Setup, Duration),
            done: impl Fn(&Setup) -> bool,
        ) {
            let pressed = Instant::now();
            while !done(s) {
                assert!(pressed.elapsed() < Duration::from_secs(secs), "never done");
                s.rig.worker.tick().unwrap();
                also(s, pressed.elapsed());
                let state = s.rig.state();
                let current = state
                    .current
                    .as_ref()
                    .map(|c| c.track.id.clone())
                    .unwrap_or_else(|| panic!("no item at {:?}", pressed.elapsed()));
                assert!(
                    current == pair.0 || current == pair.1,
                    "a third item: {current}"
                );
                assert_eq!(
                    clocked.opened.load(Ordering::SeqCst),
                    opened,
                    "the output opened anew"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let started = |s: &mut Setup, n: &str| {
            let (song, video) = pair_items_as(n, 30.);
            s.rig.run(Command::PlayAt(vec![song.clone()], 0));
            until_active(s, &song.track.id);
            (song.track.id.clone(), video.track.id.clone())
        };
        let none = |_: &mut Setup, _: Duration| {};
        // Ready, and slow to get ready (2 s for the link).
        for (n, slow) in [("40", 0), ("41", 2000)] {
            let (mut s, clocked) = real_time(setup());
            *s.pair.slow.lock().unwrap() = Duration::from_millis(slow);
            let (song, video) = started(&mut s, n);
            let opened = clocked.opened.load(Ordering::SeqCst);
            s.rig.run(Command::SwitchVersion);
            watch(&mut s, (&song, &video), opened, &clocked, 15, none, |s| {
                active(s) == video && s.rig.worker.switch.switching.is_none()
            });
        }
        // Refused: the song goes on, with the sentence.
        let (mut s, clocked) = real_time(setup());
        *s.pair.refuse.lock().unwrap() = Some(String::new());
        let (song, video) = started(&mut s, "42");
        let opened = clocked.opened.load(Ordering::SeqCst);
        s.rig.run(Command::SwitchVersion);
        watch(&mut s, (&song, &video), opened, &clocked, 15, none, |s| {
            s.rig.worker.switch.switching.is_none() && s.rig.state().error.is_some()
        });
        assert_eq!(active(&s), song);
        drop(s);
        // A second press while it gets ready: it lets go; the song goes on.
        let (mut s, clocked) = real_time(setup());
        *s.pair.slow.lock().unwrap() = Duration::from_millis(1000);
        let (song, video) = started(&mut s, "43");
        let opened = clocked.opened.load(Ordering::SeqCst);
        s.rig.run(Command::SwitchVersion);
        tick_for(&mut s, 200);
        s.rig.run(Command::SwitchVersion);
        let at = Instant::now();
        watch(&mut s, (&song, &video), opened, &clocked, 15, none, |_| {
            at.elapsed() > Duration::from_millis(1500)
        });
        assert_eq!(active(&s), song);
        drop(s);
        // A told network change while it gets ready: it goes on to the blend.
        let (mut s, clocked) = real_time(setup());
        *s.pair.slow.lock().unwrap() = Duration::from_millis(1000);
        let (song, video) = started(&mut s, "44");
        let opened = clocked.opened.load(Ordering::SeqCst);
        s.rig.run(Command::SwitchVersion);
        let mut told = false;
        watch(
            &mut s,
            (&song, &video),
            opened,
            &clocked,
            15,
            |_, since| {
                if !told && since > Duration::from_millis(300) {
                    crate::network::change_for_tests();
                    told = true;
                }
            },
            |s| active(s) == video && s.rig.worker.switch.switching.is_none(),
        );
        drop(s);
        // Pressed while the song still connects (a slow line), its video already here (it played
        // before): the video takes the song's place at once, waiting for its picture first on
        // the output. The state holds an item all that time.
        let _shape = crate::video::shape_lock();
        crate::video::set_shape(crate::video::Shape::Apart);
        crate::video::set_hold_for_picture(true);
        let (mut s, clocked) = real_time(setup());
        crate::sources::set_cache_dir(s.cache.path().to_path_buf());
        crate::sources::set_resolver(|_: &str, _: &str| -> Result<String> {
            anyhow::bail!("not asked: the video is here")
        });
        let (song, video) = pair_items_as("46", 30.);
        let file = crate::sources::cache_path(&video.track).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, wav(30)).unwrap();
        *s.pair.slow.lock().unwrap() = Duration::from_millis(3000);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until("the song connects", |w| w.loading.is_some());
        let opened = clocked.opened.load(Ordering::SeqCst);
        s.rig.run(Command::SwitchVersion);
        let (song_id, video_id) = (song.track.id.clone(), video.track.id.clone());
        watch(
            &mut s,
            (&song_id, &video_id),
            opened + 1,
            &clocked,
            15,
            none,
            |s| active(s) == video_id && s.rig.worker.position() > 0.5,
        );
        crate::video::set_hold_for_picture(false);
        crate::video::set_shape(crate::video::Shape::None);
    }

    /// The sound that leaves the output is at the state's place, all the time (the owner: "after
    /// a bit the track on the video becomes off sync"). A song of 60 s and its video of 80 s
    /// (a 17 s intro, a 3 s outro), the true shift kept; each sound tells its own time (and
    /// the place by sound can match it). The video plays on for 40 s (past the helper's
    /// buffer, across many parts, one part late), then 30 presses with short and long gaps (in
    /// the blend, while it gets ready), and seeks: at each moment the time in the sound heard
    /// is the place, within 60 ms.
    #[test]
    fn the_sound_heard_is_at_the_place() {
        use crate::sound_place::recording;
        let song_sound = recording(60., 81);
        let video_sound: Vec<f32> = recording(17., 82)
            .into_iter()
            .chain(song_sound.iter().copied())
            .chain(recording(3., 83))
            .collect();
        let (mut s, clocked) = real_time_alone(setup_with(Serve {
            latency: Some((20, 200)),
            ..Serve::new(told_wav(&song_sound), "audio/wav")
        }));
        videos_sound(&s, told_wav(&video_sound));
        let (mut song, mut video) = pair_items_as("70", 80.);
        song.track.duration = 60.;
        // The video's place is the song's plus 17 s (kept for the pair).
        for (item, shift, lengths) in [(&mut song, 17., (60., 80.)), (&mut video, -17., (80., 60.))]
        {
            let ids = item.track.catalogue.as_mut().unwrap();
            ids.other_shift = Some(shift);
            ids.shift_lengths = Some(lengths);
            ids.other_length = lengths.1;
        }
        let mut worst = 0f64;
        // Each step's worst: (off, the sound's time, the place); off three times in a row only
        // (a seek's first block may still leave as it was).
        let mut phases: std::collections::BTreeMap<String, (f64, f64, f64)> = Default::default();
        let mut seen: Vec<String> = vec![];
        let mut streak = 0;
        let mut check = |s: &mut Setup, what: &str| {
            s.rig.worker.tick().unwrap();
            let Some((at, sample, _)) = clocked.heard.lock().unwrap().stamps.back().copied() else {
                return;
            };
            if s.rig.worker.switch.switching.is_some() {
                return;
            }
            let position = s.rig.worker.position();
            let heard = told_time(sample) + at.elapsed().as_secs_f64();
            let off = heard - position;
            streak = if off.abs() >= 0.06 { streak + 1 } else { 0 };
            if streak < 3 {
                return;
            }
            worst = worst.max(off.abs());
            if streak == 3 && seen.len() < 12 {
                let w = &s.rig.worker;
                let playing = w.switch.playing.as_ref();
                seen.push(format!(
                    "{what}: off {off:.3}: active {:?}, heard {:?}, stretch {:?}, offset {:.3}, paused {:?}",
                    w.queue.active.as_ref().map(|i| i.track.id.clone()),
                    playing.map(|p| p.heard.clone()),
                    playing.map(|p| p.stretch_id.clone()),
                    playing.map_or(0., |p| p.control.offset()),
                    w.switch.paused.is_some(),
                ));
            }
            let phase = phases.entry(what.to_string()).or_insert((0., 0., position));
            if off.abs() > phase.0.abs() {
                *phase = (off, heard, position);
            }
        };
        // At full volume: the sound's own values tell its time.
        s.rig.run(Command::Volume(1.));
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        clocked.heard.lock().unwrap().stamping = true;
        let run = |s: &mut Setup, ms: u64, what: &str, check: &mut dyn FnMut(&mut Setup, &str)| {
            let until = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < until {
                check(s, what);
                std::thread::sleep(Duration::from_millis(7));
            }
        };
        run(&mut s, 3000, "the song", &mut check);
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                && w.switch.switching.is_none()
        });
        run(&mut s, 40_000, "the video, played on", &mut check);
        // Presses: short and long gaps.
        let gaps = [300u64, 1200, 150, 2500, 600, 90, 4000, 400, 1800, 250];
        for (n, gap) in gaps.iter().cycle().take(30).enumerate() {
            s.rig.run(Command::SwitchVersion);
            run(&mut s, *gap, &format!("press {n}"), &mut check);
            if n == 12 {
                s.rig.run(Command::Seek(20.));
            }
            if n == 24 {
                s.rig.run(Command::Seek(5.));
            }
        }
        s.rig.until("settled", |w| w.switch.switching.is_none());
        run(&mut s, 5000, "after the presses", &mut check);
        let bad: Vec<String> = phases
            .iter()
            .filter(|(_, (off, _, _))| off.abs() >= 0.06)
            .map(|(what, (off, heard, at))| {
                format!("{what}: off {off:.3} (heard {heard:.3}, place {at:.3})")
            })
            .collect();
        println!("the worst: {worst:.3} s");
        assert!(bad.is_empty(), "{}\n{}", bad.join("\n"), seen.join("\n"));
    }

    /// At another speed, the sound heard is at the state's place too (the testers: "lyrics drift
    /// when the speed is not 1x"): a streamed song that tells its own time plays at 2x, 0.75x,
    /// and 1.5x with the pitch moved, and the place never leaves the sound by more than 60 ms.
    #[test]
    fn the_sound_heard_is_at_the_place_at_other_speeds() {
        use crate::sound_place::recording;
        let song_sound = recording(60., 84);
        let video_sound: Vec<f32> = recording(17., 85)
            .into_iter()
            .chain(song_sound.iter().copied())
            .chain(recording(3., 86))
            .collect();
        let (mut s, clocked) = real_time_alone(setup_with(Serve {
            latency: Some((20, 200)),
            ..Serve::new(told_wav(&song_sound), "audio/wav")
        }));
        videos_sound(&s, told_wav(&video_sound));
        let (mut song, mut video) = pair_items_as("76", 80.);
        song.track.duration = 60.;
        for (item, shift, lengths) in [(&mut song, 17., (60., 80.)), (&mut video, -17., (80., 60.))]
        {
            let ids = item.track.catalogue.as_mut().unwrap();
            ids.other_shift = Some(shift);
            ids.shift_lengths = Some(lengths);
            ids.other_length = lengths.1;
        }
        s.rig.run(Command::Volume(1.));
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        clocked.heard.lock().unwrap().stamping = true;
        let mut bad: Vec<String> = vec![];
        let mut worst = 0f64;
        for (n, (speed, semitones, keep_pitch)) in [
            (2., 0., true),
            (0.75, 0., true),
            (1.5, 2., false),
            (2., 0., true),
            (1.25, 0., true),
            (2., 0., true),
        ]
        .into_iter()
        .enumerate()
        {
            s.rig.run(Command::Tempo(
                crate::tempo::Tempo {
                    speed,
                    semitones,
                    keep_pitch,
                },
                false,
            ));
            // Half the changes while it plays on (as a listener does), half with a seek; from
            // the fourth on, a switch to the other version (the song's video, and back).
            if n % 2 == 0 {
                s.rig.run(Command::Seek(20.));
            }
            if n >= 3 {
                s.rig.run(Command::SwitchVersion);
                s.rig.until("switched", |w| {
                    w.switch.switching.is_none() && w.switch.paused.is_none()
                });
            }
            let mut streak = 0;
            let until = Instant::now() + Duration::from_millis(5000);
            let settle = Instant::now() + Duration::from_millis(400);
            while Instant::now() < until {
                s.rig.worker.tick().unwrap();
                std::thread::sleep(Duration::from_millis(7));
                if Instant::now() < settle || s.rig.worker.switch.switching.is_some() {
                    continue;
                }
                let Some((at, sample, _)) = clocked.heard.lock().unwrap().stamps.back().copied()
                else {
                    continue;
                };
                let position = s.rig.worker.position();
                // The song's own time runs `speed` times as fast as the clock.
                let heard = told_time(sample) + at.elapsed().as_secs_f64() * speed as f64;
                let off = heard - position;
                streak = if off.abs() >= 0.08 { streak + 1 } else { 0 };
                worst = worst.max(off.abs());
                if streak >= 3 && bad.len() < 10 {
                    bad.push(format!(
                        "{speed}x (step {n}, {}): heard {heard:.3}, the place {position:.3}",
                        active(&s)
                    ));
                }
            }
        }
        println!("the worst: {worst:.3} s");
        assert!(
            bad.is_empty(),
            "{}",
            bad.join(
                "
"
            )
        );
    }

    /// A kept shift is only a first guess, checked by sound at every switch (DESIGN part 20; the
    /// owner: the song at 0:07, the video at 0:26, with a +17 s found late and used blindly). A
    /// song of 100 s; its video of 120 s has a 20 s scene in its middle (at 40 s) that the song
    /// does not have: the video is the song + 0 s before it, + 20 s after it. A +20 s is kept
    /// (found late). A late switch checks it there (it holds: the map learns a part); a switch
    /// near the start finds 0: the video at the same second, not 20 s ahead. The sound heard is
    /// at the state's place all the time.
    #[test]
    fn a_kept_shift_is_checked_at_every_switch() {
        use crate::sound_place::recording;
        let (a, b, scene) = (recording(40., 61), recording(60., 62), recording(20., 63));
        let song_sound: Vec<f32> = a.iter().chain(&b).copied().collect();
        let video_sound: Vec<f32> = a.iter().chain(&scene).chain(&b).copied().collect();
        let (mut s, clocked) = real_time_alone(setup_with(Serve {
            latency: Some((20, 200)),
            ..Serve::new(told_wav(&song_sound), "audio/wav")
        }));
        videos_sound(&s, told_wav(&video_sound));
        let (mut song, mut video) = pair_items_as("72", 120.);
        song.track.duration = 100.;
        for (item, shift, lengths) in [
            (&mut song, 20., (100., 120.)),
            (&mut video, -20., (120., 100.)),
        ] {
            let ids = item.track.catalogue.as_mut().unwrap();
            ids.other_shift = Some(shift);
            ids.shift_lengths = Some(lengths);
            ids.other_length = lengths.1;
        }
        let mut bad: Vec<String> = vec![];
        // Off three times in a row (a seek's first block may still leave as it was).
        let mut streak = 0;
        let mut check = |s: &mut Setup, what: &str| {
            s.rig.worker.tick().unwrap();
            let Some((at, sample, other)) = clocked.heard.lock().unwrap().stamps.back().copied()
            else {
                return;
            };
            if s.rig.worker.switch.switching.is_some() {
                return;
            }
            let position = s.rig.worker.position();
            let heard = told_time(sample) + at.elapsed().as_secs_f64();
            streak = if (heard - position).abs() >= 0.06 {
                streak + 1
            } else {
                0
            };
            if streak >= 3 && bad.len() < 10 {
                let right = other.map(|o| told_time(o) + at.elapsed().as_secs_f64());
                bad.push(format!(
                    "{what}: heard {heard:.3} (the other side says {right:?}), the place {position:.3}"
                ));
            }
        };
        let run = |s: &mut Setup, ms: u64, what: &str, check: &mut dyn FnMut(&mut Setup, &str)| {
            let until = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < until {
                check(s, what);
                std::thread::sleep(Duration::from_millis(7));
            }
        };
        let switch_to = |s: &mut Setup, id: &str| {
            s.rig.run(Command::SwitchVersion);
            s.rig.until(id, |w| {
                w.queue.active.as_ref().is_some_and(|i| i.track.id == id)
                    && w.switch.switching.is_none()
            });
        };
        s.rig.run(Command::Volume(1.));
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        clocked.heard.lock().unwrap().stamping = true;
        run(&mut s, 2000, "the song's start", &mut check);
        // Late in the song: the kept +20 s holds there.
        s.rig.run(Command::Seek(70.));
        run(&mut s, 9000, "the song, late", &mut check);
        let late = s.rig.worker.position();
        switch_to(&mut s, &video.track.id);
        let on_video = s.rig.worker.position();
        assert!(
            (on_video - late - 20.).abs() < 1.5,
            "late: the song's {late:.1} is the video's {on_video:.1} (+20 s)"
        );
        run(&mut s, 3000, "the video, late", &mut check);
        switch_to(&mut s, &song.track.id);
        run(&mut s, 2000, "the song again", &mut check);
        // Near the start: the video at the same second, not 20 s ahead.
        s.rig.run(Command::Seek(1.));
        run(&mut s, 9000, "the song, early", &mut check);
        let early = s.rig.worker.position();
        switch_to(&mut s, &video.track.id);
        let on_video = s.rig.worker.position();
        assert!(
            (on_video - early).abs() < 1.5,
            "early: the song's {early:.1} is the video's {on_video:.1} (the same second)"
        );
        run(&mut s, 3000, "the video, early", &mut check);
        let parts = s
            .rig
            .worker
            .queue
            .active
            .as_ref()
            .unwrap()
            .track
            .catalogue
            .as_ref()
            .unwrap()
            .shift_parts
            .clone();
        assert!(
            parts.iter().any(|p| p.shift.abs() < 0.05 && p.from < 10.)
                && parts
                    .iter()
                    .any(|p| (p.shift - 20.).abs() < 0.05 && p.to > 70. && p.from < 79.),
            "the map: a part +0 s early, a part +20 s late: {parts:?}"
        );
        // Back, and late again: each from the map, checked.
        switch_to(&mut s, &song.track.id);
        run(&mut s, 2000, "the song, early again", &mut check);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The owner: "constantly swappin between audio / video breaks it". A song of 150 s and its
    /// video with a 13.474 s intro of its own, the shift known only as an old single kept one.
    /// 20 s of play, then 40 presses 1 to 3 s apart (some in the blend, some while the other
    /// gets ready), then 20 s. All the time (out of a switch): the sound heard is at the state's
    /// place, and the song's time (the video's place minus 13.474 s) runs on with the clock, so
    /// each switch landed on the other version's right place: within 60 ms.
    #[test]
    fn quick_presses_keep_the_place() {
        use crate::sound_place::recording;
        const SHIFT: f64 = 13.474;
        let song_sound = recording(150., 111);
        let video_sound: Vec<f32> = recording(SHIFT, 112)
            .into_iter()
            .chain(song_sound.iter().copied())
            .chain(recording(3., 113))
            .collect();
        let video_length = video_sound.len() as f64 / 8000.;
        let (mut s, clocked) = real_time_alone(setup_with(Serve {
            latency: Some((20, 200)),
            ..Serve::new(told_wav(&song_sound), "audio/wav")
        }));
        videos_sound(&s, told_wav(&video_sound));
        let (mut song, mut video) = pair_items_as("77", video_length);
        song.track.duration = 150.;
        for (item, shift, lengths) in [
            (&mut song, SHIFT, (150., video_length)),
            (&mut video, -SHIFT, (video_length, 150.)),
        ] {
            let ids = item.track.catalogue.as_mut().unwrap();
            ids.other_shift = Some(shift);
            ids.shift_lengths = Some(lengths);
            ids.other_length = lengths.1;
        }
        let video_id = video.track.id.clone();
        let began = Instant::now();
        // The song's time minus the clock: the same all along.
        let mut base = None::<f64>;
        let mut worst = 0f64;
        let (mut bad, mut streaks) = (Vec::<String>::new(), (0, 0));
        // The last moment a switch was on its way (its last blend block may still be the
        // newest that left), and the start.
        let mut switched = Instant::now() + Duration::from_secs(1);
        let mut check = |s: &mut Setup, what: &str| {
            s.rig.worker.tick().unwrap();
            if s.rig.worker.switch.switching.is_some() {
                streaks = (0, 0);
                switched = Instant::now();
                return;
            }
            if switched.elapsed() < Duration::from_millis(60) || Instant::now() < switched {
                return;
            }
            let Some((at, sample, _)) = clocked.heard.lock().unwrap().stamps.back().copied() else {
                return;
            };
            // Silence (nothing playing yet) says no time.
            if sample == 0. {
                return;
            }
            let position = s.rig.worker.position();
            let on_video = s
                .rig
                .worker
                .queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video_id);
            let heard = told_time(sample) + at.elapsed().as_secs_f64();
            // The song's time from the sound itself (exact), against the clock: from one check
            // to the next (across a switch: where it landed) it never jumps.
            let song_time = heard - if on_video { SHIFT } else { 0. };
            let lead = song_time - began.elapsed().as_secs_f64();
            let jump = base.replace(lead).map_or(0., |before| lead - before);
            worst = worst.max(jump.abs());
            streaks.0 = if (heard - position).abs() >= 0.06 {
                streaks.0 + 1
            } else {
                0
            };
            if (streaks.0 == 3 || jump.abs() >= 0.06) && bad.len() < 12 {
                bad.push(format!(
                    "{what}: heard {heard:.3}, the place {position:.3} ({}), the song's time jumped {jump:.3}",
                    if on_video { "video" } else { "song" },
                ));
            }
        };
        let run = |s: &mut Setup, ms: u64, what: &str, check: &mut dyn FnMut(&mut Setup, &str)| {
            let until = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < until {
                check(s, what);
                std::thread::sleep(Duration::from_millis(7));
            }
        };
        s.rig.run(Command::Volume(1.));
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        clocked.heard.lock().unwrap().stamping = true;
        run(&mut s, 20_000, "the song", &mut check);
        let gaps = [1000u64, 2000, 1500, 3000, 1200, 1800, 1000, 2500];
        for (n, gap) in gaps.iter().cycle().take(40).enumerate() {
            s.rig.run(Command::SwitchVersion);
            run(&mut s, *gap, &format!("press {n}"), &mut check);
        }
        run(&mut s, 20_000, "after the presses", &mut check);
        println!("the song's time, the biggest jump: {worst:.3} s");
        assert!(
            bad.is_empty(),
            "{}",
            bad.join(
                "
"
            )
        );
    }

    /// DESIGN part 21: the video is 22 s longer than its song (a 2 s intro, and a last scene of
    /// 20 s after the song's end). A press on "Song" 10 s before the video's end: no switch; the
    /// video plays on (its place true, nothing restarts), the state says why; then the video
    /// ends and the queue goes on as after any item. A press on "Song" 2 s before the song's end
    /// place: a switch (the song has those 2 s; only the last second is refused, where it would
    /// end at once); the song plays them, then the queue goes on (the press 1 s after a seek to
    /// 59 s: at 60 s of the video, the song's 58 s).
    #[test]
    fn a_press_where_the_song_has_ended_does_not_switch() {
        use crate::sound_place::recording;
        let song_sound = recording(60., 121);
        let video_sound: Vec<f32> = recording(2., 122)
            .into_iter()
            .chain(song_sound.iter().copied())
            .chain(recording(20., 123))
            .collect();
        for (n, at, switches) in [("78", 72., false), ("79", 59., true)] {
            let (mut s, _clocked) =
                real_time_alone(setup_with(Serve::new(told_wav(&song_sound), "audio/wav")));
            videos_sound(&s, told_wav(&video_sound));
            let (mut song, mut video) = pair_items_as(n, 82.);
            song.track.duration = 60.;
            for (item, shift, lengths) in
                [(&mut song, 2., (60., 82.)), (&mut video, -2., (82., 60.))]
            {
                let ids = item.track.catalogue.as_mut().unwrap();
                ids.other_shift = Some(shift);
                ids.shift_lengths = Some(lengths);
                ids.other_length = lengths.1;
            }
            let mut list = vec![video.clone()];
            list.extend(s.rig.items(&["next"]));
            s.rig.run(Command::PlayAt(list, 0));
            until_active(&mut s, &video.track.id);
            s.rig.run(Command::Seek(at));
            tick_for(&mut s, 1000);
            s.rig.run(Command::SwitchVersion);
            if switches {
                // The song's last 2 s, then the next item; no sentence, never from 0:00.
                wait_for(&mut s, 20, "the song", |w| {
                    w.queue
                        .active
                        .as_ref()
                        .is_some_and(|i| i.track.id == song.track.id)
                });
                let place = s.rig.worker.position();
                assert!(place > 55., "the song near its end: {place}");
                wait_for(&mut s, 20, "the next item", |w| {
                    w.queue
                        .active
                        .as_ref()
                        .is_some_and(|i| i.track.id == "next")
                });
                assert!(s.rig.state().error.is_none());
                continue;
            }
            tick_for(&mut s, 1500);
            let state = s.rig.state();
            assert_eq!(active(&s), video.track.id, "no switch");
            assert!(s.rig.worker.switch.switching.is_none());
            assert_eq!(
                state.error.as_deref(),
                Some("The song ends before this place. The video plays on.")
            );
            assert_eq!(state.error_kind, ErrorKind::Source);
            assert!(state.playing);
            assert!(
                (state.position - (at + 2.5)).abs() < 0.6,
                "the video played on: {}",
                state.position
            );
            // To its end, then the queue goes on.
            wait_for(&mut s, 20, "the next item", |w| {
                assert!(
                    w.queue
                        .active
                        .as_ref()
                        .is_none_or(|a| a.track.id != song.track.id),
                    "never the song"
                );
                w.queue
                    .active
                    .as_ref()
                    .is_some_and(|i| i.track.id == "next")
            });
            drop(s);
        }
    }

    /// DESIGN part 21 rule 3: a scene of 20 s in the video's middle (at 40 s). A press inside it
    /// (where no check can find the song) puts the song where it goes on after the scene (its
    /// 40 s), never before; a press back right after puts the video on from where it was, never
    /// backwards.
    #[test]
    fn a_press_in_a_scene_goes_on_after_it() {
        use crate::model::ShiftPart;
        use crate::sound_place::recording;
        let (a, b, scene) = (
            recording(40., 124),
            recording(60., 125),
            recording(20., 126),
        );
        let song_sound: Vec<f32> = a.iter().chain(&b).copied().collect();
        let video_sound: Vec<f32> = a.iter().chain(&scene).chain(&b).copied().collect();
        let (mut s, _clocked) =
            real_time_alone(setup_with(Serve::new(told_wav(&song_sound), "audio/wav")));
        videos_sound(&s, told_wav(&video_sound));
        let (mut song, mut video) = pair_items_as("80", 120.);
        song.track.duration = 100.;
        let parts = vec![
            ShiftPart {
                from: 0.,
                to: 40.,
                shift: 0.,
            },
            ShiftPart {
                from: 40.,
                to: 100.,
                shift: 20.,
            },
        ];
        for (item, shift, lengths) in [
            (&mut song, 20., (100., 120.)),
            (&mut video, -20., (120., 100.)),
        ] {
            let ids = item.track.catalogue.as_mut().unwrap();
            ids.other_shift = Some(shift);
            ids.shift_lengths = Some(lengths);
            ids.other_length = lengths.1;
            ids.shift_parts = parts.clone();
        }
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        until_active(&mut s, &video.track.id);
        s.rig.run(Command::Seek(52.));
        tick_for(&mut s, 500);
        s.rig.run(Command::SwitchVersion);
        wait_for(&mut s, 20, "the song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == song.track.id)
                && w.switch.switching.is_none()
        });
        let place = s.rig.worker.position();
        assert!(
            (40. ..41.5).contains(&place),
            "the song goes on after the scene: {place}"
        );
        let before = 52.5;
        s.rig.run(Command::SwitchVersion);
        wait_for(&mut s, 20, "the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                && w.switch.switching.is_none()
        });
        let place = s.rig.worker.position();
        assert!(place >= before, "never backwards: {place}");
        assert!(s.rig.state().error.is_none());
    }

    /// Wait (ticking) until `done`, at most `seconds`.
    fn wait_for(s: &mut Setup, seconds: u64, what: &str, done: impl Fn(&Worker) -> bool) {
        let until = Instant::now() + Duration::from_secs(seconds);
        while !done(&s.rig.worker) {
            assert!(Instant::now() < until, "timed out: {what}");
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        s.rig.worker.tick().unwrap();
    }

    /// The lyrics' clock of the playing item now: (place, lyrics_shift, lyrics_timed).
    fn lyrics_clock(s: &mut Setup) -> (f64, f64, bool) {
        s.rig.worker.tick().unwrap();
        let state = s.rig.state();
        (state.position, state.lyrics_shift, state.lyrics_timed)
    }

    /// A song of 60 s and its video of 80 s (a 17 s intro of its own, a 3 s outro), made-up
    /// sounds: their pair items (`n`), the song's length and the video's song length set.
    fn intro_pair(n: &str) -> (Setup, ClockedOpener, QueueItem, QueueItem) {
        intro_pair_at(n, Some((20, 200)))
    }

    /// `intro_pair`, its server answering after `latency` (ms; `None`: at once).
    fn intro_pair_at(
        n: &str,
        latency: Option<(u64, u64)>,
    ) -> (Setup, ClockedOpener, QueueItem, QueueItem) {
        use crate::sound_place::recording;
        let song_sound = recording(60., 91);
        let video_sound: Vec<f32> = recording(17., 92)
            .into_iter()
            .chain(song_sound.iter().copied())
            .chain(recording(3., 93))
            .collect();
        let (s, clocked) = real_time_alone(setup_with(Serve {
            latency,
            ..Serve::new(told_wav(&song_sound), "audio/wav")
        }));
        videos_sound(&s, told_wav(&video_sound));
        let (mut song, mut video) = pair_items_as(n, 80.);
        song.track.duration = 60.;
        video.track.catalogue.as_mut().unwrap().other_length = 60.;
        (s, clocked, song, video)
    }

    /// A video's lyrics follow its song (DESIGN part 20). Until the background check finds the
    /// place (the song is heard in the video only after its own 17 s intro), the lyrics have no
    /// lit line; then `lyrics_shift` is -17 (the song's time is the video's - 17 s). It stays
    /// right after a switch to the song (0) and back (-17), and after a start of the app;
    /// `seek_lyrics` lands on the video's place for a time of the song.
    #[test]
    fn a_videos_lyrics_follow_its_song() {
        // The two sounds come at once (as a fast line, or kept on the device).
        let (mut s, _clocked, song, video) = intro_pair_at("74", None);
        let asked_before = s.served.lock().unwrap().len();
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        until_active(&mut s, &video.track.id);
        // The whole map from the two sounds: lit within seconds, not after the intro.
        wait_for(&mut s, 8, "the place found within seconds", |w| {
            w.lyrics_now(w.queue.active.as_ref(), w.position()).1
        });
        let (found_at, shift, _) = lyrics_clock(&mut s);
        let bytes: u64 = s.served.lock().unwrap()[asked_before..]
            .iter()
            .map(|r| match r.range {
                Some((from, Some(to))) => to + 1 - from,
                _ => 0,
            })
            .sum();
        println!(
            "found at {found_at:.1} s of the video; {} KB asked of the song's server",
            bytes / 1024
        );
        assert!(
            (shift + 17.).abs() < 0.05,
            "the song is the video - 17 s: {shift}"
        );
        assert!(found_at < 8., "within seconds of the start: {found_at}");
        // From then on it never goes off (40 s of play).
        let until = Instant::now() + Duration::from_secs(40);
        while Instant::now() < until {
            let (place, shift, timed) = lyrics_clock(&mut s);
            assert!(timed, "off at {place}");
            if place > 18. {
                assert!((shift + 17.).abs() < 0.05, "{shift} at {place}");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let check = s.rig.worker.lyrics.check.as_ref().unwrap();
        println!(
            "the check's cost: {} open, {:.1} s of the song read, {} checks, {} requests to the song's server, {} links asked",
            check.shared.opens.load(Ordering::SeqCst),
            check.shared.read_ms.load(Ordering::SeqCst) as f64 / 1000.,
            check.shared.checks.load(Ordering::SeqCst),
            s.served.lock().unwrap().len() - asked_before,
            s.pair.given.load(Ordering::SeqCst),
        );
        // Kept for the pair, on the video now playing.
        let kept = s
            .rig
            .worker
            .queue
            .active
            .as_ref()
            .unwrap()
            .track
            .catalogue
            .clone()
            .unwrap();
        assert!(
            kept.shift_parts
                .iter()
                .any(|p| (p.shift - 17.).abs() < 0.05)
        );
        // A tap on the line at the song's 30 s: the video's 47 s.
        s.rig.run(Command::SeekLyrics(30.));
        let (place, ..) = lyrics_clock(&mut s);
        assert!((place - 47.).abs() < 0.3, "the video's 47 s: {place}");
        // Not covered by the map there yet: no lit line until the check finds it again.
        wait_for(&mut s, 20, "found again after the seek", |w| {
            w.lyrics_now(w.queue.active.as_ref(), w.position()).1
        });
        let (place, shift, _) = lyrics_clock(&mut s);
        assert!((shift + 17.).abs() < 0.05, "{shift} at {place}");
        // To the song: its own clock.
        tick_for(&mut s, 2000);
        let (on_video, ..) = lyrics_clock(&mut s);
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == song.track.id)
                && w.switch.switching.is_none()
        });
        let (place, shift, timed) = lyrics_clock(&mut s);
        assert!(timed && shift == 0., "a song: shift 0 ({shift} {timed})");
        assert!(
            place > on_video - 17. && place < on_video - 17. + 12.,
            "the song's place: {place} (the video was at {on_video})"
        );
        // Back to the video: -17 again at once.
        tick_for(&mut s, 2000);
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                && w.switch.switching.is_none()
        });
        let (place, shift, timed) = lyrics_clock(&mut s);
        assert!(
            timed && (shift + 17.).abs() < 0.05,
            "back on the video: {shift} {timed} at {place}"
        );
        // Played on (the check grows the map), then a start of the app.
        tick_for(&mut s, 8000);
        let (before, ..) = lyrics_clock(&mut s);
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        let library = s.rig.worker.library.clone();
        let mut again = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(super::super::tests::FakeOpener::with(
                &["Speakers"],
                Some("Speakers"),
            )),
        );
        again.stream_opener = s.rig.worker.stream_opener.clone();
        s.rig.worker = again;
        let (place, shift, timed) = lyrics_clock(&mut s);
        assert!(
            (place - before).abs() < 1.,
            "the place kept: {place} {before}"
        );
        assert!(
            timed && (shift + 17.).abs() < 0.05,
            "after a start: {shift} {timed}"
        );
    }

    /// Low data mode: no background check (the song is not on this device); the lyrics of the
    /// video have no lit line until a switch finds the place.
    #[test]
    fn low_data_mode_finds_the_lyrics_place_only_at_a_switch() {
        let _quality = crate::video_quality::test_lock();
        let (mut s, _clocked, song, video) = intro_pair("75");
        crate::video_quality::set_low_data(&s.rig.worker.library, true).unwrap();
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        until_active(&mut s, &video.track.id);
        s.rig.run(Command::Seek(30.));
        tick_for(&mut s, 10_000);
        let (_, _, timed) = lyrics_clock(&mut s);
        let asked = s.served.lock().unwrap().len();
        let checked = s.rig.worker.lyrics.check.is_some();
        // At a switch: found by sound.
        s.rig.run(Command::SwitchVersion);
        wait_for(&mut s, 30, "the song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == song.track.id)
                && w.switch.switching.is_none()
        });
        tick_for(&mut s, 1000);
        s.rig.run(Command::SwitchVersion);
        wait_for(&mut s, 30, "the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                && w.switch.switching.is_none()
        });
        let after = lyrics_clock(&mut s);
        crate::video_quality::set_low_data(&s.rig.worker.library, false).unwrap();
        assert!(!checked, "no background check");
        assert_eq!(
            asked, 0,
            "nothing asked of the song's server before the switch"
        );
        assert!(!timed, "no lit line while not known");
        assert!(
            after.2 && (after.1 + 17.).abs() < 0.05,
            "found at the switch: {after:?}"
        );
    }

    /// A scene of 20 s in the video's middle (at 40 s) that the song does not have (DESIGN part
    /// 20, point 4): the check finds +0 before it; in the scene the lit line stays where it was;
    /// after it the check finds the new place (the song is the video - 20 s).
    #[test]
    fn the_lyrics_follow_across_a_scene() {
        use crate::sound_place::recording;
        let (a, b, scene) = (recording(40., 94), recording(60., 95), recording(20., 96));
        let song_sound: Vec<f32> = a.iter().chain(&b).copied().collect();
        let video_sound: Vec<f32> = a.iter().chain(&scene).chain(&b).copied().collect();
        let (mut s, _clocked) = real_time_alone(setup_with(Serve {
            latency: Some((20, 200)),
            ..Serve::new(told_wav(&song_sound), "audio/wav")
        }));
        videos_sound(&s, told_wav(&video_sound));
        let (_, mut video) = pair_items_as("76", 120.);
        video.track.catalogue.as_mut().unwrap().other_length = 100.;
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        until_active(&mut s, &video.track.id);
        s.rig.run(Command::Seek(8.));
        let until = Instant::now() + Duration::from_secs(25);
        while !s
            .rig
            .worker
            .lyrics_now(s.rig.worker.queue.active.as_ref(), s.rig.worker.position())
            .1
        {
            let w = &s.rig.worker;
            assert!(
                Instant::now() < until,
                "not found before the scene: at {:.1}, check {:?}",
                w.position(),
                w.lyrics.check.as_ref().map(|c| (
                    c.shared.opens.load(Ordering::SeqCst),
                    c.shared.read_ms.load(Ordering::SeqCst),
                    c.shared.checks.load(Ordering::SeqCst),
                    c.shared.active.load(Ordering::SeqCst),
                ))
            );
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        // Played on a little: the next checks (the song's copy is read by now) keep it covered.
        tick_for(&mut s, 5000);
        let (place, shift, timed) = lyrics_clock(&mut s);
        assert!(
            timed && shift.abs() < 0.05 && place < 40.,
            "+0 before the scene: {shift} {timed} at {place}"
        );
        // In the scene: the line held (the song's time stays put, near the scene's start).
        wait_for(&mut s, 30, "in the scene", |w| w.position() > 50.);
        let mut held = vec![];
        while s.rig.worker.position() < 58. {
            let (place, shift, timed) = lyrics_clock(&mut s);
            assert!(timed, "held, not unlit, at {place}");
            held.push(place + shift);
            std::thread::sleep(Duration::from_millis(200));
        }
        let (low, high) = held
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
        assert!(
            high - low < 0.01 && (40. ..46.).contains(&low),
            "held at {low}..{high}"
        );
        // After the scene: the new place.
        wait_for(&mut s, 30, "after the scene", |w| w.position() > 76.);
        let (place, shift, timed) = lyrics_clock(&mut s);
        assert!(
            timed && (shift + 20.).abs() < 0.05,
            "-20 after the scene: {shift} at {place}"
        );
    }

    /// The way back from Video (the tester, "THIS IS FOR": "When I switch to Video, the button
    /// to toggle back to cover art disappears"): the video was seen first in a list that does
    /// not name its song (a search result). After each kind of switch (the blend, paused, while
    /// the song connects), after a seek, after the state ticks on, and after a start of the app
    /// with the video playing, the video's other version is its song.
    #[test]
    fn a_video_reached_from_its_song_keeps_the_way_back() {
        let way_back = |s: &mut Setup| {
            s.rig.worker.tick().unwrap();
            let state = s.rig.state();
            state
                .current
                .as_ref()
                .and_then(|c| video::other_version(&c.track))
                .map(|o| o.id)
        };
        for (n, kind) in [("90", "blend"), ("91", "paused"), ("92", "connecting")] {
            let (mut s, _output) = real_time(setup());
            let (song, video) = pair_items_as(n, 30.);
            // A search result: the video with no song named.
            let mut listed = crate::catalogue::CatalogueVideo {
                source: song_source(&song.track),
                id: format!("v{n}"),
                title: "Girls (Official Video)".into(),
                duration: 30.,
                ..Default::default()
            };
            listed.song_id.clear();
            crate::catalogue::remember(&[], &[listed]);
            match kind {
                "connecting" => {
                    *s.pair.call.lock().unwrap() = Duration::from_millis(800);
                    s.rig.run(Command::PlayAt(vec![song.clone()], 0));
                    s.rig.run(Command::SwitchVersion);
                }
                "paused" => {
                    s.rig.run(Command::PlayAt(vec![song.clone()], 0));
                    until_active(&mut s, &song.track.id);
                    tick_for(&mut s, 500);
                    s.rig.run(Command::Toggle);
                    s.rig.run(Command::SwitchVersion);
                    s.rig.run(Command::Toggle);
                }
                _ => {
                    s.rig.run(Command::PlayAt(vec![song.clone()], 0));
                    until_active(&mut s, &song.track.id);
                    tick_for(&mut s, 500);
                    s.rig.run(Command::SwitchVersion);
                }
            }
            wait_for(&mut s, 15, "the video", |w| {
                w.queue
                    .active
                    .as_ref()
                    .is_some_and(|i| i.track.id == video.track.id)
                    && w.switch.switching.is_none()
            });
            assert_eq!(
                way_back(&mut s),
                Some(song.track.id.clone()),
                "{kind}: after the switch"
            );
            s.rig.run(Command::Seek(5.));
            tick_for(&mut s, 300);
            assert_eq!(
                way_back(&mut s),
                Some(song.track.id.clone()),
                "{kind}: after a seek"
            );
            if kind == "blend" {
                // The state ticks on (30 s): the pair lookups, the details, the lyrics' check.
                let until = Instant::now() + Duration::from_secs(30);
                while Instant::now() < until {
                    assert_eq!(
                        way_back(&mut s),
                        Some(song.track.id.clone()),
                        "{kind}: ticking"
                    );
                    std::thread::sleep(Duration::from_millis(50));
                }
                // A start of the app with the video playing.
                assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
                let library = s.rig.worker.library.clone();
                let mut again = Worker::new(
                    library,
                    Arc::new(Mutex::new(PlaybackState::default())),
                    Settings::default(),
                    Box::new(super::super::tests::FakeOpener::with(
                        &["Speakers"],
                        Some("Speakers"),
                    )),
                );
                again.stream_opener = s.rig.worker.stream_opener.clone();
                s.rig.worker = again;
                assert_eq!(
                    way_back(&mut s),
                    Some(song.track.id.clone()),
                    "after a start of the app"
                );
                // The same video started directly later, from the list: the pair kept.
                let mut fresh = crate::catalogue::video_track(&crate::catalogue::CatalogueVideo {
                    source: song_source(&song.track),
                    id: format!("v{n}"),
                    title: "Girls (Official Video)".into(),
                    duration: 30.,
                    ..Default::default()
                });
                fresh.catalogue.as_mut().unwrap().song_id.clear();
                s.rig.run(Command::PlayAt(
                    vec![QueueItem {
                        track: fresh.into(),
                        reason: "Search".into(),
                    }],
                    0,
                ));
                s.rig.until("the video", |w| {
                    w.queue
                        .active
                        .as_ref()
                        .is_some_and(|i| i.track.id == video.track.id)
                });
                assert_eq!(
                    way_back(&mut s),
                    Some(song.track.id.clone()),
                    "started directly"
                );
            }
            drop(s);
        }
    }

    /// The source of a catalogue track, for a list's entry.
    fn song_source(track: &Track) -> crate::catalogue::ItemSource {
        let (id, _) = track.source().unwrap();
        crate::catalogue::ItemSource {
            id: id.to_string(),
            name: "Pretend Videos".into(),
            mark: None,
            kind: crate::catalogue::SourceKind::Catalogue,
        }
    }

    /// A press while it gets ready lets it go: the song never stopped; nothing restarts.
    #[test]
    fn a_second_press_before_ready_lets_it_go() {
        let (mut s, _output) = real_time(setup());
        *s.pair.slow.lock().unwrap() = Duration::from_millis(500);
        let (song, video) = pair_items_as("21", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let output = Arc::as_ptr(s.rig.worker.sink.as_ref().unwrap());
        s.rig.run(Command::SwitchVersion);
        assert!(s.rig.worker.switch.switching.is_some());
        s.rig.run(Command::SwitchVersion);
        assert!(s.rig.worker.switch.switching.is_none());
        assert_eq!(s.rig.state().switch, SwitchState::None);
        tick_for(&mut s, 800);
        assert_eq!(active(&s), song.track.id);
        assert_ne!(active(&s), video.track.id);
        assert!(s.rig.state().playing && s.rig.state().error.is_none());
        assert_eq!(
            Arc::as_ptr(s.rig.worker.sink.as_ref().unwrap()),
            output,
            "the same output, on"
        );
    }

    /// A press in the blend turns it round: it ends on the song again.
    #[test]
    fn a_second_press_in_the_blend_blends_back() {
        let (mut s, clocked) = real_time(setup());
        // A long blend (2 s), to press in it.
        s.rig.worker.switch.blend = Some(2.);
        let (song, video) = pair_items_as("22", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let opened = clocked.opened.load(Ordering::SeqCst);
        s.rig.run(Command::SwitchVersion);
        s.rig
            .until("the blend", |w| w.switch_now().0 == SwitchState::Blending);
        tick_for(&mut s, 300);
        s.rig.run(Command::SwitchVersion);
        assert_eq!(
            s.rig.state().switch,
            SwitchState::Blending,
            "it blends back"
        );
        s.rig.until("back", |w| w.switch.switching.is_none());
        tick_for(&mut s, 100);
        assert_eq!(active(&s), song.track.id);
        assert_ne!(active(&s), video.track.id);
        assert_eq!(clocked.opened.load(Ordering::SeqCst), opened, "no reopen");
        assert!(s.rig.state().playing);
    }

    /// The other version refused: the song goes on untouched, and one plain sentence shows
    /// (the source's own, else one that names the source), as the source's kind, not counted
    /// toward the stop after failures.
    #[test]
    fn a_refused_version_leaves_the_playing_one_alone() {
        let (mut s, _output) = real_time(setup());
        let (song, video) = pair_items_as("23", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let output = Arc::as_ptr(s.rig.worker.sink.as_ref().unwrap());
        for (refusal, sentence) in [
            ("Not in your country.", "Not in your country."),
            ("", "Pretend Videos could not start the video."),
        ] {
            *s.pair.refuse.lock().unwrap() = Some(refusal.into());
            s.rig.run(Command::SwitchVersion);
            s.rig.until("the sentence", |w| {
                w.state.lock().unwrap().error.is_some() && w.switch.switching.is_none()
            });
            s.rig.worker.tick().unwrap();
            let state = s.rig.state();
            assert_eq!(state.error.as_deref(), Some(sentence));
            assert_eq!(state.error_kind, ErrorKind::Source);
            assert!(state.playing);
            assert_eq!(active(&s), song.track.id);
            assert_ne!(active(&s), video.track.id);
            assert_eq!(s.rig.worker.outside.failures, 0, "not a failure in a row");
            assert_eq!(
                Arc::as_ptr(s.rig.worker.sink.as_ref().unwrap()),
                output,
                "the same output, on"
            );
            s.rig.worker.state.lock().unwrap().error = None;
        }
    }

    #[test]
    fn get_ready_is_dropped_when_the_listener_skips_immediately() {
        let (mut s, _output) = real_time(setup());
        s.rig.worker.switch.links = Some(s.links.clone());
        let (song, _) = pair_items_as("skip-ready", 30.);
        let next = s.rig.items(&["next"]).remove(0);
        s.rig.run(Command::Play(vec![song.clone(), next]));
        until_active(&mut s, &song.track.id);
        s.rig.run(Command::ReadyOther);
        assert!(s.rig.worker.switch.ready_pending.is_some());
        s.rig.run(Command::Next);
        until_active(&mut s, "next");
        assert!(s.rig.worker.switch.ready_pending.is_none());
        assert_eq!(s.pair.given.load(Ordering::SeqCst), 0);
    }

    /// "Get ready": one request for the playing item's other version, none for an item that
    /// is not playing; the press then uses the link (no second request).
    #[test]
    fn getting_ready_asks_once_for_the_playing_item_only() {
        let (mut s, _output) = real_time(setup());
        s.rig.worker.switch.links = Some(s.links.clone());
        let (song, video) = pair_items_as("24", 30.);
        let (next, _) = pair_items_as("25", 30.);
        // Nothing plays: nothing is asked.
        s.rig.run(Command::ReadyOther);
        s.rig
            .run(Command::PlayAt(vec![song.clone(), next.clone()], 0));
        until_active(&mut s, &song.track.id);
        // Paused: nothing is asked.
        s.rig.run(Command::Toggle);
        s.rig.run(Command::ReadyOther);
        tick_for(&mut s, 100);
        assert_eq!(s.pair.given.load(Ordering::SeqCst), 0);
        s.rig.run(Command::Toggle);
        s.rig.run(Command::ReadyOther);
        s.rig.run(Command::ReadyOther);
        let pair = s.pair.clone();
        s.rig
            .until("the link", move |_| pair.given.load(Ordering::SeqCst) == 1);
        tick_for(&mut s, 100);
        assert_eq!(s.pair.given.load(Ordering::SeqCst), 1, "one request");
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        assert_eq!(
            s.pair.given.load(Ordering::SeqCst),
            1,
            "the press used the link got ready (and the next song's was never asked)"
        );
    }

    /// "Get ready" for a song's video keeps the video's picture link too (its source's one
    /// answer carries it): the app can make its picture engine ready before the press, and no
    /// request more is made for it.
    #[test]
    fn get_ready_keeps_the_videos_picture_link() {
        let _shape = video::shape_lock();
        video::set_shape(video::Shape::Apart);
        let (mut s, _output) = real_time(setup());
        s.rig.worker.switch.links = Some(s.links.clone());
        let (song, _) = pair_items_as("29", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let other = video::other_version(&song.track).unwrap();
        assert!(
            video::picture_for(&other).is_none(),
            "nothing before get ready"
        );
        s.rig.run(Command::ReadyOther);
        // The fake increments given before it returns its answer. Wait until
        // the player has actually stored the link, then check the request count.
        s.rig
            .until("the picture link", |_| video::picture_for(&other).is_some());
        let picture = video::picture_for(&other).expect("its picture link");
        assert!(picture.url.contains("/picture/v29"), "{}", picture.url);
        tick_for(&mut s, 100);
        assert_eq!(s.pair.given.load(Ordering::SeqCst), 1, "one request");
        video::set_shape(video::Shape::None);
    }

    /// A press turned round at once, then a press again: the link got ready serves both (the
    /// source is not asked again for a link it gave a moment ago).
    #[test]
    fn a_second_press_reuses_the_link_got_ready() {
        let (mut s, _output) = real_time(setup());
        s.rig.worker.switch.links = Some(s.links.clone());
        let (song, video) = pair_items_as("28", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.run(Command::ReadyOther);
        let pair = s.pair.clone();
        s.rig
            .until("the link", move |_| pair.given.load(Ordering::SeqCst) == 1);
        s.rig.run(Command::SwitchVersion);
        s.rig.run(Command::SwitchVersion);
        assert!(s.rig.worker.switch.switching.is_none(), "turned round");
        tick_for(&mut s, 200);
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        assert_eq!(
            s.pair.given.load(Ordering::SeqCst),
            1,
            "one request for both presses"
        );
    }

    /// The kbps beside the format is the heard version's: the song's link's, the video's sound
    /// part's once the video is heard, and the song's again after a switch back.
    #[test]
    fn a_switch_changes_the_kbps() {
        let (mut s, _output) = real_time(setup());
        *s.pair.kbps.lock().unwrap() = (Some(160), Some(132));
        let (song, video) = pair_items_as("170", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        tick_for(&mut s, 50);
        assert_eq!(s.rig.state().bitrate, Some(160));
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        tick_for(&mut s, 50);
        let state = s.rig.state();
        assert_eq!(state.bitrate, Some(132), "the video's sound part's");
        assert_eq!(
            state.current.unwrap().track.bitrate,
            132,
            "kept on the video"
        );
        tick_for(&mut s, 200);
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &song.track.id);
        tick_for(&mut s, 50);
        assert_eq!(s.rig.state().bitrate, Some(160), "the song's again");
    }

    /// Into a video with the app's picture hold on (DESIGN part 17): the picture link is the
    /// app's while the sound gets ready, and the sound goes in as soon as it is ready, with no
    /// wait for the first live frame (the app shows the still meanwhile).
    #[test]
    fn a_switch_into_a_video_does_not_wait_for_its_picture() {
        let _shape = video::shape_lock();
        let (mut s, _output) = real_time(setup());
        video::set_shape(video::Shape::Apart);
        video::set_hold_for_picture(true);
        s.rig.worker.clock.hold_max = Some(Duration::from_secs(8));
        let (song, video_item) = pair_items_as("26", 30.);
        let id = video_item.track.id.clone();
        video::clear_picture_state_of([id.as_str()]);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let pressed = Instant::now();
        s.rig.run(Command::SwitchVersion);
        s.rig.until("its picture link", |w| {
            w.state
                .lock()
                .unwrap()
                .switch_other
                .as_ref()
                .is_some_and(|o| video::picture_for(o).is_some())
        });
        until_active(&mut s, &id);
        assert!(
            pressed.elapsed() < Duration::from_secs(4),
            "no wait for the live frame: {:?}",
            pressed.elapsed()
        );
        assert_eq!(video::picture_ready(&id), None, "the app said nothing");
        video::set_hold_for_picture(false);
        video::set_shape(video::Shape::None);
    }

    /// Paused: the version changes with no sound and stays paused (no switch on the output).
    #[test]
    fn paused_it_changes_with_no_sound() {
        let (mut s, _output) = real_time(setup());
        let (song, video) = pair_items_as("27", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.run(Command::Toggle);
        s.rig.run(Command::SwitchVersion);
        assert!(s.rig.worker.switch.switching.is_none());
        tick_for(&mut s, 100);
        assert_eq!(
            s.rig.state().current.map(|c| c.track.id.clone()).as_deref(),
            Some(video.track.id.as_str())
        );
        assert!(!s.rig.state().playing);
    }

    /// The other version's length is not known (its video was not in the same answer): the
    /// switch decides once it is open. The stream is 30 s like the song: the same second, and
    /// the video's length is the stream's.
    #[test]
    fn a_pair_with_no_lengths_keeps_the_place_and_a_total() {
        let (mut s, _output) = real_time(setup());
        let (mut song, video) = pair_items_as("62", 0.);
        // Kept from an old plugin: the song's own length is not known either.
        song.track.duration = 0.;
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        let before = s.rig.state().position;
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        s.rig.worker.tick().unwrap();
        let state = s.rig.state();
        assert!(
            state.position > before,
            "not reset: {before} -> {}",
            state.position
        );
        assert!(
            state.current.unwrap().track.duration > 0.,
            "never a 0 total"
        );
    }

    #[test]
    fn an_unknown_length_that_fits_keeps_the_place() {
        let (mut s, _output) = real_time(setup());
        let (song, video) = pair_items_as("61", 0.);
        assert_eq!(video::other_version(&song.track).unwrap().duration, 0.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        let before = s.rig.state().position;
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        s.rig.worker.tick().unwrap();
        let state = s.rig.state();
        assert!(
            state.position > before,
            "the same place, on: {before} -> {}",
            state.position
        );
        let offset = s
            .rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset();
        assert_eq!(offset, 0.);
        assert!(
            (state.current.unwrap().track.duration - 30.).abs() < 0.1,
            "a total for the bar"
        );
        assert!(
            (state.clock.position - state.position).abs() < 0.05,
            "the clock agrees"
        );
    }

    /// Not known, and the stream's length is far from the song's: its beginning, and the
    /// position, the sound and the picture clock all say so at once.
    #[test]
    fn an_unknown_length_that_does_not_fit_keeps_the_same_second() {
        let (mut s, _output) = real_time(setup());
        let (mut song, video) = pair_items_as("62", 0.);
        // The song says 2 minutes (its stream is 30 s, which wins); the video's is 45 s.
        song.track.duration = 120.;
        videos_last(&s, 45);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        let pressed = Instant::now();
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        s.rig.worker.tick().unwrap();
        let state = s.rig.state();
        let _ = pressed;
        assert!(
            state.position > 1.4,
            "the same second (not sure where): {}",
            state.position
        );
        assert!(
            (state.clock.position - state.position).abs() < 0.05,
            "the clock agrees"
        );
        assert!(
            (state.current.unwrap().track.duration - 45.).abs() < 0.1,
            "a total for the bar"
        );
    }

    /// Paused (no blend): the version changes at the place; when it opens, a length that fits
    /// keeps the place, one that does not starts at 0.
    #[test]
    fn paused_an_unknown_length_is_decided_when_it_opens() {
        // Another length keeps the same second too (not sure where); a video with no such
        // second is at its end (it has ended there).
        for (n, video_seconds, keeps) in [("63", 30, true), ("64", 45, true)] {
            let (mut s, _output) = real_time(setup());
            videos_last(&s, video_seconds);
            let (song, video) = pair_items_as(n, 0.);
            s.rig.run(Command::PlayAt(vec![song.clone()], 0));
            until_active(&mut s, &song.track.id);
            s.rig.until("a second in", |w| w.position() > 1.5);
            s.rig.run(Command::Toggle);
            let at = s.rig.state().position;
            s.rig.run(Command::SwitchVersion);
            s.rig.run(Command::Toggle);
            until_active(&mut s, &video.track.id);
            s.rig.until("its place", |w| {
                w.pending_seek.is_none() && w.position() > 0.
            });
            s.rig.worker.tick().unwrap();
            let position = s.rig.state().position;
            if keeps {
                assert!((position - at).abs() < 0.6, "the place: {at} -> {position}");
            }
            let duration = s.rig.state().current.unwrap().track.duration;
            assert!((duration - video_seconds as f64).abs() < 0.1, "{duration}");
        }
        // A video with no such second (1 s long, the place 1.5 s): no switch (DESIGN part 21);
        // the song plays on, and the state says why; no hang, no restart of the song.
        let (mut s, _output) = real_time(setup());
        videos_last(&s, 1);
        let (song, _) = pair_items_as("65", 0.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        s.rig.run(Command::Toggle);
        s.rig.run(Command::SwitchVersion);
        s.rig.until("refused", |w| {
            w.switch.paused.is_none() && w.state.lock().unwrap().error.is_some()
        });
        let at = s.rig.worker.position();
        s.rig.run(Command::Toggle);
        tick_for(&mut s, 500);
        let state = s.rig.state();
        assert_eq!(active(&s), song.track.id, "the song plays on");
        assert_eq!(state.error.as_deref(), Some(REFUSALS[1]));
        assert!(
            state.playing && state.position > at,
            "not again from 0:00: {at} -> {}",
            state.position
        );
    }

    /// The same for a library row whose pair has no length stored (an old row).
    #[test]
    fn a_row_without_the_other_length_keeps_the_place() {
        let (mut s, _output) = real_time(setup());
        let (song, video) = pair_items_as("65", 0.);
        s.rig.worker.library.upsert(&song.track).unwrap();
        let row = s.rig.worker.library.track(&song.track.id).unwrap().unwrap();
        assert_eq!(row.catalogue.as_ref().unwrap().other_length, 0.);
        s.rig.run(Command::PlayAt(
            vec![QueueItem {
                track: row.into(),
                reason: "Songs".into(),
            }],
            0,
        ));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        let before = s.rig.state().position;
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        s.rig.worker.tick().unwrap();
        assert!(s.rig.state().position > before);
        let offset = s
            .rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset();
        assert_eq!(offset, 0.);
    }

    /// The video's listens (each with the length it counted by).
    fn listens_of(s: &Setup, id: &str) -> Vec<Listen> {
        let db = s.rig.worker.library.connection().unwrap();
        let mut statement = db
            .prepare("SELECT data FROM listens WHERE track_id=?1")
            .unwrap();
        statement
            .query_map([id], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|d| serde_json::from_str(&d.unwrap()).unwrap())
            .collect()
    }

    /// Listed 165 s, a 168 s stream: the total is the stream's (the library row keeps its
    /// own), and the clock never passes it, to the end.
    #[test]
    fn the_streams_real_length_wins_and_the_clock_never_passes_it() {
        let mut s = setup_with(Serve::new(wav(168), "audio/wav"));
        let (mut song, _) = pair_items_as("80", 0.);
        song.track.duration = 165.;
        s.rig.worker.library.upsert(&song.track).unwrap();
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.worker.tick().unwrap();
        let total = s.rig.state().current.unwrap().track.duration;
        assert!((total - 168.).abs() < 0.1, "the stream's length: {total}");
        let row = s.rig.worker.library.track(&song.track.id).unwrap().unwrap();
        assert_eq!(
            row.duration, 165.,
            "the row keeps its own (as a file's does)"
        );
        let counted = s.rig.worker.listen.as_ref().unwrap().duration;
        assert!(
            (counted - 168.).abs() < 0.1,
            "the play counts by 168 s: {counted}"
        );
        s.rig.run(Command::Seek(166.));
        let start = Instant::now();
        while s.rig.worker.queue.active.is_some() && start.elapsed() < Duration::from_secs(5) {
            s.rig.worker.tick().unwrap();
            let state = s.rig.state();
            if let Some(current) = &state.current {
                assert!(
                    state.position <= current.track.duration + 1e-6,
                    "{} of {}",
                    state.position,
                    current.track.duration
                );
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let listen = listens_of(&s, &song.track.id);
        assert!(
            listen.iter().all(|l| (l.duration - 168.).abs() < 0.1),
            "counted by 168 s"
        );
    }

    /// A song that plays on past every length known (a file whose tags say 30 s of a 60 s
    /// sound): its length grows with it; never a clock past the total.
    #[test]
    fn a_song_longer_than_any_length_known_grows_its_length() {
        let mut s = setup();
        let mut items = s.rig.items(&["long"]);
        items[0].track.duration = 30.;
        s.rig.run(Command::PlayAt(items, 0));
        s.rig.until_active("long");
        s.rig.run(Command::Seek(29.));
        let mut grew = false;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(600) {
            s.rig.worker.tick().unwrap();
            let state = s.rig.state();
            if let Some(current) = &state.current {
                assert!(state.position <= current.track.duration + 1e-6);
                grew |= current.track.duration > 30.5;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(grew, "the length grew with the sound");
    }

    /// The 2 s rule compares REAL lengths: both listed 30 s but the video really 45 s, the
    /// beginning; listed 30 and 45 but both really 30 s, the same place.
    #[test]
    fn the_two_second_rule_compares_real_lengths() {
        let (mut s, _output) = real_time(setup());
        videos_last(&s, 45);
        let (song, video) = pair_items_as("81", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        let offset = s
            .rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset();
        assert!(
            offset.abs() < 0.6,
            "the same second (not sure where): {offset}"
        );
        let total = s.rig.worker.queue.active.as_ref().unwrap().track.duration;
        assert!((total - 45.).abs() < 0.1, "{total}");
        drop(s);
        let (mut s, _output) = real_time(setup());
        let (song, video) = pair_items_as("82", 45.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("a second in", |w| w.position() > 1.5);
        let before = s.rig.state().position;
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        let offset = s
            .rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset();
        assert_eq!(offset, 0., "the same place: both are really 30 s");
        assert!(s.rig.state().position > before);
    }

    /// The end: after a switch, the item ends at the playing version's real end (a longer or a
    /// shorter video), as one item; the next one starts; its listen counts by its real length.
    #[test]
    fn the_end_is_the_playing_versions_own() {
        for seconds in [45u32, 20] {
            let mut s = setup();
            videos_last(&s, seconds);
            let (song, video) = pair_items_as(&format!("8{seconds}"), 30.);
            let mut list = vec![song.clone()];
            list.extend(s.rig.items(&["next"]));
            s.rig.run(Command::PlayAt(list, 0));
            until_active(&mut s, &song.track.id);
            s.rig.run(Command::SwitchVersion);
            until_active(&mut s, &video.track.id);
            s.rig.until("the next song", |w| {
                w.queue
                    .active
                    .as_ref()
                    .is_some_and(|i| i.track.id == "next")
            });
            // One play, of the song (it went on in the video), counted by what played last.
            assert!(listens_of(&s, &video.track.id).is_empty());
            let listens = listens_of(&s, &song.track.id);
            assert_eq!(listens.len(), 1, "one item, one listen");
            assert!(
                (listens[0].duration - seconds as f64).abs() < 0.1,
                "counted by its real {seconds} s: {}",
                listens[0].duration
            );
        }
    }

    /// A song switched to its video and back is ONE play, of the song (DESIGN part 14).
    #[test]
    fn a_switch_and_back_is_one_play_of_the_song() {
        let mut s = setup();
        let (song, video) = pair_items_as("90", 30.);
        let mut list = vec![song.clone()];
        list.extend(s.rig.items(&["next"]));
        s.rig.run(Command::PlayAt(list, 0));
        until_active(&mut s, &song.track.id);
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        assert_eq!(
            s.rig.worker.listen.as_ref().unwrap().track_id,
            song.track.id
        );
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &song.track.id);
        s.rig.until("the next song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "next")
        });
        assert_eq!(
            listens_of(&s, &song.track.id).len(),
            1,
            "one play, of the song"
        );
        assert!(
            listens_of(&s, &video.track.id).is_empty(),
            "none of the video"
        );
    }

    /// Paused (no blend): the switch goes on in the same play too.
    #[test]
    fn a_paused_switch_keeps_the_play() {
        let mut s = setup();
        let (song, video) = pair_items_as("91", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let play = s.rig.worker.listen.as_ref().unwrap().id.clone();
        s.rig.run(Command::Toggle);
        s.rig.run(Command::SwitchVersion);
        s.rig.run(Command::Toggle);
        until_active(&mut s, &video.track.id);
        let listen = s.rig.worker.listen.as_ref().unwrap();
        assert_eq!(
            (listen.id.as_str(), listen.track_id.as_str()),
            (play.as_str(), song.track.id.as_str())
        );
        assert!(
            listens_of(&s, &song.track.id).is_empty(),
            "nothing ended yet"
        );
    }

    /// A video with no song has only its own things: its own title out, its own play, no heart
    /// of a song.
    #[test]
    fn a_video_with_no_song_has_its_own_things() {
        let mut s = setup();
        let (_, mut video) = pair_items_as("92", 30.);
        video.track.title = "Solo (Official Video)".into();
        video.track.catalogue.as_mut().unwrap().song_id.clear();
        assert_eq!(video::song_id_of(&video.track), None);
        assert_eq!(video::shown_title(&video.track), "Solo (Official Video)");
        assert_eq!(video::told_names(&video.track).0, "Solo (Official Video)");
        assert_eq!(video::listen_key(&video.track), video.track.id);
        assert_eq!(video::heart_id(&s.rig.worker.library, &video.track), None);
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        until_active(&mut s, &video.track.id);
        let listen = s.rig.worker.listen.as_ref().unwrap();
        assert_eq!(listen.track_id, video.track.id);
        assert_eq!(listen.title, "Solo (Official Video)");
    }

    /// The song's ROW gets the play: a video of a song played on its own is one play of the
    /// song (its row's count, one history line), and so is a song switched to its video and
    /// back in one listen.
    #[test]
    fn the_songs_row_counts_one_play() {
        for (n, back_and_forth) in [("96", false), ("97", true)] {
            let mut s = setup();
            let (song, video) = pair_items_as(n, 30.);
            s.rig.worker.library.upsert(&song.track).unwrap();
            let first = if back_and_forth {
                song.clone()
            } else {
                video.clone()
            };
            let mut list = vec![first.clone()];
            list.extend(s.rig.items(&["next"]));
            s.rig.run(Command::PlayAt(list, 0));
            until_active(&mut s, &first.track.id);
            if back_and_forth {
                s.rig.run(Command::SwitchVersion);
                until_active(&mut s, &video.track.id);
                s.rig.run(Command::SwitchVersion);
                until_active(&mut s, &song.track.id);
            }
            // Heard enough to count (half of it).
            s.rig.worker.listen.as_mut().unwrap().listened_seconds = 20.;
            s.rig.until("the next song", |w| {
                w.queue
                    .active
                    .as_ref()
                    .is_some_and(|i| i.track.id == "next")
            });
            let row = s.rig.worker.library.track(&song.track.id).unwrap().unwrap();
            assert_eq!(row.play_count, 1, "one play of the song's row ({n})");
            assert_eq!(listens_of(&s, &song.track.id).len(), 1, "one history line");
            assert!(listens_of(&s, &video.track.id).is_empty());
        }
    }

    /// A song of 60 s and its video: 8 s of something else, then the same recording (68 s).
    fn shifted_pair(n: &str) -> (Setup, QueueItem, QueueItem) {
        let song = crate::sound_place::recording(60., 11);
        let mut video = crate::sound_place::recording(8., 12);
        video.extend_from_slice(&song);
        let s = setup_with(Serve::new(crate::sound_place::wav_of(&song), "audio/wav"));
        videos_sound(&s, crate::sound_place::wav_of(&video));
        let (mut song_item, mut video_item) = pair_items_as(n, 68.);
        song_item.track.duration = 60.;
        video_item.track.duration = 68.;
        video_item.track.catalogue.as_mut().unwrap().other_length = 60.;
        (s, song_item, video_item)
    }

    fn offset(s: &Setup) -> f64 {
        s.rig
            .worker
            .switch
            .playing
            .as_ref()
            .unwrap()
            .control
            .offset()
    }

    /// Wait for a switch's helper to settle, and say what it did: the shift and whether it
    /// searched.
    fn settled(s: &mut Setup) -> (Option<f64>, bool) {
        s.rig.until("ready", |w| {
            w.switch
                .switching
                .as_ref()
                .is_some_and(|sw| matches!(sw.prepared.ready(), Readiness::Ready))
        });
        let sw = s.rig.worker.switch.switching.as_ref().unwrap();
        (sw.prepared.shift(), sw.prepared.searched().is_some())
    }

    /// A place mapped past the other version's real end, or before its start (the live case:
    /// the song 177.983 s, its video 199.645 s, a kept shift of 13.474 s). From the video's outro
    /// to the song: the song has no such place, so no switch (DESIGN part 21): the video plays
    /// on to its end, then the next song. From the video's intro to the song: the song starts at
    /// its beginning (the place after the intro).
    #[test]
    fn a_place_past_the_other_end_does_not_switch() {
        let song_sound = crate::sound_place::recording(177.983, 51);
        let mut video_sound = crate::sound_place::recording(13.474, 52);
        video_sound.extend_from_slice(&song_sound);
        video_sound.extend(crate::sound_place::recording(8.188, 53));
        let pair = |n: &str| {
            let (mut song, mut video) = pair_items_as(n, 199.645);
            song.track.duration = 177.983;
            video.track.duration = 199.645;
            let ids = song.track.catalogue.as_mut().unwrap();
            ids.other_shift = Some(13.474);
            ids.shift_lengths = Some((177.983, 199.645));
            let ids = video.track.catalogue.as_mut().unwrap();
            ids.other_length = 177.983;
            ids.other_shift = Some(-13.474);
            ids.shift_lengths = Some((199.645, 177.983));
            (song, video)
        };
        for (n, at) in [("180", 195.), ("181", 4.)] {
            let s0 = setup_with(Serve::new(
                crate::sound_place::wav_of(&song_sound),
                "audio/wav",
            ));
            videos_sound(&s0, crate::sound_place::wav_of(&video_sound));
            let (mut s, _output) = real_time(s0);
            let (song, video) = pair(n);
            let mut list = vec![video.clone()];
            list.extend(s.rig.items(&["next"]));
            s.rig.run(Command::PlayAt(list, 0));
            until_active(&mut s, &video.track.id);
            s.rig.run(Command::Seek(at));
            tick_for(&mut s, 300);
            s.rig.run(Command::SwitchVersion);
            if at > 190. {
                // The outro: no switch; the video plays on to its end, then the next song.
                tick_for(&mut s, 500);
                assert_eq!(active(&s), video.track.id);
                assert_eq!(s.rig.state().error.as_deref(), Some(REFUSALS[0]));
                let song_id = song.track.id.clone();
                s.rig.until("the next song", |w| {
                    assert!(
                        w.queue
                            .active
                            .as_ref()
                            .is_none_or(|a| a.track.id != song_id),
                        "never the song"
                    );
                    w.queue
                        .active
                        .as_ref()
                        .is_some_and(|i| i.track.id == "next")
                });
            } else {
                // The intro, just after a seek (too little heard to check the kept shift): the
                // song's start, the place after the video's intro.
                until_active(&mut s, &song.track.id);
                s.rig.worker.tick().unwrap();
                let place = s.rig.state().position;
                assert!(place < 2., "the song's start: {place}");
                assert!((s.rig.state().current.unwrap().track.duration - 177.983).abs() < 0.1);
            }
        }
    }

    /// Lengths 8 s apart and a press right after a seek (too little heard from the output, as in
    /// the live LEMONADE case): the place is still checked by sound, with the playing version's
    /// own sound before the place (the video is the song + 8 s); going back the same way.
    #[test]
    fn a_press_right_after_a_seek_is_checked() {
        let (mut s, song, video) = shifted_pair("170");
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.run(Command::Seek(43.));
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &video.track.id);
        s.rig.worker.tick().unwrap();
        assert!(
            (offset(&s) - 8.).abs() < 0.01,
            "the video at the song's place + 8 s: {}",
            offset(&s)
        );
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &song.track.id);
        s.rig.worker.tick().unwrap();
        assert!(
            offset(&s).abs() < 0.01,
            "the same place back: {}",
            offset(&s)
        );
    }

    /// Lengths 8 s apart: the place is found by sound (the video is the song plus 8 s), to a
    /// few ms; the blend lands there; the shift is kept with the pair; going back uses it with
    /// no new search, to the same place.
    #[test]
    fn the_place_is_found_by_sound_kept_and_used_back() {
        let (mut s, song, video) = shifted_pair("100");
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("20 s in", |w| w.position() > 20.);
        s.rig.run(Command::SwitchVersion);
        let (shift, searched) = settled(&mut s);
        assert!(searched, "looked for by sound");
        let shift = shift.expect("found");
        assert!((shift - 8.).abs() < 0.005, "{shift}");
        until_active(&mut s, &video.track.id);
        assert!(
            (offset(&s) - 8.).abs() < 0.005,
            "the video at the song's place + 8 s: {}",
            offset(&s)
        );
        // Kept with the pair: on the video now playing, and on the song left behind.
        let on_video = s
            .rig
            .worker
            .queue
            .active
            .as_ref()
            .unwrap()
            .track
            .catalogue
            .clone()
            .unwrap();
        assert!((on_video.other_shift.unwrap() + 8.).abs() < 0.005);
        // The map learnt the part (in the song's time, the video = the song + 8 s).
        assert!(
            on_video
                .shift_parts
                .iter()
                .any(|p| (p.shift - 8.).abs() < 0.005 && p.to > 19.),
            "{:?}",
            on_video.shift_parts
        );
        // Back at once: too little heard to check; the part found just before covers this place:
        // the same place (the song's own time is the video's minus 8 s: where the output counts
        // from the song's start again).
        s.rig.run(Command::SwitchVersion);
        let (back, _) = settled(&mut s);
        assert!((back.unwrap() + 8.).abs() < 0.005);
        until_active(&mut s, &song.track.id);
        assert!(offset(&s).abs() < 0.005, "the same place: {}", offset(&s));
    }

    /// Heard from the video's extra intro, back to the song with an old kept shift and too
    /// little heard to check it: the song's start (the place after the intro), not a failure.
    #[test]
    fn back_to_the_song_from_the_intro_is_its_start() {
        let (mut s, song, mut video) = shifted_pair("101");
        let ids = video.track.catalogue.as_mut().unwrap();
        ids.other_shift = Some(-8.);
        ids.shift_lengths = Some((68., 60.));
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        until_active(&mut s, &video.track.id);
        s.rig.until("3 s in", |w| w.position() > 3.);
        s.rig.run(Command::SwitchVersion);
        until_active(&mut s, &song.track.id);
        s.rig.worker.tick().unwrap();
        let place = s.rig.state().position;
        assert!(place < 2., "the song's start: {place}");
        assert!(s.rig.state().error.is_none());
    }

    /// Too little heard (just after the start): not sure, the beginning.
    #[test]
    fn too_little_heard_is_the_same_second() {
        let (mut s, song, video) = shifted_pair("102");
        // A real-time output: 2 s heard when it is pressed.
        s.rig.worker.opener = Box::new(ClockedOpener::default());
        s.place = Some(real_time_place());
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("2 s in", |w| w.position() > 2.);
        s.rig.run(Command::SwitchVersion);
        let (shift, _) = settled(&mut s);
        assert_eq!(shift, None, "not sure: no shift");
        until_active(&mut s, &video.track.id);
        assert!(offset(&s).abs() < 0.6, "the same second: {}", offset(&s));
    }

    /// Paused: the same result as playing (what was heard before the pause is kept): the
    /// version changes at the place found, and stays paused.
    #[test]
    fn paused_the_place_is_found_by_sound_too() {
        let (mut s, song, video) = shifted_pair("103");
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("20 s in", |w| w.position() > 20.);
        s.rig.run(Command::Toggle);
        let at = s.rig.state().position;
        s.rig.run(Command::SwitchVersion);
        assert_eq!(
            s.rig.state().switch,
            SwitchState::GettingReady,
            "it looks first"
        );
        s.rig.until("the video", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
        });
        s.rig.worker.tick().unwrap();
        let state = s.rig.state();
        assert!(!state.playing);
        assert!(
            (state.position - (at + 8.)).abs() < 0.1,
            "{at} + 8 -> {}",
            state.position
        );
    }

    /// A second press while it looks for the place lets it go: the song plays on.
    #[test]
    fn a_second_press_while_searching_lets_it_go() {
        let (mut s, song, video) = shifted_pair("104");
        *s.pair.slow.lock().unwrap() = Duration::from_millis(300);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        s.rig.until("20 s in", |w| w.position() > 20.);
        s.rig.run(Command::SwitchVersion);
        assert_eq!(s.rig.state().switch, SwitchState::GettingReady);
        s.rig.run(Command::SwitchVersion);
        tick_for(&mut s, 400);
        assert_eq!(active(&s), song.track.id);
        assert_ne!(active(&s), video.track.id);
        assert_eq!(s.rig.state().switch, SwitchState::None);
    }

    /// "Now playing" from a real player (the silent fake output), by the one rule every app
    /// uses: a source song once; its switch to the video and back nothing again; the next song
    /// (a file) once; a file that cannot be read nothing.
    #[test]
    fn now_playing_goes_out_once_per_play() {
        let mut s = setup();
        let (song, video) = pair_items_as("120", 30.);
        let mut missing = s.rig.items(&["missing"]).remove(0);
        missing.track.path = "Z:/not/here.flac".into();
        missing.track.title = "Not Here".into();
        let mut list = vec![song.clone()];
        list.extend(s.rig.items(&["next"]));
        s.rig.run(Command::PlayAt(list, 0));
        let settings = Settings {
            lastfm_enabled: true,
            listenbrainz_enabled: true,
            ..Default::default()
        };
        let turn = std::cell::RefCell::new(crate::integrations::NowPlayingTurn::default());
        let told = std::cell::RefCell::new(Vec::<String>::new());
        let watch = |w: &Worker| {
            let state = w.state.lock().unwrap().clone();
            if let Some(song) = turn.borrow_mut().next(&state, &settings) {
                told.borrow_mut().push(song.title);
            }
        };
        let active =
            |w: &Worker, id: &str| w.queue.active.as_ref().is_some_and(|i| i.track.id == id);
        s.rig.until("the song", |w| {
            watch(w);
            active(w, &song.track.id) && w.playing && w.loading.is_none()
        });
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the video", |w| {
            watch(w);
            active(w, &video.track.id)
        });
        s.rig.run(Command::SwitchVersion);
        s.rig.until("the song again", |w| {
            watch(w);
            active(w, &song.track.id)
        });
        s.rig.until("the next song", |w| {
            watch(w);
            active(w, "next") && w.loading.is_none()
        });
        for _ in 0..20 {
            s.rig.worker.tick().unwrap();
            watch(&s.rig.worker);
        }
        assert_eq!(*told.borrow(), ["Girls", "next"], "once per play");
        // A file that cannot be read: nothing for it.
        told.borrow_mut().clear();
        s.rig.run(Command::PlayAt(vec![missing], 0));
        for _ in 0..200 {
            s.rig.worker.tick().unwrap();
            watch(&s.rig.worker);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(told.borrow().is_empty(), "{:?}", told.borrow());
    }

    /// A switch whose other version cannot open (its server is off) gives up within the open
    /// limit, not after the 30 s a dropped song waits; the song plays on untouched meanwhile; a
    /// second press during the wait turns the switch round at once.
    #[test]
    fn a_switch_that_cannot_open_gives_up_fast() {
        // At 20x the 30-second fixture can finish before the 1.5 s timeout.
        let (mut s, _output) = real_time(setup());
        s.rig.worker.clock.open_limit = Some(Duration::from_millis(1500));
        let (song, video) = pair_items_as("140", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        until_active(&mut s, &song.track.id);
        let output = Arc::as_ptr(s.rig.worker.sink.as_ref().unwrap());
        // Nothing listens on port 1.
        *s.pair.video_base.lock().unwrap() = Some("http://127.0.0.1:1".into());
        // A second press during the wait: turned round at once.
        s.rig.run(Command::SwitchVersion);
        assert!(s.rig.worker.switch.switching.is_some());
        tick_for(&mut s, 300);
        s.rig.run(Command::SwitchVersion);
        assert!(
            s.rig.worker.switch.switching.is_none(),
            "turned round at once"
        );
        assert!(s.rig.state().error.is_none());
        // Left to wait: it gives up within the limit, with the source's plain sentence.
        let pressed = Instant::now();
        s.rig.run(Command::SwitchVersion);
        s.rig.until("given up", |w| w.switch.switching.is_none());
        let took = pressed.elapsed();
        assert!(took < Duration::from_secs(5), "gave up after {took:?}");
        assert!(
            took >= Duration::from_millis(1400),
            "not before the limit: {took:?}"
        );
        s.rig.worker.tick().unwrap();
        let state = s.rig.state();
        assert_eq!(
            state.error.as_deref(),
            Some("Pretend Videos could not start the video.")
        );
        assert!(state.playing);
        assert_eq!(active(&s), song.track.id);
        assert_ne!(active(&s), video.track.id);
        assert_eq!(
            Arc::as_ptr(s.rig.worker.sink.as_ref().unwrap()),
            output,
            "the same output, on"
        );
        assert_eq!(s.rig.worker.outside.failures, 0, "not a failure in a row");
    }

    /// A fake server that answers like a real one far away (DESIGN part 17): 150 to 400 ms
    /// before each answer, then 1.5 MB/s.
    fn far(serve: Serve) -> Serve {
        Serve {
            latency: Some((150, 400)),
            speed: Some(1_500_000),
            open_speed: Some(1_500_000),
            ..serve
        }
    }

    /// Each case its own pair (no link got ready by another case).
    fn next_case() -> usize {
        static CASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(300);
        CASE.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    }

    /// One switch's time line, in ms from the press: each step's first time.
    fn time_line(
        song_wav: Vec<u8>,
        video_wav: Vec<u8>,
        (song_length, video_length): (f64, f64),
        to_video: bool,
        readied: bool,
        at: f64,
    ) -> Vec<(String, u128)> {
        let s = setup_with(far(Serve::new(song_wav, "audio/wav")));
        let (served, _) =
            crate::sources::link_tests::serve(far(Serve::new(video_wav, "audio/wav")));
        *s.pair.video_base.lock().unwrap() = Some(served);
        *s.pair.call.lock().unwrap() = Duration::from_millis(400);
        let (mut s, _output) = real_time_alone(s);
        if readied {
            s.rig.worker.switch.links = Some(s.links.clone());
        }
        let (mut song, mut video) = pair_items_as(&next_case().to_string(), video_length);
        song.track.duration = song_length;
        video.track.duration = video_length;
        video.track.catalogue.as_mut().unwrap().other_length = song_length;
        song.track.catalogue.as_mut().unwrap().other_length = video_length;
        let (first, other) = if to_video {
            (song, video)
        } else {
            (video, song)
        };
        s.rig.run(Command::PlayAt(vec![first.clone()], 0));
        until_active(&mut s, &first.track.id);
        s.rig.until("playing", |w| w.position() > 0.5);
        s.rig.run(Command::Seek(at));
        if readied {
            // The app asks it once the pair is known (the phones: `ready_other_version`).
            s.rig.run(Command::ReadyOther);
        }
        // Heard for a while there (the place by sound looks at the last 8 s).
        tick_for(&mut s, 9000);
        crate::switch::timeline::MARKS.lock().unwrap().clear();
        crate::switch::timeline::ON.store(true, std::sync::atomic::Ordering::SeqCst);
        let pressed = Instant::now();
        s.rig.run(Command::SwitchVersion);
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(9)
            && !(s.rig.worker.switch.switching.is_none()
                && s.rig
                    .worker
                    .queue
                    .active
                    .as_ref()
                    .is_some_and(|i| i.track.id == other.track.id))
        {
            s.rig.worker.tick().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            started.elapsed() < Duration::from_secs(9),
            "the switch never came"
        );
        crate::switch::mark("(the end of the wait)");
        crate::switch::timeline::ON.store(false, std::sync::atomic::Ordering::SeqCst);
        let marks = std::mem::take(&mut *crate::switch::timeline::MARKS.lock().unwrap());
        let mut line: Vec<(String, u128)> = vec![];
        for (when, what) in marks {
            // The playing version's own requests are not the switch's.
            let own = if to_video { "song/" } else { "video-sound/" };
            if what.contains(own.trim_matches('/')) && what.starts_with("a") {
                continue;
            }
            if !line.iter().any(|(w, _)| *w == what) {
                line.push((what, when.saturating_duration_since(pressed).as_millis()));
            }
        }
        line
    }

    /// The time line of switches on a network like a real one, by step (DESIGN part 17). It
    /// measures: run it alone, `cargo test -p needle-core --lib switch_time_lines -- --ignored
    /// --nocapture --test-threads=1`.
    #[test]
    #[ignore]
    fn switch_time_lines() {
        let _shape = crate::video::shape_lock();
        crate::sources::TEST_CHUNK.store(512 * 1024, std::sync::atomic::Ordering::SeqCst);
        let hold = std::env::var("NEEDLE_HOLD").is_ok();
        crate::video::set_hold_for_picture(hold);
        crate::video::set_shape(if hold {
            crate::video::Shape::Apart
        } else {
            crate::video::Shape::None
        });
        let song = crate::sound_place::recording(180., 31);
        let mut longer = crate::sound_place::recording(8., 32);
        longer.extend_from_slice(&song);
        let same = || {
            (
                crate::sound_place::wav_of(&song),
                crate::sound_place::wav_of(&song),
                (180., 180.),
            )
        };
        let other = || {
            (
                crate::sound_place::wav_of(&song),
                crate::sound_place::wav_of(&longer),
                (180., 188.),
            )
        };
        for (name, make, to_video) in [
            ("Song to Video, same length", &same as &dyn Fn() -> _, true),
            ("Video to Song, same length", &same, false),
            ("Song to Video, another length", &other, true),
            ("Video to Song, another length", &other, false),
        ] {
            for readied in [true, false] {
                let (a, b, lengths) = make();
                let line = time_line(a, b, lengths, to_video, readied, 90.);
                eprintln!(
                    "== {name}, {}",
                    if readied {
                        "after get ready"
                    } else {
                        "no get ready"
                    }
                );
                for (what, ms) in line {
                    eprintln!("  {ms:>6} ms  {what}");
                }
            }
        }
        crate::sources::TEST_CHUNK.store(0, std::sync::atomic::Ordering::SeqCst);
        crate::video::set_hold_for_picture(false);
        crate::video::set_shape(crate::video::Shape::None);
    }

    /// The end of a version reached by a switch is the end of any item, in every mode
    /// (DESIGN part 12): Repeat One plays the version that plays again (the video, after a
    /// switch to it); Repeat All goes on to the next and round the list; a next item plays; the
    /// last item stops; the sleep timer "at the end of the song" stops there; the same with a
    /// crossfade.
    #[test]
    fn a_switched_version_ends_as_any_item() {
        #[derive(Debug, Clone, Copy)]
        enum Mode {
            RepeatOne,
            RepeatAll,
            Next,
            Last,
            SleepAtTheEnd,
            NextWithCrossfade,
        }
        for mode in [
            Mode::RepeatOne,
            Mode::RepeatAll,
            Mode::Next,
            Mode::Last,
            Mode::SleepAtTheEnd,
            Mode::NextWithCrossfade,
        ] {
            let mut s = setup();
            let n = format!("50{}", mode as u8);
            let (song, video) = pair_items_as(&n, 30.);
            if matches!(mode, Mode::NextWithCrossfade) {
                let mut settings = s.rig.worker.settings.clone();
                settings.crossfade = 2.;
                s.rig.run(Command::Configure(Box::new(settings)));
            }
            let mut list = vec![song.clone()];
            if !matches!(mode, Mode::Last | Mode::RepeatOne | Mode::SleepAtTheEnd) {
                list.extend(s.rig.items(&["next"]));
            }
            s.rig.run(Command::PlayAt(list, 0));
            until_active(&mut s, &song.track.id);
            match mode {
                Mode::RepeatOne => s.rig.run(Command::Repeat(Repeat::One)),
                Mode::RepeatAll => s.rig.run(Command::Repeat(Repeat::All)),
                Mode::SleepAtTheEnd => s.rig.run(Command::Sleep(Some(SleepTimer {
                    kind: SleepKind::EndOfSong,
                    fade: false,
                }))),
                _ => {}
            }
            s.rig.run(Command::SwitchVersion);
            until_active(&mut s, &video.track.id);
            let at_video = |w: &Worker| {
                w.queue
                    .active
                    .as_ref()
                    .is_some_and(|i| i.track.id == video.track.id)
            };
            // Its end.
            s.rig.until(&format!("{mode:?}: the end"), |w| {
                !at_video(w) || !w.playing
            });
            match mode {
                Mode::RepeatOne => {
                    until_active(&mut s, &video.track.id);
                    assert!(s.rig.worker.playing, "{mode:?}: the video plays again");
                }
                Mode::RepeatAll | Mode::Next | Mode::NextWithCrossfade => {
                    s.rig.until(&format!("{mode:?}: the next"), |w| {
                        w.queue
                            .active
                            .as_ref()
                            .is_some_and(|i| i.track.id == "next")
                    });
                    assert!(s.rig.worker.playing);
                    if matches!(mode, Mode::RepeatAll) {
                        // Round the list: the song as the list has it.
                        until_active(&mut s, &song.track.id);
                    }
                }
                Mode::Last | Mode::SleepAtTheEnd => {
                    s.rig.until(&format!("{mode:?}: stopped"), |w| !w.playing);
                    tick_for(&mut s, 200);
                    assert!(!s.rig.worker.playing, "{mode:?}: stopped");
                    assert!(
                        s.rig.worker.links_idle_since().is_none(),
                        "{mode:?}: never 'playing' with nothing playing"
                    );
                }
            }
        }
    }
}
