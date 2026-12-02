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
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_13, ICoreWebView2Profile2,
};
use webview2_com::{
    ClearBrowsingDataCompletedHandler, GetCookiesCompletedHandler, HistoryChangedEventHandler,
    SourceChangedEventHandler,
};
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
    /// Values the page sets for the account (the core's `page_values`): (field, dotted name in
    /// `window`), read on the done page and given in [`SignInEvent::Done`].
    pub page_values: Vec<(String, String)>,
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
        /// The page values found: (field, value).
        page_values: Vec<(String, String)>,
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
            Self::Done { page_values, .. } => {
                let fields: Vec<&str> = page_values.iter().map(|(f, _)| f.as_str()).collect();
                write!(f, "Done(page values {fields:?})")
            }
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

    // What happened in the page, read after each message: addresses it reached (a load, or a
    // single-page move), new windows to load here instead, a press on "Finish sign-in".
    let moved: Rc<RefCell<Vec<String>>> = Rc::default();
    let here: Rc<RefCell<Vec<String>>> = Rc::default();
    let finish_pressed = Arc::new(AtomicBool::new(false));
    let (pages, popups, pressed) = (moved.clone(), here.clone(), finish_pressed.clone());
    // The service's own sites (the registrable domains of the start page and the cookie site):
    // their popups load in this window; any other new window is refused.
    let trusted: Vec<String> = [&options.start_url, &options.cookie_site]
        .iter()
        .filter_map(|link| host_of(link).map(|h| registrable(&h)))
        .collect();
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
        .with_new_window_req_handler(move |url, _| {
            if url.starts_with("https://")
                && host_of(&url).is_some_and(|h| trusted.iter().any(|d| under(&h, d)))
            {
                popups.borrow_mut().push(url);
            }
            NewWindowResponse::Deny
        })
        .with_ipc_handler(move |request: Request<String>| {
            if request.body() == FINISH_MESSAGE {
                pressed.store(true, Ordering::SeqCst);
            }
        })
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
    // A single-page move (the channel picker, history pushes) counts as a page reached.
    let mut token = Default::default();
    unsafe {
        let source = moved.clone();
        let _ = core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(link) = sender.as_ref().and_then(address_of) {
                    source.borrow_mut().push(link);
                }
                Ok(())
            })),
            &mut token,
        );
        let history = moved.clone();
        let _ = core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(link) = sender.as_ref().and_then(address_of) {
                    history.borrow_mut().push(link);
                }
                Ok(())
            })),
            &mut token,
        );
        if options.off_screen {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        // Each second: the account's cookie, the rest next to the done page, the page values.
        let _ = SetTimer(Some(hwnd), TICK, 1000, None);
    }
    let _ = events.send(SignInEvent::Shown);

    let cookies: Rc<RefCell<Option<String>>> = Rc::default();
    let reading = Rc::new(Cell::new(false));
    let insecure = Arc::new(AtomicBool::new(false));
    // The page values' answer (a JSON text), from the script's callback.
    let values_answer: Arc<Mutex<Option<String>>> = Arc::default();
    let paths = safe_page_values(&options.page_values);
    let waits = !options.done_cookie.is_empty();
    let mut current = String::new();
    let mut last_move = Instant::now();
    let mut on_done = false;
    // The account's cookie was there at the last look.
    let mut account_in = false;
    // On this page already: the line or the bar; the rest's own load of the done page.
    let mut bar_on_page = false;
    let mut rest_loaded = false;
    // On the done page with the account: the cookies, since when, what the page values gave.
    let mut finishing: Option<Finishing> = None;
    let mut values_asked: Option<Instant> = None;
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
        // A trusted popup: here, in this window.
        for link in std::mem::take(&mut *here.borrow_mut()) {
            let _ = webview.load_url(&link);
        }
        for link in std::mem::take(&mut *moved.borrow_mut()) {
            if link != current {
                last_move = Instant::now();
                rest_loaded = false;
                bar_on_page = false;
                current = link.clone();
                if refused_page(&link) {
                    insecure.store(true, Ordering::SeqCst);
                } else if google(&link) {
                    let (flag, poke) = (insecure.clone(), wake_from_any);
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
            } else {
                // The same page loaded again (its bar went with the old copy).
                bar_on_page = false;
            }
            on_done = is_done_page(&current, &options.done_url);
            if on_done && !reading.get() && finishing.is_none() {
                reading.set(true);
                read_cookies(&core, &options.cookie_site, cookies.clone(), wake);
            }
        }
        // "Finish sign-in": the done page (or, on it, finish now).
        if finish_pressed.swap(false, Ordering::SeqCst) {
            if on_done {
                if !reading.get() && finishing.is_none() {
                    reading.set(true);
                    read_cookies(&core, &options.cookie_site, cookies.clone(), wake);
                }
            } else {
                let _ = webview.load_url(&options.done_url);
            }
        }
        let read = cookies.borrow_mut().take();
        if let Some(text) = read {
            reading.set(false);
            // Never handed over without the account's own cookie (when the plugin names one).
            account_in = !text.is_empty() && (!waits || has_cookie(&text, &options.done_cookie));
            if on_done && account_in && finishing.is_none() {
                finishing = Some((text, Instant::now(), vec![]));
            } else if on_done && waits && !account_in && !bar_on_page {
                // On the done page but not signed in there yet: the window stays, with a line.
                bar_on_page = true;
                let _ = webview.evaluate_script(&bar_script(Some(&options.waiting_line), false));
            }
        }
        // Signed in on the service's pages, not on the done page: the way out, in the bar.
        if waits && account_in && !on_done && !bar_on_page && finishing.is_none() {
            bar_on_page = true;
            let _ = webview.evaluate_script(&bar_script(None, true));
        }
        // The done page with the account: its page values (the chosen channel), as the page
        // set them by its own script; asked each second for up to 5 seconds.
        if let Some((text, since, got)) = finishing.as_mut() {
            let answer = values_answer
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some(json) = answer {
                values_asked = None;
                for (field, value) in read_values(&json) {
                    if !got.iter().any(|(f, _)| *f == field) {
                        got.push((field, value));
                    }
                }
            }
            let complete = paths.iter().all(|(f, _)| got.iter().any(|(g, _)| g == f));
            if complete || since.elapsed() >= Duration::from_secs(5) {
                // The page's own account number wins over the done link's.
                let auth_user = got
                    .iter()
                    .find(|(f, _)| f == "auth_user")
                    .map(|(_, v)| v.clone())
                    .or_else(|| auth_user_of(&current));
                break Some(SignInEvent::Done {
                    cookies: std::mem::take(text),
                    auth_user,
                    page_values: std::mem::take(got),
                });
            }
            if values_asked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
                values_asked = Some(Instant::now());
                let (slot, poke) = (values_answer.clone(), wake_from_any);
                let _ =
                    webview.evaluate_script_with_callback(&values_script(&paths), move |json| {
                        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(json);
                        poke();
                    });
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
        if msg.message == WM_TIMER && finishing.is_none() {
            // Is the account in (each second, on any page: for the bar and the rest).
            if !reading.get() && (waits || on_done) {
                reading.set(true);
                read_cookies(&core, &options.cookie_site, cookies.clone(), wake);
            }
            // Resting next to the done page (the service's own site, the account in, no move
            // for 3 seconds): the done page itself, once.
            let next_to_done = host_of(&current).is_some_and(|h| {
                host_of(&options.cookie_site).is_some_and(|c| under(&h, &registrable(&c)))
            });
            if waits
                && account_in
                && !on_done
                && next_to_done
                && !rest_loaded
                && last_move.elapsed() >= Duration::from_secs(3)
            {
                rest_loaded = true;
                let _ = webview.load_url(&options.done_url);
            }
        }
    };
    unsafe {
        let _ = KillTimer(Some(hwnd), TICK);
    }
    // Every cookie and all storage go before the window does.
    clear(&core);
    drop(webview);
    drop(context);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    last
}

