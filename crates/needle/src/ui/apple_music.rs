//! Apple Music in the desktop app: the core's Apple Music source, started with the token from
//! [`am_token`](super::am_token), and on Windows the player page (`needle-am-web`, a WebView2
//! that is never shown) registered as the core's outside player "apple-music".
//!
//! The web view starts only when an Apple Music song is first needed (or the listener signs
//! in), and stops when Needle quits. On other systems nothing is started: Apple Music is not on
//! Linux, and the app says so in one line.
use super::am_token::{self, TokenState};
use needle_core::apple_music::source::{self as am, Status};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

/// Apple Music can play on this system.
pub const ON_THIS_SYSTEM: bool = cfg!(windows);

/// What the Apple Music row and page show.
#[derive(Clone, Debug, Default)]
pub struct AmView {
    /// Apple Music can play here (Windows).
    pub on_system: bool,
    /// How getting Needle's key went.
    pub token: TokenState,
    /// The core's view: signed in, songs, last sync, syncing, the sync's problem.
    pub status: Option<Status>,
    /// Apple's sign-in window is open.
    pub signing_in: bool,
    /// The player could not start, in plain words.
    pub problem: Option<String>,
}

impl AmView {
    pub fn signed_in(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.signed_in)
    }

    /// The one line that says why Apple Music cannot be used now, if it cannot.
    pub fn blocked(&self) -> Option<&'static str> {
        if !self.on_system {
            return Some("Apple Music is not on Linux.");
        }
        match self.token {
            TokenState::NotSetUp => Some("Apple Music is not set up in this build."),
            TokenState::NoNetwork if self.status.is_none() || !self.signed_in() => {
                Some("Apple Music cannot be reached. Check the network.")
            }
            _ => None,
        }
    }

    /// The sync's problem, in the listener's words.
    pub fn sync_problem(&self) -> Option<String> {
        let error = self.status.as_ref()?.error.clone()?;
        let lower = error.to_lowercase();
        Some(if lower.contains("plan") {
            "This Apple Music account has no plan that plays full songs.".into()
        } else if lower.contains("could not reach") || lower.contains("cannot be reached") {
            "Apple Music cannot be reached. Check the network.".into()
        } else if lower.contains("not set up") {
            "Apple Music is not set up in this build.".into()
        } else if lower.contains("sign in") {
            "Sign in to Apple Music again.".into()
        } else {
            error
        })
    }
}

static SIGNING_IN: AtomicBool = AtomicBool::new(false);
/// The player page sets its own volume (it says so with each time it reports).
#[cfg(windows)]
static VOLUME_APPLIED: AtomicBool = AtomicBool::new(true);
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);

#[cfg(windows)]
fn set_problem(problem: Option<String>) {
    *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = problem;
}

/// Start Apple Music at app start (Windows): the core's source, and the player, registered
/// but not running until a song needs it.
pub fn start(library: &needle_core::database::Library) {
    #[cfg(debug_assertions)]
    if super::am_demo::start(library) {
        return;
    }
    if !ON_THIS_SYSTEM {
        return;
    }
    am::start(library, am_token::developer_token);
    #[cfg(windows)]
    host::register(library.directory.join("apple-music"));
}

/// The listener is signed in to Apple Music. Only then is Apple asked anything for Search and
/// Home, and only then is Needle's key asked for (signing in asks for it too).
pub fn signed_in() -> bool {
    #[cfg(debug_assertions)]
    if let Some(view) = super::am_demo::view() {
        return view.signed_in();
    }
    am::current().is_some_and(|s| s.client().signed_in())
}

/// What the row shows. Nothing is asked here: "not set up" and "no network" show once signing
/// in (or a song) asked for Needle's key.
pub fn view() -> AmView {
    #[cfg(debug_assertions)]
    if let Some(view) = super::am_demo::view() {
        return view;
    }
    AmView {
        on_system: ON_THIS_SYSTEM,
        token: am_token::state(),
        status: am::current().map(|s| s.status()),
        signing_in: SIGNING_IN.load(Ordering::SeqCst),
        problem: PROBLEM.lock().unwrap_or_else(|e| e.into_inner()).clone(),
    }
}

