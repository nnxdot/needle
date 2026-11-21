//! Debug builds only: a hard stop for test runs against a real service.
//!
//! - `NEEDLE_REQUEST_CAP=<n>`: after `n` requests to hosts that are not this computer (a
//!   plugin's page calls, sound parts, picture parts, covers), every further one is refused
//!   before it is sent, with a log line.
//! - `NEEDLE_REQUEST_LOG=<file>`: one line for each such request (its number, its kind, the
//!   host, the range, the answer, the bytes, the time), and other lines a test adds (`note`).
//!   The address's path and query are never written (they can hold a sign-in or a token).
//!
//! - `NEEDLE_REQUEST_CAP_LOCAL=1`: this computer counts too (a rehearsal against a local
//!   server).
//!
//! In a release build nothing here asks, counts or writes.

#[cfg(debug_assertions)]
mod on {
    use std::{
        io::Write,
        sync::{
            LazyLock, Mutex,
            atomic::{AtomicU64, Ordering},
        },
        time::Instant,
    };

    pub static COUNT: AtomicU64 = AtomicU64::new(0);
    static CAP: LazyLock<Option<u64>> = LazyLock::new(|| {
        std::env::var("NEEDLE_REQUEST_CAP")
            .ok()
            .and_then(|n| n.trim().parse().ok())
    });
    static LOG: LazyLock<Option<Mutex<std::fs::File>>> = LazyLock::new(|| {
        let path = std::env::var("NEEDLE_REQUEST_LOG").ok()?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
            .map(Mutex::new)
    });
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);

    pub fn host(url: &str) -> Option<String> {
        reqwest::Url::parse(url)
            .ok()?
            .host_str()
            .map(str::to_string)
    }

    pub fn local(host: &str) -> bool {
        matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
    }

    pub fn note(line: &str) {
        let _ = *START;
        if let Some(log) = LOG.as_ref() {
            let mut file = log.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writeln!(file, "{:>8.3} {line}", START.elapsed().as_secs_f64());
        }
    }

    pub fn ask(kind: &str, url: &str) -> Result<u64, String> {
        let Some(host) = host(url) else {
            return Ok(0);
        };
        // `NEEDLE_REQUEST_CAP_LOCAL=1`: this computer counts too (a rehearsal with a local
        // server proves the stop).
        if local(&host) && std::env::var_os("NEEDLE_REQUEST_CAP_LOCAL").is_none() {
            return Ok(0);
        }
        let number = COUNT.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(cap) = *CAP
            && number > cap
        {
            COUNT.fetch_sub(1, Ordering::SeqCst);
            let line =
                format!("REQUEST CAP reached ({cap}): a {kind} request to {host} was not sent");
            note(&line);
            crate::logfile::info(&line);
            return Err(line);
        }
        Ok(number)
    }
}

/// Ask before a request to `url` (`kind`: "page", "sound", "picture", "cover"): its number
/// (0 for this computer, or in a release build), or the refusal line once the cap is reached.
pub fn ask(kind: &str, url: &str) -> Result<u64, String> {
    #[cfg(debug_assertions)]
    return on::ask(kind, url);
    #[cfg(not(debug_assertions))]
    {
        let _ = (kind, url);
        Ok(0)
    }
}

/// Write what a request (`number` from `ask`) got: the answer's code (none: it failed), the
/// bytes, and how long it took.
pub fn answered(
    number: u64,
    kind: &str,
    url: &str,
    range: &str,
    status: Option<u16>,
    bytes: u64,
    started: std::time::Instant,
) {
    #[cfg(debug_assertions)]
    if number > 0 {
        let host = on::host(url).unwrap_or_default();
        on::note(&format!(
            "#{number} {kind} {host} range={} -> {} {bytes} B in {} ms",
            if range.is_empty() { "-" } else { range },
            status.map_or("failed".to_string(), |s| s.to_string()),
            started.elapsed().as_millis()
        ));
    }
    #[cfg(not(debug_assertions))]
    let _ = (number, kind, url, range, status, bytes, started);
}

/// A line of the test's own in the request log (a decoder event, the end of a run).
pub fn note(line: &str) {
    #[cfg(debug_assertions)]
    on::note(line);
    #[cfg(not(debug_assertions))]
    let _ = line;
}

/// Requests to other hosts so far (0 in a release build).
pub fn count() -> u64 {
    #[cfg(debug_assertions)]
    return on::COUNT.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(debug_assertions))]
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn this_computer_is_not_counted() {
        assert_eq!(super::ask("page", "http://127.0.0.1:47811/x").unwrap(), 0);
        assert_eq!(super::ask("page", "not a link").unwrap(), 0);
    }
}
