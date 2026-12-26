//! Tests for catalogue sources' links: bounded parts, pacing, a server without parts, an open
//! request when the source asks for one, a link that dies part way, and a fragmented MP4 that
//! starts with its first fragment. A fake server on this computer, at a set speed; no sound.
use super::*;
use std::{
    io::{BufRead, BufReader},
    sync::atomic::{AtomicUsize, Ordering},
};

/// One request the fake server got.
#[derive(Clone, Debug)]
pub(crate) struct Served {
    pub path: String,
    /// The `Range` asked for: its start and (for a bounded one) its end; `None` for none.
    pub range: Option<(u64, Option<u64>)>,
    pub headers: Vec<(String, String)>,
}

impl Served {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

type Refuse = Arc<dyn Fn(&Served, usize) -> bool + Send + Sync>;

/// How the fake server answers.
#[derive(Clone)]
pub(crate) struct Serve {
    pub data: Arc<Vec<u8>>,
    pub content_type: &'static str,
    /// It sends parts (206); without, always the whole file (200).
    pub ranges: bool,
    /// Bytes a second for a bounded part (`None`: as fast as it can).
    pub speed: Option<u64>,
    /// Bytes a second for an open request (`bytes=N-`, or none): a service that slows those.
    pub open_speed: Option<u64>,
    /// Answer 403 to this request (with its number, from 0).
    pub refuse: Refuse,
    /// HTTP 429 with Retry-After, after the first successful range.
    pub throttle_after_first: Option<u64>,
    /// Hang up on this request with no answer (a line that drops).
    pub hang_up: Refuse,
    /// Wait this long before each answer, in ms (from the first to the second, by turns), and
    /// pace the sending smoothly: a real server far away (`None`: at once).
    pub latency: Option<(u64, u64)>,
}

impl Serve {
    pub fn new(data: Vec<u8>, content_type: &'static str) -> Self {
        Self {
            data: Arc::new(data),
            content_type,
            ranges: true,
            speed: None,
            open_speed: None,
            refuse: Arc::new(|_, _| false),
            throttle_after_first: None,
            hang_up: Arc::new(|_, _| false),
            latency: None,
        }
    }
}

/// A fake file server: `http://127.0.0.1:<port>`, and what it was asked, in order.
pub(crate) fn serve(how: Serve) -> (String, Arc<Mutex<Vec<Served>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let log: Arc<Mutex<Vec<Served>>> = Arc::default();
    let seen = log.clone();
    let count = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (how, seen, count) = (how.clone(), seen.clone(), count.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    return;
                }
                let path = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string();
                let mut headers = vec![];
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = header.split_once(':') {
                        headers.push((k.trim().to_string(), v.trim().to_string()));
                    }
                }
                let range = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("range"))
                    .and_then(|(_, v)| v.strip_prefix("bytes="))
                    .and_then(|v| {
                        let (a, b) = v.split_once('-')?;
                        Some((a.trim().parse().ok()?, b.trim().parse().ok()))
                    });
                let served = Served {
                    path,
                    range,
                    headers,
                };
                let n = count.fetch_add(1, Ordering::SeqCst);
                seen.lock().unwrap().push(served.clone());
                let mut stream = stream;
                if let Some((low, high)) = how.latency {
                    // By turns between the two, as a real network's answers vary.
                    let spread = high.saturating_sub(low);
                    let wait = low + (n as u64 * 7919) % (spread + 1);
                    std::thread::sleep(Duration::from_millis(wait));
                }
                if (how.hang_up)(&served, n) {
                    return;
                }
                if let Some(seconds) = how.throttle_after_first.filter(|_| n > 0) {
                    let _ = write!(
                        stream,
                        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {seconds}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    return;
                }
                if (how.refuse)(&served, n) {
                    let _ = stream.write_all(
                        b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    return;
                }
                let data = &how.data;
                let len = data.len() as u64;
                let (status, start, end) = match range {
                    Some((start, end)) if how.ranges => {
                        let end = end.map_or(len, |e| (e + 1).min(len));
                        ("206 Partial Content", start.min(len), end)
                    }
                    _ => ("200 OK", 0, len),
                };
                let mut head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    how.content_type,
                    end - start
                );
                if status.starts_with("206") {
                    head.push_str(&format!(
                        "Content-Range: bytes {start}-{}/{len}\r\n",
                        end.max(1) - 1
                    ));
                }
                head.push_str("\r\n");
                if stream.write_all(head.as_bytes()).is_err() {
                    return;
                }
                let bounded = range.is_some_and(|(_, e)| e.is_some());
                let speed = if bounded { how.speed } else { how.open_speed };
                let piece = 1024usize;
                let began = std::time::Instant::now();
                let mut sent = 0usize;
                for part in data[start as usize..end as usize].chunks(piece) {
                    if stream.write_all(part).is_err() {
                        return;
                    }
                    sent += part.len();
                    match speed {
                        // Smooth pacing (a sleep of under a millisecond is often much longer).
                        Some(speed) if how.latency.is_some() => {
                            let due = Duration::from_secs_f64(sent as f64 / speed as f64);
                            if let Some(wait) = due.checked_sub(began.elapsed())
                                && wait > Duration::from_millis(2)
                            {
                                std::thread::sleep(wait);
                            }
                        }
                        Some(speed) => std::thread::sleep(Duration::from_secs_f64(
                            part.len() as f64 / speed as f64,
                        )),
                        None => {}
                    }
                }
            });
        }
    });
    (base, log)
}

