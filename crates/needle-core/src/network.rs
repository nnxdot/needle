//! Whether the connection costs: metered, as mobile data, a phone's hotspot, or Low Data Mode.
//! The phones and the Mac tell the core (`set_metered`); on Windows and Linux the core asks the
//! system itself (`watch`). With Settings › Fewer lookups on metered connections on (the
//! default), background lookups (the search for artists' pictures) wait for a free network.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

static METERED: AtomicBool = AtomicBool::new(false);
/// Counts network changes: an app told of one (`set_metered`, said at each change), or a request
/// worked again after requests could not connect. Streams waiting to ask again go at once.
static EPOCH: AtomicU64 = AtomicU64::new(0);
/// The last request could not reach its server (no connection, or no answer in time).
static DOWN: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);

type Listener = Box<dyn Fn() + Send + Sync>;
static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(Vec::new());

/// Call `listener` when a network may have come back: an app tells of its network (it does at
/// each change), or the one in use stops being metered. Things waiting for a server (playlist
/// changes) try again then.
pub fn on_change(listener: impl Fn() + Send + Sync + 'static) {
    LISTENERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Box::new(listener));
}

/// A told change counts at most once in this time (DESIGN part 18, late): a phone may tell of
/// its network every few seconds on mobile data (a change of signal or of speed estimate),
/// and each counted change cuts waits short and starts listeners.
pub const TOLD_GAP: std::time::Duration = std::time::Duration::from_secs(10);
static TOLD_GAP_MS: AtomicU64 = AtomicU64::new(10_000);
/// When the last told change counted.
static LAST_TOLD: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Tests (also the bridge's): another gap between told changes that count.
#[doc(hidden)]
pub fn set_told_gap_for_tests(gap: std::time::Duration) {
    TOLD_GAP_MS.store(gap.as_millis() as u64, Ordering::SeqCst);
}

/// Whether a change told now counts, after the last one that counted (`last`).
fn told_counts(last: Option<std::time::Instant>, now: std::time::Instant, gap: Duration) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= gap)
}

/// An app told the network changed. It may only cut a wait short: it counts at most once in
/// [`TOLD_GAP`], and it does not say the network is there (`DOWN` stays until a request works:
/// a phone tells of its network also while it has none).
fn changed() {
    count_when_due();
}

/// A change (told, or a request that worked again) counts when the last one that counted is
/// [`TOLD_GAP`] ago: waits cut short, listeners started.
fn count_when_due() {
    let now = std::time::Instant::now();
    {
        let mut last = LAST_TOLD.lock().unwrap_or_else(|e| e.into_inner());
        let gap = Duration::from_millis(TOLD_GAP_MS.load(Ordering::SeqCst));
        if !told_counts(*last, now, gap) {
            return;
        }
        *last = Some(now);
    }
    count_change();
}

/// A change that counts: waits cut short, listeners started.
fn count_change() {
    EPOCH.fetch_add(1, Ordering::SeqCst);
    for listener in LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        listener();
    }
}

/// The app says whether the network it uses now is metered. Apps say it at each real change of
/// network (DESIGN part 18, late), so it also tells the network changed (counted at most once in
/// [`TOLD_GAP`]).
pub fn set_metered(on: bool) {
    METERED.store(on, Ordering::SeqCst);
    changed();
}

/// The network changed this many times in this run (see [`EPOCH`]): something that waits for
/// the network keeps the number it saw, and tries again at once when it is another.
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::SeqCst)
}

/// Whether the network seems to be away: the last request could not reach its server, and no
/// request worked since.
pub fn seems_down() -> bool {
    DOWN.load(Ordering::SeqCst)
}

/// A request could not be sent: a failed connection or no answer in time means the network
/// may be away.
pub(crate) fn note_failed(error: &reqwest::Error) {
    if error.is_connect() || error.is_timeout() || error.is_request() {
        DOWN.store(true, Ordering::SeqCst);
    }
}

