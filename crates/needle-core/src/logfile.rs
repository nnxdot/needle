//! Needle's log file and crash reports.
//!
//! The log is `<data>/logs/needle.log`; when it passes 1 MB it moves to `needle.1.log` (and
//! that to `needle.2.log`), so at most about 3 MB is kept. When Needle crashes, the panic
//! hook writes a report to `<data>/crashes/`. On the next start, reports are sent to
//! needle.nnx.fyi unless crash reports are turned off, with file paths and the user's name
//! taken out; sent reports are deleted, and unsent ones are deleted after 30 days.
use anyhow::Result;
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, RwLock},
    time::{Duration, SystemTime},
};

pub const CRASH_URL: &str = "https://needle.nnx.fyi/api/crash";
const LOG_LIMIT: u64 = 1 << 20;
const KEEP_LOGS: usize = 2;
const MAX_REPORT: usize = 24 * 1024;
const KEEP_UNSENT: Duration = Duration::from_secs(30 * 24 * 3600);

struct Log {
    folder: PathBuf,
    file: Option<File>,
    written: u64,
}

static LOG: OnceLock<Mutex<Log>> = OnceLock::new();
static CRASHES: OnceLock<PathBuf> = OnceLock::new();

pub fn log_folder(data: &Path) -> PathBuf {
    data.join("logs")
}
pub fn crash_folder(data: &Path) -> PathBuf {
    data.join("crashes")
}

