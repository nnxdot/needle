//! The Windows host: a WebView2 that is never shown, on its own thread with its own message
//! loop, so it does not depend on the caller's UI toolkit (Needle uses GPUI).

use std::cell::{Cell, RefCell};
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS, ICoreWebView2, ICoreWebView2_3,
    ICoreWebView2_8,
};
use webview2_com::{ProcessFailedEventHandler, WindowCloseRequestedEventHandler};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetMessageW, GetSystemMetrics, IDC_ARROW, LoadCursorW, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SetForegroundWindow,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, Interface, PCWSTR, w};
use wry::http::Request;
use wry::{
    NewWindowFeatures, NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::protocol::{Command, Configure, Event, SongKind};
use crate::{PAGE_FILES, PAGE_HOST, PAGE_URL};

/// wry's own default switches, plus: play without a click, and the system's media keys and
/// media overlay never reach this web view (they belong to Needle).
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,HardwareMediaKeyHandling \
                            --autoplay-policy=no-user-gesture-required";

const WM_WAKE: u32 = WM_APP + 1;
const HIDDEN_CLASS: PCWSTR = w!("NeedleAppleMusicPlayer");
const SIGN_IN_CLASS: PCWSTR = w!("NeedleAppleMusicSignIn");

thread_local! {
    /// Set by the sign-in window's WM_CLOSE; the loop closes it after the message.
    static SIGN_IN_CLOSE: Cell<bool> = const { Cell::new(false) };
}

/// How to start the player.
#[derive(Clone, Debug)]
pub struct Options {
    /// A folder of the caller's. The page files and WebView2's data (Apple's own copy of the
    /// sign-in among it) go in it.
    pub data_dir: PathBuf,
    /// Mute the web view itself, whatever the page does. For tests.
    pub muted: bool,
    /// Allow Apple's sign-in window. If false, every popup is refused.
    pub sign_in_window: bool,
    /// Allow the web view's developer tools (right click > Inspect in the sign-in window).
    pub devtools: bool,
}

#[derive(Debug)]
pub enum StartError {
    /// The page files could not be written.
    Files(String),
    /// WebView2 could not start. Most often: the WebView2 runtime is not installed.
    WebView(String),
    /// The player's thread could not start or stopped at once.
    Thread(String),
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::Files(e) => write!(f, "could not write the Apple Music page: {e}"),
            StartError::WebView(e) => write!(
                f,
                "WebView2 did not start (is the WebView2 runtime installed?): {e}"
            ),
            StartError::Thread(e) => write!(f, "the Apple Music player thread did not start: {e}"),
        }
    }
}

impl std::error::Error for StartError {}

enum Cmd {
    Send(Command),
    Shutdown,
}

/// The hidden Apple Music player. Dropping it stops the page and closes the web view.
pub struct Player {
    cmds: Sender<Cmd>,
    wake: isize,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// Starts the web view on its own thread and loads the page. Calls made before the page is
    /// loaded wait and go in order. Events come on the returned receiver.
    pub fn start(options: Options) -> Result<(Player, Receiver<Event>), StartError> {
        let (event_tx, event_rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::sync_channel::<Result<isize, StartError>>(1);
        let thread = std::thread::Builder::new()
            .name("needle-am-web".into())
            .spawn(move || match Host::new(&options, event_tx, cmd_rx) {
                Ok(host) => {
                    let _ = started_tx.send(Ok(host.hidden.0 as isize));
                    host.run();
                }
                Err(e) => {
                    let _ = started_tx.send(Err(e));
                }
            })
            .map_err(|e| StartError::Thread(e.to_string()))?;
        match started_rx.recv() {
            Ok(Ok(wake)) => Ok((
                Player {
                    cmds: cmd_tx,
                    wake,
                    thread: Some(thread),
                },
                event_rx,
            )),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                let _ = thread.join();
                Err(StartError::Thread(
                    "it stopped before the web view was made".into(),
                ))
            }
        }
    }

    fn send(&self, c: Command) {
        if self.cmds.send(Cmd::Send(c)).is_ok() {
            self.wake();
        }
    }