/// "Try again" after no network: ask for Needle's key again.
pub fn check_again() {
    std::thread::spawn(|| {
        let _ = am_token::developer_token(false);
    });
}

/// "Sign in": Apple's sign-in window, through the player page.
pub fn sign_in() {
    #[cfg(windows)]
    {
        SIGNING_IN.store(true, Ordering::SeqCst);
        host::with_player(|player| player.authorize());
    }
}

/// "Sign out": Needle forgets the token (its songs are marked missing) and the page forgets
/// Apple's sign-in.
pub fn sign_out() -> anyhow::Result<()> {
    #[cfg(debug_assertions)]
    if super::am_demo::view().is_some() {
        return Ok(());
    }
    if let Some(source) = am::current() {
        source.sign_out()?;
    }
    #[cfg(windows)]
    host::if_running(|player| player.unauthorize());
    Ok(())
}

/// "Update now".
pub fn update_now() {
    if let Some(source) = am::current() {
        source.sync_soon();
    }
}

/// Needle quits: the web view closes.
pub fn shutdown() {
    #[cfg(windows)]
    host::shutdown();
}

#[cfg(windows)]
mod host {
    use super::{SIGNING_IN, set_problem};
    use needle_am_web::{
        Configure, ErrorCode, Event as PageEvent, Options, PlayState, Player, Secret, SongKind,
    };
    use needle_core::{
        apple_music::source as am,
        logfile,
        outside::{self, Event, LoadRequest, OutsidePlayer, PlayerCan, PlayerState, Reason},
    };
    use std::{
        path::PathBuf,
        sync::{Arc, Mutex, OnceLock, atomic::Ordering},
    };

    type Job = Box<dyn FnOnce(&Player) + Send>;

    /// The player page, started on first need.
    struct Lazy {
        folder: PathBuf,
        inner: Mutex<Inner>,
    }

    #[derive(Default)]
    struct Inner {
        player: Option<Arc<Player>>,
        starting: bool,
        /// Calls made while it starts, in order.
        waiting: Vec<Job>,
        /// The song asked for while it starts (to fail it when the start fails).
        loading: Option<String>,
    }

    static LAZY: OnceLock<Arc<Lazy>> = OnceLock::new();

    pub fn register(folder: PathBuf) {
        let lazy = LAZY
            .get_or_init(|| {
                Arc::new(Lazy {
                    folder,
                    inner: Mutex::new(Inner::default()),
                })
            })
            .clone();
        outside::register(am::PLAYER, Arc::new(Host(lazy)));
    }

    /// Run `job` on the player, starting it first if needed.
    pub fn with_player(job: impl FnOnce(&Player) + Send + 'static) {
        if let Some(lazy) = LAZY.get() {
            lazy.run(Box::new(job));
        }
    }

    /// Run `job` only when the player is running.
    pub fn if_running(job: impl FnOnce(&Player)) {
        let player = LAZY.get().and_then(|l| {
            l.inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .player
                .clone()
        });
        if let Some(player) = player {
            job(&player);
        }
    }

    pub fn shutdown() {
        outside::unregister(am::PLAYER);
        if let Some(lazy) = LAZY.get() {
            let player = lazy
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .player
                .take();
            // Dropping the last handle closes the web view and joins its thread.
            drop(player);
        }
    }

    impl Lazy {
        fn run(self: &Arc<Self>, job: Job) {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(player) = inner.player.clone() {
                drop(inner);
                job(&player);
                return;
            }
            inner.waiting.push(job);
            if inner.starting {
                return;
            }
            inner.starting = true;
            drop(inner);
            let lazy = self.clone();
            std::thread::Builder::new()
                .name("apple-music-start".into())
                .spawn(move || lazy.start())
                .ok();
        }

