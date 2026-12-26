//! A catalogue plugin's sign-in on its service's own page (SIGNIN-APPS.md; the core's
//! `needle_core::web_sign_in`): Settings › Plugins › the plugin's "Account" part, the quiet
//! line on Home, the web window (`needle_am_web::sign_in`: Windows a WebView2, Linux the
//! `needle-web-sign-in` helper with WebKitGTK), and the account's changes
//! (Home, the open source page and Search load again at once).
//!
//! The window's cookies go to the plugin only (`PluginEvent::SourceSignIn`): never to a log, a
//! line, a crash report or anything kept here.

use super::{
    AppView, pal,
    widgets::{faint, meta, small_button},
};
use gpui::{prelude::*, *};
use gpui_component::{Disableable, button::ButtonVariants};
use needle_core::{
    plugins::{PluginEvent, PluginInfo},
    web_sign_in::{self, Account},
};
use std::time::{Duration, Instant};

/// This system has a sign-in window (Windows: WebView2; Linux: the WebKitGTK helper).
const HAS_WINDOW: bool = cfg!(any(windows, target_os = "linux"));
/// The line where the app has no sign-in window (no system today: Windows and Linux have one).
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub const NO_WINDOW_HERE: &str = "Sign-in is not in this app. Sign in on another device: this one keeps working without an account.";
/// Linux without WebKitGTK: the sign-in window cannot open.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const NO_WEBKIT: &str = "Sign-in needs WebKitGTK. Install it (Debian, Ubuntu: libwebkit2gtk-4.1-0; Fedora: webkit2gtk4.1), then sign in.";
/// A Google sign-in's risk, in one quiet line.
pub const GOOGLE_RISK: &str =
    "Google may limit an account that signs in here. A spare account is safer.";

/// How long the window may take to show, and the plugin to answer.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
const OPEN_WITHIN: Duration = Duration::from_secs(60);
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// A source's sign-in as the Account part shows it.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub signing_in: bool,
    pub window_open: bool,
    /// What went wrong (a plain line), until the next sign-in.
    pub line: Option<String>,
}

/// The one sign-in under way, and each source's state.
#[derive(Default)]
pub struct WebSignIns {
    running: Option<Running>,
    pub states: std::collections::HashMap<String, State>,
    /// Each source's `account_changes` as last seen (its pages load again when it moves).
    seen: std::collections::HashMap<String, u64>,
    checked: Option<Instant>,
    /// A catalogue source is turned on (Home then never shows the empty-library welcome).
    pub catalogue_on: bool,
    /// Each signed-in source's account playlist sync, as the core says it ("Playlists synced
    /// 2 min ago · 30 playlists", "Syncing playlists…"), read again while Settings shows.
    pub sync_lines: std::collections::HashMap<String, String>,
    sync_read: Option<Instant>,
    /// Linux: WebKitGTK is missing (the helper cannot start), as last seen; `None` not known.
    pub web_view_missing: Option<bool>,
    #[cfg(target_os = "linux")]
    web_view_probe: Option<std::sync::mpsc::Receiver<bool>>,
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
struct Running {
    source: String,
    name: String,
    started: Instant,
    shown: bool,
    #[cfg(any(windows, target_os = "linux"))]
    window: Option<needle_am_web::sign_in::SignInWindow>,
    #[cfg(any(windows, target_os = "linux"))]
    events: std::sync::mpsc::Receiver<needle_am_web::sign_in::SignInEvent>,
    /// Handed to the plugin: when, and the account changes before it.
    handed: Option<(Instant, u64)>,
}

/// The site a source signs in to: the core's `site` (what the listener said yes to), else the
/// cookie site's host.
pub fn site_of(account: &Account, name: &str) -> String {
    account
        .site
        .clone()
        .or_else(|| {
            account
                .web_sign_in
                .as_ref()
                .and_then(|w| web_sign_in::site_host(&w.cookie_site).ok())
        })
        .unwrap_or_else(|| name.to_string())
}

/// A sign-in on Google's pages (the risk line is about Google only).
pub fn is_google(account: &Account) -> bool {
    let Some(web) = &account.web_sign_in else {
        return false;
    };
    [&web.start_url, &web.cookie_site].iter().any(|link| {
        let host = link
            .split_once("://")
            .map(|(_, r)| r.split(['/', '?', '#', ':']).next().unwrap_or(""))
            .unwrap_or("")
            .to_ascii_lowercase();
        ["google.com", "youtube.com"]
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
    })
}

/// The window's own data folder (never Apple Music's), emptied before and after each sign-in.
fn window_folder(library: &needle_core::database::Library) -> std::path::PathBuf {
    library.directory.join("web-sign-in")
}

impl AppView {
    /// "Sign in…": the service's page in Needle's window.
    pub(super) fn start_web_sign_in(&mut self, source: &str, name: &str, cx: &mut Context<Self>) {
        let account = web_sign_in::account(source);
        let Some(web) = account.web_sign_in.clone() else {
            return;
        };
        if self.web_sign_ins.running.is_some() {
            return;
        }
        let host = site_of(&account, name);
        self.web_sign_ins.states.insert(
            source.to_string(),
            State {
                signing_in: true,
                ..Default::default()
            },
        );
        #[cfg(any(windows, target_os = "linux"))]
        {
            use needle_am_web::sign_in::{SignInOptions, SignInWindow};
            let (window, events) = SignInWindow::open(SignInOptions {
                data_dir: window_folder(&self.library),
                title: format!("Sign in to {host}"),
                start_url: web.start_url.clone(),
                done_url: web.done_url.clone(),
                cookie_site: web.cookie_site.clone(),
                test_pages: test_pages(),
                // The account's own cookie (the core's): never handed over without it.
                done_cookie: web.done_cookie.clone(),
                waiting_line: format!("Finish signing in on {name}'s own page"),
                // What the page sets for the account (the chosen channel): the core's names.
                page_values: web
                    .page_values
                    .iter()
                    .map(|(field, path)| (field.clone(), path.clone()))
                    .collect(),
                off_screen: test_quiet(),
            });
            self.web_sign_ins.running = Some(Running {
                source: source.to_string(),
                name: name.to_string(),
                started: Instant::now(),
                shown: false,
                window: Some(window),
                events,
                handed: None,
            });
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (web, host);
            self.finish_web_sign_in(source, Some(NO_WINDOW_HERE.to_string()));
        }
        cx.notify();
    }