/// A request reached its server: the network is there. After a time away, this counts as a
/// change (whatever waits for the network goes at once).
pub(crate) fn note_worked() {
    // Counted at most once in `TOLD_GAP`: while one server fails and another answers, each
    // answer would cut the failing one's wait short (its back-off would never grow).
    if DOWN.swap(false, Ordering::SeqCst) {
        count_when_due();
    }
}

/// Tests: a real change of network (it always counts, and the network is there).
#[cfg(test)]
pub(crate) fn change_for_tests() {
    DOWN.store(false, Ordering::SeqCst);
    count_change();
}

/// Whether the network in use now is metered, as far as Needle knows.
pub fn metered() -> bool {
    METERED.load(Ordering::SeqCst)
}

/// Background lookups may run now: not on a metered network while `fewer_on_metered` (Settings ›
/// Fewer lookups on metered connections) is on.
pub fn background_lookups_allowed(fewer_on_metered: bool) -> bool {
    !(fewer_on_metered && metered())
}

/// Asks the system now and every 30 seconds whether the network is metered (Windows, Linux).
/// Once per run; elsewhere the app says it (`set_metered`).
pub fn watch() {
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("metered".into())
        .spawn(|| {
            loop {
                if let Some(on) = system_metered()
                    && METERED.swap(on, Ordering::SeqCst)
                    && !on
                {
                    changed();
                }
                std::thread::sleep(Duration::from_secs(30));
            }
        });
}

/// Windows: the connection's cost as Windows sees it (set per network in Settings › Network,
/// and on by itself for mobile data and phone hotspots).
#[cfg(windows)]
fn system_metered() -> Option<bool> {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let profile = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let cost = profile.GetConnectionCost().ok()?;
    let kind = cost.NetworkCostType().ok()?;
    let costly = kind == NetworkCostType::Fixed || kind == NetworkCostType::Variable;
    Some(
        costly
            || cost.Roaming().unwrap_or(false)
            || cost.OverDataLimit().unwrap_or(false)
            || cost.ApproachingDataLimit().unwrap_or(false),
    )
}

/// Linux: NetworkManager's own answer (1 yes, 3 guessed yes), when it runs.
#[cfg(target_os = "linux")]
fn system_metered() -> Option<bool> {
    let output = std::process::Command::new("busctl")
        .args([
            "--system",
            "get-property",
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
            "Metered",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_networkmanager(&String::from_utf8_lossy(&output.stdout))
}

/// NetworkManager's Metered property as busctl prints it ("u 1").
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_networkmanager(text: &str) -> Option<bool> {
    let value: u32 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(value == 1 || value == 3)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_metered() -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networkmanager_says_metered() {
        assert_eq!(parse_networkmanager("u 1\n"), Some(true));
        assert_eq!(parse_networkmanager("u 3"), Some(true));
        assert_eq!(parse_networkmanager("u 2"), Some(false));
        assert_eq!(parse_networkmanager("u 4"), Some(false));
        assert_eq!(parse_networkmanager("nonsense"), None);
    }

    /// Windows answers whether this computer's network is metered (it may not, offline).
    #[cfg(windows)]
    #[test]
    fn windows_can_be_asked() {
        println!("metered here: {:?}", system_metered());
    }

    /// Told changes on mobile data come every few seconds: one counts in each `TOLD_GAP`.
    #[test]
    fn a_told_change_counts_at_most_once_in_the_gap() {
        let start = std::time::Instant::now();
        assert!(told_counts(None, start, TOLD_GAP));
        let mut last = Some(start);
        let mut counted = 1;
        // A tell every 2 s for a minute.
        for n in 1..=30 {
            let now = start + Duration::from_secs(2 * n);
            if told_counts(last, now, TOLD_GAP) {
                counted += 1;
                last = Some(now);
            }
        }
        assert_eq!(counted, 7, "one each 10 s, not 31");
    }

    #[test]
    fn lookups_wait_on_a_metered_network_only_when_asked() {
        set_metered(true);
        assert!(!background_lookups_allowed(true));
        assert!(background_lookups_allowed(false));
        set_metered(false);
        assert!(background_lookups_allowed(true));
    }
}