        /// On a thread of its own: Needle's key, the web view, the page's configure.
        fn start(self: Arc<Self>) {
            let failed = |reason: Reason, plain: Option<String>| {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.starting = false;
                inner.waiting.clear();
                SIGNING_IN.store(false, Ordering::SeqCst);
                set_problem(plain);
                if let Some(id) = inner.loading.take() {
                    outside::event(
                        am::PLAYER,
                        Event::State {
                            id: Some(id),
                            state: PlayerState::Failed(reason),
                        },
                    );
                }
            };
            let token = match super::am_token::developer_token(false) {
                Ok(token) => token,
                Err(needle_core::apple_music::AppleMusicError::NoNetwork(_)) => {
                    return failed(Reason::Network, None);
                }
                Err(_) => {
                    let plain = "Apple Music is not set up in this build.".to_string();
                    return failed(Reason::Unknown(Some(plain.clone())), Some(plain));
                }
            };
            let options = Options {
                data_dir: self.folder.clone(),
                muted: false,
                sign_in_window: true,
                devtools: false,
            };
            let (player, events) = match Player::start(options) {
                Ok(started) => started,
                Err(error) => {
                    logfile::warn(format!("Apple Music player: {error}"));
                    let plain = "Apple Music needs Microsoft Edge WebView2, which did not start."
                        .to_string();
                    return failed(Reason::Unknown(Some(plain.clone())), Some(plain));
                }
            };
            player.configure(configure(token));
            let player = Arc::new(player);
            {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.player = Some(player.clone());
                inner.starting = false;
                inner.loading = None;
                for job in inner.waiting.drain(..) {
                    job(&player);
                }
            }
            set_problem(None);
            let lazy = self.clone();
            std::thread::Builder::new()
                .name("apple-music-events".into())
                .spawn(move || lazy.pump(events))
                .ok();
        }

        /// The page's messages, to the core and to the sign-in.
        fn pump(self: Arc<Self>, events: std::sync::mpsc::Receiver<PageEvent>) {
            let mut loads = 0usize;
            let mut last_plain: Option<String> = None;
            for event in events {
                match event {
                    PageEvent::PageLoaded => {
                        loads += 1;
                        // Loaded again (the web view's page restarted): configure again, and
                        // register again so a song playing goes on from where it was.
                        if loads > 1
                            && let Ok(token) = super::am_token::developer_token(false)
                        {
                            let player = self
                                .inner
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .player
                                .clone();
                            if let Some(player) = player {
                                player.configure(configure(token));
                                outside::register(am::PLAYER, Arc::new(Host(self.clone())));
                            }
                        }
                    }
                    PageEvent::Ready { .. } => {}
                    PageEvent::Authorized {
                        user_token,
                        storefront,
                    } => {
                        SIGNING_IN.store(false, Ordering::SeqCst);
                        if let Some(source) = am::current() {
                            let storefront = Some(storefront).filter(|s| !s.is_empty());
                            if let Err(error) =
                                source.sign_in(user_token.expose(), storefront.as_deref())
                            {
                                set_problem(Some(format!("{error:#}")));
                            }
                        }
                    }
                    PageEvent::SignedOut => SIGNING_IN.store(false, Ordering::SeqCst),
                    PageEvent::SignInWindow(open) => {
                        if !open {
                            SIGNING_IN.store(false, Ordering::SeqCst);
                        }
                    }
                    PageEvent::State {
                        state, id, reason, ..
                    } => {
                        let state = match state {
                            PlayState::Loading => PlayerState::Loading,
                            PlayState::Playing => PlayerState::Playing,
                            PlayState::Paused => PlayerState::Paused,
                            PlayState::Ended => PlayerState::Ended,
                            PlayState::Failed => PlayerState::Failed(Reason::from_code(
                                reason.map(code).unwrap_or("unknown"),
                                last_plain.take(),
                            )),
                        };
                        outside::event(
                            am::PLAYER,
                            Event::State {
                                id: Some(id),
                                state,
                            },
                        );
                    }
                    PageEvent::Time {
                        position,
                        duration,
                        volume_applied,
                        ..
                    } => {
                        if let Some(applied) = volume_applied {
                            crate::ui::apple_music::VOLUME_APPLIED
                                .store(applied, std::sync::atomic::Ordering::Relaxed);
                        }
                        outside::event(am::PLAYER, Event::Time { position, duration });
                    }
                    PageEvent::Error { plain, .. } => last_plain = Some(plain),
                    PageEvent::HostError(line) => {
                        logfile::warn(format!("Apple Music player: {line}"));
                    }
                }
            }
        }
    }