/// Start the log and the crash reporter for the library in `data`.
pub fn init(data: &Path) {
    let folder = log_folder(data);
    let _ = fs::create_dir_all(&folder);
    let _ = fs::create_dir_all(crash_folder(data));
    let _ = CRASHES.set(crash_folder(data));
    if LOG
        .set(Mutex::new(Log {
            folder,
            file: None,
            written: 0,
        }))
        .is_ok()
    {
        info(format!(
            "Needle {} started on {} {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }
    install_panic_hook();
}

fn write(level: &str, message: &str) {
    #[cfg(test)]
    tap(&log_line(level, message));
    let Some(log) = LOG.get() else { return };
    let Ok(mut log) = log.lock() else { return };
    if log.file.is_none() || log.written > LOG_LIMIT {
        let path = log.folder.join("needle.log");
        if log.written > LOG_LIMIT || fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
            log.file = None;
            for n in (1..KEEP_LOGS).rev() {
                let _ = fs::rename(
                    log.folder.join(format!("needle.{n}.log")),
                    log.folder.join(format!("needle.{}.log", n + 1)),
                );
            }
            let _ = fs::rename(&path, log.folder.join("needle.1.log"));
        }
        log.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        log.written = fs::metadata(&path).map_or(0, |m| m.len());
    }
    let line = log_line(level, message);
    if let Some(file) = log.file.as_mut()
        && file.write_all(line.as_bytes()).is_ok()
    {
        log.written += line.len() as u64;
    }
}

/// One line of the log as it is written: the time, the level, and the message with its secret
/// words hidden (see [`hide_secrets`]) and its web links cut (see [`hide_links`]).
fn log_line(level: &str, message: &str) -> String {
    format!(
        "{} {level} {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        hide_links(&hide_secrets(message)).replace('\n', "\n    ")
    )
}

/// Every log line written in this test run (the last few thousand), for tests that prove a
/// line never holds something.
#[cfg(test)]
static TAPPED: Mutex<std::collections::VecDeque<String>> =
    Mutex::new(std::collections::VecDeque::new());

#[cfg(test)]
fn tap(line: &str) {
    let mut all = TAPPED.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= 5000 {
        all.pop_front();
    }
    all.push_back(line.to_string());
}

/// The log lines of this test run so far (see [`TAPPED`]).
#[cfg(test)]
pub(crate) fn tapped() -> Vec<String> {
    TAPPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .cloned()
        .collect()
}

// ---- Secret words ---------------------------------------------------------------------------

/// What stands in for a secret word.
pub const HIDDEN: &str = "<hidden>";
/// The most secret words kept; past it, the oldest go (a signed request's own header is a new
/// word each second).
const MOST_SECRET_WORDS: usize = 512;
/// A secret's whole value is hidden from this length on.
const SHORTEST_SECRET: usize = 6;
/// A part of a secret (a cookie's value, a word of a header) is hidden from this length on,
/// when it is not only letters (so a cookie's name or a word such as "Bearer" stays).
const SHORTEST_PART: usize = 8;

/// Secret words of this run: what plugins keep with `set_secret` or read with `secret`, what
/// an app gave a sign-in, and the values of the `Cookie` and `Authorization` headers plugins
/// send. Newest last.
static SECRET_WORDS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Keep a secret, and its parts, out of every log line, crash report, error message and call
/// fact from now on (see [`hide_secrets`]). The parts: each `name=value`'s value (a cookie
/// text, a form), and each word (a header such as `<scheme> <time>_<hash>`).
pub fn hide_secret(value: &str) {
    let value = value.trim();
    let mut words: Vec<&str> = vec![];
    if value.chars().count() >= SHORTEST_SECRET {
        words.push(value);
    }
    for part in value.split([';', ',', '&', ' ', '\t', '\n', '\r']) {
        let part = part.trim();
        let tail = part.split_once('=').map_or(part, |(_, v)| v.trim());
        for word in [part, tail] {
            let word = word.trim_matches('"');
            if word.chars().count() >= SHORTEST_PART && !word.chars().all(char::is_alphabetic) {
                words.push(word);
            }
        }
    }
    if words.is_empty() {
        return;
    }
    let mut all = SECRET_WORDS.write().unwrap_or_else(|e| e.into_inner());
    for word in words {
        if let Some(at) = all.iter().position(|known| known == word) {
            let known = all.remove(at);
            all.push(known);
        } else {
            all.push(word.to_string());
        }
    }
    let over = all.len().saturating_sub(MOST_SECRET_WORDS);
    all.drain(..over);
}

/// The text with every secret word (see [`hide_secret`]) as [`HIDDEN`]; and, kept or not, what
/// follows a `Cookie:` or `Authorization:` header name (to the line's end) and the word after a
/// signature's name (`…HASH <time>_<hash>`).
pub fn hide_secrets(text: &str) -> String {
    let mut out = text.to_string();
    {
        let all = SECRET_WORDS.read().unwrap_or_else(|e| e.into_inner());
        // Longest first, so a whole value goes before its parts.
        let mut words: Vec<&String> = all.iter().filter(|w| out.contains(w.as_str())).collect();
        words.sort_by_key(|w| std::cmp::Reverse(w.len()));
        for word in words {
            out = out.replace(word.as_str(), HIDDEN);
        }
    }
    hide_headers(&out)
}

/// A header's value after its name (`Cookie:` and `Authorization:`, any case), to the line's
/// end; and the word after a word that ends in `HASH` (a signature's name).
fn hide_headers(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains("cookie:") && !lower.contains("authorization:") && !text.contains("HASH ") {
        return text.to_string();
    }
    let mut lines = vec![];
    for line in text.split('\n') {
        let lower = line.to_ascii_lowercase();
        let header = ["cookie:", "authorization:"]
            .iter()
            .filter_map(|name| lower.find(name).map(|at| at + name.len()))
            .min();
        let line = match header {
            Some(end) => format!("{} {HIDDEN}", &line[..end]),
            None => line.to_string(),
        };
        let mut words: Vec<String> = vec![];
        let mut after_hash = false;
        for word in line.split(' ') {
            if after_hash && !word.is_empty() {
                words.push(HIDDEN.to_string());
                after_hash = false;
                continue;
            }
            after_hash = word.len() > 4 && word.ends_with("HASH");
            words.push(word.to_string());
        }
        lines.push(words.join(" "));
    }
    lines.join("\n")
}

pub fn info(message: impl AsRef<str>) {
    write("INFO ", message.as_ref());
}
pub fn warn(message: impl AsRef<str>) {
    write("WARN ", message.as_ref());
}
pub fn error(message: impl AsRef<str>) {
    write("ERROR", message.as_ref());
}

fn install_panic_hook() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    if INSTALLED.set(()).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let message = hide_links(&hide_secrets(&message));
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let report = format!(
            "Needle {} on {} {}\nThread: {thread}\nPanic: {message}\nAt: {place}\n\n{backtrace}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
        );
        error(format!("Crash in {thread}: {message} at {place}"));
        if let Some(folder) = CRASHES.get() {
            // Two crashes in the same moment still get a file each.
            static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
            for _ in 0..8 {
                let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let name = format!("crash-{stamp}-{}-{serial}.txt", std::process::id());
                if let Ok(mut file) = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(folder.join(name))
                {
                    let _ = file.write_all(report.as_bytes());
                    break;
                }
            }
        }
        previous(info);
    }));
}

