//! The playback worker's rules for songs a catalogue source brings as links, when they fail.
//!
//! - Only the next song is opened ahead of its turn. One that fails then, while another song
//!   plays, stays in the queue, shows nothing, and is tried again when its turn comes.
//! - At its turn, a failure says the source's own sentence once for the whole run of
//!   failures, and the next song plays. After [`MAX_FAILURES`] in a row (the same rule as for
//!   the outside player) the playback stops at that song with one plain line, the queue kept.
//! - A source that said "try again in a while" (`SourceError::retry_after`) is not asked
//!   again for that time: the playback stops at once with its sentence.
//!
//! Also here: what kind each shown error is, so the apps can show a source's sentence as it is,
//! and the file type a link gave, for the player's chip.
use super::outside_run::MAX_FAILURES;
use super::*;

/// What kind of error the player shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErrorKind {
    /// Anything else (the output, a music server, a seek).
    #[default]
    Playback,
    /// A file on this device that cannot be read ("Cannot decode …").
    File,
    /// A catalogue source's own sentence: show it as it is.
    Source,
}

impl ErrorKind {
    pub fn name(self) -> &'static str {
        match self {
            ErrorKind::Playback => "playback",
            ErrorKind::File => "file",
            ErrorKind::Source => "source",
        }
    }
}

#[derive(Default)]
pub(super) struct Links {
    /// A song opened ahead of its turn that failed: tried again at its turn.
    pub(super) prep_failed: Option<String>,
    /// The error this worker showed last, and its kind.
    shown: Option<(String, ErrorKind)>,
}

impl Worker {
    /// Show `text` as the player's error.
    pub(super) fn set_error(&mut self, text: String, kind: ErrorKind) {
        self.state.lock().unwrap().error = Some(text.clone());
        self.links.shown = Some((text, kind));
    }

    /// The kind of the error shown now (one set elsewhere is a playback error).
    pub(super) fn error_kind(&self, shown: Option<&str>) -> ErrorKind {
        match (shown, &self.links.shown) {
            (Some(shown), Some((text, kind))) if shown == text => *kind,
            _ => ErrorKind::Playback,
        }
    }

    /// A song could not be opened. `popped`: it was taken out of the queue already.
    pub(super) fn open_failed(&mut self, item: QueueItem, error: anyhow::Error, popped: bool) {
        if !crate::catalogue::is_catalogue_track(&item.track) {
            if !popped {
                self.queue.pending.pop_front();
            }
            self.cannot_decode(&item, error);
            return;
        }
        if popped {
            self.queue.pending.push_front(item.clone());
        }
        let source = crate::sources::source_error(&error);
        let sentence = source.map_or_else(|| format!("{error:#}"), |e| e.message.clone());
        let resting = source.is_some_and(|e| e.retry_after.is_some());
        crate::logfile::warn(format!(
            "A song from a music source could not play ({}): {sentence}",
            item.track.title
        ));
        let another_plays = self.sink.as_ref().is_some_and(|s| !s.empty());
        if another_plays {
            // Opened ahead of its turn: quietly tried again when its turn comes.
            self.links.prep_failed = Some(item.track.id.clone());
            return;
        }
        self.links.prep_failed = None;
        self.loading = None;
        self.queue.touch();
        self.outside.failures += 1;
        if resting || self.outside.failures >= MAX_FAILURES {
            let line = if resting {
                sentence
            } else {
                format!(
                    "{sentence} {MAX_FAILURES} songs in a row could not play, so Needle stopped."
                )
            };
            self.outside.failures = 0;
            // Stop at this song, paused, with the queue as it is: Play tries it again.
            self.finish_listen();
            if let Some(active) = self.queue.active.take() {
                self.queue.previous.push(active);
            }
            let items = self.queue.tail();
            self.suspend(items, 0.);
            self.playing = false;
            self.set_error(line, ErrorKind::Source);
            return;
        }
        // The next song plays; the run of failures says its first sentence only.
        self.queue.pending.pop_front();
        if self.outside.failures == 1 {
            self.set_error(sentence, ErrorKind::Source);
        }
    }

    /// Whether the song first in line waits for its turn after a failed early open.
    pub(super) fn waits_for_its_turn(&self, item: &QueueItem) -> bool {
        self.links.prep_failed.as_deref() == Some(item.track.id.as_str())
            && self.sink.as_ref().is_some_and(|s| !s.empty())
    }

    /// The file type a catalogue song's link gave, on the song (the queue's copy and the one
    /// playing), and on its library row when that has none. For the player's chip.
    pub(super) fn note_format(&self, item: &mut QueueItem) {
        if !item.track.format.is_empty() {
            return;
        }
        let Some(format) = crate::sources::link_format(&item.track.id) else {
            return;
        };
        item.track.format = crate::sources::chip_format(&format);
        if let Ok(Some(mut row)) = self.library.track(&item.track.id)
            && row.format.is_empty()
        {
            row.format = item.track.format.clone();
            let _ = self.library.upsert(&row);
        }
    }
}
