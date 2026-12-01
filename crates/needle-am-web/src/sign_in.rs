//! A service's own sign-in page in a window of Needle's (a catalogue plugin's web sign-in, see
//! `needle_core::web_sign_in`): a WebView2 that IS shown, on its own thread with its own
//! message loop, so it lives on when Needle's windows hide, minimise or close.
//!
//! The window keeps its own cookies and storage: an InPrivate profile (nothing written to disk)
//! in its own data folder (never Apple Music's), emptied before and after. It opens only https
//! pages, keeps the system's own user agent (Google refuses a faked one) and opens no popups.
//! When it reaches the done page it reads the cookies of the cookie site only, HttpOnly ones
//! too (`name=value; …`), deletes every cookie and all browsing data, and closes. The text goes
//! out only in [`SignInEvent::Done`]: never in a log line or an error.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_13, ICoreWebView2Profile2,
};
use webview2_com::{ClearBrowsingDataCompletedHandler, GetCookiesCompletedHandler};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetMessageW, GetSystemMetrics, IDC_ARROW, KillTimer, LoadCursorW, MSG,
    PostMessageW, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SW_SHOWNOACTIVATE,
    SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
    WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};
use wry::http::{Request, Response};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

use crate::windows_host::{Win, instance};

const CLASS: PCWSTR = w!("NeedleWebSignIn");
/// Wakes the loop (a cookie answer, a page check, the caller's close).
const WM_WAKE: u32 = WM_APP + 7;

thread_local! {
    /// Set by the window's WM_CLOSE (the listener closed it).
    static CLOSE_ASKED: Cell<bool> = const { Cell::new(false) };
}

/// A test page (test builds): what an https address of the test site answers.
#[derive(Clone, Debug, Default)]
pub struct TestPage {
    pub status: u16,
    /// Headers, such as `Set-Cookie` (several) and `Location`.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Test builds: pages of a made-up site `https://<name>.localhost`, answered here (no request
/// leaves the computer). The function gets the path and query.
pub type TestPages = (String, Arc<dyn Fn(&str) -> TestPage + Send + Sync>);

/// What to open.
#[derive(Clone)]
pub struct SignInOptions {
    /// A folder for this window only (WebView2's own data): emptied before and after.
    pub data_dir: PathBuf,
    /// The window's title ("Sign in to music.youtube.com").
    pub title: String,
    pub start_url: String,
    /// The window is done at this page: the same scheme and host, a path that starts with its.
    pub done_url: String,
    /// `https://<host>`: the one site whose cookies are read.
    pub cookie_site: String,
    pub test_pages: Option<TestPages>,
    /// The cookie that says the account is in (the core's `done_cookie`; "" = none): the
    /// window is done only on the done page with this cookie for the cookie site. Without
    /// it there, the window stays, with `waiting_line` on the page.
    pub done_cookie: String,
    pub waiting_line: String,
    /// Test copies: the window is made off the screens and never comes to the front.
    pub off_screen: bool,
}

/// What the window says.
pub enum SignInEvent {
    /// It is on the screen.
    Shown,
    /// It reached the done page: the cookie site's cookies (`name=value; …`) and the account's
    /// number from the done link's `authuser`, when there.
    Done {
        cookies: String,
        auth_user: Option<String>,
    },
    /// The listener closed it before the done page.
    Closed,
    /// Google refused the window ("This browser or app may not be secure").
    Refused,
    /// It could not open or stopped (no cookie text in it).
    Failed(String),
}

impl std::fmt::Debug for SignInEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Shown => write!(f, "Shown"),
            // Never the text.
            Self::Done { auth_user, .. } => write!(f, "Done(auth_user {auth_user:?})"),
            Self::Closed => write!(f, "Closed"),
            Self::Refused => write!(f, "Refused"),
            Self::Failed(e) => write!(f, "Failed({e})"),
        }
    }
}

/// The open window. Dropping it closes the window (its cookies and storage go first).
pub struct SignInWindow {
    hwnd: Arc<Mutex<Option<isize>>>,
    stop: Arc<AtomicBool>,
}

impl SignInWindow {
    /// Open the window on its own thread. Its events come on the receiver; the last one is
    /// `Done`, `Closed`, `Refused` or `Failed`.
    pub fn open(options: SignInOptions) -> (SignInWindow, Receiver<SignInEvent>) {
        let (events, received) = mpsc::channel();
        let hwnd = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let (slot, stopped) = (hwnd.clone(), stop.clone());
        let failed = events.clone();
        let started = std::thread::Builder::new()
            .name("needle-web-sign-in".into())
            .spawn(move || run(options, events, slot, stopped));
        if let Err(e) = started {
            let _ = failed.send(SignInEvent::Failed(format!(
                "the sign-in window did not start: {e}"
            )));
        }
        (SignInWindow { hwnd, stop }, received)
    }