/// Hosts whose name may stay in a log: public services everyone uses, so the log can say
/// which one failed. A host matches its name or any name under it (`webservice.fanart.tv`).
/// Any other host (a home Navidrome or Jellyfin server, say) is private and becomes
/// `<server>`.
const PUBLIC_HOSTS: &[&str] = &[
    "fanart.tv",
    "musicbrainz.org",
    "coverartarchive.org",
    "listenbrainz.org",
    "acoustid.org",
    "lrclib.net",
    "deezer.com",
    "apple.com",
    "mzstatic.com",
    "last.fm",
    "audioscrobbler.com",
    "wikidata.org",
    "wikimedia.org",
    "kpopping.com",
    "discord.com",
    "huggingface.co",
    "github.com",
    "githubusercontent.com",
    "nnx.fyi",
];

/// The web link that starts `rest`, as a log may show it: the scheme and the host for a
/// public service, `<server>` for any other, and never the path, the query (a Subsonic
/// link's `u=`, `t=`, `s=`, `p=`), the fragment, the port, or a name and password before an
/// `@`. Returns the text to write and how many bytes of `rest` it stands for. A link starts
/// a word: in `xhttps://` there is none.
fn link_at(rest: &str, previous: char) -> Option<(String, usize)> {
    if previous.is_alphanumeric() {
        return None;
    }
    let b = rest.as_bytes();
    let starts = |p: &[u8]| b.len() >= p.len() && b[..p.len()].eq_ignore_ascii_case(p);
    let scheme = if starts(b"https://") {
        "https"
    } else if starts(b"http://") {
        "http"
    } else {
        return None;
    };
    let start = scheme.len() + 3;
    let end = rest[start..]
        .find(|c: char| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '|' | '(' | ')' | '`')
        })
        .map_or(rest.len(), |i| start + i);
    let link = &rest[start..end];
    let authority_end = link.find(['/', '?', '#']).unwrap_or(link.len());
    let authority = &link[..authority_end];
    let mut out = format!("{scheme}://");
    if authority.is_empty() {
        return Some((out, start));
    }
    // A name and password before the host (`user:pass@host`) never stay.
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host = match host_port.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => host_port.split(':').next().unwrap_or_default(),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let public = !host.is_empty()
        && PUBLIC_HOSTS.iter().any(|known| {
            host == *known
                || host
                    .strip_suffix(known)
                    .is_some_and(|under| under.ends_with('.'))
        });
    out.push_str(if public { &host } else { "<server>" });
    let after = &link[authority_end..];
    if after.is_empty() || after == "/" {
        out.push_str(after);
    } else {
        out.push_str("/\u{2026}");
    }
    Some((out, end))
}

