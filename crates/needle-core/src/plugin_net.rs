//! What plugins of both languages (Rhai and JavaScript) get for talking to a catalogue's
//! server: `http_request` (any method, headers, the status as data), a request budget the
//! host enforces, and a small cache with a maximum age in the plugin's own folder.
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::Duration,
};

/// The most web requests one plugin may make in a minute.
pub const REQUESTS_PER_MINUTE: usize = 60;
/// Of those, the most its background work may make (a playlist read, a link got ready, a
/// pair looked for): the rest is kept for what the listener does.
pub const BACKGROUND_PER_MINUTE: usize = 30;
/// The most web requests one plugin may make in a day (24 hours, sliding).
pub const REQUESTS_PER_DAY: usize = 2_000;
/// The biggest answer `http_request` gives a plugin.
pub const MAX_REPLY: usize = 8 << 20;
/// How long a request waits for the server unless the plugin asks for less or more.
const DEFAULT_TIMEOUT: u64 = 15;
/// The longest wait a plugin may ask for.
const MAX_TIMEOUT: u64 = 30;
/// The most headers a plugin may send with one request.
const MAX_HEADERS: usize = 64;
/// The biggest value one cache entry may hold (as JSON text).
pub const MAX_CACHE_VALUE: usize = 8 << 20;
/// The most a plugin's cache may hold; the entries written longest ago go first.
pub const MAX_CACHE: u64 = 64 << 20;
/// The cache's folder inside the plugin's own.
pub const CACHE_FOLDER: &str = ".cache";

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 24 * 60 * MINUTE_MS;

/// One plugin's requests of the last day, to hold it to `REQUESTS_PER_MINUTE` and
/// `REQUESTS_PER_DAY`. Times are milliseconds from any fixed point (tests give their own).
#[derive(Debug, Default)]
pub struct Budget {
    /// When each request of the last day was made, oldest first.
    made: VecDeque<i64>,
    /// When each background request of the last minute was made, oldest first.
    background: VecDeque<i64>,
}

/// Which limit a refused request hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverBudget {
    Minute,
    Day,
}

impl Budget {
    /// Count a request made at `now`, or refuse it (and count nothing) when the plugin has
    /// used its minute's or its day's requests.
    pub fn spend(&mut self, now: i64) -> Result<(), OverBudget> {
        self.spend_as(now, false)
    }

    /// As [`Budget::spend`], for background work (`background`): it may use at most
    /// [`BACKGROUND_PER_MINUTE`] of the minute, so the listener's own requests always have room.
    pub fn spend_as(&mut self, now: i64, background: bool) -> Result<(), OverBudget> {
        while self
            .background
            .front()
            .is_some_and(|&at| at <= now - MINUTE_MS)
        {
            self.background.pop_front();
        }
        if background && self.background.len() >= BACKGROUND_PER_MINUTE {
            return Err(OverBudget::Minute);
        }
        while self.made.front().is_some_and(|&at| at <= now - DAY_MS) {
            self.made.pop_front();
        }
        if self.made.len() >= REQUESTS_PER_DAY {
            return Err(OverBudget::Day);
        }
        let last_minute = self
            .made
            .iter()
            .rev()
            .take_while(|&&at| at > now - MINUTE_MS)
            .count();
        if last_minute >= REQUESTS_PER_MINUTE {
            return Err(OverBudget::Minute);
        }
        self.made.push_back(now);
        if background {
            self.background.push_back(now);
        }
        Ok(())
    }

    /// The seconds until a request of this kind has room again (at least 1).
    pub fn wait_seconds(&self, now: i64, background: bool) -> u64 {
        let window: Vec<i64> = if background && self.background.len() >= BACKGROUND_PER_MINUTE {
            self.background.iter().copied().collect()
        } else {
            self.made
                .iter()
                .copied()
                .filter(|&at| at > now - MINUTE_MS)
                .collect()
        };
        let oldest = window.first().copied().unwrap_or(now);
        ((oldest + MINUTE_MS - now).max(0) as u64)
            .div_ceil(1000)
            .max(1)
    }
}

