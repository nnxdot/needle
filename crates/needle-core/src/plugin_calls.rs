//! Facts about plugin calls, for the apps' test builds (to measure on a real phone): the last
//! [`KEPT`] calls, each with why it was made, how long it waited in the plugin's line and ran,
//! its requests and heavy work, and how it ended; and the steps of the last Song | Video switch
//! from the press. No links, no ids of songs, no keys or cookies are kept.
//!
//! Why a call is made also decides its place in the plugin's line (see `PluginHost`): what the
//! listener pressed, typed or opened goes first; work ahead and pair lookups go after it.
use std::{
    cell::Cell,
    collections::VecDeque,
    fmt::Write as _,
    sync::Mutex,
    time::{Duration, Instant},
};

/// How many calls are kept.
pub const KEPT: usize = 40;

/// Why a plugin call is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Why {
    /// The listener pressed, typed or opened it, and waits for it now.
    #[default]
    Listener,
    /// Got ready ahead (the next song's link, the other version's link).
    Ahead,
    /// A song's music video looked for (the playing and the next song's pair).
    Pair,
}

impl Why {
    pub fn name(self) -> &'static str {
        match self {
            Why::Listener => "listener",
            Why::Ahead => "ahead",
            Why::Pair => "pair",
        }
    }
    /// Whether the call waits behind the listener's.
    pub fn background(self) -> bool {
        self != Why::Listener
    }
}

thread_local! {
    static WHY: Cell<Why> = const { Cell::new(Why::Listener) };
    /// The call running on this (the plugin's) thread: requests, their time in the network
    /// (ms), their bytes, and heavy work (ms).
    static NOW: Cell<(u32, u64, u64, u64)> = const { Cell::new((0, 0, 0, 0)) };
}

/// Run `f` with its plugin calls made for `why` (a call from a thread not marked is the
/// listener's).
pub fn as_why<T>(why: Why, f: impl FnOnce() -> T) -> T {
    let before = WHY.replace(why);
    let out = f();
    WHY.set(before);
    out
}

/// Mark this thread's calls from now on (a helper thread made for one job).
pub fn set_why(why: Why) {
    WHY.set(why);
}

/// Why this thread's calls are made.
pub fn why_now() -> Why {
    WHY.get()
}

/// A request of the call under way came back (`ms` in the network, `bytes` of answer).
pub(crate) fn note_request(ms: u64, bytes: u64) {
    NOW.with(|now| {
        let (n, total, b, heavy) = now.get();
        now.set((n + 1, total + ms, b + bytes, heavy));
    });
}

/// Heavy work of the call under way took `ms`.
pub(crate) fn note_heavy(ms: u64) {
    NOW.with(|now| {
        let (n, total, b, heavy) = now.get();
        now.set((n, total, b, heavy + ms));
    });
}

/// One call.
#[derive(Clone, Debug)]
struct Fact {
    at: Instant,
    function: String,
    why: Why,
    waited: Duration,
    ran: Duration,
    requests: u32,
    network_ms: u64,
    bytes: u64,
    heavy_ms: u64,
    end: String,
}

static CALLS: Mutex<VecDeque<Fact>> = Mutex::new(VecDeque::new());

/// A call starts on the plugin's thread.
pub(crate) fn begin() -> Instant {
    NOW.with(|now| now.set((0, 0, 0, 0)));
    Instant::now()
}

/// A call ended: keep its facts.
pub(crate) fn end(
    function: &str,
    why: Why,
    asked_at: Instant,
    started: Instant,
    answer: &Result<serde_json::Value, String>,
) {
    let (requests, network_ms, bytes, heavy_ms) = NOW.with(|now| now.get());
    let end = match answer {
        Ok(value) => match value["error"].as_str() {
            Some(_) => match value["retry_after"].as_f64() {
                Some(seconds) => format!("rest {seconds:.0} s"),
                None => "its own no".into(),
            },
            None => "ok".into(),
        },
        Err(error) => format!("error: {}", short(error)),
    };
    let fact = Fact {
        at: started,
        function: function.to_string(),
        why,
        waited: started.saturating_duration_since(asked_at),
        ran: started.elapsed(),
        requests,
        network_ms,
        bytes,
        heavy_ms,
        end,
    };
    let mut calls = CALLS.lock().unwrap_or_else(|e| e.into_inner());
    if calls.len() >= KEPT {
        calls.pop_front();
    }
    calls.push_back(fact);
}

/// An error's first words, with no link in it.
fn short(error: &str) -> String {
    let error = crate::logfile::hide_secrets(error);
    let words: String = error
        .split_whitespace()
        .take_while(|w| !w.contains("://"))
        .collect::<Vec<_>>()
        .join(" ");
    words.chars().take(80).collect()
}

