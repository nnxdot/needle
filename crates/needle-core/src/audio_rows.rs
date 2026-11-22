//! The playback worker's part for a song's pair wherever it plays from.
//!
//! A song of a catalogue source knows its music video (`Track.catalogue.video_id`) when its
//! source's list said so. A library row made from it keeps that (and its page and ids) in the
//! row's own data, and nothing that writes the row again strips it (`CatalogueIds::merge`:
//! "Add to library" again from a list without it, a source's sync, "Refresh everything").
//!
//! A row made before that, or from a list that did not carry the video: when it plays, what the
//! source's lists gave lately is used, else the source is asked once for the song
//! (`song(id)`, on a helper thread; not while it said to try again later). What it answers is
//! put on the playing item, its copies in the queue, and the row (marked `looked_up`, so a song
//! with no video is not asked again), and the switch shows a moment later.
use super::*;
use crate::model::CatalogueIds;
use crate::video;

#[derive(Default)]
pub(super) struct RowsRun {
    /// Songs asked of their source since the start (one request a song).
    pub(super) asked: std::collections::HashSet<String>,
    /// What came back, by library id, for the tick to put in place.
    found: Arc<Mutex<Vec<(String, CatalogueIds)>>>,
}

/// What a source's song says of its own ids.
fn ids_of(song: &crate::catalogue::CatalogueSong) -> CatalogueIds {
    CatalogueIds {
        artist_id: song.artist_id.clone(),
        album_id: song.album_id.clone(),
        video_id: song.video_id.clone(),
        other_length: song.video_duration,
        web_url: crate::catalogue::web_url(&song.web_url),
        ..Default::default()
    }
}

impl Worker {
    /// A song started: when it is a source's song with no pair known yet, find it.
    pub(super) fn find_pair(&mut self, track: &Track) {
        if video::is_video(track) || !crate::catalogue::is_catalogue_track(track) {
            return;
        }
        let ids = track.catalogue.clone().unwrap_or_default();
        if !ids.video_id.is_empty() || ids.looked_up {
            return;
        }
        let Some((source, id)) = track.source().map(|(s, i)| (s.to_string(), i)) else {
            return;
        };
        // What the source's lists gave lately: no request.
        if let Some(seen) = crate::catalogue::seen_song(&source, &id)
            && !seen.video_id.is_empty()
        {
            self.rows
                .found
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((track.id.clone(), ids_of(&seen)));
            return;
        }
        if self.rows.asked.contains(&track.id) || crate::sources::resting(&source).is_some() {
            return;
        }
        #[cfg(test)]
        let finder = self
            .clock
            .song_finder
            .clone()
            .or_else(crate::catalogue::song_finder);
        #[cfg(not(test))]
        let finder = crate::catalogue::song_finder();
        let Some(finder) = finder else {
            return;
        };
        self.rows.asked.insert(track.id.clone());
        let (found, library_id) = (self.rows.found.clone(), track.id.clone());
        std::thread::spawn(move || {
            if let Some(song) = finder(&source, &id) {
                let mut ids = ids_of(&song);
                // Answered: a song with no video is not asked again.
                ids.looked_up = true;
                found
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((library_id, ids));
            }
        });
    }

    /// Put a pair found on the playing item, its copies in the queue, and its row.
    pub(super) fn take_pairs(&mut self) {
        let found: Vec<(String, CatalogueIds)> =
            std::mem::take(&mut *self.rows.found.lock().unwrap_or_else(|e| e.into_inner()));
        if found.is_empty() {
            return;
        }
        for (id, ids) in found {
            let fill = |item: &mut QueueItem| {
                if item.track.id == id {
                    item.track.catalogue =
                        CatalogueIds::merged(item.track.catalogue.as_ref(), Some(&ids));
                }
            };
            self.queue.active.iter_mut().for_each(fill);
            self.loading.iter_mut().for_each(fill);
            self.queue.staged.iter_mut().for_each(fill);
            self.queue.pending.iter_mut().for_each(fill);
            self.queue.previous.iter_mut().for_each(fill);
            self.queue.cycle.iter_mut().for_each(fill);
            self.queue.repeat_tail.iter_mut().for_each(fill);
            self.keep_on_row(&id, &ids);
        }
        self.queue.touch();
        self.clock.dirty = true;
    }