/// Each plugin's budget, by id. Kept beside the plugins, so turning a plugin off and on
/// again (which loads it anew) does not give it a fresh budget.
static BUDGETS: LazyLock<Mutex<HashMap<String, Budget>>> = LazyLock::new(Default::default);

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Count one request of `plugin` (named `name` in the message), or refuse it with a plain
/// line: Needle's own wait, never the service's. Background work (see
/// `plugin_calls::Why::background`, the call under way on this thread) has its own share.
pub fn spend(plugin: &str, name: &str) -> Result<(), String> {
    let background = crate::plugin_calls::why_now().background();
    let now = now_ms();
    let mut all = BUDGETS.lock().unwrap_or_else(|e| e.into_inner());
    let budget = all.entry(plugin.to_string()).or_default();
    match budget.spend_as(now, background) {
        Ok(()) => Ok(()),
        Err(OverBudget::Minute) => {
            let seconds = budget.wait_seconds(now, background);
            Err(format!(
                "Needle is waiting a moment: too many requests to {name} in a minute. Try again in {seconds} s."
            ))
        }
        Err(OverBudget::Day) => Err(format!(
            "Needle is waiting: too many requests to {name} today (at most {REQUESTS_PER_DAY}). Try again tomorrow."
        )),
    }
}

/// What `http_request` sends: `#{ method, url, headers, body, timeout }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    /// Seconds.
    pub timeout: Option<u64>,
}

impl Request {
    /// Read a request from a plugin's map. Only `url` must be there; the method is GET.
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let url = value["url"]
            .as_str()
            .filter(|u| !u.is_empty())
            .ok_or("http_request needs a url")?
            .to_string();
        let method = value["method"]
            .as_str()
            .unwrap_or("GET")
            .trim()
            .to_ascii_uppercase();
        if !matches!(
            method.as_str(),
            "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
        ) {
            return Err(format!("http_request cannot send a {method} request"));
        }
        let mut headers = vec![];
        if let Some(map) = value["headers"].as_object() {
            for (key, value) in map {
                let value = match value {
                    Value::String(s) => s.clone(),
                    Value::Null => continue,
                    other => other.to_string(),
                };
                headers.push((key.clone(), value));
            }
        }
        if headers.len() > MAX_HEADERS {
            return Err(format!(
                "http_request can send at most {MAX_HEADERS} headers"
            ));
        }
        let body = match &value["body"] {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            // A map or a list goes as JSON.
            other => Some(other.to_string()),
        };
        let timeout = value["timeout"].as_f64().map(|t| t.max(1.) as u64);
        Ok(Self {
            method,
            url,
            headers,
            body,
            timeout,
        })
    }
}

/// What `http_request` gives back: `#{ status, headers, body }`. A status that is not a
/// success is data, not an error: the plugin decides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    pub status: u16,
    /// Header names in lower case; a header sent more than once is joined with ", ".
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn to_value(&self) -> Value {
        let mut headers = Map::new();
        for (key, value) in &self.headers {
            headers.insert(key.clone(), Value::String(value.clone()));
        }
        json!({ "status": self.status, "headers": headers, "body": self.body })
    }
}

/// Whether a plugin may reach this address: web addresses only (`http://` and `https://`),
/// as for every other request a plugin makes.
pub fn reachable(url: &str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "That is not a web address".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("Plugins can only reach http:// and https:// addresses".into());
    }
    Ok(parsed)
}

/// The most requests `http_requests` sends at once.
pub const TOGETHER: usize = 4;
/// The most requests one `http_requests` call takes.
pub const MOST_IN_ONE: usize = 16;