/// Web links as [`link_at`] writes them, the rest of the text as it is. Every line of the
/// log goes through this, and so does a crash report as it is written, so a link's sign-in
/// (a Subsonic link's `u=`, `t=`, `s=`) never reaches a file, even before [`scrub`].
pub fn hide_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut previous = ' ';
    while let Some(c) = rest.chars().next() {
        if let Some((link, used)) = link_at(rest, previous) {
            out.push_str(&link);
            rest = &rest[used..];
            previous = '/';
            continue;
        }
        out.push(c);
        previous = c;
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Take out anything that could say who the user is or what their files are called:
/// paths (with drive letters, UNC, or long-path prefixes), web links (see [`link_at`]), the
/// user's name, and the computer's name.
pub fn scrub(text: &str) -> String {
    let text = &hide_secrets(text);
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    let mut previous = ' ';
    let starts_path = |s: &str, previous: char| -> Option<usize> {
        let b = s.as_bytes();
        if s.starts_with("\\\\") || s.starts_with("//") {
            return Some(2);
        }
        // A Unix path such as /home/ann/Music: a slash at the start of a word, then a name.
        if b.len() >= 2
            && b[0] == b'/'
            && (b[1].is_ascii_alphanumeric() || matches!(b[1], b'.' | b'_' | b'~'))
            && (previous.is_whitespace() || matches!(previous, '"' | '\'' | '(' | '=' | ':'))
        {
            return Some(1);
        }
        // A drive such as C:\ or D:/: one letter, at the start of a word (`abc:/x` and the
        // `s:/` in `https://` are not drives).
        if b.len() >= 3
            && !previous.is_alphanumeric()
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/')
        {
            return Some(3);
        }
        None
    };
    while !rest.is_empty() {
        if let Some((link, used)) = link_at(rest, previous) {
            out.push_str(&link);
            rest = &rest[used..];
            previous = '/';
        } else if starts_path(rest, previous).is_some() {
            // A path runs to the end of the line, or to a quote or bracket.
            let end = rest
                .find(['\n', '"', '\'', '<', '>', '|', ')', '('])
                .unwrap_or(rest.len());
            // Keep the names of source files: they say where the crash was.
            let path = &rest[..end];
            let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
            let mut parts = name.trim_end().split(':');
            let file = parts.next().unwrap_or_default();
            let line = parts.next().unwrap_or_default();
            if file.ends_with(".rs") && !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit())
            {
                out.push_str("<src>/");
                out.push_str(name.trim_end());
            } else {
                out.push_str("<path>");
            }
            rest = &rest[end..];
            previous = '/';
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            previous = c;
            rest = &rest[c.len_utf8()..];
        }
    }
    for name in ["USERNAME", "COMPUTERNAME", "USER"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .filter(|n| n.len() >= 3)
    {
        out = out.replace(&name, "<name>");
    }
    out
}

/// Crash reports waiting to be sent, oldest first: only the `crash-*.txt` files, never the
/// list of macOS reports already kept, which lives in the same folder.
pub fn pending(data: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(crash_folder(data))
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "txt"))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("crash-"))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

#[derive(Serialize)]
struct Report<'a> {
    version: &'a str,
    os: String,
    report: String,
}

/// What a crash report sends, exactly: shown in Settings before anything is sent.
pub fn prepare(text: &str) -> String {
    let mut report = scrub(text);
    if report.len() > MAX_REPORT {
        let mut cut = MAX_REPORT;
        while !report.is_char_boundary(cut) {
            cut -= 1;
        }
        report.truncate(cut);
        report.push_str("\n…");
    }
    report
}

/// Keeps a crash report the system made (the app's own crash, not only the core's), to be
/// sent as the core's are: cleaned of paths and names when it is sent.
pub fn keep_report(data: &Path, text: &str) -> bool {
    let folder = crash_folder(data);
    let _ = fs::create_dir_all(&folder);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    for serial in 0..8 {
        let name = format!("crash-{stamp}-system-{serial}.txt");
        if let Ok(mut file) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(name))
        {
            return file.write_all(text.as_bytes()).is_ok();
        }
    }
    false
}