    /// The window's news and the plugin's answer (each poll); and the accounts' changes.
    // A system without a window: what follows the hand-over is not there.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(clippy::needless_return))]
    pub(super) fn poll_web_sign_in(&mut self, cx: &mut Context<Self>) {
        self.follow_account_changes(cx);
        #[cfg(target_os = "linux")]
        self.follow_web_view_probe(cx);
        let Some(run) = self.web_sign_ins.running.as_mut() else {
            return;
        };
        let (source, name) = (run.source.clone(), run.name.clone());
        // Handed to the plugin: its answer moves `account_changes`.
        if let Some((at, seen)) = run.handed {
            let account = web_sign_in::account(&source);
            if account.changes != seen {
                let line = account.sign_in_error.clone().or_else(|| {
                    (!account.signed_in)
                        .then(|| format!("{name} did not take the sign-in. Try again."))
                });
                self.finish_web_sign_in(&source, line);
            } else if at.elapsed() > ANSWER_WITHIN {
                self.finish_web_sign_in(
                    &source,
                    Some(format!("{name} did not answer the sign-in. Try again.")),
                );
            }
            cx.notify();
            return;
        }
        #[cfg(any(windows, target_os = "linux"))]
        {
            use needle_am_web::sign_in::SignInEvent;
            let mut ended = None;
            while let Ok(event) = run.events.try_recv() {
                match event {
                    SignInEvent::Shown => {
                        run.shown = true;
                        // It opened: WebKitGTK is here (Linux).
                        self.web_sign_ins.web_view_missing = Some(false);
                        if let Some(state) = self.web_sign_ins.states.get_mut(&source) {
                            state.window_open = true;
                        }
                    }
                    SignInEvent::Done {
                        cookies,
                        auth_user,
                        page_values,
                    } => {
                        // The window closes itself (its cookies and storage go first).
                        run.window = None;
                        let seen = web_sign_in::account(&source).changes;
                        run.handed = Some((Instant::now(), seen));
                        let mut fields = std::collections::BTreeMap::new();
                        fields.insert(web_sign_in::COOKIES.to_string(), cookies);
                        if let Some(n) = auth_user {
                            fields.insert(web_sign_in::AUTH_USER.to_string(), n);
                        }
                        // The page's values, each as its own field (the core checks them, and
                        // hides them in logs as it hides the cookies).
                        for (field, value) in page_values {
                            fields.insert(field, value);
                        }
                        self.plugins.send(PluginEvent::SourceSignIn {
                            plugin: source.clone(),
                            fields,
                        });
                        if let Some(state) = self.web_sign_ins.states.get_mut(&source) {
                            state.window_open = false;
                        }
                        break;
                    }
                    SignInEvent::Closed => {
                        ended = Some(
                            "The sign-in window closed before the sign-in was done.".to_string(),
                        );
                    }
                    SignInEvent::Refused => {
                        ended = Some(
                            "Google did not allow a sign-in in this window (\"This browser or app may not be secure\")."
                                .to_string(),
                        );
                    }
                    SignInEvent::NoWebView => {
                        // Linux without WebKitGTK: the Account part says what to install.
                        self.web_sign_ins.web_view_missing = Some(true);
                        ended = Some(NO_WEBKIT.to_string());
                    }
                    SignInEvent::Failed(_) => {
                        ended = Some("The sign-in window could not open. Try again.".to_string());
                    }
                }
            }
            let late = !run.shown && run.handed.is_none() && run.started.elapsed() > OPEN_WITHIN;
            if late {
                ended = Some("The sign-in window did not open. Try again.".to_string());
            }
            if let Some(line) = ended {
                self.finish_web_sign_in(&source, Some(line));
            }
            cx.notify();
        }
    }