    fn wake(&self) {
        let hwnd = HWND(self.wake as *mut _);
        let _ = unsafe { PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0)) };
    }

    /// Gives the page the developer token (and a kept Music User Token). Send it first.
    pub fn configure(&self, c: Configure) {
        self.send(c.into());
    }

    /// Opens Apple's sign-in window. [`Event::Authorized`] comes when the listener is done.
    pub fn authorize(&self) {
        self.send(Command::Authorize);
    }

    pub fn unauthorize(&self) {
        self.send(Command::Unauthorize);
    }

    /// Loads one song, ready to play. `start_at` in seconds.
    pub fn load(&self, id: &str, kind: SongKind, start_at: Option<f64>) {
        self.send(Command::Load {
            id: id.into(),
            kind,
            start_at,
            allow_preview: false,
        });
    }

    /// As [`load`](Self::load), but when the listener is not signed in, Apple may play a
    /// 30-second preview instead of failing with `not-signed-in`. For tests.
    pub fn load_allowing_preview(&self, id: &str, kind: SongKind, start_at: Option<f64>) {
        self.send(Command::Load {
            id: id.into(),
            kind,
            start_at,
            allow_preview: true,
        });
    }

    pub fn play(&self) {
        self.send(Command::Play);
    }

    pub fn pause(&self) {
        self.send(Command::Pause);
    }

    pub fn seek(&self, seconds: f64) {
        self.send(Command::Seek { seconds });
    }

    /// 0.0 to 1.0.
    pub fn set_volume(&self, value: f64) {
        self.send(Command::Volume {
            value: value.clamp(0.0, 1.0),
        });
    }

    pub fn stop(&self) {
        self.send(Command::Stop);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if self.cmds.send(Cmd::Shutdown).is_ok() {
            self.wake();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A window handle for wry.
pub(crate) struct Win(pub(crate) HWND);

impl HasWindowHandle for Win {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = std::num::NonZeroIsize::new(self.0.0 as isize).ok_or(HandleError::Unavailable)?;
        let handle = Win32WindowHandle::new(raw);
        // SAFETY: the window lives longer than every web view built on it.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for Win {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

struct SignIn {
    hwnd: HWND,
    webview: Option<WebView>,
}

struct Host {
    hidden: HWND,
    webview: WebView,
    events: Sender<Event>,
    cmds: Receiver<Cmd>,
    /// Messages for the page that wait for it to load.
    waiting: Vec<String>,
    /// How many times the page finished loading (set by the load handler).
    loads: Rc<Cell<u32>>,
    loads_seen: u32,
    sign_in: Rc<RefCell<Option<SignIn>>>,
    // Keeps WebView2's data folder setting alive as long as the web view.
    _context: WebContext,
}

impl Host {
    fn new(
        options: &Options,
        events: Sender<Event>,
        cmds: Receiver<Cmd>,
    ) -> Result<Host, StartError> {
        let page_dir = options.data_dir.join("page");
        std::fs::create_dir_all(&page_dir).map_err(|e| StartError::Files(e.to_string()))?;
        for (name, body) in PAGE_FILES {
            std::fs::write(page_dir.join(name), body)
                .map_err(|e| StartError::Files(e.to_string()))?;
        }

        register_classes();
        let hidden = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                HIDDEN_CLASS,
                w!("Needle Apple Music player"),
                WS_OVERLAPPED,
                0,
                0,
                640,
                480,
                None,
                None,
                instance(),
                None,
            )
        }
        .map_err(|e| StartError::WebView(format!("hidden window: {e}")))?;

        let mut context = WebContext::new(Some(options.data_dir.join("webview2")));
        let loads = Rc::new(Cell::new(0u32));
        let sign_in: Rc<RefCell<Option<SignIn>>> = Rc::new(RefCell::new(None));

        let ipc_events = events.clone();
        let load_count = loads.clone();
        let popup_slot = sign_in.clone();
        let popup_events = events.clone();
        let allow_sign_in = options.sign_in_window;
        let devtools = options.devtools;
        let muted = options.muted;

        let webview = WebViewBuilder::new_with_web_context(&mut context)
            .with_additional_browser_args(BROWSER_ARGS)
            .with_autoplay(true)
            .with_focused(false)
            .with_devtools(devtools)
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
            .with_ipc_handler(move |req: Request<String>| {
                if let Some(ev) = Event::from_page(req.body()) {
                    let _ = ipc_events.send(ev);
                }
            })
            .with_on_page_load_handler(move |ev, url| {
                if matches!(ev, PageLoadEvent::Finished) && url.starts_with(PAGE_URL) {
                    load_count.set(load_count.get() + 1);
                }
            })
            .with_new_window_req_handler(move |url, features| {
                if !allow_sign_in || !is_apple_sign_in(&url) {
                    return NewWindowResponse::Deny;
                }
                open_sign_in(&popup_slot, &popup_events, features, devtools, muted)
            })
            .build(&Win(hidden))
            .map_err(|e| {
                unsafe {
                    let _ = DestroyWindow(hidden);
                }
                StartError::WebView(e.to_string())
            })?;

        let core = webview.webview();
        if muted {
            mute(&core);
        }
        let crash_events = events.clone();
        let mut token = Default::default();
        unsafe {
            let _ = core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    let _ =
                        crash_events.send(Event::HostError("a WebView2 process stopped".into()));
                    Ok(())
                })),
                &mut token,
            );
        }
        let mapped = core
            .cast::<ICoreWebView2_3>()
            .and_then(|c3| unsafe {
                c3.SetVirtualHostNameToFolderMapping(
                    &HSTRING::from(PAGE_HOST),
                    &HSTRING::from(page_dir.as_os_str()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
                )
            })
            .map_err(|e| StartError::WebView(format!("virtual host mapping: {e}")));
        if let Err(e) = mapped {
            drop(webview);
            unsafe {
                let _ = DestroyWindow(hidden);
            }
            return Err(e);
        }
        webview
            .load_url(PAGE_URL)
            .map_err(|e| StartError::WebView(e.to_string()))?;

        Ok(Host {
            hidden,
            webview,
            events,
            cmds,
            waiting: Vec::new(),
            loads,
            loads_seen: 0,
            sign_in,
            _context: context,
        })
    }

    fn run(mut self) {
        let mut msg = MSG::default();
        loop {
            let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if got.0 <= 0 {
                break;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !self.after_message() {
                break;
            }
        }
        // The web view goes first, then its window.
        let Host {
            hidden,
            webview,
            _context,
            ..
        } = self;
        drop(webview);
        drop(_context);
        unsafe {
            let _ = DestroyWindow(hidden);
        }
    }

    /// Runs after every message. False when the player shuts down.
    fn after_message(&mut self) -> bool {
        if SIGN_IN_CLOSE.replace(false) {
            self.close_sign_in();
        }
        let loads = self.loads.get();
        if loads != self.loads_seen {
            self.loads_seen = loads;
            let _ = self.events.send(Event::PageLoaded);
            for json in std::mem::take(&mut self.waiting) {
                self.to_page(&json);
            }
        }
        while let Ok(cmd) = self.cmds.try_recv() {
            match cmd {
                Cmd::Send(c) => match serde_json::to_string(&c) {
                    Ok(json) if self.loads_seen > 0 => self.to_page(&json),
                    Ok(json) => self.waiting.push(json),
                    Err(e) => {
                        let _ = self
                            .events
                            .send(Event::HostError(format!("message not written: {e}")));
                    }
                },
                Cmd::Shutdown => {
                    self.shutdown();
                    return false;
                }
            }
        }
        true
    }

    fn to_page(&self, json: &str) {
        let script = format!("window.needleReceive&&window.needleReceive({json})");
        if let Err(e) = self.webview.evaluate_script(&script) {
            let _ = self
                .events
                .send(Event::HostError(format!("message not delivered: {e}")));
        }
    }

    fn close_sign_in(&self) {
        let taken = self.sign_in.borrow_mut().take();
        if let Some(mut s) = taken {
            drop(s.webview.take());
            unsafe {
                let _ = DestroyWindow(s.hwnd);
            }
            let _ = self.events.send(Event::SignInWindow(false));
        }
    }

    fn shutdown(&mut self) {
        if self.loads_seen > 0 {
            self.to_page(r#"{"type":"stop"}"#);
        }
        self.close_sign_in();
        unsafe {
            if let Ok(c8) = self.webview.webview().cast::<ICoreWebView2_8>() {
                let _ = c8.SetIsMuted(true);
            }
            PostQuitMessage(0);
        }
    }
}

fn mute(core: &ICoreWebView2) {
    if let Ok(c8) = core.cast::<ICoreWebView2_8>() {
        let _ = unsafe { c8.SetIsMuted(true) };
    }
}

/// Only Apple's own https pages may open (MusicKit opens authorize.music.apple.com).
fn is_apple_sign_in(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    let host = host.to_ascii_lowercase();
    host == "apple.com" || host.ends_with(".apple.com")
}

/// Apple's sign-in: a normal small window that IS shown, with Apple's page in it. It closes
/// when Apple's page calls `window.close()` or when the listener closes it.
fn open_sign_in(
    slot: &Rc<RefCell<Option<SignIn>>>,
    events: &Sender<Event>,
    features: NewWindowFeatures,
    devtools: bool,
    muted: bool,
) -> NewWindowResponse {
    // One sign-in window at a time.
    if let Some(mut old) = slot.borrow_mut().take() {
        drop(old.webview.take());
        unsafe {
            let _ = DestroyWindow(old.hwnd);
        }
    }

    let scale = f64::from(unsafe { GetDpiForSystem() }.max(96)) / 96.0;
    let (w, h) = features
        .size
        .map(|s| (s.width, s.height))
        .unwrap_or((650.0, 650.0));
    let (cw, ch) = ((w.max(400.0) * scale) as i32, (h.max(500.0) * scale) as i32);
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    unsafe {
        let _ = AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0));
    }
    let (ww, wh) = (rect.right - rect.left, rect.bottom - rect.top);
    let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            SIGN_IN_CLASS,
            w!("Sign in to Apple Music"),
            WS_OVERLAPPEDWINDOW,
            ((sw - ww) / 2).max(0),
            ((sh - wh) / 2).max(0),
            ww,
            wh,
            None,
            None,
            instance(),
            None,
        )
    } {
        Ok(h) => h,
        Err(e) => {
            let _ = events.send(Event::HostError(format!("sign-in window: {e}")));
            return NewWindowResponse::Deny;
        }
    };

    let built = WebViewBuilder::new()
        .with_environment(features.opener.environment.clone())
        .with_focused(true)
        .with_devtools(devtools)
        .build(&Win(hwnd));
    let webview = match built {
        Ok(wv) => wv,
        Err(e) => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            let _ = events.send(Event::HostError(format!("sign-in web view: {e}")));
            return NewWindowResponse::Deny;
        }
    };
    let core = webview.webview();
    if muted {
        mute(&core);
    }
    let hwnd_bits = hwnd.0 as isize;
    let mut token = Default::default();
    unsafe {
        let _ = core.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = PostMessageW(
                    Some(HWND(hwnd_bits as *mut _)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
                Ok(())
            })),
            &mut token,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    *slot.borrow_mut() = Some(SignIn {
        hwnd,
        webview: Some(webview),
    });
    let _ = events.send(Event::SignInWindow(true));
    NewWindowResponse::Create { webview: core }
}

