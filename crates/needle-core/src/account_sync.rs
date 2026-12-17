//! The full sync of a plugin source's account playlists (see `crate::plugin_playlists`): its
//! last run kept in the library (when, how it ended, its counts), what the apps show of it
//! ([`status_line`]), and when it is tried again.
//!
//! - A failed or resting full sync is tried again once: at the end of the rest, else after 1,
//!   5, then 15 minutes ([`retry_after`]). One timer at a time; none after a sign-out.
//! - A listing with no playlist counts as failed: a signed-in account always lists its own
//!   "Liked music".
//! - At an app start, a full sync runs for a signed-in account whose last one failed, never ran,
//!   or is older than a day ([`due_at_start`]), in the background line, after the first pages.
use crate::database::Library;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A full sync older than this runs again at an app start.
pub const STALE_AFTER: i64 = 24 * 60 * 60;

/// The last full sync of a source's account playlists, as kept in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    /// When it ended (Unix seconds); 0: never.
    pub at: i64,
    pub ok: bool,
    /// Why it failed: the error's first words, with no link.
    pub error: String,
    pub listed: usize,
    pub added: usize,
    pub waiting: usize,
    /// Playlists whose songs were read since, and not read (they wait for a later try).
    pub read: usize,
    pub not_read: usize,
    /// Failed runs in a row.
    pub failures: u32,
    /// When it is tried again (Unix seconds); 0: no try is set.
    pub next_at: i64,
}

fn key(plugin: &str) -> String {
    format!("account-sync:{plugin}")
}