    /// Linux: is WebKitGTK there (the helper starts)? Asked once, off the main thread, when a
    /// catalogue source is on, so the Account part can say what to install before a press.
    #[cfg(target_os = "linux")]
    fn follow_web_view_probe(&mut self, cx: &mut Context<Self>) {
        let signs = &mut self.web_sign_ins;
        if let Some(answer) = signs.web_view_probe.as_ref().map(|r| r.try_recv()) {
            match answer {
                Ok(missing) => {
                    signs.web_view_probe = None;
                    signs.web_view_missing = Some(missing);
                    cx.notify();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => signs.web_view_probe = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
            return;
        }
        if signs.web_view_missing.is_some() || !signs.catalogue_on {
            return;
        }
        let (tell, answer) = std::sync::mpsc::channel();
        signs.web_view_probe = Some(answer);
        let _ = std::thread::Builder::new()
            .name("needle-web-view-probe".into())
            .spawn(move || {
                let _ = tell.send(needle_am_web::sign_in::web_view_missing());
            });
    }

    /// Test builds: as the listener's press on the sign-in window's Close.
    #[cfg(debug_assertions)]
    pub(super) fn press_sign_in_close(&self) {
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(window) = self
            .web_sign_ins
            .running
            .as_ref()
            .and_then(|r| r.window.as_ref())
        {
            window.press_close();
        }
    }

    fn finish_web_sign_in(&mut self, source: &str, line: Option<String>) {
        if self
            .web_sign_ins
            .running
            .as_ref()
            .is_some_and(|r| r.source == source)
        {
            // Dropping the window closes it (when it is still open).
            self.web_sign_ins.running = None;
        }
        self.web_sign_ins.states.insert(
            source.to_string(),
            State {
                line,
                ..Default::default()
            },
        );
    }

    /// "Sign out": the plugin forgets the account; the window's store goes again.
    pub(super) fn web_sign_out(&mut self, source: &str, cx: &mut Context<Self>) {
        self.plugins
            .send(PluginEvent::SourceSignOut(source.to_string()));
        self.web_sign_ins.states.remove(source);
        if self.web_sign_ins.running.is_none() {
            let folder = window_folder(&self.library);
            std::thread::spawn(move || {
                let _ = std::fs::remove_dir_all(folder);
            });
        }
        cx.notify();
    }

    /// When a source's `account_changes` moves (a sign-in, a sign-out, a session that ended):
    /// its Home, its open page and Search are old: they load again at once (not after Home's
    /// once-a-minute rule).
    fn follow_account_changes(&mut self, cx: &mut Context<Self>) {
        if self
            .web_sign_ins
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        self.web_sign_ins.checked = Some(Instant::now());
        self.follow_sync_lines(cx);
        let ids: Vec<String> = self
            .plugins
            .plugins()
            .into_iter()
            .filter(|p| p.catalogue.is_some())
            .map(|p| p.manifest.id)
            .collect();
        if self.web_sign_ins.catalogue_on != !ids.is_empty() {
            self.web_sign_ins.catalogue_on = !ids.is_empty();
            cx.notify();
        }
        let mut changed = vec![];
        for id in ids {
            let now = web_sign_in::account(&id).changes;
            let before = self.web_sign_ins.seen.insert(id.clone(), now);
            if before.is_some_and(|b| b != now) {
                changed.push(id);
            }
        }
        if changed.is_empty() {
            return;
        }
        // Home: the source's shelves again, now.
        self.cat
            .home
            .retain(|(info, _)| !changed.contains(&info.id));
        self.cat.home_asked = None;
        self.load_catalogue_home();
        // The open source page.
        if let super::Page::Catalogue { source, .. } = &self.page
            && changed.contains(source)
        {
            self.retry_catalogue_page(cx);
        }
        // Search's answers.
        if !self.cat.searched.is_empty() {
            self.cat.search.clear();
            self.search_catalogues(cx);
        }
        cx.notify();
    }

    /// The account playlist sync lines, read again every 2 seconds while Settings shows (the
    /// core's `account_sync::status_line`), so "Syncing playlists…" moves on by itself.
    fn follow_sync_lines(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.page, super::Page::Settings | super::Page::Sources)
            || self
                .web_sign_ins
                .sync_read
                .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.web_sign_ins.sync_read = Some(Instant::now());
        let now = chrono::Utc::now().timestamp();
        let lines: std::collections::HashMap<String, String> = self
            .plugins
            .plugins()
            .into_iter()
            .filter(|p| p.enabled && p.catalogue.is_some())
            .map(|p| p.manifest.id)
            .filter(|id| web_sign_in::account(id).can().playlists)
            .map(|id| {
                let running = needle_core::plugins::playlists_syncing(&id);
                let line = needle_core::account_sync::status_line(&self.library, &id, running, now);
                (id, line)
            })
            .collect();
        if lines != self.web_sign_ins.sync_lines {
            self.web_sign_ins.sync_lines = lines;
            cx.notify();
        }
    }

    /// "Sync now": the account's playlists synced now (it returns at once; the line follows
    /// it). Its refusal ("… are syncing now.", a rest, signed out) as a plain message.
    fn sync_now(&mut self, source: &str, cx: &mut Context<Self>) {
        match self.plugins.sync_playlists_now(source) {
            Ok(()) => {
                // The line says so at once.
                self.web_sign_ins.sync_read = None;
                self.follow_sync_lines(cx);
            }
            Err(line) => self.notify(format!("{line:#}")),
        }
        cx.notify();
    }

    /// Settings › Plugins › a plugin that signs in on the web: its "Account" part.
    pub(super) fn account_part(
        &self,
        plugin: &PluginInfo,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !plugin.enabled || plugin.catalogue.is_none() {
            return None;
        }
        let id = plugin.manifest.id.clone();
        let account = web_sign_in::account(&id);
        account.web_sign_in.as_ref()?;
        let p = pal(cx);
        let name = plugin.manifest.name.clone();
        let state = self
            .web_sign_ins
            .states
            .get(&id)
            .cloned()
            .unwrap_or_default();
        // The WebKitGTK line is the row's own text: not again in red.
        let line = state
            .line
            .clone()
            .or(account.sign_in_error.clone())
            .filter(|l| l != NO_WEBKIT);
        let host = site_of(&account, &name);
        let row = |title: &str, about: String, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title.to_string()),
                        )
                        .child(meta(about, cx).w_full()),
                )
                .child(div().flex_shrink_0().child(control))
        };
        let part = div()
            .mt_1()
            .pt_3()
            .border_t_1()
            .border_color(p.line_soft)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink_3)
                    .child("Account"),
            );
        let part = if account.signed_in {
            let out = id.clone();
            let sync = id.clone();
            // The account's playlists: how their sync goes, one quiet line, with Sync now.
            let sync_line = self
                .web_sign_ins
                .sync_lines
                .get(&id)
                .filter(|l| !l.is_empty() && account.can().playlists)
                .cloned();
            part.child(row(
                "Signed in",
                "Home, search and the heart use your account".into(),
                small_button(SharedString::from(format!("sign-out-{id}")), "Sign out")
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| this.web_sign_out(&out, cx)))
                    .into_any_element(),
            ))
            .when_some(sync_line, |el, line| {
                el.child(super::widgets::text_and_button(
                    faint(line, cx),
                    small_button(SharedString::from(format!("sync-now-{id}")), "Sync now")
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| this.sync_now(&sync, cx))),
                ))
            })
        } else if HAS_WINDOW {
            let (start, start_name) = (id.clone(), name.clone());
            let about = if state.window_open {
                "Finish in the sign-in window".to_string()
            } else if state.signing_in {
                "Signing in…".to_string()
            } else if self.web_sign_ins.web_view_missing == Some(true) {
                NO_WEBKIT.to_string()
            } else {
                format!("Sign in to {host} for {name}")
            };
            part.child(row(
                "Not signed in",
                about,
                small_button(
                    SharedString::from(format!("sign-in-{id}")),
                    if state.signing_in {
                        "Signing in…"
                    } else {
                        "Sign in…"
                    },
                )
                .disabled(state.signing_in)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_web_sign_in(&start, &start_name, cx)
                }))
                .into_any_element(),
            ))
        } else {
            part.child(row(
                "Not signed in",
                NO_WINDOW_HERE.into(),
                div().into_any_element(),
            ))
        };
        Some(
            part.when_some(line.filter(|_| !account.signed_in), |el, line| {
                el.child(meta(line, cx).w_full().text_color(p.danger))
            })
            .when(!account.signed_in && is_google(&account), |el| {
                el.child(faint(GOOGLE_RISK, cx).w_full())
            })
            .into_any_element(),
        )
    }

    /// Home: one quiet line above a signed-out source's shelves ("Sign in to <host> for
    /// <plugin>"), a press opens the sign-in.
    pub(super) fn home_sign_in_line(
        &self,
        info: &needle_core::catalogue::CatalogueInfo,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let account = web_sign_in::account(&info.id);
        if account.signed_in || account.web_sign_in.is_none() {
            return None;
        }
        let p = pal(cx);
        let state = self
            .web_sign_ins
            .states
            .get(&info.id)
            .cloned()
            .unwrap_or_default();
        let host = site_of(&account, &info.name);
        // A sign-in that did not work says why here too (where the listener is), not only in
        // Settings; a press tries again.
        let refused = state.line.clone().or(account.sign_in_error.clone());
        let text = if HAS_WINDOW {
            if state.signing_in {
                "Signing in…".to_string()
            } else if self.web_sign_ins.web_view_missing == Some(true) {
                NO_WEBKIT.to_string()
            } else if let Some(line) = &refused {
                format!("{line} Sign in to {host} again.")
            } else {
                format!("Sign in to {host} for {}", info.name)
            }
        } else {
            NO_WINDOW_HERE.to_string()
        };
        let (source, name) = (info.id.clone(), info.name.clone());
        Some(
            div()
                .id(SharedString::from(format!("home-sign-in-{}", info.id)))
                .px_8()
                .pt_4()
                .text_size(px(12.5))
                .text_color(if refused.is_some() && !state.signing_in {
                    p.danger
                } else {
                    p.ink_2
                })
                .when(HAS_WINDOW && !state.signing_in, |el| {
                    el.cursor_pointer().hover(|s| s.text_color(p.ink)).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.start_web_sign_in(&source, &name, cx)
                        }),
                    )
                })
                .child(text)
                .into_any_element(),
        )
    }
}