pub(crate) fn instance() -> Option<windows::Win32::Foundation::HINSTANCE> {
    unsafe { GetModuleHandleW(None) }.ok().map(|m| m.into())
}

fn register_classes() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let hidden = WNDCLASSW {
            lpfnWndProc: Some(hidden_proc),
            hInstance: instance().unwrap_or_default(),
            lpszClassName: HIDDEN_CLASS,
            ..Default::default()
        };
        RegisterClassW(&hidden);
        let sign_in = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(sign_in_proc),
            hInstance: instance().unwrap_or_default(),
            hCursor: cursor,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
            lpszClassName: SIGN_IN_CLASS,
            ..Default::default()
        };
        RegisterClassW(&sign_in);
    });
}

unsafe extern "system" fn hidden_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // Only wakes the loop; the loop reads the commands after it.
        WM_WAKE => LRESULT(0),
        // The hidden window never closes by itself; only the player's shutdown destroys it.
        WM_CLOSE => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe extern "system" fn sign_in_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            SIGN_IN_CLOSE.set(true);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::is_apple_sign_in;

    #[test]
    fn only_apple_pages_open() {
        assert!(is_apple_sign_in(
            "https://authorize.music.apple.com/woa?a=1"
        ));
        assert!(is_apple_sign_in("https://idmsa.apple.com/"));
        assert!(!is_apple_sign_in("http://authorize.music.apple.com/"));
        assert!(!is_apple_sign_in("https://apple.com.evil.example/"));
        assert!(!is_apple_sign_in("https://evilapple.com/"));
        assert!(!is_apple_sign_in("https://needle.localhost/popup.html"));
    }
}