/// Send requests side by side, at most [`TOGETHER`] at once, and give their answers (or `{
/// error }`) in the same order. The budget is counted by the caller. Each request's time and
/// size count for the plugin call under way (on this thread).
pub fn send_together(requests: Vec<Result<Request, String>>) -> Vec<Value> {
    let mut answers: Vec<Value> = Vec::with_capacity(requests.len());
    for group in requests.chunks(TOGETHER) {
        let sent: Vec<(Result<Response, String>, u64)> = std::thread::scope(|scope| {
            let running: Vec<_> = group
                .iter()
                .map(|request| {
                    scope.spawn(move || {
                        let began = std::time::Instant::now();
                        let answer = match request {
                            Ok(request) => send(request),
                            Err(error) => Err(error.clone()),
                        };
                        (answer, began.elapsed().as_millis() as u64)
                    })
                })
                .collect();
            running
                .into_iter()
                .map(|r| {
                    r.join()
                        .unwrap_or_else(|_| (Err("The request failed".into()), 0))
                })
                .collect()
        });
        for (answer, ms) in sent {
            answers.push(match answer {
                Ok(response) => {
                    crate::plugin_calls::note_request(ms, response.body.len() as u64);
                    response.to_value()
                }
                Err(error) => json!({ "error": error }),
            });
        }
    }
    answers
}

/// Send a plugin's request. The budget is counted by the caller.
pub fn send(request: &Request) -> Result<Response, String> {
    // A sign-in the plugin sends (its cookies, its signature) never reaches a log line, a
    // crash report, an error message or a call fact.
    for (key, value) in &request.headers {
        if key.eq_ignore_ascii_case("cookie") || key.eq_ignore_ascii_case("authorization") {
            crate::logfile::hide_secret(value);
        }
    }
    let url = reachable(&request.url)?;
    let method = reqwest::Method::from_bytes(request.method.as_bytes())
        .map_err(|_| format!("http_request cannot send a {} request", request.method))?;
    let timeout = request
        .timeout
        .unwrap_or(DEFAULT_TIMEOUT)
        .clamp(1, MAX_TIMEOUT);
    let client = crate::integrations::client().map_err(|e| e.to_string())?;
    let mut builder = client
        .request(method, url)
        .timeout(Duration::from_secs(timeout));
    for (key, value) in &request.headers {
        builder = builder.header(key.as_str(), value.as_str());
    }
    if let Some(body) = &request.body {
        builder = builder.body(body.clone());
    }
    // Debug test runs: the hard stop for requests to a real service.
    let number = crate::request_cap::ask("page", &request.url)?;
    let asked_at = std::time::Instant::now();
    let response = builder.send().map_err(|e| {
        crate::request_cap::answered(number, "page", &request.url, "", None, 0, asked_at);
        crate::network::note_failed(&e);
        crate::sources::http_error(&e)
    })?;
    crate::network::note_worked();
    let status = response.status().as_u16();
    let host = response
        .url()
        .host_str()
        .unwrap_or("the server")
        .to_string();
    let mut headers: Vec<(String, String)> = vec![];
    for (key, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).to_string();
        match headers.iter_mut().find(|(k, _)| k == key.as_str()) {
            Some((_, old)) => {
                old.push_str(", ");
                old.push_str(&value);
            }
            None => headers.push((key.as_str().to_string(), value)),
        }
    }
    let mut bytes = vec![];
    response
        .take(MAX_REPLY as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("The connection to {host} failed"))?;
    let range = request
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("range"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    crate::request_cap::answered(
        number,
        "page",
        &request.url,
        range,
        Some(status),
        bytes.len() as u64,
        asked_at,
    );
    crate::plugin_calls::note_request(asked_at.elapsed().as_millis() as u64, bytes.len() as u64);
    if bytes.len() > MAX_REPLY {
        return Err(format!(
            "The answer from {host} is over {} MB, too big for a plugin",
            MAX_REPLY >> 20
        ));
    }
    Ok(Response {
        status,
        headers,
        body: String::from_utf8_lossy(&bytes).to_string(),
    })
}