    /// As the listener's press on the window's Close (tests): it closes and says `Closed`.
    pub fn press_close(&self) {
        if let Some(h) = *self.hwnd.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ =
                unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Close it (as dropping it does).
    pub fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = *self.hwnd.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), WM_WAKE, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl Drop for SignInWindow {
    fn drop(&mut self) {
        self.close();
    }
}

/// Whether `url` is the done page: the same scheme and host (and port) as `done`, and a path
/// that starts with its.
pub fn is_done_page(url: &str, done: &str) -> bool {
    let parts = |link: &str| -> Option<(String, String, String)> {
        let (scheme, rest) = link.split_once("://")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (host, tail) = rest.split_at(end);
        let path = tail.split(['?', '#']).next().unwrap_or("");
        let path = if path.is_empty() { "/" } else { path };
        Some((
            scheme.to_ascii_lowercase(),
            host.to_ascii_lowercase(),
            path.to_string(),
        ))
    };
    match (parts(url), parts(done)) {
        (Some((s, h, p)), Some((ds, dh, dp))) => s == ds && h == dh && p.starts_with(&dp),
        _ => false,
    }
}

/// The account's number from a link's `authuser=<n>` (digits only).
pub fn auth_user_of(url: &str) -> Option<String> {
    let query = url.split_once('?')?.1.split('#').next()?;
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == "authuser")
        .map(|(_, v)| v.to_string())
        .filter(|v| !v.is_empty() && v.len() <= 3 && v.bytes().all(|b| b.is_ascii_digit()))
}

/// Google's refusal of a window it does not trust.
fn refused_page(url: &str) -> bool {
    url.contains("/signin/rejected") || url.contains("disallowed_useragent")
}

fn google(url: &str) -> bool {
    let host = url
        .strip_prefix("https://")
        .and_then(|r| r.split(['/', '?', '#', ':']).next())
        .unwrap_or("")
        .to_ascii_lowercase();
    host == "google.com" || host.ends_with(".google.com")
}

/// Empty the folder (WebView2 may hold its files a moment after it stops).
fn empty(dir: &std::path::Path) {
    for _ in 0..20 {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(250)),
        }
    }
}

fn register_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance().unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
    });
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            CLOSE_ASKED.set(true);
            LRESULT(0)
        }
        WM_WAKE => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The window's whole life, on its own thread.
fn run(
    options: SignInOptions,
    events: Sender<SignInEvent>,
    slot: Arc<Mutex<Option<isize>>>,
    stop: Arc<AtomicBool>,
) {
    // Nothing of an earlier sign-in (or another account) is in it.
    empty(&options.data_dir);
    let ended = open_and_wait(&options, &events, &slot, &stop);
    if let Some(last) = ended {
        let _ = events.send(last);
    }
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    empty(&options.data_dir);
}

