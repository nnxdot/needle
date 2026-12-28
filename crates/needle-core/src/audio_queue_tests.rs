//! A long session, Previous pressed again and again (also faster than a song loads), then a tap
//! on each song up next: each tap plays exactly that song, and Up next and Previous stay whole
//! (no song lost, none doubled). The phones' tap in Up next is `Command::Jump(index)` (the
//! bridge's `jump`), the computer's and the Mac's `Command::JumpTo(id, index)`.

use super::tests::{FakeOpener, Rig, ids, rig};
use super::*;

const SONGS: usize = 90;

fn names(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i:02}")).collect()
}

fn list(rig: &Rig, names: &[String]) -> Vec<QueueItem> {
    rig.items(&names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Ticks until a song plays (none loading) and the list the phones read is the queue's own.
fn settle(rig: &mut Rig) {
    rig.until("a song plays and Up next is published", |w| {
        w.loading.is_none() && w.queue.active.is_some() && w.published_version == w.queue.version
    });
}

/// What the phone shows as Up next.
fn shown(rig: &Rig) -> Vec<String> {
    ids(rig.state().queue.iter())
}

/// The queue's parts, for a failure's message.
fn dump(rig: &Rig) -> String {
    let q = &rig.worker.queue;
    format!(
        "previous {:?} active {:?} staged {:?} pending {:?} held {:?} loading {:?} shown {:?}",
        ids(&q.previous),
        ids(&q.active),
        ids(&q.staged),
        ids(&q.pending),
        ids(&q.repeat_tail),
        ids(&rig.worker.loading),
        shown(rig)
    )
}

/// Every song of the session is in Previous, playing, or Up next, once.
fn assert_whole(rig: &Rig, all: &[String], when: &str) {
    let q = &rig.worker.queue;
    let mut now: Vec<String> = ids(q.previous.iter().chain(q.active.iter()));
    now.extend(ids(&q.upcoming()));
    now.sort();
    let mut want = all.to_vec();
    want.sort();
    assert_eq!(now, want, "{when}: a song lost or doubled: {}", dump(rig));
}

/// A long session: songs skipped, played to their end, and jumped to in Up next.
fn session(rig: &mut Rig, all: &[String]) {
    rig.run(Command::PlayAt(list(rig, all), 0));
    settle(rig);
    for step in 0..30 {
        let before = rig.active();
        match step % 3 {
            0 => rig.run(Command::Next),
            1 => {
                // Played to its end.
                rig.run(Command::Seek(59.8));
            }
            _ => {
                let up = shown(rig);
                let at = step % 4;
                assert!(at < up.len(), "step {step}: {}", dump(rig));
                rig.run(Command::Jump(at));
                rig.until_active(&up[at]);
            }
        }
        rig.until("the next song", |w| {
            w.queue.active.as_ref().map(|i| i.track.id.clone()) != before
        });
        settle(rig);
        assert_whole(rig, all, &format!("session step {step}"));
    }
}

/// Previous `times` times, as fast as a finger: every other press comes before the song the
/// last one asked for has started (no tick between).
fn spam_previous(rig: &mut Rig, all: &[String], times: usize) {
    for press in 0..times {
        if press % 2 == 0 {
            rig.worker.handle(Command::Previous).unwrap();
        } else {
            rig.run(Command::Previous);
        }
    }
    settle(rig);
    assert_whole(rig, all, "after Previous");
}

/// Taps each place of Up next in turn (the first, the second, ... and the last), as the phone
/// does: each tap plays exactly the song shown there, with what follows it up next.
fn tap_each(rig: &mut Rig, all: &[String], jump: impl Fn(&[String], usize) -> Command) {
    let mut place = 0;
    loop {
        let up = shown(rig);
        if up.is_empty() {
            break;
        }
        let at = if place % 3 == 2 {
            up.len() - 1
        } else {
            place.min(up.len() - 1)
        };
        let playing = rig.active().unwrap();
        let previous = ids(&rig.worker.queue.previous);
        rig.run(jump(&up, at));
        rig.until_active(&up[at]);
        settle(rig);
        assert!(
            rig.state().error.is_none(),
            "tap {at}: {:?}",
            rig.state().error
        );
        assert_eq!(shown(rig), up[at + 1..], "tap {at} of {up:?}");
        // The playing song and the songs jumped over are kept for Previous, in order.
        let mut want = previous;
        want.push(playing);
        want.extend_from_slice(&up[..at]);
        assert_eq!(
            ids(&rig.worker.queue.previous),
            want,
            "Previous after tap {at}"
        );
        assert_whole(rig, all, &format!("tap {at}"));
        place += 1;
    }
}

fn by_index(_: &[String], at: usize) -> Command {
    Command::Jump(at)
}
fn by_id(up: &[String], at: usize) -> Command {
    Command::JumpTo(up[at].clone(), at)
}

fn speakers() -> Rig {
    rig(
        FakeOpener::with(&["Speakers"], Some("Speakers")),
        Settings::default(),
    )
}

/// Exercise repeated seeks, device-independent decoding, and queue publication on
/// one player. Retain only a weak handle so that a reference leak is observable.
#[test]
#[ignore = "long playback stress test with a simulated audio output"]
fn sustained_queue_and_seek_stress() {
    let devices = FakeOpener::with(&["Speakers"], Some("Speakers"));
    let mut rig = rig(devices.clone(), Settings::default());
    let mut opens = 0;
    let all = names("s", SONGS);
    rig.run(Command::PlayAt(list(&rig, &all), 0));
    settle(&mut rig);
    for round in 1..=500 {
        let old = Arc::downgrade(&rig.state().queue);
        for step in 0..24 {
            rig.run(Command::Next);
            settle(&mut rig);
            rig.run(Command::Seek((step + 1) as f64));
            rig.until("seek settles", |w| w.pending_seek.is_none());
            assert_whole(&rig, &all, "after seek");
        }
        // One Previous can restart the current item. The extras hold the first.
        spam_previous(&mut rig, &all, 28);
        assert_eq!(rig.active().as_deref(), Some("s00"));
        assert!(old.upgrade().is_none(), "retained stale queue snapshot");
        assert!(rig.state().error.is_none());
        opens += devices.drain_open_history();
        println!(
            "round {round} · process {} · {opens} opens",
            std::process::id()
        );
    }
}

#[test]
fn taps_in_up_next_after_many_previous_play_the_song_tapped() {
    for jump in [by_index as fn(&[String], usize) -> Command, by_id] {
        let mut rig = speakers();
        let all = names("s", SONGS);
        session(&mut rig, &all);
        spam_previous(&mut rig, &all, 25);
        tap_each(&mut rig, &all, jump);
    }
}

#[test]
fn previous_pressed_more_often_than_songs_were_played_keeps_the_queue() {
    let mut rig = speakers();
    let all = names("s", 12);
    rig.run(Command::PlayAt(list(&rig, &all), 0));
    settle(&mut rig);
    for _ in 0..5 {
        rig.run(Command::Next);
        settle(&mut rig);
    }
    // Far more presses than songs behind: the first song plays, everything else is up next.
    spam_previous(&mut rig, &all, 20);
    assert_eq!(rig.active().as_deref(), Some("s00"));
    assert!(rig.worker.queue.previous.is_empty());
    assert_eq!(shown(&rig), all[1..]);
    tap_each(&mut rig, &all, by_index);
}

#[test]
fn taps_after_many_previous_with_shuffle() {
    let mut rig = speakers();
    let all = names("s", SONGS);
    rig.run(Command::SetShuffle(true));
    session(&mut rig, &all);
    spam_previous(&mut rig, &all, 25);
    tap_each(&mut rig, &all, by_index);
}

#[test]
fn taps_after_many_previous_under_repeat_all_keep_the_whole_list() {
    let mut rig = speakers();
    let all = names("s", SONGS);
    rig.run(Command::Repeat(Repeat::All));
    session(&mut rig, &all);
    spam_previous(&mut rig, &all, 25);
    // Repeat All plays the whole list again after its end, not only the songs from the one
    // Previous reached.
    assert_eq!(rig.worker.queue.list().len(), SONGS, "the Repeat list");
    tap_each(&mut rig, &all, by_index);
    assert_eq!(rig.worker.queue.list().len(), SONGS, "the Repeat list");
}

#[test]
fn taps_after_many_previous_under_repeat_one() {
    let mut rig = speakers();
    let all = names("s", SONGS);
    session(&mut rig, &all);
    rig.run(Command::Repeat(Repeat::One));
    settle(&mut rig);
    // Next under Repeat One goes on to the next song, and keeps the one before for Previous.
    rig.run(Command::Next);
    settle(&mut rig);
    assert_whole(&rig, &all, "Next under Repeat One");
    spam_previous(&mut rig, &all, 25);
    tap_each(&mut rig, &all, by_index);
}

#[test]
fn a_tap_on_a_list_read_before_previous_plays_the_song_tapped() {
    // The phone shows Up next as it was a moment ago: Previous was pressed since.
    let mut rig = speakers();
    let all = names("s", 12);
    rig.run(Command::PlayAt(list(&rig, &all), 0));
    settle(&mut rig);
    for _ in 0..5 {
        rig.run(Command::Next);
        settle(&mut rig);
    }
    let up = shown(&rig);
    rig.worker.handle(Command::Previous).unwrap();
    rig.run(Command::JumpTo(up[2].clone(), 2));
    rig.until_active(&up[2]);
    settle(&mut rig);
    assert_eq!(shown(&rig), up[3..]);
    assert_whole(&rig, &all, "a tap on an old list");
    // A song no longer up next says so, and the song playing goes on.
    let playing = rig.active();
    let gone = rig.worker.handle(Command::JumpTo("s00".into(), 0));
    assert!(gone.is_err(), "a tap that cannot play says why");
    assert_eq!(rig.active(), playing);
    assert!(rig.worker.handle(Command::Jump(99)).is_err());
}

/// A queue with a source's song and a video, which open on a helper thread and take a while:
/// Previous is pressed again and again while one is still loading.
#[test]
fn taps_after_previous_while_a_source_song_and_a_video_load() {
    let mut rig = speakers();
    let fixture = rig.items(&["x"])[0].track.path.clone();
    rig.worker.stream_opener = Some(Arc::new(move |_track| {
        std::thread::sleep(Duration::from_millis(120));
        crate::audio_file::decode_track(&Track {
            path: fixture.clone(),
            ..Default::default()
        })
    }));
    let streamed = |id: &str| {
        let track = Track {
            id: id.into(),
            title: id.into(),
            path: crate::sources::path_for("queuetest", id),
            duration: 60.,
            ..Default::default()
        };
        QueueItem {
            track: track.into(),
            reason: "test".into(),
        }
    };
    let mut all = names("s", 20);
    let mut items = list(&rig, &all);
    items.insert(3, streamed("src1"));
    items.insert(6, streamed(&format!("{}v1", crate::video::PREFIX)));
    all.insert(3, "src1".into());
    all.insert(6, format!("{}v1", crate::video::PREFIX));
    rig.run(Command::PlayAt(items, 0));
    settle(&mut rig);
    for _ in 0..10 {
        rig.run(Command::Next);
        settle(&mut rig);
        assert_whole(&rig, &all, "Next");
    }
    // Back across the video and the source's song, faster than they load.
    for _ in 0..8 {
        rig.run(Command::Previous);
    }
    settle(&mut rig);
    assert_whole(&rig, &all, "Previous while loading");
    // A tap while the song Previous reached is still loading.
    rig.run(Command::Previous);
    let up = ids(&rig.worker.queue.upcoming());
    let at = up.len() - 2;
    rig.run(Command::Jump(at));
    rig.until_active(&up[at]);
    settle(&mut rig);
    assert_whole(&rig, &all, "a tap while loading");
    spam_previous(&mut rig, &all, 12);
    tap_each(&mut rig, &all, by_index);
}

fn queued(active: &str, staged: &[&str], pending: &[&str]) -> Queue {
    let items =
        |ids: &[&str]| -> Vec<QueueItem> { ids.iter().map(|id| super::tests::item(id)).collect() };
    Queue {
        active: Some(super::tests::item(active)),
        staged: items(staged).into(),
        pending: items(pending).into(),
        ..Default::default()
    }
}

#[test]
fn a_song_skipped_before_it_started_leaves_up_next() {
    // b was put on the output after a, and Next skipped it before its first sample: the
    // output says only that c started.
    let mut q = queued("a", &["b", "c"], &["d"]);
    q.started(super::tests::item("c"));
    assert_eq!(ids(&q.active), ["c"]);
    assert_eq!(ids(&q.previous), ["a", "b"]);
    assert_eq!(ids(&q.upcoming()), ["d"]);
    // A song that is not on the output (another player's, a switch) changes nothing else.
    q.started(super::tests::item("x"));
    assert_eq!(ids(&q.previous), ["a", "b", "c"]);
    assert_eq!(ids(&q.upcoming()), ["d"]);
}

#[test]
fn repeat_one_keeps_the_song_left_by_next_and_previous_up_next() {
    let mut q = queued("b", &[], &[]);
    q.previous = vec![super::tests::item("a")];
    q.repeat = Repeat::One;
    q.repeat_tail = ["c", "d"].iter().map(|id| super::tests::item(id)).collect();
    // Previous: a plays (again and again); b is held first up next, where a tap finds it.
    assert_eq!(ids(&q.back().unwrap()), ["a"]);
    assert_eq!(ids(&q.upcoming()), ["b", "c", "d"]);
    assert!(q.previous.is_empty());
    q.clear_playing();
    q.load(vec![super::tests::item("a")]);
    let a = q.pending.pop_front().unwrap();
    q.started(a);
    assert_eq!(ids(&q.jump(0).unwrap()), ["b"]);
    assert_eq!(ids(&q.previous), ["a"]);
    // Next: the song left goes to previous, as with any Next.
    q.clear_playing();
    q.load(vec![super::tests::item("b")]);
    let b = q.pending.pop_front().unwrap();
    q.started(b);
    assert_eq!(ids(&q.next_held()), ["c"]);
    assert_eq!(ids(&q.previous), ["a", "b"]);
    assert_eq!(ids(&q.upcoming()), ["d"]);
}