// ---- The cache ------------------------------------------------------------------------------

fn cache_file(folder: &Path, key: &str) -> PathBuf {
    folder.join(CACHE_FOLDER).join(format!(
        "{}.json",
        &blake3::hash(key.as_bytes()).to_hex()[..32]
    ))
}

/// A value the plugin kept with `cache_set`, while it is younger than the age it was kept
/// for; `None` when there is none (or it is too old: then it is removed).
pub fn cache_get(folder: &Path, key: &str, now: i64) -> Option<Value> {
    let path = cache_file(folder, key);
    let entry: Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
    // The key itself is kept, so two keys with the same hash never give each other's values.
    if entry["key"].as_str() != Some(key) {
        return None;
    }
    let until = entry["until"].as_i64()?;
    if now >= until {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(entry["value"].clone())
}

/// Keep `value` under `key` for at most `max_age` seconds. Values over `MAX_CACHE_VALUE`
/// are refused; the cache keeps under `MAX_CACHE`, dropping the oldest entries.
pub fn cache_set(
    folder: &Path,
    key: &str,
    value: &Value,
    max_age: i64,
    now: i64,
) -> Result<(), String> {
    if max_age <= 0 {
        let _ = std::fs::remove_file(cache_file(folder, key));
        return Ok(());
    }
    let text =
        json!({ "key": key, "until": now.saturating_add(max_age), "value": value }).to_string();
    if text.len() > MAX_CACHE_VALUE {
        return Err(format!(
            "cache_set keeps at most {} MB in one entry",
            MAX_CACHE_VALUE >> 20
        ));
    }
    let path = cache_file(folder, key);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    crate::sources::prune(&folder.join(CACHE_FOLDER), MAX_CACHE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugin's requests share one kept-alive client: ten requests to one server use one
    /// connection (each new client opened its own, with its own TLS on https).
    #[test]
    fn a_plugins_requests_reuse_one_connection() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = connections.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut stream = stream;
                    loop {
                        let mut line = String::new();
                        // One request: lines up to the empty one.
                        loop {
                            line.clear();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            if line == "\r\n" {
                                break;
                            }
                        }
                        if stream
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                            .is_err()
                        {
                            return;
                        }
                    }
                });
            }
        });
        for _ in 0..10 {
            let request =
                Request::from_value(&json!({ "url": format!("http://127.0.0.1:{port}/x") }))
                    .unwrap();
            let answer = send(&request).unwrap();
            assert_eq!(answer.body, "ok");
        }
        assert_eq!(
            connections.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "one connection for ten requests"
        );
    }

    /// Not a test: the time of ten https requests with a new client each, against one kept
    /// client (a local https server: `NEEDLE_TLS_URL`, its certificate in `NEEDLE_TLS_CERT`).
    #[test]
    #[ignore]
    fn measure_a_kept_client() {
        let (Ok(url), Ok(cert)) = (
            std::env::var("NEEDLE_TLS_URL"),
            std::env::var("NEEDLE_TLS_CERT"),
        ) else {
            return;
        };
        use rustls::pki_types::{CertificateDer, pem::PemObject};
        let cert = CertificateDer::from_pem_slice(&std::fs::read(cert).unwrap()).unwrap();
        let build = || {
            crate::tls::client_builder_trusting(cert.clone())
                .build()
                .unwrap()
        };
        let began = std::time::Instant::now();
        for _ in 0..10 {
            build().get(&url).send().unwrap().bytes().unwrap();
        }
        let each = began.elapsed();
        let kept = build();
        let began = std::time::Instant::now();
        for _ in 0..10 {
            kept.get(&url).send().unwrap().bytes().unwrap();
        }
        println!(
            "MEASURE ten https requests: a new client each {each:?}, one kept client {:?}",
            began.elapsed()
        );
        let began = std::time::Instant::now();
        for _ in 0..10 {
            let _ = build();
        }
        println!("MEASURE building a client: {:?} each", began.elapsed() / 10);
    }

    #[test]
    fn the_budget_holds_a_plugin_to_its_minute_and_its_day() {
        let mut budget = Budget::default();
        let start = 1_000_000;
        // A minute's requests, at once.
        for i in 0..REQUESTS_PER_MINUTE {
            assert_eq!(budget.spend(start + i as i64), Ok(()));
        }
        assert_eq!(budget.spend(start + 100), Err(OverBudget::Minute));
        // A refused request is not counted: a minute after the first, there is room again.
        assert_eq!(budget.spend(start + MINUTE_MS), Ok(()));
        assert_eq!(budget.spend(start + MINUTE_MS + 1), Ok(()));
        // The day: requests spread over hours (never a minute's worth in a minute).
        let mut now = start + 2 * MINUTE_MS;
        let mut made = REQUESTS_PER_MINUTE + 2;
        while made < REQUESTS_PER_DAY {
            assert_eq!(budget.spend(now), Ok(()), "request {made}");
            made += 1;
            now += 2_000;
        }
        now += MINUTE_MS;
        assert_eq!(budget.spend(now), Err(OverBudget::Day));
        // A day after the first requests, they no longer count.
        assert_eq!(budget.spend(start + DAY_MS + 1), Ok(()));
    }

    #[test]
    fn requests_are_read_leniently_and_only_web_addresses_are_reached() {
        let request = Request::from_value(&json!({
            "url": "https://example.com/x",
            "method": "post",
            "headers": { "X-One": "1", "X-Two": 2, "X-None": null },
            "body": { "a": 1 },
        }))
        .unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.headers.len(), 2);
        assert_eq!(request.body.as_deref(), Some("{\"a\":1}"));
        assert!(Request::from_value(&json!({ "url": "https://e.com", "method": "BREW" })).is_err());
        assert!(Request::from_value(&json!({})).is_err());
        assert!(reachable("file:///etc/passwd").is_err());
        assert!(reachable("ftp://example.com/").is_err());
        assert!(reachable("http://127.0.0.1:9/").is_ok());
    }

    #[test]
    fn the_cache_keeps_values_until_their_age() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        cache_set(folder, "player", &json!("v1"), 60, 1000).unwrap();
        assert_eq!(cache_get(folder, "player", 1059), Some(json!("v1")));
        assert_eq!(cache_get(folder, "player", 1060), None, "too old");
        assert_eq!(cache_get(folder, "player", 1000), None, "and removed");
        cache_set(folder, "map", &json!({ "a": [1, 2] }), 10, 0).unwrap();
        assert_eq!(cache_get(folder, "map", 5), Some(json!({ "a": [1, 2] })));
        assert_eq!(cache_get(folder, "other", 5), None);
        let big = Value::String("x".repeat(MAX_CACHE_VALUE));
        assert!(cache_set(folder, "big", &big, 10, 0).is_err());
    }

    /// Background work has half the minute: the listener's requests always have room.
    #[test]
    fn background_work_leaves_room_for_the_listener() {
        let mut budget = Budget::default();
        let start = 1_000_000;
        for i in 0..BACKGROUND_PER_MINUTE {
            assert_eq!(budget.spend_as(start + i as i64, true), Ok(()));
        }
        assert_eq!(budget.spend_as(start + 100, true), Err(OverBudget::Minute));
        let wait = budget.wait_seconds(start + 100, true);
        assert!((59..=60).contains(&wait), "{wait}");
        for i in 0..(REQUESTS_PER_MINUTE - BACKGROUND_PER_MINUTE) {
            assert_eq!(
                budget.spend_as(start + 200 + i as i64, false),
                Ok(()),
                "{i}"
            );
        }
        assert_eq!(budget.spend_as(start + 300, false), Err(OverBudget::Minute));
        // A minute later, both have room again.
        assert_eq!(budget.spend_as(start + MINUTE_MS + 300, true), Ok(()));
    }
}