    /// Keep what is known of a song's source on its library row, when it has one.
    pub(super) fn keep_on_row(&self, id: &str, ids: &CatalogueIds) {
        if let Ok(Some(mut row)) = self.library.track(id) {
            let merged = CatalogueIds::merged(row.catalogue.as_ref(), Some(ids));
            if merged != row.catalogue {
                row.catalogue = merged;
                let _ = self.library.upsert(&row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::video_run::tests::{SOURCE, pair_items_as, source};
    use super::*;
    use crate::catalogue::{self, CatalogueSong, CatalogueVideo};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// `setup` with a real-time output: the fast fake one plays a 30 s song in 1.5 s, which a
    /// busy machine can let run out between two steps.
    fn setup() -> super::super::video_run::tests::Setup {
        let mut s = super::super::video_run::tests::setup();
        s.place = Some(super::super::tests::real_time_place());
        s.rig.worker.opener = Box::new(super::super::tests::ClockedOpener::default());
        s.rig.worker.stall_timeout = Duration::from_secs(3);
        s.rig.worker.seek_timeout = Duration::from_secs(3);
        s
    }

    fn song(n: &str, video: bool) -> CatalogueSong {
        CatalogueSong {
            source: source(),
            id: format!("s{n}"),
            title: format!("Song {n}"),
            artist: "Band".into(),
            artist_id: "r1".into(),
            album: "Album".into(),
            album_id: "a1".into(),
            duration: 30.,
            video_id: if video {
                format!("v{n}")
            } else {
                String::new()
            },
            video_duration: if video { 30. } else { 0. },
            web_url: format!("https://music.example.com/s{n}"),
            ..Default::default()
        }
    }

    fn row_of(s: &super::super::video_run::tests::Setup, id: &str) -> Track {
        s.rig.worker.library.track(id).unwrap().unwrap()
    }

    fn play(s: &mut super::super::video_run::tests::Setup, track: Track) {
        let id = track.id.clone();
        s.rig.run(Command::PlayAt(
            vec![QueueItem {
                track,
                reason: "Songs".into(),
            }],
            0,
        ));
        s.rig.until_active(&id);
    }

    fn other(s: &super::super::video_run::tests::Setup) -> Option<String> {
        s.rig
            .state()
            .current
            .and_then(|c| video::other_version(&c.track))
            .map(|t| t.id)
    }

    /// End to end: a catalogue song with its video, added to the library, played from Songs:
    /// the row has the pair, the page and the ids as the catalogue item does; "get ready" asks
    /// once; the switch goes to the video.
    #[test]
    fn a_row_from_a_source_has_its_pair() {
        let mut s = setup();
        s.rig.worker.switch.links = Some(s.links.clone());
        let ids = catalogue::add_to_library(&s.rig.worker.library, &[song("40", true)]).unwrap();
        let row = row_of(&s, &ids[0]);
        let item = catalogue::song_track(&song("40", true));
        assert_eq!(row.id, item.id);
        assert_eq!(row.catalogue, item.catalogue, "the pair, page and ids");
        assert_eq!(
            crate::sources::is_stream_only(&row),
            crate::sources::is_stream_only(&item)
        );
        play(&mut s, row.clone());
        assert!(other(&s).is_some(), "the switch shows");
        s.rig.run(Command::ReadyOther);
        let pair = s.pair.clone();
        s.rig
            .until("ready", move |_| pair.given.load(Ordering::SeqCst) == 1);
        s.rig.run(Command::SwitchVersion);
        let video_id = video::other_version(&row).unwrap().id;
        s.rig.until_active(&video_id);
        assert_eq!(s.pair.given.load(Ordering::SeqCst), 1);
    }

    /// Added again from a list that does not carry the video (an album page): the pair stays;
    /// a new id the list gives is taken.
    #[test]
    fn adding_again_without_the_pair_keeps_it() {
        let s = setup();
        let library = &s.rig.worker.library;
        catalogue::add_to_library(library, &[song("41", true)]).unwrap();
        let mut again = song("41", false);
        again.album_id = "a2".into();
        again.web_url = String::new();
        let ids = catalogue::add_to_library(library, &[again]).unwrap();
        let ids_now = row_of(&s, &ids[0]).catalogue.unwrap();
        assert_eq!(ids_now.video_id, "v41");
        assert_eq!(ids_now.album_id, "a2", "a new id is taken");
        assert_eq!(ids_now.web_url, "https://music.example.com/s41");
    }

    /// A source's sync (and "Refresh everything") rewrites the rows: the pair, page and ids
    /// stay unless the list gives new ones.
    #[test]
    fn a_sync_keeps_the_pair() {
        let s = setup();
        let library = &s.rig.worker.library;
        let ids = catalogue::add_to_library(library, &[song("42", true)]).unwrap();
        let listed = |extra: serde_json::Value| {
            let mut value = serde_json::json!({ "id": "s42", "title": "Song 42 (new title)" });
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            crate::sources::Song::from_value(&value).unwrap()
        };
        for full in [false, true] {
            crate::sources::apply_with(library, SOURCE, &[listed(serde_json::json!({}))], full)
                .unwrap();
            let row = row_of(&s, &ids[0]);
            assert_eq!(row.title, "Song 42 (new title)");
            assert_eq!(row.catalogue.unwrap().video_id, "v42", "full: {full}");
        }
        let new =
            listed(serde_json::json!({ "video_id": "v99", "web_url": "http://x.example.com" }));
        crate::sources::apply_with(library, SOURCE, &[new], false).unwrap();
        let ids_now = row_of(&s, &ids[0]).catalogue.unwrap();
        assert_eq!(ids_now.video_id, "v99", "the source's new video");
        assert_eq!(
            ids_now.web_url, "https://music.example.com/s42",
            "a bad link is no change"
        );
    }

    /// Played (its stream cached) and played again, the catalogue item is still itself: no
    /// row is made, and it keeps its pair.
    #[test]
    fn a_cached_song_keeps_its_pair() {
        // The fast fake output: the song plays to its end in about 1.5 s.
        let mut s = super::super::video_run::tests::setup();
        let (song_item, _) = pair_items_as("43", 30.);
        s.rig.run(Command::PlayAt(vec![song_item.clone()], 0));
        s.rig.until_active(&song_item.track.id);
        s.rig.until("played to its end", |w| !w.playing);
        assert!(
            s.rig
                .worker
                .library
                .track(&song_item.track.id)
                .unwrap()
                .is_none()
        );
        play(&mut s, song_item.track.clone());
        assert!(other(&s).is_some());
    }

    /// A queue saved and restored (a restart): a catalogue item that is not a row comes back
    /// whole with its pair; a row comes back as the row, with the pair the item knew.
    #[test]
    fn a_restored_queue_keeps_its_pairs() {
        let s = setup();
        let library = &s.rig.worker.library;
        let (lone, _) = pair_items_as("44", 30.);
        // A row made before this fix: no pair stored.
        let mut old_row = catalogue::song_track(&song("45", false));
        old_row.catalogue = None;
        library.upsert(&old_row).unwrap();
        let queued = QueueItem {
            track: catalogue::song_track(&song("45", true)),
            reason: "Album".into(),
        };
        let queue = Queue {
            active: Some(lone.clone()),
            pending: vec![queued].into(),
            ..Default::default()
        };
        let saved = serde_json::to_string(&queue.session(12.)).unwrap();
        let back: Session = serde_json::from_str(&saved).unwrap();
        let restored = back.resolve(library);
        assert_eq!(restored.items.len(), 2, "the catalogue item is not dropped");
        assert_eq!(restored.items[0].track.id, lone.track.id);
        assert!(video::other_version(&restored.items[0].track).is_some());
        assert_eq!(restored.items[1].track.id, old_row.id);
        assert_eq!(
            restored.items[1].track.catalogue.as_ref().unwrap().video_id,
            "v45",
            "the row, with the pair the queue knew"
        );
        // An old session (no catalogue items saved) still reads.
        let old: Session =
            serde_json::from_str(r#"{"current":null,"queue":[],"position":0,"repeat":"Off"}"#)
                .unwrap();
        assert!(old.catalogue.is_empty());
    }

    /// A row with no pair stored asks its source once when it plays; the pair then shows, and
    /// stays on the row. Played again: no second request. A source with no video for it is not
    /// asked again (even after a restart). A source that said "try again later" is not asked.
    #[test]
    fn an_old_row_asks_its_source_once() {
        let mut s = setup();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        s.rig.worker.clock.song_finder = Some(Arc::new(move |_: &str, id: &str| {
            count.fetch_add(1, Ordering::SeqCst);
            Some(song(id.trim_start_matches('s'), id == "s46"))
        }));
        let mut old = catalogue::song_track(&song("46", false));
        old.catalogue = None;
        s.rig.worker.library.upsert(&old).unwrap();
        play(&mut s, old.clone());
        s.rig.until("the pair", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| video::other_version(&i.track).is_some())
        });
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let row = row_of(&s, &old.id);
        let ids = row.catalogue.unwrap();
        assert_eq!(
            (ids.video_id.as_str(), ids.looked_up),
            ("v46", true),
            "kept on the row"
        );
        assert_eq!(ids.web_url, "https://music.example.com/s46");
        play(&mut s, old.clone());
        s.rig.worker.tick().unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 1, "no second request");
        // A song its source has no video for: asked once, then never again.
        let mut plain = catalogue::song_track(&song("47", false));
        plain.catalogue = None;
        s.rig.worker.library.upsert(&plain).unwrap();
        play(&mut s, plain.clone());
        s.rig.until("answered", |w| {
            w.library
                .track(&plain.id)
                .ok()
                .flatten()
                .and_then(|t| t.catalogue)
                .is_some_and(|c| c.looked_up)
        });
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        s.rig.worker.rows.asked.clear();
        let answered = row_of(&s, &plain.id);
        play(&mut s, answered);
        s.rig.worker.tick().unwrap();
        assert_eq!(
            asked.load(Ordering::SeqCst),
            2,
            "not asked again after a restart"
        );
        // A resting source is not asked.
        let resting = catalogue::ItemSource {
            id: "video-rows-resting".into(),
            name: "Resting".into(),
            mark: None,
            kind: catalogue::SourceKind::Catalogue,
        };
        catalogue::describe_sources([resting.clone()]);
        crate::sources::rest_for_tests("video-rows-resting", 600);
        let mut rested = catalogue::song_track(&CatalogueSong {
            source: resting,
            ..song("48", false)
        });
        rested.catalogue = None;
        s.rig.worker.find_pair(&rested);
        assert_eq!(asked.load(Ordering::SeqCst), 2, "resting: not asked");
    }

    /// What the source's lists gave lately gives an old row its pair with no request.
    #[test]
    fn a_seen_list_gives_the_pair_without_asking() {
        let mut s = setup();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        s.rig.worker.clock.song_finder = Some(Arc::new(move |_: &str, _: &str| {
            count.fetch_add(1, Ordering::SeqCst);
            None
        }));
        let mut old = catalogue::song_track(&song("49", false));
        old.catalogue = None;
        s.rig.worker.library.upsert(&old).unwrap();
        catalogue::remember(&[song("49", true)], &[]);
        play(&mut s, old.clone());
        s.rig.until("the pair", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| video::other_version(&i.track).is_some())
        });
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        assert_eq!(row_of(&s, &old.id).catalogue.unwrap().video_id, "v49");
    }

