//! A service's own sign-in page in a window of Needle's, on Linux (a catalogue plugin's web
//! sign-in, see `needle_core::web_sign_in`; the same contract as the Windows `sign_in`).
//!
//! GPUI uses no GTK, and WebKitGTK needs a GTK main loop, so the window is a small program of
//! its own: `needle-web-sign-in` (crate `needle-web-sign-in`, WebKitGTK through wry). Needle
//! starts it, sends what to open on its stdin and reads what it says on its stdout (JSON lines,
//! [`Ask`] and [`Says`]). The cookie text comes only in its last line, [`Says::Done`], and goes
//! only into [`SignInEvent::Done`]: never into a log line, an error or a crash report. Its stderr
//! is read only to see whether WebKitGTK is missing; it is never logged.
//!
//! The helper keeps its cookies and storage in memory (an ephemeral WebKit data manager), and
//! deletes them before it says its last line. Its GTK and WebKit files (the XDG data and cache
//! folders) are in the window's own folder, emptied before and after. When Needle stops, the
//! helper's input ends and it closes itself.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::sign_in_rules::{Ask, Says};
pub use crate::sign_in_rules::{
    SignInEvent, SignInOptions, TestPage, TestPages, auth_user_of, is_done_page,
};

/// The helper program's name (next to Needle, or in `<prefix>/libexec/needle/`).
pub const HELPER: &str = "needle-web-sign-in";

/// Tests: how many cookies the helper found after it deleted them all (-1: not known yet).
pub static COOKIES_LEFT: AtomicIsize = AtomicIsize::new(-1);

/// The open window. Dropping it closes the window (its cookies and storage go first).
pub struct SignInWindow {
    input: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
}

impl SignInWindow {
    /// Start the helper on its own thread. Its events come on the receiver; the last one is
    /// `Done`, `Closed`, `Refused`, `NoWebView` or `Failed`. `test_pages` is not used here (the
    /// Linux helper is tested with a local https site).
    pub fn open(options: SignInOptions) -> (SignInWindow, Receiver<SignInEvent>) {
        let (events, received) = mpsc::channel();
        let input = Arc::new(Mutex::new(None));
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (i, c, s) = (input.clone(), child.clone(), stop.clone());
        let failed = events.clone();
        let started = std::thread::Builder::new()
            .name("needle-web-sign-in".into())
            .spawn(move || run(options, events, i, c, s));
        if let Err(e) = started {
            let _ = failed.send(SignInEvent::Failed(format!(
                "the sign-in window did not start: {e}"
            )));
        }
        (SignInWindow { input, child, stop }, received)
    }

    /// As the listener's press on the window's Close (tests): it closes and says `Closed`.
    pub fn press_close(&self) {
        tell(&self.input, &Ask::PressClose);
    }

    /// Close it (as dropping it does). The helper deletes its cookies and storage and exits;
    /// one that does not within 10 seconds is stopped.
    pub fn close(&self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        tell(&self.input, &Ask::Close);
        // The end of its input closes it too.
        lock(&self.input).take();
        let child = self.child.clone();
        let _ = std::thread::Builder::new()
            .name("needle-web-sign-in-stop".into())
            .spawn(move || {
                for _ in 0..40 {
                    std::thread::sleep(Duration::from_millis(250));
                    match lock(&child).as_mut().map(|c| c.try_wait()) {
                        Some(Ok(None)) => {}
                        _ => return,
                    }
                }
                if let Some(c) = lock(&child).as_mut() {
                    let _ = c.kill();
                }
            });
    }
}

