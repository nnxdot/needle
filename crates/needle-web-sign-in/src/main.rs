//! Needle's web sign-in window on Linux (a catalogue plugin's web sign-in, see
//! `needle_core::web_sign_in`): a service's own sign-in page in WebKitGTK, in a program of its
//! own because Needle's windows use no GTK. Needle starts it (`needle_am_web::sign_in` on
//! Linux) and they talk in JSON lines: what to open comes on stdin ([`Ask`]), what happens goes
//! out on stdout ([`Says`]). It does what the Windows window does (`needle_am_web::sign_in`
//! on Windows), with the same rules (`needle_am_web::sign_in_rules`):
//!
//! - its own cookies and storage, in memory only (an ephemeral WebKit data manager); every
//!   cookie and all data deleted before its last line;
//! - https pages only; the system's own user agent (Google refuses a faked one); no popups but
//!   the service's own, which load in this window;
//! - at the done page it reads the cookie site's cookies, HttpOnly ones too (`name=value; …`),
//!   and the plugin's safe page values; the text goes only into its last line, [`Says::Done`],
//!   never to stderr or anywhere else;
//! - the window's Close, the end of its input (Needle gone) or [`Ask::Close`] close it.
//!
//! `needle-web-sign-in --check` only starts and ends: Needle uses it to see whether WebKitGTK is
//! installed (without it the program cannot start).

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("needle-web-sign-in is Needle's sign-in window on Linux only.");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
fn main() {
    // The libraries loaded: WebKitGTK is here.
    if std::env::args().any(|a| a == "--check") {
        return;
    }
    std::process::exit(window::main());
}

#[cfg(target_os = "linux")]
mod window {
    use std::cell::{Cell, RefCell};
    use std::io::Write;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use gtk::gio::Cancellable;
    use gtk::glib;
    use gtk::prelude::*;
    use needle_am_web::sign_in_rules::{
        Ask, FINISH_MESSAGE, INSECURE_SCRIPT, Says, allowed_page, auth_user_for, bar_script,
        google, has_cookie, is_done_page, next_to_done, read_values, refused_page,
        safe_page_values, trusted_popup, trusted_sites, values_script,
    };
    use webkit2gtk::{
        CookieManagerExt, WebViewExt, WebsiteDataManagerExt, WebsiteDataManagerExtManual,
        WebsiteDataTypes,
    };
    use wry::http::Request;
    use wry::{
        NewWindowResponse, PageLoadEvent, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix,
    };

    /// Needle asked to close it, or its input ended (Needle gone).
    static CLOSE: AtomicBool = AtomicBool::new(false);
    /// Tests: as the listener's press on the window's Close.
    static PRESS_CLOSE: AtomicBool = AtomicBool::new(false);

    /// What to open (the first line).
    struct Open {
        title: String,
        start_url: String,
        done_url: String,
        cookie_site: String,
        done_cookie: String,
        waiting_line: String,
        page_values: Vec<(String, String)>,
        off_screen: bool,
    }

    /// One line to Needle; false when Needle is gone.
    fn say(says: &Says) -> bool {
        let Ok(line) = serde_json::to_string(says) else {
            return false;
        };
        let mut out = std::io::stdout().lock();
        writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
    }

    pub fn main() -> i32 {
        // The first line says what to open; anything else (a close, the end) ends it here.
        let mut first = String::new();
        let _ = std::io::stdin().read_line(&mut first);
        let open = match serde_json::from_str::<Ask>(&first) {
            Ok(Ask::Open {
                title,
                start_url,
                done_url,
                cookie_site,
                done_cookie,
                waiting_line,
                page_values,
                off_screen,
            }) => Open {
                title,
                start_url,
                done_url,
                cookie_site,
                done_cookie,
                waiting_line,
                page_values,
                off_screen,
            },
            _ => return 0,
        };
        // Only https pages, as the core allows (it checked them too).
        if !open.start_url.starts_with("https://")
            || !open.done_url.starts_with("https://")
            || !open.cookie_site.starts_with("https://")
        {
            say(&Says::Failed {
                error: "the sign-in links must be https".into(),
            });
            return 1;
        }
        if gtk::init().is_err() {
            say(&Says::Failed {
                error: "there is no screen for the sign-in window".into(),
            });
            return 1;
        }
        // Later lines: a close, a press on Close (tests); the end of the input closes it.
        let _ = std::thread::Builder::new()
            .name("needle-web-sign-in-input".into())
            .spawn(|| {
                for line in std::io::stdin().lines() {
                    let Ok(line) = line else { break };
                    match serde_json::from_str::<Ask>(&line) {
                        Ok(Ask::Close) => break,
                        Ok(Ask::PressClose) => {
                            PRESS_CLOSE.store(true, Ordering::SeqCst);
                            glib::MainContext::default().wakeup();
                        }
                        _ => {}
                    }
                }
                CLOSE.store(true, Ordering::SeqCst);
                glib::MainContext::default().wakeup();
            });
        let (last, cookies_left) = open_and_wait(&open);
        // Every cookie and all storage are gone before the last line.
        say(&Says::Cleared { cookies_left });
        if let Some(last) = last {
            say(&last);
        }
        0
    }