/// Shows the window and runs its loop; the last event (None when the caller closed it).
fn open_and_wait(
    options: &SignInOptions,
    events: &Sender<SignInEvent>,
    slot: &Arc<Mutex<Option<isize>>>,
    stop: &Arc<AtomicBool>,
) -> Option<SignInEvent> {
    if std::fs::create_dir_all(&options.data_dir).is_err() {
        return Some(SignInEvent::Failed(
            "the sign-in window's folder could not be made".into(),
        ));
    }
    register_class();
    let scale = f64::from(unsafe { GetDpiForSystem() }.max(96)) / 96.0;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: (480.0 * scale) as i32,
        bottom: (680.0 * scale) as i32,
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0));
    }
    let (ww, wh) = (rect.right - rect.left, rect.bottom - rect.top);
    let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &HSTRING::from(options.title.as_str()),
            WS_OVERLAPPEDWINDOW,
            if options.off_screen {
                -32000
            } else {
                ((sw - ww) / 2).max(0)
            },
            if options.off_screen {
                -32000
            } else {
                ((sh - wh) / 2).max(0)
            },
            ww,
            wh,
            None,
            None,
            instance(),
            None,
        )
    } {
        Ok(h) => h,
        Err(e) => return Some(SignInEvent::Failed(format!("the sign-in window: {e}"))),
    };
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(hwnd.0 as isize);
    let wake = move || {
        let _ = unsafe { PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0)) };
    };
    let hwnd_bits = hwnd.0 as isize;
    let wake_from_any = move || {
        let _ = unsafe {
            PostMessageW(
                Some(HWND(hwnd_bits as *mut _)),
                WM_WAKE,
                WPARAM(0),
                LPARAM(0),
            )
        };
    };

    let finished: Rc<RefCell<Vec<String>>> = Rc::default();
    let pages = finished.clone();
    let mut context = WebContext::new(Some(options.data_dir.join("webview2")));
    let mut builder = WebViewBuilder::new_with_web_context(&mut context)
        // Its own profile in memory: no cookie or storage of it is written to disk.
        .with_incognito(true)
        .with_focused(true)
        .with_devtools(false)
        .with_browser_accelerator_keys(false)
        .with_url(options.start_url.as_str())
        // Only the service's pages: no other schemes, no app links.
        .with_navigation_handler(|url| url.starts_with("https://") || url == "about:blank")
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                pages.borrow_mut().push(url);
            }
        });
    if let Some((name, answer)) = options.test_pages.clone() {
        builder = builder.with_https_scheme(true).with_custom_protocol(
            name,
            move |_, request: Request<Vec<u8>>| {
                let uri = request.uri();
                let path = uri.path_and_query().map_or("/", |p| p.as_str());
                let page = answer(path);
                let mut response = Response::builder().status(page.status.max(100));
                for (key, value) in &page.headers {
                    response = response.header(key.as_str(), value.as_str());
                }
                response
                    .header("Content-Type", "text/html; charset=utf-8")
                    .body(std::borrow::Cow::Owned(page.body.into_bytes()))
                    .unwrap_or_else(|_| Response::new(std::borrow::Cow::Borrowed(&[][..])))
            },
        );
    }
    let webview = match builder.build(&Win(hwnd)) {
        Ok(webview) => webview,
        Err(e) => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Some(SignInEvent::Failed(format!(
                "WebView2 did not start (is the WebView2 runtime installed?): {e}"
            )));
        }
    };
    use wry::WebViewExtWindows;
    let core: ICoreWebView2 = webview.webview();
    unsafe {
        if options.off_screen {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    let _ = events.send(SignInEvent::Shown);

    // The cookies of the done page, once read; Google's "may not be secure" page.
    let cookies: Rc<RefCell<Option<String>>> = Rc::default();
    let reading = Rc::new(Cell::new(false));
    let insecure = Arc::new(AtomicBool::new(false));
    let mut done_link = String::new();
    // On the done page (its cookie not there yet: asked again each second), and whether the
    // page shows the line.
    let mut on_done = false;
    let mut line_shown = false;
    let waits = !options.done_cookie.is_empty();
    let mut msg = MSG::default();
    let last = loop {
        if stop.load(Ordering::SeqCst) {
            break None;
        }
        if CLOSE_ASKED.replace(false) {
            break Some(SignInEvent::Closed);
        }
        if insecure.load(Ordering::SeqCst) {
            break Some(SignInEvent::Refused);
        }
        let read = cookies.borrow_mut().take();
        if let Some(text) = read {
            reading.set(false);
            // Never handed over without the account's own cookie (when the plugin names one).
            if !text.is_empty() && (!waits || has_cookie(&text, &options.done_cookie)) {
                break Some(SignInEvent::Done {
                    cookies: text,
                    auth_user: auth_user_of(&done_link),
                });
            }
            // On the done page but not signed in there yet: the window stays, with one line.
            if on_done && waits && !line_shown {
                line_shown = true;
                let _ = webview.evaluate_script(&waiting_script(&options.waiting_line));
            }
        }
        for url in std::mem::take(&mut *finished.borrow_mut()) {
            let done_page = is_done_page(&url, &options.done_url);
            if done_page != on_done && waits {
                unsafe {
                    if done_page {
                        let _ = SetTimer(Some(hwnd), DONE_TIMER, 1000, None);
                    } else {
                        let _ = KillTimer(Some(hwnd), DONE_TIMER);
                    }
                }
            }
            on_done = done_page;
            if done_page {
                // A new load of the page: its line goes with the old page.
                line_shown = false;
            }
            if refused_page(&url) {
                insecure.store(true, Ordering::SeqCst);
                wake();
            } else if done_page && !reading.get() {
                reading.set(true);
                done_link = url;
                read_cookies(&core, &options.cookie_site, cookies.clone(), wake);
            } else if done_page {
                done_link = url;
            } else if google(&url) {
                let flag = insecure.clone();
                let poke = wake_from_any;
                let _ = webview.evaluate_script_with_callback(
                    "(document.body && document.body.innerText.indexOf('may not be secure') >= 0) ? 1 : 0",
                    move |found| {
                        if found.trim() == "1" {
                            flag.store(true, Ordering::SeqCst);
                            poke();
                        }
                    },
                );
            }
        }
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 <= 0 {
            break None;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // On the done page without the account's cookie: look again each second.
        if msg.message == WM_TIMER && on_done && !reading.get() {
            reading.set(true);
            read_cookies(&core, &options.cookie_site, cookies.clone(), wake);
        }
    };
    // Every cookie and all storage go before the window does.
    clear(&core);
    drop(webview);
    drop(context);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    last
}

/// The timer that reads the cookies again while the done page waits for its cookie.
const DONE_TIMER: usize = 7;

/// Whether a `name=value; …` text holds a cookie of this name.
fn has_cookie(text: &str, name: &str) -> bool {
    text.split(';')
        .filter_map(|part| part.trim().split_once('='))
        .any(|(n, _)| n == name)
}

/// A plain line on top of the page (the done page while the account is not in yet).
fn waiting_script(line: &str) -> String {
    let text = serde_json::to_string(line).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(function(){{var d=document.getElementById('needle-wait');if(!d){{d=document.createElement('div');d.id='needle-wait';         d.style.cssText='position:fixed;left:0;right:0;top:0;z-index:2147483647;padding:12px 16px;font:15px system-ui,sans-serif;background:#1f1f1f;color:#fff;text-align:center';         (document.body||document.documentElement).appendChild(d);}}d.textContent={text};}})();"
    )
}

/// Read the cookie site's cookies (HttpOnly too) as one `name=value; …` text into `into`.
fn read_cookies(
    core: &ICoreWebView2,
    site: &str,
    into: Rc<RefCell<Option<String>>>,
    wake: impl Fn() + Clone + 'static,
) {
    let Ok(manager) = (unsafe {
        core.cast::<ICoreWebView2_2>()
            .and_then(|c| c.CookieManager())
    }) else {
        *into.borrow_mut() = Some(String::new());
        wake();
        return;
    };
    let (none, wake_none) = (into.clone(), wake.clone());
    let handler = GetCookiesCompletedHandler::create(Box::new(move |result, list| {
        let mut text = String::new();
        if result.is_ok()
            && let Some(list) = list
        {
            let mut count = 0u32;
            unsafe {
                let _ = list.Count(&mut count);
            }
            let mut parts = vec![];
            for i in 0..count {
                let Ok(cookie) = (unsafe { list.GetValueAtIndex(i) }) else {
                    continue;
                };
                let (mut name, mut value) = (PWSTR::null(), PWSTR::null());
                unsafe {
                    let _ = cookie.Name(&mut name);
                    let _ = cookie.Value(&mut value);
                }
                let (name, value) = (
                    webview2_com::take_pwstr(name),
                    webview2_com::take_pwstr(value),
                );
                if !name.is_empty() {
                    parts.push(format!("{name}={value}"));
                }
            }
            text = parts.join("; ");
        }
        *into.borrow_mut() = Some(text);
        wake();
        Ok(())
    }));
    let asked = unsafe { manager.GetCookies(&HSTRING::from(site), &handler) };
    if asked.is_err() {
        // No answer will come: none.
        *none.borrow_mut() = Some(String::new());
        wake_none();
    }
}

/// Delete every cookie and all browsing data of the window's profile.
fn clear(core: &ICoreWebView2) {
    unsafe {
        if let Ok(manager) = core
            .cast::<ICoreWebView2_2>()
            .and_then(|c| c.CookieManager())
        {
            let _ = manager.DeleteAllCookies();
        }
        if let Ok(profile) = core
            .cast::<ICoreWebView2_13>()
            .and_then(|c| c.Profile())
            .and_then(|p| p.cast::<ICoreWebView2Profile2>())
        {
            let _ = profile.ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(
                Box::new(|_| Ok(())),
            ));
        }
    }
}

