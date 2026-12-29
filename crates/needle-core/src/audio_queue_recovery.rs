//! A single, short-lived replacement undo. Only explicit Play and PlayAt requests
//! can create one. Internal play/restart calls must never replace the saved queue.

use super::{Command, Library, Player, Queue, QueueItem, Worker};
use crate::{apple_music, catalogue, server_playlists, tempo::Tempo, web_sign_in};
use anyhow::Result;
use std::{
    collections::HashMap,
    mem,
    time::{Duration, Instant},
};

const UNDO_WINDOW: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(super) struct Recovery {
    enabled: bool,
    saved: Option<Snapshot>,
    // After an account change the queue still playing belongs to the old context too.
    skip_current: bool,
}

struct Snapshot {
    version: u64,
    queue: Queue,
    position: f64,
    playing: bool,
    loop_range: Option<(f64, f64)>,
    song_tempo: Option<Tempo>,
    sources: HashMap<String, SavedSource>,
    expires: Instant,
    requested: bool,
}

struct SavedSource {
    account: Source,
    // Signing out of a music server marks all its library songs missing.
    // Check one row per server on restore, never on the tick or UI thread.
    server_track: Option<String>,
}

/// Only in-memory, non-secret source information.
#[derive(PartialEq)]
struct Source {
    changes: u64,
    signed_in: bool,
    version: Option<String>,
}

impl Source {
    fn now(id: &str) -> Self {
        let account = web_sign_in::account(id);
        Self {
            changes: account.changes,
            signed_in: if id == apple_music::source::ID {
                apple_music::source::current().is_some_and(|s| s.client().signed_in())
            } else {
                account.signed_in
            },
            version: catalogue::source_version(id),
        }
    }
}

impl Snapshot {
    fn valid(&self) -> bool {
        Instant::now() < self.expires
            && self
                .sources
                .iter()
                .all(|(id, saved)| saved.account == Source::now(id))
    }

    fn sources_available(&self, library: &Library) -> bool {
        self.sources.iter().all(|(id, saved)| {
            !server_playlists::is_signing_out(library, id)
                && saved.server_track.as_ref().is_none_or(|track| {
                    // A search result or catalogue item may never have had a row.
                    library.track(track).is_ok_and(|row| {
                        row.is_none_or(|t| {
                            !t.missing && t.source().is_some_and(|(source, _)| source == id)
                        })
                    })
                })
        })
    }
}

impl Recovery {
    fn available(&mut self) -> Option<&mut Snapshot> {
        if self.saved.as_ref().is_some_and(|s| !s.valid()) {
            self.saved = None;
        }
        self.saved.as_mut().filter(|s| !s.requested)
    }
}

impl Player {
    /// Opt in to keeping one queue replacement for 15 seconds. Off by default,
    /// shared by clones, never persisted. Turning it off revokes a pending undo.
    pub fn set_queue_undo_enabled(&self, enabled: bool) {
        let mut recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
        recovery.enabled = enabled;
        if !enabled {
            recovery.saved = None;
        }
    }

    /// True while a recent queue replacement can still be undone.
    pub fn can_undo_queue(&self) -> bool {
        self.recovery
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .available()
            .is_some()
    }

    /// Claim the current undo once. True means the request was queued. The
    /// playback thread checks its identity, expiry and source context again.
    pub fn undo_queue(&self) -> bool {
        let mut recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
        let Some(saved) = recovery.available() else {
            return false;
        };
        saved.requested = true;
        self.tx.send(Command::UndoQueue(saved.version)).is_ok()
    }

    /// Call on source or account changes, including ones without a core change
    /// counter. Also prevent the next Play from saving the old account's queue.
    pub fn discard_queue_undo(&self) {
        let mut recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
        recovery.skip_current = true;
        recovery.saved = None;
    }
}

impl Worker {
    pub(super) fn expire_queue_undo(&self) {
        let mut recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
        if recovery
            .saved
            .as_ref()
            .is_some_and(|s| Instant::now() >= s.expires)
        {
            recovery.saved = None;
        }
    }