impl AppView {
    /// Whether the heart is full: a like on its way first; then the account's like (a song of
    /// a source that takes likes now: `needle_core::likes`); else Needle's own favourite.
    pub(super) fn hearted(&self, track: &needle_core::model::Track, rating: i64) -> bool {
        if let Some(&on) = self.likes_waiting.get(&track.id) {
            return on;
        }
        needle_core::likes::liked(track).unwrap_or(rating >= 4)
    }

    /// The heart pressed. A song of a source that takes likes now: the like goes to the
    /// account (one request; the heart shows it at once and goes back, with the plain line,
    /// when the service does not take it). A song in the library: its favourite too.
    pub(super) fn press_heart(&mut self, track: &needle_core::model::Track, rating: i64) {
        let on = !self.hearted(track, rating);
        if needle_core::likes::target(track).is_some() {
            self.likes_waiting.insert(track.id.clone(), on);
            let (host, sender, song) = (self.plugins.clone(), self.sender.clone(), track.clone());
            std::thread::spawn(move || {
                let answer =
                    needle_core::likes::like(&host, &song, on).map_err(|e| format!("{e:#}"));
                let _ = sender.send(super::Event::Liked(song.id.clone(), answer.err()));
            });
        }
        let in_library = self
            .library
            .track(&self.heart_target(&track.id))
            .ok()
            .flatten()
            .is_some_and(|t| !t.missing);
        if in_library {
            self.set_rating(std::slice::from_ref(&track.id), if on { 5 } else { 0 });
        } else if on {
            let serial = self.heart_pop.as_ref().map_or(0, |(_, n)| n + 1);
            self.heart_pop = Some((track.id.clone(), serial));
        }
    }
}