use windows::core::Interface;

#[cfg(test)]
mod tests {
    use super::{auth_user_of, is_done_page};

    #[test]
    fn the_done_page_and_its_account() {
        let done = "https://music.youtube.com/";
        assert!(is_done_page("https://music.youtube.com/", done));
        assert!(is_done_page("https://music.youtube.com/?authuser=1", done));
        assert!(is_done_page("https://MUSIC.youtube.com/library", done));
        assert!(!is_done_page("http://music.youtube.com/", done));
        assert!(!is_done_page(
            "https://music.youtube.com.evil.example/",
            done
        ));
        assert!(!is_done_page("https://accounts.google.com/", done));
        assert!(is_done_page(
            "https://site.localhost/done?x=1",
            "https://site.localhost/done"
        ));
        assert!(!is_done_page(
            "https://site.localhost/start",
            "https://site.localhost/done"
        ));
        assert_eq!(
            auth_user_of("https://music.youtube.com/?authuser=2").as_deref(),
            Some("2")
        );
        assert_eq!(
            auth_user_of("https://music.youtube.com/?a=1&authuser=x"),
            None
        );
        assert_eq!(auth_user_of("https://music.youtube.com/"), None);
        assert!(super::has_cookie("A=1; SAPISID=x; B=2", "SAPISID"));
        assert!(!super::has_cookie("A=1; XSAPISID=x", "SAPISID"));
        assert!(!super::has_cookie("", "SAPISID"));
    }
}