    fn configure(token: String) -> Configure {
        let storefront = am::current()
            .map(|s| s.status().storefront)
            .filter(|s| !s.is_empty());
        Configure {
            developer_token: Secret::new(token),
            user_token: am::kept_user_token().map(Secret::new),
            storefront,
            app_name: "Needle".into(),
            app_build: env!("CARGO_PKG_VERSION").into(),
        }
    }

    fn code(code: ErrorCode) -> &'static str {
        match code {
            ErrorCode::NotSignedIn => "not-signed-in",
            ErrorCode::NoPlan => "no-plan",
            ErrorCode::NotInCatalogue => "not-in-catalogue",
            ErrorCode::ProtectionFailed => "protection-failed",
            ErrorCode::Network => "network",
            ErrorCode::TokenRefused => "token-refused",
            ErrorCode::Unknown => "unknown",
        }
    }

    /// The core's outside player "apple-music". Calls come on the playback thread; each goes to
    /// the page as a message and returns at once.
    struct Host(Arc<Lazy>);

    impl OutsidePlayer for Host {
        fn load(&self, request: LoadRequest) {
            let kind = match request.kind.as_str() {
                "song" => SongKind::Song,
                "library-song" => SongKind::LibrarySong,
                _ => {
                    outside::event(
                        am::PLAYER,
                        Event::State {
                            id: Some(request.id),
                            state: PlayerState::Failed(Reason::NotInCatalogue),
                        },
                    );
                    return;
                }
            };
            {
                let mut inner = self.0.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.player.is_none() {
                    inner.loading = Some(request.id.clone());
                }
            }
            let start = Some(request.start_at).filter(|s| *s > 0.);
            self.0
                .run(Box::new(move |p| p.load(&request.id, kind, start)));
        }
        fn play(&self) {
            self.0.run(Box::new(|p| p.play()));
        }
        fn pause(&self) {
            self.0.run(Box::new(|p| p.pause()));
        }
        fn seek(&self, seconds: f64) {
            self.0.run(Box::new(move |p| p.seek(seconds)));
        }
        fn set_volume(&self, volume: f32) {
            // Before the first song there is nothing to set: the volume comes with the load.
            let live = {
                let inner = self.0.inner.lock().unwrap_or_else(|e| e.into_inner());
                inner.player.is_some() || inner.starting
            };
            if live {
                self.0.run(Box::new(move |p| p.set_volume(volume as f64)));
            }
        }
        fn stop(&self) {
            // Nothing to stop until it runs.
            if let Some(player) = self
                .0
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .player
                .clone()
            {
                player.stop();
            }
        }
        fn can(&self) -> PlayerCan {
            // The page jumps exactly and reports its time 4 times a second; it cannot change
            // the speed or the pitch.
            PlayerCan {
                seek: true,
                exact_time: true,
                rate: false,
                pitch: false,
                // What the page last said of its volume.
                volume: crate::ui::apple_music::VOLUME_APPLIED
                    .load(std::sync::atomic::Ordering::Relaxed),
            }
        }
    }
}