/// Test builds: the made-up start page stays (no done page), for a Close before the end.
#[cfg(debug_assertions)]
pub static TEST_STAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Test builds: a quiet test copy opens the sign-in window off the screens.
#[cfg(any(windows, target_os = "linux"))]
fn test_quiet() -> bool {
    cfg!(debug_assertions)
        && std::env::var_os("NEEDLE_TEST_QUIET").is_some()
        // The one look at a real sign-in page: that window is on the screen.
        && std::env::var_os("NEEDLE_E2E_SIGN_IN_LOOK").is_none()
}

/// Linux: the helper is tested with a local https site, not pages answered inside the app.
#[cfg(target_os = "linux")]
fn test_pages() -> Option<needle_am_web::sign_in::TestPages> {
    None
}

/// Test builds: a made-up site `https://needle-sign-in.localhost` answered inside the app
/// (`NEEDLE_TEST_SIGN_IN_PAGES`): `/start` sets two cookies (one HttpOnly) and goes to `/done`
/// (with `authuser=1`). No request leaves the computer.
#[cfg(windows)]
fn test_pages() -> Option<needle_am_web::sign_in::TestPages> {
    use needle_am_web::sign_in::TestPage;
    if !cfg!(debug_assertions) || std::env::var_os("NEEDLE_TEST_SIGN_IN_PAGES").is_none() {
        return None;
    }
    Some((
        "needle-sign-in".to_string(),
        std::sync::Arc::new(|path: &str| {
            #[cfg(debug_assertions)]
            let stay = TEST_STAY.load(std::sync::atomic::Ordering::Relaxed);
            #[cfg(not(debug_assertions))]
            let stay = false;
            // `NEEDLE_TEST_SIGN_IN_LATE`: the done page first comes without the account's
            // cookie (the friend's case); the cookie comes 2.5 s later.
            let late = std::env::var_os("NEEDLE_TEST_SIGN_IN_LATE").is_some();
            let cookies = || {
                vec![
                    (
                        "Set-Cookie".to_string(),
                        "SID=made-up-sid; Path=/; Secure; HttpOnly".to_string(),
                    ),
                    (
                        "Set-Cookie".to_string(),
                        "SAPISID=made-up-sapisid; Path=/; Secure".to_string(),
                    ),
                ]
            };
            if late && path.starts_with("/start") {
                return TestPage {
                    status: 200,
                    headers: vec![("Set-Cookie".into(), "PREF=made-up-pref; Path=/; Secure".into())],
                    body: "<!doctype html><title>Made-up sign-in</title>                           <script>setTimeout(()=>location.href='/done?authuser=1',400)</script>"
                        .into(),
                };
            }
            if late && path.starts_with("/late") {
                return TestPage {
                    status: 200,
                    headers: cookies(),
                    body: "<!doctype html><title>Made-up sign-in</title>                           <script>location.href='/done?authuser=1&after=1'</script>"
                        .into(),
                };
            }
            if late && path.starts_with("/done") && !path.contains("after=1") {
                return TestPage {
                    status: 200,
                    headers: vec![],
                    body: "<!doctype html><title>Not signed in here</title><p>Signed out page.</p>                           <script>setTimeout(()=>location.href='/late',2500)</script>"
                        .into(),
                };
            }
            if path.starts_with("/start") && stay {
                TestPage {
                    status: 200,
                    headers: vec![],
                    body: "<!doctype html><title>Made-up sign-in</title><p>Type here.</p>".into(),
                }
            } else if path.starts_with("/start") {
                TestPage {
                    status: 200,
                    headers: vec![
                        (
                            "Set-Cookie".into(),
                            "SID=made-up-sid; Path=/; Secure; HttpOnly".into(),
                        ),
                        (
                            "Set-Cookie".into(),
                            "SAPISID=made-up-sapisid; Path=/; Secure".into(),
                        ),
                    ],
                    body: "<!doctype html><title>Made-up sign-in</title><p>Signing in…</p>\
                           <script>setTimeout(()=>location.href='/done?authuser=1',400)</script>"
                        .into(),
                }
            } else {
                TestPage {
                    status: 200,
                    headers: vec![],
                    body: "<!doctype html><title>Done</title><p>Done.</p>".into(),
                }
            }
        }),
    ))
}
