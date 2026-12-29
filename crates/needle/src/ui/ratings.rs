//! One writer for hearts and stars. A click changes the visible copy immediately. The queue
//! and music servers see successful changes in database order.
use super::{AppView, Command, Event, Library, Player, QueueItem, SharedTrack, Track, motion};
use crossbeam_channel::Sender;
use needle_core::plugins::{PluginEvent, PluginHost};
use std::{collections::HashMap, sync::Arc, thread::JoinHandle};

struct Edit {
    sequence: u64,
    ids: Vec<String>,
    stars: i64,
    library_only: bool,
    current: Option<SharedTrack>,
    queue: Arc<Vec<QueueItem>>,
}

pub(super) struct Saved {
    sequence: u64,
    ids: Vec<String>,
    // A service heart with no local row is handled separately by the likes service.
    result: Result<Option<i64>, String>,
}

impl Edit {
    fn write(&self, library: &Library) -> anyhow::Result<Option<Vec<String>>> {
        let known = library.known_ids(&self.ids)?;
        // A video with no row of its own uses the song's row. Search the captured queue
        // once for all unknown IDs, not once for every song in a large selection.
        let mut targets = self.ids.clone();
        if self.ids.iter().any(|id| !known.contains(id)) {
            let mut songs = HashMap::new();
            let mut unknown: std::collections::HashSet<_> =
                self.ids.iter().filter(|id| !known.contains(*id)).collect();
            for track in self
                .current
                .iter()
                .chain(self.queue.iter().map(|i| &i.track))
            {
                if unknown.remove(&track.id) {
                    if let Some(song) = needle_core::video::song_id_of(track) {
                        songs.insert(&track.id, song);
                    }
                    if unknown.is_empty() {
                        break;
                    }
                }
            }
            for target in &mut targets {
                if let Some(song) = songs.get(target) {
                    *target = song.clone();
                }
            }
        }
        if self.library_only && library.track(&targets[0])?.is_none_or(|t| t.missing) {
            return Ok(None);
        }
        library.rate_many(&targets, self.stars)?;
        Ok(Some(targets))
    }
}

#[derive(Default)]
struct Pending {
    sequence: u64,
    stars: i64,
    confirmed: Option<i64>,
}

#[derive(Default)]
struct Preview(HashMap<String, Pending>);

impl Preview {
    fn begin(&mut self, sequence: u64, ids: &[String], stars: i64) {
        for id in ids {
            let row = self.0.entry(id.clone()).or_default();
            row.sequence = sequence;
            row.stars = stars;
        }
    }

    fn overlay(&mut self, track: &Track) -> Option<i64> {
        let row = self.0.get_mut(&track.id)?;
        row.confirmed.get_or_insert(track.rating);
        (track.rating != row.stars).then_some(row.stars)
    }

    /// The writer returns in order. Even a superseded success changes the value to restore
    /// if the latest click fails. An older failure must never roll back a newer click.
    fn finish(&mut self, saved: Saved) -> (HashMap<String, i64>, Option<String>) {
        let mut changes = HashMap::new();
        let rating = saved.result.as_ref().ok().copied().flatten();
        for id in saved.ids {
            if let Some(row) = self.0.get_mut(&id) {
                if let Some(stars) = rating {
                    row.confirmed = Some(stars);
                }
                if row.sequence > saved.sequence {
                    continue;
                }
                if let Some(stars) = row.confirmed.filter(|&s| s != row.stars) {
                    changes.insert(id.clone(), stars);
                }
                self.0.remove(&id);
            } else if let Some(stars) = rating {
                // A video was resolved to this song by the worker.
                changes.insert(id, stars);
            }
        }
        (changes, saved.result.err())
    }
}

pub(super) struct Ratings {
    jobs: Option<Sender<Edit>>,
    worker: Option<JoinHandle<()>>,
    sequence: u64,
    preview: Preview,
    // A block already being read can arrive after an edit committed, from an older
    // SQLite snapshot. Keep those successful edits only for the life of this load.
    during_load: HashMap<String, i64>,
}