    /// A later edit or deliberate navigation must not be rolled back by a late tap.
    pub(super) fn check_queue_edit(&self, command: &Command) {
        let upcoming =
            self.queue.staged.len() + self.queue.pending.len() + self.queue.repeat_tail.len();
        match command {
            Command::Stop
            | Command::Shutdown
            | Command::ClearQueue
            | Command::Next
            | Command::Previous
            | Command::Shuffle => {}
            Command::Remove(i) if *i < upcoming => {}
            Command::Move(from, to) if from != to && *from < upcoming && *to < upcoming => {}
            Command::SetShuffle(on) if *on != self.queue.shuffle => {}
            Command::Repeat(mode) if *mode != self.queue.repeat => {}
            Command::Enqueue(items) | Command::PlayNext(items) if !items.is_empty() => {}
            Command::Rated(ids, stars) => {
                let mut recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(saved) = &mut recovery.saved {
                    saved.queue.rate(ids, *stars);
                }
                return;
            }
            _ => return,
        }
        self.invalidate_queue_undo();
    }

    pub(super) fn invalidate_queue_undo(&self) {
        self.recovery
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .saved = None;
    }

    pub(super) fn before_replacement(&self, items: &[QueueItem]) {
        let mut recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
        let skip = mem::take(&mut recovery.skip_current);
        if !recovery.enabled {
            return;
        }
        recovery.saved = None;
        let q = &self.queue;
        if skip
            || items.is_empty()
            || (q.active.is_none() && q.staged.is_empty() && q.pending.is_empty())
            || (self.sink.as_ref().is_some_and(|s| s.empty())
                && q.staged.is_empty()
                && q.pending.is_empty())
        {
            return;
        }
        // Check both sides, including songs reachable only by Previous or Repeat All.
        let mut sources = HashMap::new();
        for item in q
            .active
            .iter()
            .chain(&q.staged)
            .chain(&q.pending)
            .chain(&q.repeat_tail)
            .chain(&q.previous)
            .chain(&q.cycle)
            .chain(&q.order)
            .chain(items)
        {
            if let Some((id, _)) = item.track.source()
                && !sources.contains_key(id)
            {
                if server_playlists::is_signing_out(&self.library, id) {
                    return;
                }
                sources.insert(
                    id.to_owned(),
                    SavedSource {
                        account: Source::now(id),
                        server_track: (!catalogue::is_catalogue_track(&item.track))
                            .then(|| item.track.id.clone()),
                    },
                );
            }
        }
        let position = if self.loading.is_some() {
            self.pending_seek.map_or(0., |(target, _)| target)
        } else {
            self.position()
        };
        // Work on a private copy. In particular don't drain start events, call
        // Previous or move songs between the live queue's staged and pending lists.
        let mut queue = q.clone();
        if self.loading.is_some() {
            queue.previous.extend(queue.active.take());
        }
        if queue.active.is_none() {
            queue.active = queue
                .staged
                .pop_front()
                .or_else(|| queue.pending.pop_front());
        }
        let current = queue.active.as_ref().map(|i| &i.track.id);
        recovery.saved = Some(Snapshot {
            version: q.version,
            position: if position.is_finite() {
                position.max(0.)
            } else {
                0.
            },
            playing: self.playing || self.scrub_resume,
            loop_range: self
                .loop_range
                .filter(|_| self.loop_track.as_ref() == current),
            song_tempo: self
                .tempo_song
                .as_ref()
                .filter(|id| Some(*id) == current)
                .map(|_| self.tempo.get()),
            queue,
            sources,
            expires: Instant::now() + UNDO_WINDOW,
            requested: false,
        });
    }