    /// From a video, the switch goes to the song's library row when there is one (its rating
    /// and plays), and the row learns its video.
    #[test]
    fn from_a_video_the_switch_goes_to_the_library_row() {
        let mut s = setup();
        let mut row = catalogue::song_track(&song("50", false));
        row.catalogue = None;
        row.rating = 4;
        s.rig.worker.library.upsert(&row).unwrap();
        let video = catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v50".into(),
            title: "Song 50 (Video)".into(),
            artist: "Band".into(),
            duration: 30.,
            song_id: "s50".into(),
            song_duration: 30.,
            ..Default::default()
        });
        play(&mut s, video.clone());
        s.rig.run(Command::SwitchVersion);
        s.rig.until_active(&row.id);
        let active = s.rig.worker.queue.active.clone().unwrap().track;
        assert_eq!(active.rating, 4, "the listener's own row");
        assert_eq!(active.title, "Song 50");
        assert_eq!(row_of(&s, &row.id).catalogue.unwrap().video_id, "v50");
    }

    /// A video that has a song shares the song's names (its artist, artist id and album where
    /// its own are missing), the heart, the radio seed, and the names that go out; its play is
    /// its own listen.
    #[test]
    fn a_video_shares_its_songs_names_heart_radio_and_what_goes_out() {
        let mut s = setup();
        let (mut song_item, video_item) = pair_items_as("70", 30.);
        song_item.track.album = "REVIVE+".into();
        song_item.track.catalogue.as_mut().unwrap().artist_id = "r70".into();
        // The video as an artist's own list gives it: no artist of its own.
        catalogue::remember(
            &[],
            &[CatalogueVideo {
                source: source(),
                id: "v70".into(),
                title: "Girls (Official MV)".into(),
                duration: 30.,
                song_id: "s70".into(),
                song_duration: 30.,
                ..Default::default()
            }],
        );
        s.rig.run(Command::PlayAt(vec![song_item.clone()], 0));
        s.rig.until_active(&song_item.track.id);
        s.rig.run(Command::SwitchVersion);
        s.rig.until_active(&video_item.track.id);
        let playing = s.rig.worker.queue.active.clone().unwrap().track;
        assert_eq!(playing.title, "Girls (Official MV)", "its own title");
        assert_eq!(playing.artist, "Band", "never Unknown artist");
        assert_eq!(playing.album, "REVIVE+", "the From <album> line");
        let ids = playing.catalogue.clone().unwrap();
        assert_eq!(ids.artist_id, "r70");
        assert_eq!(ids.song_title, "Girls");
        // What goes out: the song's names; the listen is the video's own.
        let (title, artist, album) = video::told_names(&playing);
        assert_eq!(
            (title.as_str(), artist.as_str(), album.as_str()),
            ("Girls", "Band", "REVIVE+")
        );
        let now = crate::integrations::NowPlaying::of(&playing);
        assert_eq!(now.title, "Girls");
        let listen = s.rig.worker.listen.clone().unwrap();
        assert_eq!(listen.track_id, song_item.track.id, "a play of the song");
        assert_eq!(listen.title, "Girls", "sent as the song");
        // The radio starts from the song.
        assert_eq!(
            video::radio_seed(&playing),
            Some(catalogue::Seed::Song("s70".into()))
        );
        // The heart: the song's, also while the song is not in the library (it does what a heart
        // on that song does); the song's row once it is.
        assert_eq!(
            video::heart_id(&s.rig.worker.library, &playing),
            Some(song_item.track.id.clone())
        );
        s.rig.worker.library.upsert(&song_item.track).unwrap();
        assert_eq!(
            video::heart_id(&s.rig.worker.library, &playing),
            Some(song_item.track.id.clone())
        );
        // A video played straight from the artist's list, its song seen: the song's names too.
        catalogue::remember(&[song("71", true)], &[]);
        let from_list = catalogue::video_track(&CatalogueVideo {
            source: source(),
            id: "v71".into(),
            title: "Song 71 MV".into(),
            song_id: "s71".into(),
            ..Default::default()
        });
        assert_eq!(from_list.artist, "Band");
        assert_eq!(from_list.album, "Album");
    }

    /// The plays recorded for an item: (heard seconds, qualified).
    fn plays_of(s: &super::super::video_run::tests::Setup, id: &str) -> Vec<(f64, bool)> {
        let db = s.rig.worker.library.connection().unwrap();
        let mut statement = db
            .prepare("SELECT data FROM listens WHERE track_id=?1")
            .unwrap();
        statement
            .query_map([id], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|d| {
                let l: Listen = serde_json::from_str(&d.unwrap()).unwrap();
                (l.listened_seconds, l.qualified)
            })
            .collect()
    }

    /// A source song from a link stream: what counts as heard is how far its place moved
    /// while it played. A jump forward is no listening (no false scrobble); a whole play is one
    /// play that counts.
    #[test]
    fn a_link_songs_play_counts_what_was_heard() {
        // The fast fake output: 30 s songs play in about 1.5 s.
        let mut s = super::super::video_run::tests::setup();
        let (song, _) = pair_items_as("110", 30.);
        let mut list = vec![song.clone()];
        list.extend(s.rig.items(&["next"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until_active(&song.track.id);
        s.rig.until("3 s in", |w| w.position() > 3.);
        s.rig.run(Command::Seek(25.));
        s.rig.until("the next song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "next")
        });
        let plays = plays_of(&s, &song.track.id);
        assert_eq!(plays.len(), 1);
        assert!(plays[0].0 < 12., "the jump is not heard: {}", plays[0].0);
        assert!(!plays[0].1, "not half of it: no scrobble");
        // Played whole: it counts.
        let (whole, _) = pair_items_as("111", 30.);
        let mut list = vec![whole.clone()];
        list.extend(s.rig.items(&["next2"]));
        s.rig.run(Command::PlayAt(list, 0));
        s.rig.until("the next song", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == "next2")
        });
        let plays = plays_of(&s, &whole.track.id);
        assert_eq!(plays.len(), 1, "one play");
        // More than half heard (the fast fake output can end between two ticks of a busy
        // machine: its last seconds are not counted), so it counts.
        assert!(plays[0].0 > 15. && plays[0].1, "{plays:?}");
    }

    /// A play open at the quit goes on after the restart when the same song resumes: one
    /// play, not two.
    #[test]
    fn a_play_goes_on_after_a_restart() {
        let mut s =
            super::super::video_run::tests::setup_with(crate::sources::link_tests::Serve::new(
                super::super::video_run::tests::wav(120),
                "audio/wav",
            ));
        let (mut song, _) = pair_items_as("112", 120.);
        song.track.duration = 120.;
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until_active(&song.track.id);
        s.rig.until("20 s in", |w| w.position() > 20.);
        let play = s.rig.worker.listen.clone().unwrap();
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        assert!(
            plays_of(&s, &song.track.id).is_empty(),
            "kept, not recorded yet"
        );
        // Start again on the same library: the play waits with its song.
        let library = s.rig.worker.library.clone();
        let opener = s.rig.worker.stream_opener.clone();
        let mut again = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(super::super::tests::FakeOpener::with(
                &["Speakers"],
                Some("Speakers"),
            )),
        );
        again.stream_opener = opener;
        s.rig.worker = again;
        let kept = s.rig.worker.listen.clone().unwrap();
        assert_eq!(kept.id, play.id, "the same play");
        s.rig.run(Command::Toggle);
        s.rig.until_active(&song.track.id);
        let id = song.track.id.clone();
        s.rig.until("the play is recorded at the end", move |w| {
            w.library
                .connection()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM listens WHERE track_id=?1",
                    [&id],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
                > 0
        });
        let plays = plays_of(&s, &song.track.id);
        assert_eq!(plays.len(), 1, "one play for the whole song: {plays:?}");
        assert!(plays[0].1);
    }

    /// A source's song and a music video of it, not in the library: their cover links come back
    /// with the queue after a restart (no list needed), and the play keeps its cover for history.
    #[test]
    fn covers_come_back_after_a_restart() {
        let mut s = super::super::video_run::tests::setup();
        let (mut song, mut video) = pair_items_as("130", 30.);
        song.track.catalogue.as_mut().unwrap().picture = "https://covers.example/s130.jpg".into();
        crate::video::fill_from_song(&mut video.track, &song.track);
        let cover = Some("https://covers.example/s130.jpg".to_string());
        s.rig
            .run(Command::PlayAt(vec![song.clone(), video.clone()], 0));
        s.rig.until_active(&song.track.id);
        assert_eq!(
            s.rig.worker.listen.as_ref().map(|l| l.cover.clone()),
            cover.clone(),
            "the play keeps its cover"
        );
        s.rig.run(Command::Toggle);
        assert!(!s.rig.worker.handle(Command::Shutdown).unwrap());
        let library = s.rig.worker.library.clone();
        let again = Worker::new(
            library,
            Arc::new(Mutex::new(PlaybackState::default())),
            Settings::default(),
            Box::new(super::super::tests::FakeOpener::with(
                &["Speakers"],
                Some("Speakers"),
            )),
        );
        let active = again.queue.active.clone().expect("the queue comes back");
        assert_eq!(active.track.id, song.track.id);
        assert_eq!(crate::video::small_cover_link(&active.track), cover);
        let next = again.queue.upcoming();
        let restored = next
            .iter()
            .find(|i| i.track.id == video.track.id)
            .expect("the video comes back");
        assert_eq!(
            crate::video::small_cover_link(&restored.track),
            cover,
            "the video wears its song's cover"
        );
    }

    /// A kept stream of a video that cannot be read (a bad file in the cache, as a long-used
    /// test copy may hold) no longer fails every play, a restart too: it goes, and the video is
    /// fetched again and plays.
    #[test]
    fn a_kept_stream_that_cannot_be_read_is_fetched_again() {
        let mut s = super::super::video_run::tests::setup();
        let (_, video) = pair_items_as("150", 30.);
        let path = crate::sources::cache_path_in(s.cache.path(), &video.track).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"not a sound file at all").unwrap();
        s.rig.run(Command::PlayAt(vec![video.clone()], 0));
        s.rig.until("the video plays", |w| {
            w.queue
                .active
                .as_ref()
                .is_some_and(|i| i.track.id == video.track.id)
                && w.playing
                && w.position() > 0.5
        });
        assert!(s.rig.state().error.is_none());
    }

    /// A video that only an app's own player could play (picture and sound in one file) where
    /// the app has none: it stops with one plain line, never "playing" with nothing playing.
    #[test]
    fn a_video_nothing_here_can_play_stops_with_a_line() {
        let mut s = super::super::video_run::tests::setup();
        s.pair
            .muxed_only
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let (_, video) = pair_items_as("151", 30.);
        s.rig.run(Command::PlayAt(vec![video], 0));
        s.rig.until("stopped, with its line", |w| {
            !w.playing && w.state.lock().unwrap().error.is_some()
        });
    }

    /// A song that failed to open while nothing is active is a failure that shows its line, even
    /// when the output still holds something: it is not held back for a turn that never comes.
    #[test]
    fn a_failed_open_with_nothing_active_is_not_held_back() {
        let mut s = super::super::video_run::tests::setup();
        let (song, video) = pair_items_as("152", 30.);
        s.rig.run(Command::PlayAt(vec![song.clone()], 0));
        s.rig.until("the song plays", |w| w.position() > 0.5);
        assert!(!s.rig.worker.sink.as_ref().unwrap().empty());
        // Something left in the output with nothing active (how it got there is not known).
        s.rig.worker.queue.active = None;
        s.rig.worker.queue.pending.push_front(video.clone());
        s.rig
            .worker
            .open_failed(video, anyhow::anyhow!("403 Forbidden"), false);
        assert!(s.rig.worker.links.prep_failed.is_none(), "not held back");
        assert_eq!(s.rig.worker.outside.failures, 1, "counted");
        assert!(s.rig.state().error.is_some(), "its line shows");
    }

    /// "Playing" with no item and nothing on its way while the output still holds something
    /// (what an iPhone run logged after a switched video's end on Repeat One): within 2 s the
    /// end is played as at any end. Repeat One plays the last item again; Repeat Off stops and
    /// says so, the output closed.
    #[test]
    fn playing_with_no_item_recovers_as_an_end() {
        for repeat in [Repeat::One, Repeat::Off] {
            let s0 = super::super::video_run::tests::setup();
            let place = super::super::tests::real_time_place();
            let mut s = s0;
            s.place = Some(place);
            s.rig.worker.opener = Box::new(super::super::tests::ClockedOpener::default());
            let (song, _) = pair_items_as("160", 30.);
            s.rig.run(Command::Repeat(repeat));
            s.rig.run(Command::PlayAt(vec![song.clone()], 0));
            s.rig.until_active(&song.track.id);
            s.rig.until("playing", |w| w.position() > 0.3);
            // The state the iPhone logged: the item gone from the queue, the output still on.
            let active = s.rig.worker.queue.active.take().unwrap();
            s.rig.worker.queue.previous.push(active);
            assert!(!s.rig.worker.sink.as_ref().unwrap().empty());
            let start = Instant::now();
            s.rig.until("recovered", |w| {
                w.queue.active.is_some() || w.loading.is_some() || !w.playing
            });
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "{:?}",
                start.elapsed()
            );
            match repeat {
                Repeat::One => {
                    s.rig.until_active(&song.track.id);
                    assert!(s.rig.worker.playing, "it plays again");
                }
                _ => {
                    assert!(!s.rig.worker.playing, "it stops and says so");
                    assert!(s.rig.worker.sink.is_none(), "the output closed");
                }
            }
        }
    }
}