impl Ratings {
    pub(super) fn new(
        library: Library,
        player: Player,
        plugins: PluginHost,
        events: Sender<Event>,
    ) -> Self {
        let (jobs, inbox) = crossbeam_channel::unbounded::<Edit>();
        let worker = std::thread::Builder::new()
            .name("ratings".into())
            .spawn(move || {
                for edit in inbox {
                    let result = edit.write(&library);
                    let mut ids = edit.ids;
                    let result = result.map_err(|e| e.to_string()).map(|targets| {
                        let mut targets = targets?;
                        for id in targets.iter().filter(|id| id.starts_with("src-")) {
                            plugins.send(PluginEvent::Rated {
                                track_id: id.clone(),
                                stars: edit.stars,
                            });
                        }
                        // Keep the video's player copy and its song's library copy in sync.
                        for i in 0..targets.len() {
                            if targets[i] != ids[i] {
                                targets.push(ids[i].clone());
                                ids.push(targets[i].clone());
                            }
                        }
                        player.send(Command::Rated(targets, edit.stars));
                        Some(edit.stars)
                    });
                    let _ = events.send(Event::Ratings(Saved {
                        sequence: edit.sequence,
                        ids,
                        result,
                    }));
                }
            })
            .ok();
        Self {
            jobs: Some(jobs),
            worker,
            sequence: 0,
            preview: Preview::default(),
            during_load: HashMap::new(),
        }
    }

    pub(super) fn finish(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub(super) fn overlay(&mut self, track: &mut SharedTrack) {
        if let Some(stars) = self.preview.overlay(track) {
            track.rating = stars;
        }
    }

    pub(super) fn end_load(&mut self) {
        self.during_load.clear();
    }

    pub(super) fn arriving(&mut self, rows: &mut [SharedTrack], complete: bool) {
        if !self.during_load.is_empty() {
            for track in rows.iter_mut() {
                if let Some(&stars) = self.during_load.get(&track.id)
                    && track.rating != stars
                {
                    track.rating = stars;
                }
            }
        }
        if !self.preview.0.is_empty() {
            for track in rows {
                self.overlay(track);
            }
        }
        if complete {
            self.end_load();
        }
    }
}

impl AppView {
    pub(super) fn set_rating(&mut self, ids: &[String], rating: i64) {
        self.queue_rating(ids, rating, false);
    }

    pub(super) fn rate_heart(&mut self, track: &Track, rating: i64) {
        self.queue_rating(std::slice::from_ref(&track.id), rating, true);
    }

    fn queue_rating(&mut self, ids: &[String], rating: i64, library_only: bool) {
        if ids.is_empty() {
            return;
        }
        if motion::by_key() {
            self.heart_pop = None;
        } else if let [id] = ids
            && rating >= 4
        {
            let serial = self.heart_pop.as_ref().map_or(0, |(_, n)| n + 1);
            self.heart_pop = Some((id.clone(), serial));
        }
        self.ratings.sequence += 1;
        let sequence = self.ratings.sequence;
        let edit = Edit {
            sequence,
            ids: ids.to_vec(),
            stars: rating,
            library_only,
            current: self.playback.current.as_ref().map(|i| i.track.clone()),
            queue: self.playback.queue.clone(),
        };
        if !self
            .ratings
            .jobs
            .as_ref()
            .is_some_and(|jobs| jobs.send(edit).is_ok())
        {
            self.fail("Could not save the rating.");
            return;
        }
        self.ratings.preview.begin(sequence, ids, rating);
        for track in &mut self.tracks {
            self.ratings.overlay(track);
        }
        if let Some(track) = &mut self.focused
            && let Some(stars) = self.ratings.preview.overlay(track)
        {
            track.rating = stars;
        }
        if let Some(item) = &mut self.playback.current {
            self.ratings.overlay(&mut item.track);
        }
    }