impl Drop for SignInWindow {
    fn drop(&mut self) {
        self.close();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One line to the helper (nothing when it is gone).
fn tell(input: &Mutex<Option<ChildStdin>>, ask: &Ask) {
    if let Some(pipe) = lock(input).as_mut()
        && let Ok(line) = serde_json::to_string(ask)
    {
        let _ = writeln!(pipe, "{line}").and_then(|()| pipe.flush());
    }
}

/// Where the helper is: next to the program, else `<prefix>/libexec/needle/` (the packages put
/// it in `/usr/libexec/needle/`). Test builds: `NEEDLE_WEB_SIGN_IN_HELPER` first.
pub fn helper_path() -> Option<PathBuf> {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os("NEEDLE_WEB_SIGN_IN_HELPER")
    {
        return Some(PathBuf::from(path));
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [
        dir.join(HELPER),
        dir.join("../libexec/needle").join(HELPER),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// Whether the system lacks WebKitGTK (the helper cannot start: its libraries are missing).
/// It starts the helper with `--check`, which only loads its libraries and ends; a few
/// milliseconds. No helper at all is not this (it says so when a sign-in starts).
pub fn web_view_missing() -> bool {
    let Some(path) = helper_path() else {
        return false;
    };
    match Command::new(path)
        .arg("--check")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(out) => !out.status.success() && libraries_missing(&out.stderr),
        Err(_) => false,
    }
}

/// The dynamic loader's own line when a library is not there.
fn libraries_missing(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr).contains("error while loading shared libraries")
}

/// Empty the folder.
fn empty(dir: &Path) {
    for _ in 0..20 {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

/// The helper's whole life, on its own thread.
fn run(
    options: SignInOptions,
    events: Sender<SignInEvent>,
    input: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
) {
    COOKIES_LEFT.store(-1, Ordering::SeqCst);
    // Nothing of an earlier sign-in (or another account) is in it.
    empty(&options.data_dir);
    let last = start_and_follow(&options, &events, &input, &child, &stop);
    if let Some(last) = last
        && !stop.load(Ordering::SeqCst)
    {
        let _ = events.send(last);
    }
    lock(&input).take();
    // It ends by itself after its last line; one that does not within 10 seconds is stopped.
    for _ in 0..40 {
        match lock(&child).as_mut().map(|c| c.try_wait()) {
            Some(Ok(None)) => std::thread::sleep(Duration::from_millis(250)),
            _ => break,
        }
    }
    if let Some(mut c) = lock(&child).take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    empty(&options.data_dir);
}

/// Starts the helper and reads what it says; the last event (None when Needle closed it).
fn start_and_follow(
    options: &SignInOptions,
    events: &Sender<SignInEvent>,
    input: &Arc<Mutex<Option<ChildStdin>>>,
    child: &Arc<Mutex<Option<Child>>>,
    stop: &Arc<AtomicBool>,
) -> Option<SignInEvent> {
    let Some(path) = helper_path() else {
        return Some(SignInEvent::Failed(
            "the sign-in helper (needle-web-sign-in) is not installed".into(),
        ));
    };
    let (data, cache) = (options.data_dir.join("data"), options.data_dir.join("cache"));
    if std::fs::create_dir_all(&data).is_err() || std::fs::create_dir_all(&cache).is_err() {
        return Some(SignInEvent::Failed(
            "the sign-in window's folder could not be made".into(),
        ));
    }
    let mut command = Command::new(path);
    command
        // GTK's and WebKit's own files go to the window's folder, never the listener's.
        .env("XDG_DATA_HOME", &data)
        .env("XDG_CACHE_HOME", &cache)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // WebKitGTK's DMA-BUF drawing shows an empty window on some drivers (NVIDIA, VMs); a
    // sign-in page needs no fast drawing.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        command.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let mut spawned = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Some(SignInEvent::Failed(format!(
                "the sign-in helper did not start: {e}"
            )));
        }
    };
    let (Some(stdin), Some(stdout), Some(mut stderr)) = (
        spawned.stdin.take(),
        spawned.stdout.take(),
        spawned.stderr.take(),
    ) else {
        let _ = spawned.kill();
        return Some(SignInEvent::Failed("the sign-in helper had no pipes".into()));
    };
    *lock(child) = Some(spawned);
    *lock(input) = Some(stdin);
    // Its stderr (WebKit's warnings): drained so it never blocks; the end is kept to see a
    // missing library. Never logged.
    let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
    let kept = tail.clone();
    let drain = std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buffer) {
            if n == 0 {
                break;
            }
            let mut t = lock(&kept);
            t.extend_from_slice(&buffer[..n]);
            let over = t.len().saturating_sub(8192);
            t.drain(..over);
        }
    });
    tell(
        input,
        &Ask::Open {
            title: options.title.clone(),
            start_url: options.start_url.clone(),
            done_url: options.done_url.clone(),
            cookie_site: options.cookie_site.clone(),
            done_cookie: options.done_cookie.clone(),
            waiting_line: options.waiting_line.clone(),
            page_values: options.page_values.clone(),
            off_screen: options.off_screen,
        },
    );
    if stop.load(Ordering::SeqCst) {
        // Closed before it started.
        tell(input, &Ask::Close);
        lock(input).take();
    }
    let mut last = None;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        let Ok(says) = serde_json::from_str::<Says>(&line) else {
            continue;
        };
        match says {
            Says::Shown => {
                let _ = events.send(SignInEvent::Shown);
            }
            Says::Cleared { cookies_left } => {
                COOKIES_LEFT.store(cookies_left as isize, Ordering::SeqCst);
            }
            Says::Done {
                cookies,
                auth_user,
                page_values,
            } => {
                last = Some(SignInEvent::Done {
                    cookies,
                    auth_user,
                    page_values,
                });
            }
            Says::Closed => last = Some(SignInEvent::Closed),
            Says::Refused => last = Some(SignInEvent::Refused),
            Says::Failed { error } => last = Some(SignInEvent::Failed(error)),
        }
    }
    let _ = drain.join();
    if last.is_some() || stop.load(Ordering::SeqCst) {
        return last;
    }
    // It ended without a last line.
    let missing = libraries_missing(&lock(&tail));
    Some(if missing {
        SignInEvent::NoWebView
    } else {
        SignInEvent::Failed("the sign-in window stopped".into())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_missing_library_is_seen() {
        assert!(super::libraries_missing(
            b"needle-web-sign-in: error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file: No such file or directory\n"
        ));
        assert!(!super::libraries_missing(b"(WebKitWebProcess): some warning\n"));
    }
}