    /// The done page with the account in: its cookies, since when, and the page values found.
    type Finishing = (String, Instant, Vec<(String, String)>);

    /// Shows the window and runs its loop: the last line (None when Needle closed it) and how
    /// many cookies were left after the deletion.
    fn open_and_wait(options: &Open) -> (Option<Says>, usize) {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title(&options.title);
        window.set_default_size(480, 680);
        if options.off_screen {
            // Test copies: off the screens, never in front.
            window.set_accept_focus(false);
            window.set_focus_on_map(false);
            window.move_(-32000, -32000);
        } else {
            window.set_position(gtk::WindowPosition::Center);
        }
        let close_asked = Rc::new(Cell::new(false));
        let asked = close_asked.clone();
        window.connect_delete_event(move |_, _| {
            asked.set(true);
            glib::Propagation::Stop
        });
        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.add(&vbox);

        // What happened in the page, read after each event: addresses it reached (a load, or a
        // single-page move), new windows to load here instead, a press on "Finish sign-in".
        let moved: Rc<RefCell<Vec<String>>> = Rc::default();
        let here: Rc<RefCell<Vec<String>>> = Rc::default();
        let finish_pressed = Rc::new(Cell::new(false));
        let (pages, popups, pressed) = (moved.clone(), here.clone(), finish_pressed.clone());
        // The service's own sites: their popups load in this window; any other is refused.
        let trusted = trusted_sites(&options.start_url, &options.cookie_site);
        let built = WebViewBuilder::new()
            // Its own store in memory (an ephemeral WebKit data manager): nothing on disk.
            .with_incognito(true)
            .with_focused(!options.off_screen)
            .with_devtools(false)
            .with_url(options.start_url.as_str())
            // Only the service's pages: no other schemes, no app links.
            .with_navigation_handler(|url| allowed_page(&url))
            .with_new_window_req_handler(move |url, _| {
                if trusted_popup(&url, &trusted) {
                    popups.borrow_mut().push(url);
                }
                NewWindowResponse::Deny
            })
            .with_ipc_handler(move |request: Request<String>| {
                if request.body() == FINISH_MESSAGE {
                    pressed.set(true);
                }
            })
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Finished) {
                    pages.borrow_mut().push(url);
                }
            })
            .build_gtk(&vbox);
        let webview = match built {
            Ok(webview) => webview,
            Err(e) => {
                window.close();
                return (
                    Some(Says::Failed {
                        error: format!("WebKitGTK did not start: {e}"),
                    }),
                    0,
                );
            }
        };
        let view = webview.webview();
        if !view.is_ephemeral() {
            // Never a sign-in in a store that could be written to disk.
            drop(webview);
            window.close();
            return (
                Some(Says::Failed {
                    error: "the sign-in window's store is not its own".into(),
                }),
                0,
            );
        }
        // A single-page move (the channel picker, history pushes) counts as a page reached.
        let source = moved.clone();
        view.connect_uri_notify(move |v| {
            if let Some(link) = v.uri().filter(|l| !l.is_empty()) {
                source.borrow_mut().push(link.to_string());
            }
        });
        window.show_all();
        if !options.off_screen {
            window.present();
        }
        // Each second: the account's cookie, the rest next to the done page, the page values.
        let tick = Rc::new(Cell::new(false));
        let ticked = tick.clone();
        let timer = glib::timeout_add_local(Duration::from_secs(1), move || {
            ticked.set(true);
            glib::ControlFlow::Continue
        });
        say(&Says::Shown);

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
        let mut finishing: Option<Finishing> = None;
        let mut values_asked: Option<Instant> = None;
        let last = loop {
            if CLOSE.load(Ordering::SeqCst) {
                break None;
            }
            if close_asked.replace(false) || PRESS_CLOSE.swap(false, Ordering::SeqCst) {
                break Some(Says::Closed);
            }
            if insecure.load(Ordering::SeqCst) {
                break Some(Says::Refused);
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
                        let flag = insecure.clone();
                        let _ = webview.evaluate_script_with_callback(INSECURE_SCRIPT, move |found| {
                            if found.trim() == "1" {
                                flag.store(true, Ordering::SeqCst);
                            }
                        });
                    }
                } else {
                    // The same page loaded again (its bar went with the old copy).
                    bar_on_page = false;
                }
                on_done = is_done_page(&current, &options.done_url);
                if on_done && !reading.get() && finishing.is_none() {
                    reading.set(true);
                    read_cookies(&view, &options.cookie_site, cookies.clone());
                }
            }
            // "Finish sign-in": the done page (or, on it, finish now).
            if finish_pressed.replace(false) {
                if on_done {
                    if !reading.get() && finishing.is_none() {
                        reading.set(true);
                        read_cookies(&view, &options.cookie_site, cookies.clone());
                    }
                } else {
                    let _ = webview.load_url(&options.done_url);
                }
            }
            let read = cookies.borrow_mut().take();
            if let Some(text) = read {
                reading.set(false);
                // Never handed over without the account's own cookie (when the plugin names one).
                account_in =
                    !text.is_empty() && (!waits || has_cookie(&text, &options.done_cookie));
                if on_done && account_in && finishing.is_none() {
                    finishing = Some((text, Instant::now(), vec![]));
                } else if on_done && waits && !account_in && !bar_on_page {
                    // On the done page but not signed in there yet: the window stays, with a line.
                    bar_on_page = true;
                    let _ =
                        webview.evaluate_script(&bar_script(Some(&options.waiting_line), false));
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
                    let auth_user = auth_user_for(got, &current);
                    break Some(Says::Done {
                        cookies: std::mem::take(text),
                        auth_user,
                        page_values: std::mem::take(got),
                    });
                }
                if values_asked.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
                    values_asked = Some(Instant::now());
                    let slot = values_answer.clone();
                    let _ =
                        webview.evaluate_script_with_callback(&values_script(&paths), move |json| {
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(json);
                        });
                }
            }
            // Wait for the next event (a page, a script's answer, the timer, Needle's line).
            gtk::main_iteration();
            if tick.replace(false) && finishing.is_none() {
                // Is the account in (each second, on any page: for the bar and the rest).
                if !reading.get() && (waits || on_done) {
                    reading.set(true);
                    read_cookies(&view, &options.cookie_site, cookies.clone());
                }
                // Resting next to the done page (the service's own site, the account in, no
                // move for 3 seconds): the done page itself, once.
                if waits
                    && account_in
                    && !on_done
                    && next_to_done(&current, &options.cookie_site)
                    && !rest_loaded
                    && last_move.elapsed() >= Duration::from_secs(3)
                {
                    rest_loaded = true;
                    let _ = webview.load_url(&options.done_url);
                }
            }
        };
        timer.remove();
        // Every cookie and all storage go before the window does.
        let left = clear(&view, &[&options.cookie_site, &options.start_url]);
        window.hide();
        drop(webview);
        window.close();
        settle(Duration::from_millis(200), || false);
        (last, left)
    }

    /// Run the loop until `done` or `most` has passed.
    fn settle(most: Duration, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() && start.elapsed() < most {
            if !gtk::main_iteration_do(false) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// Read the cookie site's cookies (HttpOnly too) as one `name=value; …` text into `into`.
    fn read_cookies(view: &webkit2gtk::WebView, site: &str, into: Rc<RefCell<Option<String>>>) {
        let Some(manager) = view
            .website_data_manager()
            .and_then(|m| m.cookie_manager())
        else {
            *into.borrow_mut() = Some(String::new());
            return;
        };
        manager.cookies(site, None::<&Cancellable>, move |result| {
            let text = match result {
                Ok(mut list) => list
                    .iter_mut()
                    .filter_map(|cookie| {
                        let name = cookie.name()?.to_string();
                        let value = cookie.value().map(|v| v.to_string()).unwrap_or_default();
                        (!name.is_empty()).then(|| format!("{name}={value}"))
                    })
                    .collect::<Vec<_>>()
                    .join("; "),
                Err(_) => String::new(),
            };
            *into.borrow_mut() = Some(text);
        });
    }

    /// Delete every cookie and all data of the window's store, and count the cookies the sites
    /// still have after (0).
    fn clear(view: &webkit2gtk::WebView, sites: &[&str]) -> usize {
        let Some(manager) = view.website_data_manager() else {
            return 0;
        };
        let cleared = Arc::new(AtomicBool::new(false));
        let flag = cleared.clone();
        manager.clear(
            WebsiteDataTypes::ALL,
            glib::TimeSpan::from_seconds(0),
            None::<&Cancellable>,
            move |_| flag.store(true, Ordering::SeqCst),
        );
        settle(Duration::from_secs(5), || cleared.load(Ordering::SeqCst));
        let mut left = 0;
        for site in sites {
            let found: Rc<RefCell<Option<String>>> = Rc::default();
            read_cookies(view, site, found.clone());
            settle(Duration::from_secs(2), || found.borrow().is_some());
            let text = found.borrow_mut().take().unwrap_or_default();
            left += text.split("; ").filter(|p| !p.is_empty()).count();
        }
        left
    }
}