/// A macOS crash report (`.ips`) as Needle sends it: what went wrong and where, in the
/// crashed thread, and nothing else (no Mac's identifiers, no paths, no other programs).
pub fn from_ips(ips: &str) -> Option<String> {
    let (head, body) = ips.split_once('\n')?;
    let head: serde_json::Value = serde_json::from_str(head).ok()?;
    let body: serde_json::Value = serde_json::from_str(body).ok()?;
    if head["bundleID"].as_str() != Some("fyi.nnx.Needle") {
        return None;
    }
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let images = body["usedImages"].as_array().cloned().unwrap_or_default();
    let frame = |f: &serde_json::Value| -> String {
        let image = f["imageIndex"]
            .as_u64()
            .and_then(|i| images.get(i as usize))
            .map(|i| text(&i["name"]))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "?".into());
        match f["symbol"].as_str() {
            Some(symbol) => format!(
                "{image}  {symbol} + {}",
                f["symbolLocation"].as_u64().unwrap_or(0)
            ),
            None => format!("{image}  + 0x{:x}", f["imageOffset"].as_u64().unwrap_or(0)),
        }
    };
    let mut out = format!(
        "Needle {} on macos {} (the system's report)\nmacOS {}\n",
        text(&head["app_version"]),
        std::env::consts::ARCH,
        text(&head["os_version"]),
    );
    let exception = &body["exception"];
    out.push_str(&format!(
        "Exception: {} {} {}\n",
        text(&exception["type"]),
        text(&exception["signal"]),
        text(&exception["subtype"]),
    ));
    if let Some(indicator) = body["termination"]["indicator"].as_str() {
        out.push_str(&format!("Termination: {indicator}\n"));
    }
    // What the app said as it stopped (a Swift fatal error, an exception's reason).
    if let Some(said) = body["asi"].as_object() {
        for lines in said.values().filter_map(|v| v.as_array()) {
            for line in lines.iter().filter_map(|l| l.as_str()).take(6) {
                out.push_str(&format!("Message: {line}\n"));
            }
        }
    }
    let threads = body["threads"].as_array().cloned().unwrap_or_default();
    let crashed = body["faultingThread"].as_u64().unwrap_or(0) as usize;
    if let Some(thread) = threads.get(crashed) {
        out.push_str(&format!(
            "\nThread {crashed} {} crashed:\n",
            text(&thread["queue"])
        ));
        for (i, f) in thread["frames"]
            .as_array()
            .into_iter()
            .flatten()
            .take(60)
            .enumerate()
        {
            out.push_str(&format!("{i:>3}  {}\n", frame(f)));
        }
    }
    if let Some(frames) = body["lastExceptionBacktrace"].as_array() {
        out.push_str("\nLast exception backtrace:\n");
        for (i, f) in frames.iter().take(40).enumerate() {
            out.push_str(&format!("{i:>3}  {}\n", frame(f)));
        }
    }
    Some(out)
}

/// macOS's own reports of Needle's crashes from the last two weeks, each kept once to be
/// sent (see [`keep_report`]). Returns how many were new.
#[cfg(target_os = "macos")]
pub fn collect_mac_crashes(data: &Path) -> usize {
    let Some(home) = std::env::var_os("HOME") else {
        return 0;
    };
    let reports = PathBuf::from(home).join("Library/Logs/DiagnosticReports");
    // Not a .txt: 1.7.1 kept this list as system-seen.txt, which was sent as a crash report
    // and then deleted, so every report was kept and sent again at the next start.
    let seen_file = crash_folder(data).join("system-seen.list");
    let old_file = crash_folder(data).join("system-seen.txt");
    let mut seen: Vec<String> = [&seen_file, &old_file]
        .iter()
        .flat_map(|f| {
            fs::read_to_string(f)
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let _ = fs::remove_file(&old_file);
    let mut new = 0;
    for entry in fs::read_dir(&reports).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("Needle-") && name.ends_with(".ips")) || seen.contains(&name) {
            continue;
        }
        let recent = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age < std::time::Duration::from_secs(14 * 86_400));
        if recent
            && let Ok(ips) = fs::read_to_string(entry.path())
            && let Some(report) = from_ips(&ips)
            && keep_report(data, &report)
        {
            new += 1;
        }
        seen.push(name);
    }
    // The names only, so each report is kept once; the list stays short.
    let keep = seen.len().saturating_sub(200);
    let _ = fs::write(&seen_file, seen[keep..].join("\n"));
    if new > 0 {
        info(format!("Kept {new} crash reports from macOS"));
    }
    new
}

/// Send waiting crash reports when `send` is true; delete sent ones and ones older than
/// 30 days. Returns how many were sent.
pub fn send_pending(data: &Path, send: bool) -> usize {
    let mut sent = 0;
    for file in pending(data) {
        let old = fs::metadata(&file)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > KEEP_UNSENT);
        // Reports older than 30 days are never sent.
        if send
            && !old
            && let Ok(text) = fs::read_to_string(&file)
            && post(&text).is_ok()
        {
            let _ = fs::remove_file(&file);
            sent += 1;
            continue;
        }
        if old {
            let _ = fs::remove_file(&file);
        }
    }
    if sent > 0 {
        info(format!("Sent {sent} crash reports"));
    }
    sent
}