    pub(super) fn restore_queue(&mut self, version: u64) -> Result<()> {
        let saved = self
            .recovery
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .saved
            .take_if(|s| s.requested && s.version == version);
        let Some(mut saved) = saved else {
            return Ok(());
        };
        if !saved.valid() || !saved.sources_available(&self.library) {
            return Ok(());
        }
        // A server check can yield to an account change or a consumer going away.
        {
            let recovery = self.recovery.lock().unwrap_or_else(|e| e.into_inner());
            if !recovery.enabled || recovery.skip_current || !saved.valid() {
                return Ok(());
            }
        }
        self.close();
        self.links.network_wait = None;
        self.links.network_since = None;
        self.links.prep_failed = None;
        self.outside.failures = 0;
        self.heard_at = None;
        self.state.lock().unwrap().error = None;
        self.resume_position = saved.position;
        // The old output is gone. Everything staged there must now wait in
        // front of pending, in the same order, including duplicate songs.
        while let Some(item) = saved.queue.staged.pop_back() {
            saved.queue.pending.push_front(item);
        }
        saved.queue.version = self.queue.version;
        self.queue = saved.queue;
        self.queue.touch();
        self.loop_range = saved.loop_range;
        self.loop_track = saved
            .loop_range
            .and_then(|_| self.queue.active.as_ref().map(|i| i.track.id.clone()));
        self.tempo_song = saved
            .song_tempo
            .and_then(|_| self.queue.active.as_ref().map(|i| i.track.id.clone()));
        self.tempo
            .set(saved.song_tempo.unwrap_or_else(|| self.settings.tempo()));
        // Restore paused first. Toggle uses the usual resume path, including
        // delayed stream seeks and keeping the queue paused if opening fails.
        if saved.playing {
            self.handle(Command::Toggle)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{
        Repeat,
        tests::{FakeOpener, Rig, ids, rig},
    };
    use crossbeam_channel::Receiver;

    // Drive the public API and the worker separately to test late commands
    // deterministically, using the temporary library and simulated output.
    fn setup() -> (Rig, Player, Receiver<Command>) {
        let rig = rig(FakeOpener::with(&[], Some("Speakers")), Default::default());
        let (tx, rx) = crossbeam_channel::unbounded();
        let player = Player {
            tx,
            state: rig.worker.state.clone(),
            recovery: rig.worker.recovery.clone(),
            clock: Default::default(),
            deck: rig.worker.deck.control.clone(),
            effects: Default::default(),
            stem_mix: rig.worker.stem_mix.clone(),
            worker: Default::default(),
        };
        (rig, player, rx)
    }

    #[test]
    fn off_by_default_and_disabling_revokes_an_in_flight_request() {
        let (mut rig, player, rx) = setup();
        rig.run(Command::Play(rig.items(&["a", "b"])));
        rig.until_active("a");
        rig.run(Command::PlayAt(rig.items(&["x", "y"]), 0));
        rig.until_active("x");
        assert!(rig.worker.recovery.lock().unwrap().saved.is_none());
        assert!(!player.can_undo_queue() && !player.undo_queue());
        player.set_queue_undo_enabled(true);
        assert!(!player.can_undo_queue());
        rig.run(Command::Play(rig.items(&["c", "d"])));
        rig.until_active("c");
        assert!(player.clone().undo_queue());
        player.set_queue_undo_enabled(false);
        assert!(rig.worker.recovery.lock().unwrap().saved.is_none());
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("c"));
        assert_eq!(ids(rig.state().queue.iter()), ["d"]);
        assert!(!player.can_undo_queue());
    }

    #[test]
    fn capture_is_read_only_and_skips_and_reopens_never_create_undo() {
        let (mut rig, player, _) = setup();
        player.set_queue_undo_enabled(true);
        rig.run(Command::Play(rig.items(&["a", "b", "c", "d"])));
        rig.until_active("a");
        rig.run(Command::Jump(1));
        rig.until_active("c");
        rig.run(Command::ReopenOutput);
        rig.until_active("c");
        rig.run(Command::Toggle);
        rig.run(Command::Seek(0.));
        assert!(!player.can_undo_queue());
        let before = rig.worker.queue.session(0.);
        let version = rig.worker.queue.version;
        let staged = ids(&rig.worker.queue.staged);
        rig.worker.before_replacement(&rig.items(&["other"]));
        assert!(player.can_undo_queue());
        assert_eq!(version, rig.worker.queue.version);
        assert_eq!(staged, ids(&rig.worker.queue.staged));
        assert_eq!(
            serde_json::to_value(before).unwrap(),
            serde_json::to_value(rig.worker.queue.session(0.)).unwrap()
        );
        rig.run(Command::Previous);
        assert_eq!(rig.active().as_deref(), Some("b"));
        assert_eq!(ids(&rig.worker.queue.previous), ["a"]);
        assert_eq!(ids(rig.state().queue.iter()), ["c", "d"]);
        assert!(!player.can_undo_queue());
        rig.run(Command::Next);
        assert_eq!(rig.active().as_deref(), Some("c"));
        assert!(!player.can_undo_queue());
    }

    #[test]
    fn restores_paused_position_staged_duplicates_pending_and_history_once() {
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        let mut list = rig.items(&["start", "a", "b", "b", "tail"]);
        list[3].reason = "second copy".into();
        rig.run(Command::PlayAt(list, 1));
        rig.until_active("a");
        rig.run(Command::Jump(0));
        rig.until_active("b");
        rig.run(Command::Toggle);
        rig.run(Command::Seek(12.));
        rig.run(Command::Loop(Some((10., 20.))));
        let at = rig.worker.position();
        assert!((at - 12.).abs() < 0.5);
        assert_eq!(ids(&rig.worker.queue.staged), ["b"]);
        assert_eq!(ids(&rig.worker.queue.pending), ["tail"]);
        rig.run(Command::Play(rig.items(&["other", "other2"])));
        rig.until_active("other");
        let version = rig.state().queue_version;
        assert!(player.can_undo_queue() && player.undo_queue());
        assert!(!player.can_undo_queue() && !player.undo_queue());
        rig.run(rx.try_recv().unwrap());
        let state = rig.state();
        assert_eq!(rig.active().as_deref(), Some("b"));
        assert!(!state.playing && rig.worker.sink.is_none());
        assert_eq!(state.position, at);
        assert_eq!(state.loop_range, Some((10., 20.)));
        assert_eq!(ids(state.queue.iter()), ["b", "tail"]);
        assert_eq!(state.queue[0].reason, "second copy");
        assert_eq!(ids(&rig.worker.queue.previous), ["a"]);
        assert_eq!(
            ids(&rig.worker.queue.cycle),
            ["start", "a", "b", "b", "tail"]
        );
        assert!(state.queue_version > version);
        assert!(!player.undo_queue());
        assert_eq!(player.queue_remaining_seconds(), 180. - at);
    }

    #[test]
    fn playing_undo_restores_shuffle_repeat_one_and_song_tempo() {
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        rig.run(Command::SetShuffle(true));
        rig.run(Command::Repeat(Repeat::One));
        let original = ["a", "b", "c", "d"];
        rig.run(Command::PlayAt(rig.items(&original), 1));
        rig.until_active("b");
        rig.run(Command::Tempo(
            Tempo {
                speed: 1.5,
                ..Default::default()
            },
            true,
        ));
        rig.run(Command::Seek(10.));
        let held = ids(rig.state().queue.iter());
        rig.run(Command::PlayAt(rig.items(&["x", "y"]), 0));
        rig.until_active("x");
        assert!(player.undo_queue());
        rig.run(rx.try_recv().unwrap());
        rig.until_active("b");
        let state = rig.state();
        assert!(state.position >= 9.5, "position {}", state.position);
        assert!(state.playing && state.shuffle && state.tempo_song_only);
        assert_eq!(state.tempo.speed, 1.5);
        assert_eq!(state.repeat, Repeat::One);
        assert_eq!(ids(&rig.worker.queue.order), original);
        assert_eq!(ids(&rig.worker.queue.cycle), original);
        assert_eq!(ids(&rig.worker.queue.repeat_tail), held);
        assert_eq!(ids(state.queue.iter()), held);
    }

    #[test]
    fn late_undo_cannot_consume_a_new_replacement_or_overwrite_an_edit() {
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        for song in ["a", "b"] {
            rig.run(Command::Play(rig.items(&[song])));
            rig.until_active(song);
        }
        assert!(player.undo_queue());
        rig.run(Command::Play(rig.items(&["c"])));
        rig.until_active("c");
        assert!(player.undo_queue());
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("c"));
        rig.run(rx.try_recv().unwrap());
        rig.until_active("b");
        assert!(!player.can_undo_queue());
        rig.run(Command::Play(rig.items(&["new"])));
        rig.until_active("new");
        assert!(player.undo_queue());
        rig.run(Command::Enqueue(rig.items(&["added"])));
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("new"));
        assert_eq!(ids(rig.state().queue.iter()), ["added"]);
    }

    #[test]
    fn expiry_and_source_changes_revoke_undo_without_touching_playback() {
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        rig.run(Command::Play(rig.items(&["a"])));
        rig.until_active("a");
        rig.run(Command::Play(rig.items(&["b"])));
        rig.until_active("b");
        assert!(player.undo_queue());
        player
            .recovery
            .lock()
            .unwrap()
            .saved
            .as_mut()
            .unwrap()
            .expires = Instant::now();
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("b"));

        // A source reachable only via Repeat All still belongs to this snapshot.
        let source = "queue-undo-account-test";
        let mut old = rig.items(&["past"]).remove(0);
        old.track.path = crate::sources::path_for(source, "past");
        rig.worker.queue.cycle.push(old);
        rig.run(Command::Play(rig.items(&["c"])));
        rig.until_active("c");
        assert!(player.undo_queue());
        web_sign_in::changed(source);
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("c"));
        rig.run(Command::Play(rig.items(&["d"])));
        rig.until_active("d");
        assert!(player.can_undo_queue());
        player.discard_queue_undo();
        assert!(!player.undo_queue());
        rig.run(Command::Play(rig.items(&["e"])));
        rig.until_active("e");
        assert!(!player.can_undo_queue());
    }

    #[test]
    fn a_forgotten_server_or_changed_plugin_cannot_be_restored() {
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        let server = "queue-undo-server-test";
        let mut items = rig.items(&["from-server", "next"]);
        items[0].track.path = crate::sources::path_for(server, "one");
        rig.worker.library.upsert(&items[0].track).unwrap();
        rig.worker.queue.hold(items.clone());
        rig.run(Command::Play(rig.items(&["a"])));
        rig.until_active("a");
        assert!(player.undo_queue());
        assert_eq!(
            crate::sources::forget(&rig.worker.library, server).unwrap(),
            1
        );
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("a"));

        rig.run(Command::Stop);
        rig.worker.queue.hold(items);
        rig.run(Command::Play(rig.items(&["b"])));
        rig.until_active("b");
        // Simulate a different captured plugin version without changing global plugins.
        let mut recovery = player.recovery.lock().unwrap();
        let saved = recovery.saved.as_mut().unwrap();
        saved.sources.get_mut(server).unwrap().account.version = Some("old".into());
        drop(recovery);
        assert!(!player.can_undo_queue() && !player.undo_queue());
        assert!(player.recovery.lock().unwrap().saved.is_none());
        assert_eq!(rig.active().as_deref(), Some("b"));
    }

    #[test]
    fn a_waiting_seek_is_restored_once_and_an_output_failure_leaves_it_paused() {
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        let items = rig.items(&["opening", "next"]);
        rig.worker.queue.load(items);
        rig.worker.loading = rig.worker.queue.pending.front().cloned();
        rig.worker.pending_seek = Some((17., Instant::now()));
        rig.worker.playing = true;
        rig.run(Command::Play(rig.items(&["chosen"])));
        rig.until_active("chosen");
        assert!(rig.worker.handle(Command::Jump(99)).is_err());
        assert!(rig.worker.handle(Command::PlayAt(vec![], 0)).is_err());
        assert!(player.undo_queue());
        rig.worker.opener = Box::new(FakeOpener::default());
        assert!(rig.worker.handle(rx.try_recv().unwrap()).is_err());
        rig.worker.tick().unwrap();
        assert_eq!(rig.active().as_deref(), Some("opening"));
        assert_eq!(ids(rig.state().queue.iter()), ["next"]);
        assert!(!rig.state().playing && !player.can_undo_queue());
        assert_eq!(rig.state().position, 17.);
    }

    #[test]
    fn a_natural_transition_does_not_replace_undo_and_the_tick_releases_it() {
        let (mut rig, player, _) = setup();
        player.set_queue_undo_enabled(true);
        rig.run(Command::Play(rig.items(&["before"])));
        rig.until_active("before");
        rig.run(Command::Play(rig.items(&["a", "b"])));
        rig.until_active("a");
        rig.run(Command::Seek(59.8));
        rig.until_active("b");
        let mut recovery = player.recovery.lock().unwrap();
        let saved = recovery.saved.as_mut().unwrap();
        assert_eq!(ids(&saved.queue.active), ["before"]);
        saved.expires = Instant::now();
        drop(recovery);
        rig.worker.tick().unwrap();
        assert!(player.recovery.lock().unwrap().saved.is_none());
        assert_eq!(rig.active().as_deref(), Some("b"));
    }

    #[test]
    fn a_late_tap_cannot_resume_playback_after_the_sleep_timer_stops_it() {
        use crate::audio::{SleepKind, SleepTimer};
        let (mut rig, player, rx) = setup();
        player.set_queue_undo_enabled(true);
        for song in ["first", "second"] {
            rig.run(Command::Play(rig.items(&[song])));
            rig.until_active(song);
        }
        assert!(player.undo_queue());
        rig.run(Command::Sleep(Some(SleepTimer {
            kind: SleepKind::After(0.),
            fade: false,
        })));
        rig.run(rx.try_recv().unwrap());
        assert_eq!(rig.active().as_deref(), Some("second"));
        assert!(!rig.state().playing && !player.can_undo_queue());
    }
}