/// The done page with the account in: its cookies, since when, and the page values found.
type Finishing = (String, Instant, Vec<(String, String)>);

/// The once-a-second timer.
const TICK: usize = 7;
/// What the bar's "Finish sign-in" sends.
const FINISH_MESSAGE: &str = "needle-finish-sign-in";

/// A page's address, from WebView2.
fn address_of(view: &ICoreWebView2) -> Option<String> {
    let mut link = PWSTR::null();
    unsafe { view.Source(&mut link) }.ok()?;
    Some(webview2_com::take_pwstr(link)).filter(|l| !l.is_empty())
}

/// A link's host, in small letters.
fn host_of(link: &str) -> Option<String> {
    let rest = link.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let host = host.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// A host's registrable domain: its last two labels (three for a country's second level, as
/// `co.uk`). Enough for the services' own sites (`google.com`, `youtube.com`).
fn registrable(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    let take = if n >= 3 && labels[n - 1].len() == 2 && labels[n - 2].len() <= 3 {
        3
    } else {
        2
    };
    labels[n.saturating_sub(take)..].join(".")
}

/// `host` is `domain` or one of its subdomains.
fn under(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// The page values a plugin may ask for (the core checks them too): at most 4; a field is a
/// plain name; a path is up to 8 identifier parts joined by dots (never a call).
fn safe_page_values(asked: &[(String, String)]) -> Vec<(String, String)> {
    let field_ok = |f: &str| {
        !f.is_empty() && f.len() <= 32 && f.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    let part_ok = |p: &str| {
        !p.is_empty()
            && !p.as_bytes()[0].is_ascii_digit()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
    };
    asked
        .iter()
        .filter(|(f, p)| field_ok(f) && p.split('.').count() <= 8 && p.split('.').all(part_ok))
        .take(4)
        .cloned()
        .collect()
}

/// One small script that only reads those dotted names from `window`, and gives the strings
/// and numbers it found as a JSON text.
fn values_script(paths: &[(String, String)]) -> String {
    let map: serde_json::Map<String, serde_json::Value> = paths
        .iter()
        .map(|(f, p)| (f.clone(), serde_json::Value::from(p.as_str())))
        .collect();
    let paths = serde_json::Value::Object(map).to_string();
    format!(
        "(function(){{var p={paths},o={{}};for(var k in p){{var v=window,a=p[k].split('.');\
         for(var i=0;i<a.length&&v!==null&&v!==undefined;i++){{v=v[a[i]];}}\
         if(typeof v==='string'||typeof v==='number'){{o[k]=String(v);}}}}return JSON.stringify(o);}})()"
    )
}

/// The script's answer (WebView2 gives the JSON of its result: a JSON text in a string).
fn read_values(answer: &str) -> Vec<(String, String)> {
    let text: String = serde_json::from_str(answer).unwrap_or_default();
    let map: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&text).unwrap_or_default();
    map.into_iter().filter(|(_, v)| !v.is_empty()).collect()
}

/// Whether a `name=value; …` text holds a cookie of this name.
fn has_cookie(text: &str, name: &str) -> bool {
    text.split(';')
        .filter_map(|part| part.trim().split_once('='))
        .any(|(n, _)| n == name)
}

/// A bar on top of the page: a plain line (the done page while the account is not in yet),
/// or "Finish sign-in" (the account is in on the service's pages: it loads the done page).
fn bar_script(line: Option<&str>, button: bool) -> String {
    let text = serde_json::to_string(line.unwrap_or("")).unwrap_or_else(|_| "\"\"".into());
    let message = serde_json::to_string(FINISH_MESSAGE).unwrap_or_default();
    format!(
        "(function(){{var d=document.getElementById('needle-bar');if(!d){{d=document.createElement('div');d.id='needle-bar';\
         d.style.cssText='position:fixed;left:0;right:0;top:0;z-index:2147483647;padding:10px 16px;font:15px system-ui,sans-serif;background:#1f1f1f;color:#fff;display:flex;gap:12px;align-items:center;justify-content:center';\
         (document.body||document.documentElement).appendChild(d);}}d.textContent={text};\
         if({button}){{var b=document.createElement('button');b.textContent='Finish sign-in';\
         b.style.cssText='font:15px system-ui,sans-serif;padding:6px 14px;border-radius:16px;border:0;background:#fff;color:#111;cursor:pointer';\
         b.onclick=function(){{window.ipc.postMessage({message});}};d.appendChild(b);}}}})();"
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

    #[test]
    fn trusted_popups_and_page_values() {
        use super::{host_of, read_values, registrable, safe_page_values, under};
        let h = host_of("https://accounts.google.com/signin?x=1").unwrap();
        assert_eq!(registrable(&h), "google.com");
        assert_eq!(registrable("music.youtube.com"), "youtube.com");
        assert_eq!(registrable("www.example.co.uk"), "example.co.uk");
        assert!(under("www.youtube.com", "youtube.com") && under("youtube.com", "youtube.com"));
        assert!(!under("evilyoutube.com", "youtube.com"));
        let asked = vec![
            (
                "data_sync_id".to_string(),
                "yt.config_.DATASYNC_ID".to_string(),
            ),
            (
                "auth_user".to_string(),
                "yt.config_.SESSION_INDEX".to_string(),
            ),
            ("bad".to_string(), "alert(1)".to_string()),
            ("bad2".to_string(), "a.b.c.d.e.f.g.h.i".to_string()),
        ];
        let safe = safe_page_values(&asked);
        assert_eq!(safe.len(), 2);
        let answer =
            serde_json::to_string(r#"{"data_sync_id":"123||456","auth_user":"1"}"#).unwrap();
        assert_eq!(
            read_values(&answer),
            vec![
                ("auth_user".to_string(), "1".to_string()),
                ("data_sync_id".to_string(), "123||456".to_string())
            ]
        );
    }
}