// ---- The last account playlist sync ------------------------------------------------------------

/// The last full sync of an account's (or a music server's) playlists, and the background reads
/// of their songs since.
#[derive(Clone, Debug)]
struct SyncFact {
    /// When it ended (Unix seconds).
    at: i64,
    listed: usize,
    added: usize,
    waiting: usize,
    end: String,
    read: usize,
    not_read: usize,
}

static SYNC: Mutex<Option<SyncFact>> = Mutex::new(None);

/// A full playlist sync ended: what it listed, added and left waiting for their songs, and how
/// it ended (`Err`: the error's first words, with no link).
pub(crate) fn note_sync(result: &Result<(usize, usize, usize), String>) {
    let (listed, added, waiting, end) = match result {
        Ok((listed, added, waiting)) => (*listed, *added, *waiting, "ok".to_string()),
        Err(error) => (0, 0, 0, format!("error: {}", short(error))),
    };
    set_sync(
        chrono::Utc::now().timestamp(),
        listed,
        added,
        waiting,
        end,
        0,
        0,
    );
}

/// The last playlist sync as kept (after a start: see `account_sync::restore_facts`).
pub(crate) fn set_sync(
    at: i64,
    listed: usize,
    added: usize,
    waiting: usize,
    end: String,
    read: usize,
    not_read: usize,
) {
    *SYNC.lock().unwrap_or_else(|e| e.into_inner()) = Some(SyncFact {
        at,
        listed,
        added,
        waiting,
        end,
        read,
        not_read,
    });
}

/// An error's first words, with no link and no secret (for the facts and the sync's status).
pub(crate) fn short_error(error: &str) -> String {
    short(error)
}

/// A background read of one playlist's songs ended (`read`: its songs are there now).
pub(crate) fn note_read(read: bool) {
    if let Some(fact) = SYNC.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        if read {
            fact.read += 1;
        } else {
            fact.not_read += 1;
        }
    }
}

/// The line about the last playlist sync (no names, no ids).
fn sync_line() -> String {
    match SYNC.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        None => "Account playlists: no sync since the start.".into(),
        Some(f) => format!(
            "Account playlists: the last sync {:.1} min ago: {} listed, {} new, {} waiting for their songs, {}; since then {} read, {} not read.",
            (chrono::Utc::now().timestamp() - f.at).max(0) as f64 / 60.,
            f.listed,
            f.added,
            f.waiting,
            f.end,
            f.read,
            f.not_read
        ),
    }
}

// ---- The last switch -------------------------------------------------------------------------

/// The last switch: when it was pressed, and each step since (once each), in ms from the press.
/// A switch: when it was pressed, and its steps (each with its ms from the press).
type Steps = (Instant, Vec<(&'static str, u64)>);
static SWITCH: Mutex<Option<Steps>> = Mutex::new(None);
/// Steps are kept for this long after a press.
const SWITCH_STEPS_FOR: Duration = Duration::from_secs(60);

/// The listener pressed the Song | Video switch.
pub(crate) fn switch_pressed() {
    *SWITCH.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), vec![]));
    SWITCH_DONE.store(false, std::sync::atomic::Ordering::SeqCst);
    // Its other version's link may be asked now: the listener's call.
    listener_soon();
}

/// The switch landed, turned round, failed or was refused: what happens after it (the next
/// item's work ahead) is not its step.
pub(crate) fn switch_done() {
    SWITCH_DONE.store(true, std::sync::atomic::Ordering::SeqCst);
}
static SWITCH_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// A step of the switch under way, the first time it happens since the press.
pub(crate) fn switch_step(step: &'static str) {
    if SWITCH_DONE.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let mut switch = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((pressed, steps)) = switch.as_mut()
        && pressed.elapsed() < SWITCH_STEPS_FOR
        && !steps.iter().any(|(s, _)| *s == step)
    {
        steps.push((step, pressed.elapsed().as_millis() as u64));
    }
}

// ---- The listener's call goes first ---------------------------------------------------------

/// A listener's call to a plugin is about to come (an item opens, a switch was pressed): until
/// it is sent (at most [`LISTENER_SOON`]), the plugin starts no background call, so the
/// listener never waits behind one that started a moment before (the tester: 0.9 s behind a
/// pair lookup sent 1 ms earlier).
static SOON: Mutex<Option<Instant>> = Mutex::new(None);
const LISTENER_SOON: Duration = Duration::from_millis(1500);

pub(crate) fn listener_soon() {
    *SOON.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + LISTENER_SOON);
}