/// A catalogue source's song.
pub(crate) fn catalogue_track(source: &str, id: &str, format: &str) -> Track {
    to_track(
        source,
        &Song {
            id: id.into(),
            title: format!("Song {id}"),
            format: format.into(),
            ..Default::default()
        },
        0,
    )
}

/// Links for the songs of a catalogue source: each from `link(id, failed)`.
pub(crate) fn links_for(
    source: &'static str,
    link: impl Fn(&str, Option<u16>) -> Result<Link> + Send + Sync + 'static,
) -> Arc<LinkResolver> {
    Arc::new(move |plugin, id, failed| {
        (plugin == source).then(|| link(id, failed).map(Resolved::Link))
    })
}

fn no_server(_: &str, _: &str) -> Result<String> {
    bail!("not a music server's song")
}

fn bytes(size: usize) -> Vec<u8> {
    (0..size as u32).map(|i| (i % 251) as u8).collect()
}

fn read_some(job: &Arc<Download>, at: u64, length: usize) -> Vec<u8> {
    job.add_reader();
    let mut reader = Growing::new(job.clone());
    reader.seek(SeekFrom::Start(at)).unwrap();
    let mut out = vec![0u8; length];
    reader.read_exact(&mut out).unwrap();
    out
}

/// A catalogue link comes in bounded parts with its headers, stays a few parts ahead of what
/// is read, and arrives whole when someone waits for the whole song; a service that slows an
/// open request does not slow it.
#[test]
fn a_link_comes_in_bounded_parts_ahead_of_the_reader() {
    let data = bytes(4 * CHUNK as usize + 1000);
    let mut how = Serve::new(data.clone(), "audio/mp4");
    // The service crawls for an open request, as the real one did.
    how.open_speed = Some(32 * 1024);
    let (base, log) = serve(how);
    let links = links_for("parts-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            headers: vec![("X-Client".into(), "needle-test".into())],
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("parts-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    // Read the first bytes; then nothing reads for a while.
    assert_eq!(read_some(&job, 0, 1000), data[..1000]);
    std::thread::sleep(Duration::from_millis(1200));
    let ahead = job.lock().received;
    assert!(
        ahead <= 1000 + super::ahead() + CHUNK,
        "stays near the reader: {ahead}"
    );
    assert!(!job.lock().done);
    // Someone waits for the whole song: it all comes, quickly (an open request at the
    // service's crawl would take two seconds).
    let started = Instant::now();
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(std::fs::read(&target).unwrap(), data);
    let log = log.lock().unwrap().clone();
    assert_eq!(log.len(), 5, "{log:?}");
    for (n, served) in log.iter().enumerate() {
        let (start, end) = served.range.unwrap();
        assert_eq!(start, n as u64 * CHUNK);
        assert_eq!(end, Some(start + CHUNK - 1), "a bounded part");
        assert_eq!(served.header("x-client"), Some("needle-test"));
    }
    assert_eq!(job.lock().requests, 5);
}

/// The item that plays, with "Low data mode" off: its whole file comes at once, in its parts in
/// order, with no wait for the reader; its shape (from the parts as they come) is whole before
/// the reader has read 10 %. With Low data mode on, or for the next item (not playing): at most
/// a few parts ahead, as before.
#[test]
fn the_playing_item_downloads_whole_at_once() {
    let _quality = crate::video_quality::test_lock();
    let data = bytes(20 * CHUNK as usize);
    let (base, log) = serve(Serve::new(data.clone(), "audio/mp4"));
    let links = links_for("whole-at-once-test", move |id, _| {
        Ok(Link {
            url: format!("{base}/{id}"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let library = crate::database::Library::open(dir.path().join("library")).unwrap();
    let run = |id: &str, playing: bool, low_data: bool| {
        crate::video_quality::set_low_data(&library, low_data).unwrap();
        let track = catalogue_track("whole-at-once-test", id, "m4a");
        const PLAYER: usize = 0x5eed;
        crate::sources::set_playing(PLAYER, playing.then_some(&track));
        let target = cache_path_in(dir.path(), &track).unwrap();
        let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
        assert_eq!(read_some(&job, 0, 1000), data[..1000]);
        let started = Instant::now();
        let mut whole_at = None;
        while started.elapsed() < Duration::from_millis(1500) {
            let progress = job.lock();
            if progress.done || progress.covered_until(0) == Some(data.len() as u64) {
                whole_at = Some(started.elapsed());
                // The reader has read 1000 bytes of 320 KB (well under 10 %).
                assert!(progress.read_to < data.len() as u64 / 10);
                break;
            }
            drop(progress);
            std::thread::sleep(Duration::from_millis(10));
        }
        let received = job.lock().received;
        job.release();
        crate::sources::set_playing(PLAYER, None);
        (whole_at, received)
    };
    // Plays, Low data mode off: whole, at once.
    let (whole, _) = run("a", true, false);
    assert!(whole.is_some(), "whole before the reader read on");
    let asked: Vec<_> = log
        .lock()
        .unwrap()
        .iter()
        .filter(|s| s.path.ends_with("/a"))
        .map(|s| s.range.unwrap().0)
        .collect();
    assert_eq!(asked.len(), 20, "in its parts: {asked:?}");
    assert!(
        asked.windows(2).all(|w| w[1] == w[0] + CHUNK),
        "in order: {asked:?}"
    );
    // Plays, Low data mode on: a few parts ahead only.
    let (whole, received) = run("b", true, true);
    assert!(
        whole.is_none() && received <= 1000 + super::ahead() + CHUNK,
        "{received}"
    );
    // The next item (not playing): a few parts ahead only.
    let (whole, received) = run("c", false, false);
    assert!(
        whole.is_none() && received <= 1000 + super::ahead() + CHUNK,
        "{received}"
    );
    crate::video_quality::set_low_data(&library, false).unwrap();
}

/// "Loading now" (DESIGN part 22): a request in flight, or bytes in the last half second; not
/// while it asks again after a dropped connection (the player waits for the network).
#[test]
fn loading_now_is_a_request_or_fresh_bytes() {
    let mut progress = Progress::default();
    assert!(!progress.loading_now(), "nothing asked");
    progress.asking = true;
    assert!(progress.loading_now(), "a request in flight");
    progress.asking = false;
    progress.bytes_at = Some(Instant::now());
    assert!(
        progress.loading_now(),
        "between two parts that follow at once"
    );
    progress.bytes_at = Some(Instant::now() - Duration::from_millis(600));
    assert!(!progress.loading_now(), "half a second after the last byte");
    progress.asking = true;
    progress.retrying = true;
    assert!(
        !progress.loading_now(),
        "asking again: waiting for the network"
    );
}

/// The seek bar's loading wave (DESIGN part 22): true while the playing item's whole sound comes,
/// false after it; with Low data mode on, false while it is held a few parts ahead and true
/// again while the next part comes; false for a song on the device.
#[test]
fn sound_loading_follows_the_download() {
    let _quality = crate::video_quality::test_lock();
    let data = bytes(20 * CHUNK as usize);
    let mut how = Serve::new(data.clone(), "audio/mp4");
    // About 1.5 s for the whole file.
    how.speed = Some(220 * 1024);
    let (base, _log) = serve(how);
    let links = links_for("loading-wave-test", move |id, _| {
        Ok(Link {
            url: format!("{base}/{id}"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let library = crate::database::Library::open(dir.path().join("library")).unwrap();
    const PLAYER: usize = 0x10ad;
    // Plays, Low data mode off: loading all the way, then not.
    crate::video_quality::set_low_data(&library, false).unwrap();
    let track = catalogue_track("loading-wave-test", "a", "m4a");
    crate::sources::set_playing(PLAYER, Some(&track));
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    assert_eq!(read_some(&job, 0, 1000), data[..1000]);
    let (mut seen, started) = (0, Instant::now());
    while !job.lock().done && started.elapsed() < Duration::from_secs(10) {
        if crate::sources::sound_loading(&track) {
            seen += 1;
        } else {
            assert!(job.lock().done, "never off while it comes");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(seen > 10, "loading while it came ({seen})");
    std::thread::sleep(Duration::from_millis(600));
    assert!(!crate::sources::sound_loading(&track), "whole: not loading");
    job.release();
    // Plays, Low data mode on: held a few parts ahead (not loading), then the reader moves on.
    crate::video_quality::set_low_data(&library, true).unwrap();
    let held = catalogue_track("loading-wave-test", "b", "m4a");
    crate::sources::set_playing(PLAYER, Some(&held));
    let target = cache_path_in(dir.path(), &held).unwrap();
    let job = download_with(&held, &target, dir.path(), &no_server, Some(&links)).unwrap();
    assert_eq!(read_some(&job, 0, 1000), data[..1000]);
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && crate::sources::sound_loading(&held) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!crate::sources::sound_loading(&held), "held: not loading");
    let received = job.lock().received;
    assert!(received < data.len() as u64, "held before the end");
    let reader = {
        let job = job.clone();
        let at = received;
        std::thread::spawn(move || read_some(&job, at, 1000))
    };
    let until = Instant::now() + Duration::from_secs(3);
    let mut again = false;
    while Instant::now() < until && !again {
        again = crate::sources::sound_loading(&held);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(again, "loading again while the next part comes");
    reader.join().unwrap();
    job.release();
    job.release();
    crate::sources::set_playing(PLAYER, None);
    crate::video_quality::set_low_data(&library, false).unwrap();
    // A song on the device: never loading.
    let file = Track {
        id: "on-device".into(),
        path: dir.path().join("song.flac").to_string_lossy().into(),
        ..Default::default()
    };
    assert!(!crate::sources::sound_loading(&file));
}

/// A server that does not send parts answers the first part with the whole file: it is read
/// whole, in one request.
#[test]
fn a_server_without_parts_is_read_whole() {
    let data = bytes(3 * CHUNK as usize);
    let mut how = Serve::new(data.clone(), "audio/mp4");
    how.ranges = false;
    let (base, log) = serve(how);
    let links = links_for("whole-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("whole-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
    assert_eq!(std::fs::read(&target).unwrap(), data);
    assert_eq!(log.lock().unwrap().len(), 1);
}

/// A source that asks for one open request gets one, as a music server's song does.
#[test]
fn a_source_may_ask_for_one_open_request() {
    let data = bytes(CHUNK as usize * 2);
    let (base, log) = serve(Serve::new(data.clone(), "audio/mp4"));
    let links = links_for("open-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            open_ended: true,
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("open-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
    assert_eq!(std::fs::read(&target).unwrap(), data);
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert!(log[0].range.is_none(), "{:?}", log[0]);
}

#[test]
fn media_delay_parses_http_dates_and_bounds_delays() {
    assert_eq!(media_retry_delay(Some(" 120 ")), Some(120));
    assert_eq!(media_retry_delay(Some("999999")), Some(86400));
    assert_eq!(media_retry_delay(None), None);
    assert_eq!(media_retry_delay(Some("unknown")), None);
    let date = (chrono::Utc::now() + chrono::Duration::seconds(120))
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();
    assert!(matches!(media_retry_delay(Some(&date)), Some(115..=120)));
}

#[test]
fn media_throttle_pauses_the_source_before_the_next_song() {
    let source = "media-throttle-test";
    let mut how = Serve::new(bytes(3 * CHUNK as usize), "audio/mp4");
    how.throttle_after_first = Some(7200);
    let (base, log) = serve(how);
    let count = Arc::new(AtomicUsize::new(0));
    let asked = count.clone();
    let links = links_for(source, move |_, _| {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(Link {
            url: format!("{base}/song"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track(source, "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    assert!(job.finish(Duration::from_secs(15)).is_err());
    job.release();
    assert_eq!(log.lock().unwrap().len(), 2);
    assert!(
        resting(source)
            .unwrap()
            .message
            .contains("limiting requests")
    );
    note_rest(
        source,
        &SourceError {
            message: "Shorter".into(),
            retry_after: Some(2),
        }
        .into(),
    );
    assert!(resting(source).unwrap().retry_after.unwrap() > 7100);
    assert!(link_for(source, "b", &no_server, Some(&links)).is_err());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

/// A link that stops working part way (403): the source is asked once for a new one, and the
/// next part starts where the song stopped, still bounded.
#[test]
fn a_dying_link_goes_on_from_the_same_byte() {
    let data = bytes(3 * CHUNK as usize);
    let mut how = Serve::new(data.clone(), "audio/mp4");
    // The old link works for its first part only.
    how.refuse = Arc::new(|served, _| {
        served.path.ends_with("old") && served.range.is_some_and(|(start, _)| start > 0)
    });
    let (base, log) = serve(how);
    let asked: Arc<Mutex<Vec<Option<u16>>>> = Arc::default();
    let told = asked.clone();
    let links = links_for("dying-test", move |_, failed| {
        told.lock().unwrap().push(failed);
        let token = if failed.is_some() { "new" } else { "old" };
        Ok(Link {
            url: format!("{base}/song?{token}"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("dying-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
    assert_eq!(
        std::fs::read(&target).unwrap(),
        data,
        "whole, without a gap"
    );
    assert_eq!(*asked.lock().unwrap(), vec![None, Some(403)]);
    let log = log.lock().unwrap().clone();
    let fresh = log.iter().find(|s| s.path.ends_with("new")).unwrap();
    assert_eq!(fresh.range, Some((CHUNK, Some(2 * CHUNK - 1))));
}

/// A source that says "not now, try in five minutes" is not asked again meanwhile; its
/// sentence comes back as it is.
#[test]
fn a_source_that_asks_for_a_rest_is_left_alone() {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let links: Arc<LinkResolver> = Arc::new(move |plugin, _, _| {
        (plugin == "rest-test").then(|| {
            count.fetch_add(1, Ordering::SeqCst);
            Err(SourceError {
                message: "Too many plays from here. Try again in a few minutes.".into(),
                retry_after: Some(300),
            }
            .into())
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("rest-test", "a", "m4a");
    for _ in 0..3 {
        let error = match open_with_links(&track, dir.path(), &no_server, Some(&links)) {
            Err(error) => error,
            Ok(_) => panic!("it cannot play"),
        };
        assert_eq!(
            error.to_string(),
            "Too many plays from here. Try again in a few minutes."
        );
        let source = source_error(&error).unwrap();
        assert!(source.retry_after.is_some_and(|s| s > 200));
    }
    assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once, not again");
}

/// A catalogue song's failed stream is not the source's own sentence: the detail (here the
/// 403) is for the log, and the player says a plain line in its place. A music server's says
/// which song, as before.
#[test]
fn a_failed_link_is_not_the_sources_own_sentence() {
    let mut how = Serve::new(bytes(1000), "audio/mp4");
    how.refuse = Arc::new(|_, _| true);
    let (base, _) = serve(how);
    let links = links_for("words-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("words-test", "a", "m4a");
    let error = match open_with_links(&track, dir.path(), &no_server, Some(&links)) {
        Err(error) => error,
        Ok(_) => panic!("it cannot play"),
    };
    let text = error.to_string();
    assert!(text.contains("403"), "the detail, for the log: {text}");
    assert!(!text.contains("could not be streamed"), "{text}");
    assert!(source_error(&error).is_none(), "not the source's own words");
}

/// The source's own "no" when it is asked again for a link part way stays its own sentence.
#[test]
fn the_sources_own_no_when_asked_again_stays_its_own() {
    let mut how = Serve::new(bytes(1000), "audio/mp4");
    how.refuse = Arc::new(|_, _| true);
    let (base, _) = serve(how);
    let links = links_for("words-again-test", move |_, failed| match failed {
        None => Ok(Link {
            url: format!("{base}/song"),
            ..Default::default()
        }),
        Some(_) => Err(SourceError {
            message: "This song was taken down.".into(),
            retry_after: None,
        }
        .into()),
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("words-again-test", "a", "m4a");
    let error = match open_with_links(&track, dir.path(), &no_server, Some(&links)) {
        Err(error) => error,
        Ok(_) => panic!("it cannot play"),
    };
    assert_eq!(error.to_string(), "This song was taken down.");
    assert!(source_error(&error).is_some());
}

/// A reader that waits a little past the download keeps its wish until the download gets
/// there (before, the wish was dropped when it was not far enough for a jump; the download then
/// stopped at its lead, short of the reader, and the stream waited for ever: a switch into the
/// song at 99 s did).
#[test]
fn a_reader_just_past_the_download_is_never_forgotten() {
    let mut progress = Progress::default();
    progress.add(0, 600_000);
    progress.want = Some(1_582_892);
    // Within the jump distance: no jump yet, and the wish is kept.
    assert_eq!(progress.jump_for_reader(0, 600_000), None);
    assert_eq!(progress.want, Some(1_582_892));
    // Further on, or behind the part: the download goes there, and the wish is done.
    assert_eq!(progress.jump_for_reader(0, 100_000), Some(1_582_892));
    assert_eq!(progress.want, None);
    progress.want = Some(10);
    assert_eq!(
        progress.jump_for_reader(0, 600_000),
        None,
        "it is here already"
    );
    assert_eq!(progress.want, None);
}

/// A seek far ahead in a stream that has just opened arrives: the download jumps to the
/// waiting reader at once (before, the jump waited for the reader to read near there, which it
/// never could: a switch into a song at 99 s stood still for ever).
#[test]
fn a_far_seek_in_a_fresh_stream_arrives() {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..8000 * 200 {
        writer
            .write_sample(((i as f32 * 0.1).sin() * 300.) as i16)
            .unwrap();
    }
    writer.finalize().unwrap();
    let mut how = Serve::new(bytes.into_inner(), "audio/wav");
    how.speed = Some(2_000_000);
    let (base, _) = serve(how);
    let links = links_for("far-seek-test", move |id, _| {
        Ok(Link {
            url: format!("{base}/{id}"),
            format: Some("wav".into()),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("far-seek-test", "far", "wav");
    let mut source = open_with_links(&track, dir.path(), &no_server, Some(&links)).unwrap();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let sought = source.try_seek(Duration::from_secs(150)).is_ok();
        let _ = done.send(sought && source.next().is_some());
    });
    assert_eq!(
        finished.recv_timeout(Duration::from_secs(10)),
        Ok(true),
        "the seek 2.4 MB ahead arrived"
    );
}

/// A source that takes long to give one song's link does not hold back another song's stream
/// (the source is asked with no lock held).
#[test]
fn a_slow_answer_does_not_hold_other_streams_back() {
    let (base, _) = serve(Serve::new(fragmented(), "audio/mp4"));
    let links = links_for("lock-test", move |id, _| {
        if id == "slow" {
            std::thread::sleep(Duration::from_millis(800));
        }
        Ok(Link {
            url: format!("{base}/{id}"),
            format: Some("m4a".into()),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    let slow = {
        let (links, folder) = (links.clone(), folder.clone());
        std::thread::spawn(move || {
            let track = catalogue_track("lock-test", "slow", "m4a");
            open_with_links(&track, &folder, &no_server, Some(&links)).map(|_| ())
        })
    };
    std::thread::sleep(Duration::from_millis(100));
    let started = std::time::Instant::now();
    let track = catalogue_track("lock-test", "fast", "m4a");
    assert!(open_with_links(&track, &folder, &no_server, Some(&links)).is_ok());
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "not held back: {:?}",
        started.elapsed()
    );
    slow.join().unwrap().unwrap();
}

/// The fragmented MP4 fixture: AAC in 1 s fragments (ftyp, moov, sidx, then moof + mdat).
pub(crate) fn fragmented() -> Vec<u8> {
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stream/fragmented.m4a"
    ))
    .to_vec()
}

/// A fragmented MP4 starts with its first fragment, while the rest still comes at a slow
/// speed, plays through whole, and seeks ahead.
#[test]
fn a_fragmented_mp4_starts_with_its_first_fragment() {
    let data = fragmented();
    let speed = 6 * 1024;
    let whole = data.len() as f64 / speed as f64;
    let mut how = Serve::new(data.clone(), "audio/mp4");
    how.speed = Some(speed as u64);
    let (base, _) = serve(how);
    let links = links_for("fmp4-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            format: Some("m4a".into()),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("fmp4-test", "a", "");
    let started = Instant::now();
    let mut source = open_with_links(&track, dir.path(), &no_server, Some(&links)).unwrap();
    let first = source.next();
    let to_first = started.elapsed();
    assert!(first.is_some());
    assert!(
        to_first.as_secs_f64() < 2.0 && to_first.as_secs_f64() < whole / 2.,
        "first sound after {to_first:?}; the whole file takes {whole:.1} s"
    );
    assert_eq!(source.sample_rate(), 44_100);
    assert_eq!(link_format(&track.id).as_deref(), Some("m4a"));
    // The rest plays, as it comes.
    let mut samples = 1usize;
    for _ in source.by_ref() {
        samples += 1;
    }
    let seconds = samples as f64 / 2. / 44_100.;
    assert!((seconds - 8.).abs() < 0.2, "{seconds} s");

    // Again, from the cache this time: a seek ahead goes there.
    let mut again = open_with_links(&track, dir.path(), &no_server, Some(&links)).unwrap();
    again.try_seek(Duration::from_secs(6)).unwrap();
    let left = again.count() as f64 / 2. / 44_100.;
    assert!((left - 2.).abs() < 0.3, "{left} s left after the seek");
}

/// The fixture's header says 0 seconds (as many fragmented files do); Needle shows the decoder
/// the length its segment index gives, so a seek is not taken back to the start.
#[test]
fn a_fragmented_mp4_knows_its_length() {
    let data = fragmented();
    let (base, _) = serve(Serve::new(data, "audio/mp4"));
    let links = links_for("fmp4-length-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            format: Some("m4a".into()),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    // The song itself says nothing of its length: the index does.
    let track = catalogue_track("fmp4-length-test", "a", "");
    let source = open_with_links(&track, dir.path(), &no_server, Some(&links)).unwrap();
    let length = source.total_duration().unwrap().as_secs_f64();
    assert!((length - 8.).abs() < 0.1, "{length} s");
}

/// A seek ahead in a fragmented MP4 that is still coming goes there.
#[test]
fn a_seek_ahead_in_a_fragmented_mp4_while_it_comes() {
    let data = fragmented();
    let mut how = Serve::new(data.clone(), "audio/mp4");
    how.speed = Some(6 * 1024);
    let (base, _) = serve(how);
    let links = links_for("fmp4-seek-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            format: Some("m4a".into()),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("fmp4-seek-test", "a", "");
    let mut source = open_with_links(&track, dir.path(), &no_server, Some(&links)).unwrap();
    assert!(source.next().is_some());
    source.try_seek(Duration::from_secs(5)).unwrap();
    let left = source.count() as f64 / 2. / 44_100.;
    assert!((left - 3.).abs() < 0.3, "{left} s left after the seek");
}

/// A fragmented MP4 whose link dies part way (in the middle of a fragment): one new link, the
/// song goes on from the byte where it stopped, and it decodes whole.
#[test]
fn a_fragmented_mp4_survives_a_dying_link() {
    let data = fragmented();
    let mut how = Serve::new(data.clone(), "audio/mp4");
    how.speed = Some(32 * 1024);
    how.refuse = Arc::new(|served, _| {
        served.path.ends_with("old") && served.range.is_some_and(|(start, _)| start > 0)
    });
    let (base, log) = serve(how);
    let links = links_for("fmp4-dying-test", move |_, failed| {
        let token = if failed.is_some() { "new" } else { "old" };
        Ok(Link {
            url: format!("{base}/song?{token}"),
            format: Some("m4a".into()),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("fmp4-dying-test", "a", "");
    let source = open_with_links(&track, dir.path(), &no_server, Some(&links)).unwrap();
    let seconds = source.count() as f64 / 2. / 44_100.;
    assert!((seconds - 8.).abs() < 0.2, "{seconds} s");
    let log = log.lock().unwrap().clone();
    let fresh: Vec<&Served> = log.iter().filter(|s| s.path.ends_with("new")).collect();
    assert_eq!(
        fresh.first().and_then(|s| s.range),
        Some((CHUNK, Some(2 * CHUNK - 1))),
        "went on at the byte where it stopped (inside a fragment): {log:?}"
    );
    assert!(
        data.len() as u64 > 2 * CHUNK,
        "the test file is in several parts"
    );
}

/// A fragmented MP4 that streams (a source's song, a music video's sound) gets its shape as it
/// comes: part of it while it downloads, all of it when it is whole. Both brands sources use.
#[test]
fn a_fragmented_stream_is_shaped_as_it_comes() {
    for brand in [*b"M4A ", *b"dash"] {
        let mut data = fragmented();
        data[8..12].copy_from_slice(&brand);
        let mut how = Serve::new(data, "audio/mp4");
        how.speed = Some(6 * 1024);
        let (base, _) = serve(how);
        let source = if brand == *b"dash" {
            "fmp4-shape-dash"
        } else {
            "fmp4-shape-m4a"
        };
        let links = links_for(source, move |_, _| {
            Ok(Link {
                url: format!("{base}/song"),
                format: Some("m4a".into()),
                ..Default::default()
            })
        });
        let dir = tempfile::tempdir().unwrap();
        let library = crate::database::Library::open(dir.path().join("data")).unwrap();
        let cache = dir.path().join("stream-cache");
        // As a source's song: no format of its own.
        let mut track = catalogue_track(source, "a", "");
        track.duration = 8.;
        let (t, c) = (track.clone(), cache.clone());
        let player = std::thread::spawn(move || {
            open_with_links(&t, &c, &no_server, Some(&links))
                .unwrap()
                .count()
        });
        let mut part_seen = 0.;
        while !player.is_finished() {
            let shape = library.part_shape(&track, partial_copy_in(&cache, &track));
            if shape.known == Some(crate::waveform::ShapeKnown::Partly) {
                assert!(shape.waveform.loudness.iter().any(|&v| v > 0));
                part_seen = shape.until;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        player.join().unwrap();
        assert!(
            part_seen > 0.2 && part_seen < 1.,
            "{brand:?}: part of it while it came ({part_seen})"
        );
        let file = cache_path_in(&cache, &track).unwrap();
        let whole = library.streamed_waveform(&track, Some(file)).unwrap();
        assert!(
            whole.loudness.iter().filter(|&&v| v > 0).count() > 200,
            "{brand:?}: whole"
        );
        assert_eq!(library.waveform(&track.id).unwrap(), Some(whole), "kept");
    }
}

/// Wi-Fi -> mobile data -> Wi-Fi in one song (DESIGN part 18): after each change the old link
/// is refused; each refusal gets a fresh link (not two within `FRESH_GAP`), and the song goes on
/// from the same byte, whole.
#[test]
fn a_song_goes_on_after_two_network_changes() {
    let data = bytes(6 * CHUNK as usize);
    // The network's number: a link from another network is refused.
    let network = Arc::new(AtomicUsize::new(0));
    let mut how = Serve::new(data.clone(), "audio/mp4");
    let now = network.clone();
    how.refuse = Arc::new(move |served, n| {
        // The network changes before the third and the sixth request.
        if n == 2 || n == 5 {
            now.fetch_add(1, Ordering::SeqCst);
        }
        !served
            .path
            .ends_with(&format!("net{}", now.load(Ordering::SeqCst)))
    });
    let (base, _) = serve(how);
    // Why each link was asked for, and when.
    type Asked = Vec<(Option<u16>, Instant)>;
    let asked: Arc<Mutex<Asked>> = Arc::default();
    let told = asked.clone();
    let links = links_for("changes-test", move |_, failed| {
        told.lock().unwrap().push((failed, Instant::now()));
        Ok(Link {
            url: format!("{base}/song?net{}", network.load(Ordering::SeqCst)),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("changes-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
    assert_eq!(
        std::fs::read(&target).unwrap(),
        data,
        "whole, without a gap"
    );
    let asked = asked.lock().unwrap().clone();
    let why: Vec<Option<u16>> = asked.iter().map(|a| a.0).collect();
    assert_eq!(
        why,
        [None, Some(403), Some(403)],
        "one fresh link per change"
    );
    assert!(
        asked[2].1 - asked[1].1 >= FRESH_GAP,
        "not faster than the gap"
    );
}

/// A line that drops (the server hangs up): the song waits, asks again with growing waits, and
/// at once when an app says the network changed; it goes on from the same byte, whole.
#[test]
fn a_dropped_line_waits_and_goes_on_when_the_network_is_back() {
    let data = bytes(4 * CHUNK as usize);
    let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut how = Serve::new(data.clone(), "audio/mp4");
    let away = down.clone();
    how.hang_up = Arc::new(move |_, n| {
        // The network goes away after the second request.
        if n == 2 {
            away.store(true, Ordering::SeqCst);
        }
        away.load(Ordering::SeqCst)
    });
    let (base, _) = serve(how);
    let links = links_for("dropped-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("dropped-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    job.lock().want_all = true;
    job.changed.notify_all();
    // Away long enough to be in the growing waits (1, 2, 4 s ...).
    let began = Instant::now();
    while !job.lock().retrying {
        assert!(began.elapsed() < Duration::from_secs(10), "it waits");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(3500));
    assert!(
        job.lock().error.is_none() && !job.lock().done,
        "still waiting"
    );
    // Back, and the app says so: it goes on at once, not after the rest of its wait.
    down.store(false, Ordering::SeqCst);
    let back = Instant::now();
    crate::network::change_for_tests();
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
    assert!(
        back.elapsed() < Duration::from_millis(1500),
        "at once: {:?}",
        back.elapsed()
    );
    assert_eq!(
        std::fs::read(&target).unwrap(),
        data,
        "whole, without a gap"
    );
}

/// An app that tells of network changes every 200 ms (a phone on mobile data, each change of
/// signal): a dropped line still asks again with growing waits, not at each tell.
#[test]
fn told_changes_do_not_hurry_a_dropped_line() {
    let data = bytes(4 * CHUNK as usize);
    let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut how = Serve::new(data, "audio/mp4");
    let away = down.clone();
    how.hang_up = Arc::new(move |_, n| {
        if n == 1 {
            away.store(true, Ordering::SeqCst);
        }
        away.load(Ordering::SeqCst)
    });
    let (base, log) = serve(how);
    let links = links_for("told-test", move |_, _| {
        Ok(Link {
            url: format!("{base}/song"),
            ..Default::default()
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let track = catalogue_track("told-test", "a", "m4a");
    let target = cache_path_in(dir.path(), &track).unwrap();
    let job = download_with(&track, &target, dir.path(), &no_server, Some(&links)).unwrap();
    job.lock().want_all = true;
    job.changed.notify_all();
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(7) {
        crate::network::set_metered(false);
        std::thread::sleep(Duration::from_millis(200));
    }
    let asked = log.lock().unwrap().len();
    // Two answers, then waits of 1, 2 and 4 s (and at most one cut short): about 5 requests,
    // never one for each of the 35 tells.
    assert!(asked <= 7, "{asked} requests in 7 s");
    down.store(false, Ordering::SeqCst);
    job.finish(Duration::from_secs(30)).unwrap();
    job.release();
}