/// The request body, kept under the site's 32 KB limit even after JSON escaping.
fn crash_json(text: &str) -> Result<String> {
    let mut report = prepare(text);
    loop {
        let body = serde_json::to_string(&Report {
            version: env!("CARGO_PKG_VERSION"),
            os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            report: report.clone(),
        })?;
        if body.len() <= 30 * 1024 {
            return Ok(body);
        }
        let mut cut = report.len() * 3 / 4;
        while !report.is_char_boundary(cut) {
            cut -= 1;
        }
        report.truncate(cut);
    }
}

fn post(text: &str) -> Result<()> {
    crate::integrations::client()?
        .post(CRASH_URL)
        .header("Content-Type", "application/json")
        .body(crash_json(text)?)
        .timeout(Duration::from_secs(15))
        .send()?
        .error_for_status()?;
    Ok(())
}

/// The last part of the log, for "Copy error report".
pub fn recent(data: &Path, lines: usize) -> String {
    let text = fs::read_to_string(log_folder(data).join("needle.log")).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// The log file being written now, in the log folder.
pub fn log_file(data: &Path) -> PathBuf {
    log_folder(data).join("needle.log")
}

/// "Copy error report": the version and system, the recent log, and the last crash, without
/// file paths or names, to paste in an email.
pub fn error_report(data: &Path) -> String {
    let crash = pending(data)
        .last()
        .and_then(|f| fs::read_to_string(f).ok())
        .map(|t| format!("\n\nLast crash:\n{t}"))
        .unwrap_or_default();
    prepare(&format!(
        "Needle {} on {} {}\n\nRecent log:\n{}{crash}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        recent(data, 80)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_report_has_the_version_and_the_recent_log() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(log_folder(dir.path())).unwrap();
        std::fs::write(log_file(dir.path()), "first\nsecond\n").unwrap();
        let report = error_report(dir.path());
        assert!(report.starts_with(&format!("Needle {}", env!("CARGO_PKG_VERSION"))));
        assert!(report.contains("first\nsecond"));
        assert!(!report.contains("Last crash"));
    }

    #[test]
    fn a_macos_report_keeps_what_went_wrong_and_where_only() {
        let head = r#"{"app_name":"Needle","app_version":"1.7.0","bundleID":"fyi.nnx.Needle","os_version":"macOS 26.1 (25B78)","name":"Needle"}"#;
        let body = r#"{"crashReporterKey":"SECRET-KEY","modelCode":"Mac16,12","userID":501,
            "procPath":"/Users/someone/Applications/Needle.app/Contents/MacOS/Needle",
            "exception":{"type":"EXC_BREAKPOINT","signal":"SIGTRAP"},
            "termination":{"indicator":"Trace/BPT trap: 5"},
            "asi":{"libswiftCore.dylib":["Needle/Store.swift:120: Fatal error: Index out of range"]},
            "faultingThread":0,
            "threads":[{"queue":"com.apple.main-thread","frames":[
                {"imageIndex":1,"imageOffset":4096,"symbol":"Store.tick()","symbolLocation":44},
                {"imageIndex":0,"imageOffset":8192}]}],
            "usedImages":[{"name":"Needle","path":"/Users/someone/Applications/Needle.app/Contents/MacOS/Needle"},
                {"name":"libswiftCore.dylib","path":"/usr/lib/swift/libswiftCore.dylib"}]}"#;
        let report = from_ips(&format!("{head}\n{body}")).unwrap();
        assert!(report.starts_with("Needle 1.7.0 on macos"));
        assert!(report.contains("EXC_BREAKPOINT SIGTRAP"));
        assert!(report.contains("Fatal error: Index out of range"));
        assert!(report.contains("libswiftCore.dylib  Store.tick() + 44"));
        assert!(report.contains("Needle  + 0x2000"));
        for private in ["SECRET-KEY", "Mac16,12", "someone", "501"] {
            assert!(!report.contains(private), "{private} in {report}");
        }
        // Another program's report is not Needle's.
        assert!(
            from_ips(&format!(
                "{}\n{body}",
                head.replace("fyi.nnx.Needle", "com.other.App")
            ))
            .is_none()
        );
    }

    #[test]
    fn scrubbing_removes_paths_and_names_but_keeps_source_places() {
        let text = "Cannot open C:\\Users\\Ann\\Music\\Secret Song.flac\nnot found: \\\\nas\\share\\x.mp3 (os error 2)\nAt: crates\\needle-core\\src\\audio.rs:120\n at C:\\Users\\build\\.cargo\\registry\\src\\rodio-0.21\\src\\sink.rs:40";
        let out = scrub(text);
        let unix =
            scrub("open /home/alice/Music/private.flac: no\n\"/Users/bob/x.mp3\" 24/96 kHz and/or");
        assert!(!unix.contains("alice") && !unix.contains("bob"), "{unix}");
        assert!(unix.contains("24/96 kHz and/or"), "{unix}");
        let named = scrub("C:\\Users\\ann\\private-playlist.rs could not be read");
        assert!(!named.contains("private-playlist"), "{named}");
        assert!(!out.contains("Secret Song"), "{out}");
        assert!(!out.contains("nas\\share"), "{out}");
        assert!(out.contains("<path>"));
        assert!(out.contains("audio.rs:120"));
        assert!(out.contains("sink.rs:40"));
    }

    #[test]
    fn web_links_keep_a_public_host_only_and_never_a_path_or_query() {
        // The tester's line: the host stays, the path goes, and it is not `http<path>`.
        let fanart = "artist pictures for Stubbie: HTTP status server error (503 Service Unavailable) for url (https://webservice.fanart.tv/v3/music/abc?api_key=k)";
        assert_eq!(
            scrub(fanart),
            "artist pictures for Stubbie: HTTP status server error (503 Service Unavailable) for url (https://webservice.fanart.tv/\u{2026})"
        );
        // A host that is not a known public service is private.
        assert_eq!(scrub("https://host/a?b"), "https://<server>/\u{2026}");
        assert_eq!(
            scrub("see http://192.168.1.5:4533/x."),
            "see http://<server>/\u{2026}"
        );
        assert_eq!(scrub("https://music.apple.com"), "https://music.apple.com");
        assert_eq!(scrub("(https://lrclib.net/)"), "(https://lrclib.net/)");
        // A name like a public one is not one.
        assert_eq!(scrub("https://notfanart.tv/x"), "https://<server>/\u{2026}");
        assert_eq!(
            scrub("https://fanart.tv.evil.example/x"),
            "https://<server>/\u{2026}"
        );
        // A scheme alone, a name and password before the host, upper case.
        assert_eq!(scrub("http://"), "http://");
        assert_eq!(scrub("http:// then"), "http:// then");
        assert_eq!(
            scrub("HTTPS://ann:secret@MUSICBRAINZ.ORG/ws/2"),
            "https://musicbrainz.org/\u{2026}"
        );
        // A Subsonic link: the user name, the token and the salt never stay, in the log either.
        let subsonic = "error sending request for url (https://music.home.example:4533/rest/stream.view?u=ann&t=0123abcd&s=salt99&v=1.16.1&c=Needle&f=json&id=7&p=enc:70617373)";
        for text in [scrub(subsonic), hide_links(subsonic)] {
            for private in [
                "ann",
                "0123abcd",
                "salt99",
                "70617373",
                "music.home",
                "4533",
            ] {
                assert!(!text.contains(private), "{private} in {text}");
            }
            assert!(text.contains("(https://<server>/\u{2026})"), "{text}");
        }
        // Inside a word, it is not a link.
        assert_eq!(hide_links("xhttps://a/b"), "xhttps://a/b");
        // The log keeps paths for the computer's own reading; only links change.
        assert_eq!(
            hide_links("C:\\Users\\x\\Music and https://host/a?b"),
            "C:\\Users\\x\\Music and https://<server>/\u{2026}"
        );
    }

    #[test]
    fn a_drive_is_one_letter_at_the_start_of_a_word() {
        assert_eq!(scrub("open C:\\Users\\x\\Music"), "open <path>");
        assert_eq!(scrub("D:/x"), "<path>");
        assert_eq!(scrub("(d:\\a b) next"), "(<path>) next");
        // Not a drive: the word stays (what follows may still read as a Unix path).
        assert!(scrub("abc:/x").starts_with("abc:"), "{}", scrub("abc:/x"));
        assert_eq!(scrub("key:\\value"), "key:\\value");
    }

    #[test]
    fn a_secret_word_and_a_sign_in_header_never_stay_in_a_line() {
        hide_secret("A=FAKEunitvalue123; B=x");
        let line = log_line(
            "INFO ",
            "sent A=FAKEunitvalue123
Cookie: Z=FAKEnotkept456
Authorization: Bearer FAKEtoken.789
X SAPISIDHASH 1_FAKEab next",
        );
        for secret in [
            "FAKEunitvalue123",
            "FAKEnotkept456",
            "FAKEtoken.789",
            "1_FAKEab",
        ] {
            assert!(!line.contains(secret), "{secret} in {line}");
        }
        assert!(line.contains("Cookie:") && line.contains(" next"), "{line}");
        // A short or letters-only part stays: "B=x", a name such as "Bearer".
        assert_eq!(hide_secrets("B=x Bearer"), "B=x Bearer");
    }

    #[test]
    fn the_log_file_never_holds_a_link_s_sign_in() {
        let log = log_line(
            "WARN ",
            "A song from Navidrome could not play: for url (https://nas.local/rest/stream.view?u=ann&t=tok123&s=salt456)",
        );
        assert!(!log.contains("tok123") && !log.contains("salt456"), "{log}");
        assert!(log.contains("(https://<server>/\u{2026})"), "{log}");
    }

    #[test]
    fn a_crash_leaves_a_report_and_the_log_says_so() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path());
        info("hello from the test");
        let _ = std::thread::Builder::new()
            .name("crasher".into())
            .spawn(|| panic!("the test crashed on purpose"))
            .unwrap()
            .join();
        let _ = std::thread::Builder::new()
            .name("crasher".into())
            .spawn(|| panic!("the test crashed on purpose"))
            .unwrap()
            .join();
        let reports = pending(dir.path());
        assert_eq!(reports.len(), 2, "two crashes, two reports: {reports:?}");
        let report = fs::read_to_string(&reports[0]).unwrap();
        assert!(
            report.contains("Panic: the test crashed on purpose"),
            "{report}"
        );
        assert!(report.contains("Thread: crasher"));
        assert!(report.contains("logfile.rs"));
        let log = recent(dir.path(), 10);
        assert!(log.contains("hello from the test"));
        assert!(log.contains("Crash in crasher"));
    }

    #[test]
    fn crash_reports_wait_and_old_ones_are_cleared() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(crash_folder(dir.path())).unwrap();
        fs::write(crash_folder(dir.path()).join("crash-1.txt"), "Panic: x").unwrap();
        assert_eq!(pending(dir.path()).len(), 1);
        // With reports off, a new report stays until it is 30 days old.
        assert_eq!(send_pending(dir.path(), false), 0);
        assert_eq!(pending(dir.path()).len(), 1);
        // The list of macOS reports already kept is never a report.
        fs::write(
            crash_folder(dir.path()).join("system-seen.list"),
            "Needle-1.ips",
        )
        .unwrap();
        fs::write(
            crash_folder(dir.path()).join("system-seen.txt"),
            "Needle-1.ips",
        )
        .unwrap();
        assert_eq!(pending(dir.path()).len(), 1);
        let long = "a".repeat(MAX_REPORT * 2);
        assert!(prepare(&long).len() <= MAX_REPORT + 4);
        // Quotes and backslashes double in JSON; the body still fits.
        let escapes = "\"\\\n".repeat(MAX_REPORT);
        assert!(crash_json(&escapes).unwrap().len() <= 30 * 1024);
    }
}