/// The listener's call was sent: background calls may go again.
pub(crate) fn listener_sent() {
    *SOON.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// How long background calls still wait for the listener's (`None`: they need not).
pub(crate) fn background_held() -> Option<Duration> {
    let until = (*SOON.lock().unwrap_or_else(|e| e.into_inner()))?;
    until.checked_duration_since(Instant::now())
}

/// The facts as plain text (the newest call last): for the apps' test builds.
pub fn facts_text() -> String {
    let mut text = String::new();
    let calls = CALLS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let _ = writeln!(
        text,
        "Plugin calls (the last {}, newest last):",
        calls.len()
    );
    for fact in &calls {
        let _ = writeln!(
            text,
            "{:>6.1} s ago  {:<12} {:<8} waited {:>5} ms  ran {:>5} ms  {} requests ({} ms in the network, {} KB)  heavy {} ms  {}",
            fact.at.elapsed().as_secs_f64(),
            fact.function,
            fact.why.name(),
            fact.waited.as_millis(),
            fact.ran.as_millis(),
            fact.requests,
            fact.network_ms,
            fact.bytes / 1024,
            fact.heavy_ms,
            fact.end
        );
    }
    match SWITCH.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some((pressed, steps)) => {
            let _ = writeln!(
                text,
                "The last switch ({:.1} s ago), ms from the press:",
                pressed.elapsed().as_secs_f64()
            );
            for (step, ms) in steps {
                let _ = writeln!(text, "{ms:>7} ms  {step}");
            }
        }
        None => text.push_str("No switch yet.\n"),
    }
    let _ = writeln!(text, "{}", crate::video_quality::facts_line());
    let _ = writeln!(text, "{}", sync_line());
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The facts keep what a call did and nothing of its links; the last 40 only.
    #[test]
    fn the_facts_keep_no_links_and_the_last_forty() {
        let asked = Instant::now();
        std::thread::sleep(Duration::from_millis(20));
        let started = begin();
        note_request(120, 4096);
        note_request(80, 2048);
        note_heavy(300);
        end(
            "search-facts-test",
            Why::Listener,
            asked,
            started,
            &Err("The server https://music.example/abc?token=x did not answer".into()),
        );
        let text = facts_text();
        let line = text
            .lines()
            .find(|l| l.contains("search-facts-test"))
            .unwrap();
        assert!(line.contains("listener"), "{line}");
        assert!(
            line.contains("2 requests (200 ms in the network, 6 KB)"),
            "{line}"
        );
        assert!(line.contains("heavy 300 ms"), "{line}");
        assert!(!text.contains("://") && !text.contains("token"), "{text}");
        let waited: u64 = line
            .split("waited")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        assert!(waited >= 20, "{line}");
        for _ in 0..KEPT + 5 {
            let started = begin();
            end(
                "home",
                Why::Ahead,
                started,
                started,
                &Ok(serde_json::json!({})),
            );
        }
        assert_eq!(CALLS.lock().unwrap().len(), KEPT);
        // A switch's steps, once each, from the press.
        switch_pressed();
        switch_step("video(id) answered");
        switch_step("video(id) answered");
        switch_step("the sound's link");
        let text = facts_text();
        assert_eq!(text.matches("video(id) answered").count(), 1);
        assert!(text.contains("the sound's link"));
    }

    /// The switch's steps end with it: the next item's work after it is not listed; while the
    /// listener's call is about to come, background calls wait (until it is sent, at most
    /// 1.5 s).
    #[test]
    fn the_switch_lists_its_own_steps_and_the_listener_goes_first() {
        switch_pressed();
        switch_step("the other version's sound handed to the output");
        switch_done();
        switch_step("a sound's first bytes");
        let text = facts_text();
        assert!(text.contains("handed to the output"));
        assert!(!text.contains("a sound's first bytes"), "{text}");
        // The press opened the listener's window.
        listener_soon();
        assert!(background_held().is_some_and(|w| w <= LISTENER_SOON));
        listener_sent();
        assert!(background_held().is_none());
    }

    /// The facts say how the last playlist sync ended and what was read since; a failed one
    /// says so, with no link.
    #[test]
    fn the_facts_tell_the_last_playlist_sync() {
        note_sync(&Ok((30, 2, 28)));
        note_read(true);
        note_read(true);
        note_read(false);
        let line = sync_line();
        assert!(
            line.contains(
                "30 listed, 2 new, 28 waiting for their songs, ok; since then 2 read, 1 not read"
            ),
            "{line}"
        );
        note_sync(&Err(
            "The service answered 429 for https://music.example.com/x".into(),
        ));
        let line = sync_line();
        assert!(
            line.contains("error: The service answered 429 for"),
            "{line}"
        );
        assert!(!line.contains("music.example.com"), "{line}");
        assert!(facts_text().contains("Account playlists: the last sync"));
    }
}