    pub(super) fn ratings_saved(&mut self, saved: Saved) {
        if (self.loading || self.tracks.len() < self.matched_total)
            && !self.page.is_grid()
            && let Ok(Some(stars)) = saved.result
        {
            self.ratings
                .during_load
                .extend(saved.ids.iter().map(|id| (id.clone(), stars)));
        }
        let (changes, error) = self.ratings.preview.finish(saved);
        if !changes.is_empty() {
            for track in self
                .tracks
                .iter_mut()
                .chain(self.playback.current.iter_mut().map(|i| &mut i.track))
            {
                if let Some(&stars) = changes.get(&track.id)
                    && track.rating != stars
                {
                    track.rating = stars;
                }
            }
            if let Some(track) = &mut self.focused
                && let Some(&stars) = changes.get(&track.id)
            {
                track.rating = stars;
            }
        }
        if let Some(error) = error {
            self.fail(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use needle_core::{model::CatalogueIds, sources, video};

    #[test]
    fn overlapping_edits_undo_only_failed_rows_and_keep_the_last_success() {
        let mut preview = Preview::default();
        let a = Track {
            id: "a".into(),
            rating: 1,
            ..Default::default()
        };
        let b = Track {
            id: "b".into(),
            rating: 3,
            ..Default::default()
        };
        let ids = vec![a.id.clone(), b.id.clone()];
        preview.begin(1, &ids, 5);
        assert_eq!(preview.overlay(&a), Some(5));
        assert_eq!(preview.overlay(&b), Some(5));
        preview.begin(2, &ids[..1], 0);
        let (changes, _) = preview.finish(Saved {
            sequence: 1,
            ids: ids.clone(),
            result: Err("busy".into()),
        });
        assert_eq!(changes, HashMap::from([(b.id, 3)]));
        // A stale player poll or an arriving list block must keep the second click.
        assert_eq!(preview.overlay(&a), Some(0));
        preview.begin(3, &ids[..1], 4);
        assert!(
            preview
                .finish(Saved {
                    sequence: 2,
                    ids: ids[..1].to_vec(),
                    result: Ok(Some(0)),
                })
                .0
                .is_empty()
        );
        assert_eq!(preview.overlay(&a), Some(4));
        let (changes, _) = preview.finish(Saved {
            sequence: 3,
            ids: ids[..1].to_vec(),
            result: Err("busy".into()),
        });
        assert_eq!(changes, HashMap::from([(a.id, 0)]));
        assert!(preview.0.is_empty());
    }

    #[test]
    fn rows_from_a_stale_snapshot_keep_committed_and_pending_edits() {
        let id = String::from("a");
        let mut ratings = Ratings {
            jobs: None,
            worker: None,
            sequence: 0,
            preview: Preview::default(),
            during_load: HashMap::from([(id.clone(), 4)]),
        };
        let row = SharedTrack::from(Track {
            id: id.clone(),
            ..Default::default()
        });
        let mut block = [row.clone()];
        ratings.arriving(&mut block, false);
        assert_eq!(block[0].rating, 4);
        ratings.preview.begin(1, std::slice::from_ref(&id), 3);
        let mut block = [row];
        ratings.arriving(&mut block, true);
        assert_eq!(block[0].rating, 3);
        assert!(ratings.during_load.is_empty());
        assert_eq!(
            ratings
                .preview
                .finish(Saved {
                    sequence: 1,
                    ids: vec![id.clone()],
                    result: Err("busy".into()),
                })
                .0[&id],
            4
        );
    }

    #[test]
    fn heart_uses_the_queued_videos_song_unless_the_video_has_its_own_row() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path()).unwrap();
        let mut video = sources::to_track(
            "test",
            &sources::Song {
                id: format!("{}12", video::PREFIX),
                ..Default::default()
            },
            1,
        );
        video.catalogue = Some(CatalogueIds {
            song_id: "34".into(),
            ..Default::default()
        });
        let song = video::other_version(&video).unwrap();
        let edit = Edit {
            sequence: 1,
            ids: vec![video.id.clone()],
            stars: 5,
            library_only: true,
            current: None,
            queue: Arc::new(vec![QueueItem {
                track: video.clone().into(),
                reason: String::new(),
            }]),
        };
        assert_eq!(edit.write(&library).unwrap(), None);
        library.upsert(&song).unwrap();
        assert_eq!(edit.write(&library).unwrap(), Some(vec![song.id.clone()]));
        assert_eq!(library.track(&song.id).unwrap().unwrap().rating, 5);
        library.upsert(&video).unwrap();
        let edit = Edit { stars: 2, ..edit };
        assert_eq!(edit.write(&library).unwrap(), Some(vec![video.id.clone()]));
        assert_eq!(library.track(&video.id).unwrap().unwrap().rating, 2);
        assert_eq!(library.track(&song.id).unwrap().unwrap().rating, 5);
    }
}