/// The last full sync of `plugin`'s account playlists (all empty: never).
pub fn state(library: &Library, plugin: &str) -> SyncState {
    library
        .get_json(&key(plugin))
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn store(library: &Library, plugin: &str, state: &SyncState) {
    if let Err(error) = library.set_json(&key(plugin), state) {
        crate::logfile::warn(format!("A playlist sync's state was not kept: {error:#}"));
    }
}

/// The wait before the next try after `failures` failed runs in a row (a rest: its seconds).
pub fn retry_after(failures: u32, rest: Option<u64>) -> Duration {
    if let Some(seconds) = rest.filter(|s| *s > 0) {
        return Duration::from_secs(seconds);
    }
    let minutes = match failures {
        0 | 1 => 1,
        2 => 5,
        _ => 15,
    };
    #[cfg(test)]
    return Duration::from_millis(100 * minutes);
    #[cfg(not(test))]
    Duration::from_secs(60 * minutes)
}

/// A full sync ended (`Err`: why, with no link; `rest`: the seconds the source asked to wait).
/// Kept, and given to the plugin call facts. When it failed: the wait before it is tried again.
pub(crate) fn note_end(
    library: &Library,
    plugin: &str,
    result: &Result<(usize, usize, usize), String>,
    rest: Option<u64>,
    now: i64,
) -> Option<Duration> {
    let before = state(library, plugin);
    crate::plugin_calls::note_sync(result);
    let (state, wait) = match result {
        Ok((listed, added, waiting)) => (
            SyncState {
                at: now,
                ok: true,
                listed: *listed,
                added: *added,
                waiting: *waiting,
                ..Default::default()
            },
            None,
        ),
        Err(error) => {
            let failures = before.failures + 1;
            let wait = retry_after(failures, rest);
            (
                SyncState {
                    at: now,
                    ok: false,
                    error: crate::plugin_calls::short_error(error),
                    failures,
                    next_at: now + wait.as_secs().max(1) as i64,
                    ..Default::default()
                },
                Some(wait),
            )
        }
    };
    store(library, plugin, &state);
    wait
}

/// One playlist's songs were read (`read`), or could not be (they wait for a later try).
pub(crate) fn note_read(library: &Library, plugin: &str, read: bool) {
    crate::plugin_calls::note_read(read);
    let mut state = state(library, plugin);
    if state.at == 0 {
        return;
    }
    if read {
        state.read += 1;
    } else {
        state.not_read += 1;
    }
    store(library, plugin, &state);
}

/// No try is set any more (it ran, or the source signed out).
pub(crate) fn tried(library: &Library, plugin: &str) {
    let mut state = state(library, plugin);
    if state.next_at != 0 {
        state.next_at = 0;
        store(library, plugin, &state);
    }
}

/// Whether a full sync runs at an app start: the last one failed, never ran, or is older than
/// a day (or its time is in the future: the clock went back).
pub fn due_at_start(library: &Library, plugin: &str, now: i64) -> bool {
    let state = state(library, plugin);
    state.at == 0 || !state.ok || state.at > now || now - state.at > STALE_AFTER
}

/// "2 min ago", "3 h ago": how long ago `at` was.
fn ago(at: i64, now: i64) -> String {
    let seconds = (now - at).max(0);
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

/// What an app shows of the account's playlist sync, in the account part (no ids):
/// "Playlists synced 2 min ago · 30 playlists · 12 still loading", "Playlists not synced yet",
/// "Syncing playlists…", "Playlist sync failed: <why>. Needle tries again in 5 min.".
pub fn status_line(library: &Library, plugin: &str, running: bool, now: i64) -> String {
    if running {
        return "Syncing playlists…".into();
    }
    let state = state(library, plugin);
    if state.at == 0 {
        return "Playlists not synced yet".into();
    }
    if !state.ok {
        let why = state.error.trim().trim_end_matches('.');
        return if state.next_at > now {
            let minutes = (state.next_at - now + 59) / 60;
            format!("Playlist sync failed: {why}. Needle tries again in {minutes} min.")
        } else {
            format!("Playlist sync failed: {why}.")
        };
    }
    let loading = library
        .playlists()
        .map(|all| {
            all.iter()
                .filter(|p| {
                    p.server
                        .as_ref()
                        .is_some_and(|s| s.plugin == plugin && s.songs_waiting)
                })
                .count()
        })
        .unwrap_or(0);
    let mut line = format!(
        "Playlists synced {} · {} playlist{}",
        ago(state.at, now),
        state.listed,
        if state.listed == 1 { "" } else { "s" }
    );
    if loading > 0 {
        line.push_str(&format!(" · {loading} still loading"));
    }
    line
}

/// The newest kept sync of these sources, for the plugin call facts after a start.
pub(crate) fn restore_facts<'a>(library: &Library, plugins: impl Iterator<Item = &'a str>) {
    let newest = plugins
        .map(|p| state(library, p))
        .filter(|s| s.at > 0)
        .max_by_key(|s| s.at);
    if let Some(s) = newest {
        let end = if s.ok {
            "ok".to_string()
        } else {
            format!("error: {}", s.error)
        };
        crate::plugin_calls::set_sync(s.at, s.listed, s.added, s.waiting, end, s.read, s.not_read);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Both tests write the process-wide last sync displayed in plugin diagnostics.
    static SYNC_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("library")).unwrap();
        (dir, library)
    }

    #[test]
    fn a_failed_sync_is_tried_again_later_and_says_so() {
        let _guard = SYNC_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, library) = library();
        let p = "sync-state-test";
        let now = 1_800_000_000;
        assert_eq!(
            status_line(&library, p, false, now),
            "Playlists not synced yet"
        );
        assert!(due_at_start(&library, p, now), "never ran");
        // Failures: 1, 5, 15 minutes; a rest: its seconds.
        let first = note_end(
            &library,
            p,
            &Err("The service answered 503".into()),
            None,
            now,
        );
        assert_eq!(first, Some(retry_after(1, None)));
        let line = status_line(&library, p, false, now);
        assert!(
            line.starts_with(
                "Playlist sync failed: The service answered 503. Needle tries again in"
            ),
            "{line}"
        );
        assert!(due_at_start(&library, p, now), "it failed");
        note_end(&library, p, &Err("x".into()), None, now);
        assert_eq!(state(&library, p).failures, 2);
        assert_eq!(retry_after(2, None), retry_after(1, None) * 5);
        assert_eq!(retry_after(3, None), retry_after(1, None) * 15);
        assert_eq!(retry_after(9, Some(40)), Duration::from_secs(40));
        // It worked: no more failures, the counts, and not due for a day.
        assert_eq!(note_end(&library, p, &Ok((30, 2, 28)), None, now), None);
        note_read(&library, p, true);
        let kept = state(&library, p);
        assert!(kept.ok && kept.failures == 0 && kept.listed == 30 && kept.read == 1);
        assert_eq!(
            status_line(&library, p, false, now + 120),
            "Playlists synced 2 min ago · 30 playlists"
        );
        assert_eq!(status_line(&library, p, true, now), "Syncing playlists…");
        assert!(!due_at_start(&library, p, now + 3600));
        assert!(
            due_at_start(&library, p, now + STALE_AFTER + 1),
            "older than a day"
        );
        assert!(due_at_start(&library, p, now - 10), "the clock went back");
    }

    /// After a start, the facts tell the kept sync.
    #[test]
    fn the_facts_tell_the_kept_sync_after_a_start() {
        let _guard = SYNC_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, library) = library();
        let p = "sync-facts-kept";
        note_end(
            &library,
            p,
            &Ok((4242, 7, 3)),
            None,
            chrono::Utc::now().timestamp(),
        );
        crate::plugin_calls::set_sync(0, 0, 0, 0, String::new(), 0, 0);
        restore_facts(&library, std::iter::once(p));
        let facts = crate::plugin_calls::facts_text();
        assert!(facts.contains("4242 listed, 7 new, 3 waiting"), "{facts}");
    }
}
