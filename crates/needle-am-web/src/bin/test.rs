//! Test program for the hidden Apple Music player.
//!
//! `needle-am-web-test --check`  no window, no sound, no sign-in: loads Apple's script with the
//!                               developer token and checks what an unsigned player does.
//! `needle-am-web-test --owner`  a small window with six buttons, for the owner's own Apple
//!                               account: proves a full song plays past 30 seconds. Sound plays.
//!
//! Both read the developer token at run time from `%USERPROFILE%\.needle-musickit\dev-token.txt`
//! (or `--token-file <path>`). It is never printed.
//! `--song <id>` picks the catalogue song (default: Queen, Bohemian Rhapsody, 5:54).

#[cfg(not(windows))]
fn main() {
    eprintln!("needle-am-web-test runs on Windows only.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    std::process::exit(app::main());
}

#[cfg(windows)]
mod app {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    use needle_am_web::{
        Configure, ErrorCode, Event, Options, PlayState, Player, Secret, SongKind,
    };
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_PUSHBUTTON, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW,
        GetMessageW, HMENU, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW,
        SetTimer, SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_COMMAND, WM_DESTROY, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX,
        WS_OVERLAPPED, WS_SYSMENU, WS_VISIBLE,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    const DEFAULT_SONG: &str = "6781024437";

    pub fn main() -> i32 {
        let args: Vec<String> = std::env::args().collect();
        let value = |name: &str| {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        let song = value("--song").unwrap_or_else(|| DEFAULT_SONG.into());
        let token_file = value("--token-file")
            .map(PathBuf::from)
            .unwrap_or_else(default_token_file);
        let check = args.iter().any(|a| a == "--check");
        let owner = args.iter().any(|a| a == "--owner");
        if check == owner {
            eprintln!(
                "Use one of: --check (no window, no sound) or --owner (window, sound, your sign-in)."
            );
            return 64;
        }
        let token = match std::fs::read_to_string(&token_file) {
            Ok(t) if !t.trim().is_empty() => Secret::new(t.trim()),
            Ok(_) => {
                eprintln!(
                    "The developer token file is empty: {}. Stop.",
                    token_file.display()
                );
                return 1;
            }
            Err(_) => {
                eprintln!(
                    "The developer token file is missing: {}. Stop.",
                    token_file.display()
                );
                return 1;
            }
        };
        if check {
            run_check(token, &song)
        } else {
            run_owner(token, &song)
        }
    }

    fn default_token_file() -> PathBuf {
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join(".needle-musickit").join("dev-token.txt")
    }

    fn data_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("needle-am-web").join(name)
    }

    fn configure(token: Secret) -> Configure {
        Configure {
            developer_token: token,
            user_token: None,
            storefront: None,
            app_name: "Needle".into(),
            app_build: env!("CARGO_PKG_VERSION").into(),
        }
    }

    /// Prints an event with no secret in it.
    fn describe(ev: &Event) -> String {
        match ev {
            Event::Authorized { storefront, .. } => {
                format!("authorized (storefront {storefront}; user token kept hidden)")
            }
            other => format!("{other:?}"),
        }
    }

    // ---------------------------------------------------------------------------------------
    // --check
    // ---------------------------------------------------------------------------------------

    fn run_check(token: Secret, song: &str) -> i32 {
        let started = Instant::now();
        let ms = || started.elapsed().as_millis();
        println!("== needle-am-web --check: hidden, muted, no sign-in ==");
        let options = Options {
            data_dir: data_dir("check"),
            muted: true,
            sign_in_window: false,
            devtools: false,
        };
        println!("Data folder: {}", options.data_dir.display());
        let (player, events) = match Player::start(options) {
            Ok(p) => p,
            Err(e) => {
                println!("FAILED: {e}");
                return 1;
            }
        };
        println!(
            "[{:>5} ms] web view made, page asked for ({})",
            ms(),
            needle_am_web::PAGE_URL
        );
        player.configure(configure(token));

        // 1. The page loads and Apple's script configures.
        let ready = wait(&events, Duration::from_secs(40), |ev| {
            println!("[{:>5} ms] {}", ms(), describe(ev));
            matches!(ev, Event::Ready { .. } | Event::Error { .. })
        });
        let Some(Event::Ready {
            key_system,
            music_kit_version,
            ..
        }) = ready
        else {
            println!("FAILED: no ready from the page");
            return 1;
        };
        println!("  Apple's script loaded from Apple's server: MusicKit {music_kit_version}");
        println!(
            "  key system MusicKit chose: {}",
            if key_system.is_empty() {
                "none"
            } else {
                &key_system
            }
        );
        print_memory("hidden player, page ready, nothing loaded");

        // 2. An unsigned load + play: the page refuses with not-signed-in.
        player.set_volume(0.0);
        println!(
            "\n[{:>5} ms] unsigned load + play of catalogue song {song}",
            ms()
        );
        player.load(song, SongKind::Song, None);
        player.play();
        let mut errors = Vec::new();
        let _ = wait(&events, Duration::from_secs(15), |ev| {
            println!("[{:>5} ms] {}", ms(), describe(ev));
            if let Event::Error { code, .. } = ev {
                errors.push(*code);
            }
            errors.len() >= 2
        });
        let refused = errors.iter().all(|c| *c == ErrorCode::NotSignedIn) && !errors.is_empty();
        println!(
            "  result: {}",
            if refused {
                "not-signed-in (for the load and for the play)"
            } else {
                "NOT as expected"
            }
        );

        // 3. What Apple itself does unsigned: allow a preview. Muted web view, volume 0; once
        //    it plays, volume 0.5 is asked for (still muted) and read back, then a stop.
        println!(
            "\n[{:>5} ms] the same song with previews allowed (web view muted, volume 0)",
            ms()
        );
        player.set_volume(0.0);
        player.load_allowing_preview(song, SongKind::Song, None);
        player.play();
        let mut outcome = String::from("no answer within 25 s");
        let mut stop_sent_at = None;
        let mut volume_asked_at: Option<Instant> = None;
        let mut volume_result = String::from("volume: no answer");
        let _ = wait(&events, Duration::from_secs(25), |ev| {
            println!("[{:>5} ms] {}", ms(), describe(ev));
            match ev {
                Event::State {
                    state: PlayState::Playing,
                    preview,
                    ..
                } if volume_asked_at.is_none() => {
                    // The web view stays muted: nothing is heard.
                    player.set_volume(0.5);
                    volume_asked_at = Some(Instant::now());
                    outcome = format!(
                        "Apple played it (preview flag {:?}); volume 0.5 asked (muted)",
                        preview
                    );
                    false
                }
                Event::Time {
                    duration,
                    volume,
                    volume_applied,
                    ..
                } if stop_sent_at.is_none()
                    && volume_asked_at
                        .is_some_and(|t| t.elapsed() >= Duration::from_millis(300)) =>
                {
                    volume_result = match (volume, volume_applied) {
                        (Some(v), Some(a)) => format!("volume in force {v:.3}, applied {a}"),
                        _ => "volume: the page did not tell".into(),
                    };
                    player.stop();
                    stop_sent_at = Some(ms());
                    outcome.push_str("; stop sent");
                    if *duration > 0.0 {
                        outcome.push_str(&format!("; Apple's duration for it: {duration:.1} s"));
                    }
                    true
                }
                Event::State {
                    state: PlayState::Failed,
                    reason,
                    ..
                } => {
                    outcome = format!("failed: {reason:?}");
                    false
                }
                Event::Error {
                    code,
                    plain,
                    detail,
                } => {
                    outcome = format!(
                        "error {code:?}: {plain} ({})",
                        detail.as_deref().unwrap_or("-")
                    );
                    true
                }
                _ => false,
            }
        });
        if stop_sent_at.is_some() {
            // Let the stop land, then make sure no more time messages come.
            let quiet = wait(&events, Duration::from_millis(1500), |ev| {
                println!("[{:>5} ms] after stop: {}", ms(), describe(ev));
                matches!(ev, Event::Time { .. })
            });
            outcome.push_str(if quiet.is_none() {
                "; quiet after stop"
            } else {
                "; STILL SENDING TIME after stop"
            });
        }
        println!("  result: {outcome}");
        if volume_asked_at.is_some() {
            println!("  volume step: {volume_result}");
        }
        print_memory("hidden player, after the preview test");

        drop(player);
        println!(
            "\nDone in {:.1} s. Player closed.",
            started.elapsed().as_secs_f64()
        );
        0
    }

    /// Reads events until `done` says so or the time is up. Returns the last event read.
    fn wait(
        events: &Receiver<Event>,
        limit: Duration,
        mut done: impl FnMut(&Event) -> bool,
    ) -> Option<Event> {
        let end = Instant::now() + limit;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match events.recv_timeout(left) {
                Ok(ev) => {
                    if done(&ev) {
                        return Some(ev);
                    }
                }
                Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => {
                    return None;
                }
            }
        }
    }

    /// Working set and private bytes of this process and every process under it.
    fn print_memory(label: &str) {
        let me = std::process::id();
        let mut procs: Vec<(u32, u32, String)> = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return;
            };
            let mut e = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                    procs.push((
                        e.th32ProcessID,
                        e.th32ParentProcessID,
                        String::from_utf16_lossy(&e.szExeFile[..end]),
                    ));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        let mut tree = vec![me];
        let mut i = 0;
        while i < tree.len() {
            let parent = tree[i];
            for (pid, ppid, _) in &procs {
                if *ppid == parent && !tree.contains(pid) {
                    tree.push(*pid);
                }
            }
            i += 1;
        }
        let (mut ws_all, mut private_all) = (0usize, 0usize);
        println!("\n[memory] {label}");
        for pid in &tree {
            let name = procs
                .iter()
                .find(|p| p.0 == *pid)
                .map(|p| p.2.clone())
                .unwrap_or_default();
            let (ws, private) = memory_of(*pid);
            ws_all += ws;
            private_all += private;
            println!(
                "  {:>7.1} MB working set {:>7.1} MB private  {name}",
                mb(ws),
                mb(private)
            );
        }
        println!(
            "  total: {} processes, {:.1} MB private bytes ({:.1} MB working set, which counts shared pages once per process)",
            tree.len(),
            mb(private_all),
            mb(ws_all)
        );
    }

    fn mb(b: usize) -> f64 {
        b as f64 / 1_048_576.0
    }

    fn memory_of(pid: u32) -> (usize, usize) {
        unsafe {
            let Ok(h): Result<HANDLE, _> = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                false,
                pid,
            ) else {
                return (0, 0);
            };
            let mut c = PROCESS_MEMORY_COUNTERS {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                ..Default::default()
            };
            let ok = K32GetProcessMemoryInfo(h, &mut c, c.cb).as_bool();
            let _ = CloseHandle(h);
            if ok {
                (c.WorkingSetSize, c.PagefileUsage)
            } else {
                (0, 0)
            }
        }
    }

    // ---------------------------------------------------------------------------------------
    // --owner
    // ---------------------------------------------------------------------------------------

    const BUTTONS: [(i32, PCWSTR); 6] = [
        (1, w!("Sign in")),
        (2, w!("Play one song")),
        (3, w!("Pause")),
        (4, w!("Seek to 1:00")),
        (5, w!("Sign out")),
        (6, w!("Volume 50%")),
    ];

    thread_local! {
        static CLICKS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    }

    #[derive(Default)]
    struct Shown {
        state: String,
        position: f64,
        duration: f64,
        preview: bool,
        signed_in: Option<bool>,
        error: String,
        volume: Option<(f64, bool)>,
    }

    impl Shown {
        fn line(&self) -> String {
            let signed = match self.signed_in {
                Some(true) => "yes",
                Some(false) => "no",
                None => "starting",
            };
            let volume = match self.volume {
                Some((v, true)) => format!("{:.0}%", v * 100.0),
                Some((v, false)) => format!("{:.0}% (NOT the asked volume)", v * 100.0),
                None => "-".into(),
            };
            format!(
                "Signed in: {signed}   State: {}{}   Time: {} / {}   Volume in force: {volume}   Last error: {}",
                if self.state.is_empty() {
                    "-"
                } else {
                    &self.state
                },
                if self.preview { " (PREVIEW)" } else { "" },
                clock(self.position),
                clock(self.duration),
                if self.error.is_empty() {
                    "none"
                } else {
                    &self.error
                },
            )
        }
    }

    fn clock(s: f64) -> String {
        let s = s.max(0.0) as u64;
        format!("{}:{:02}", s / 60, s % 60)
    }

    fn run_owner(token: Secret, song: &str) -> i32 {
        println!("== needle-am-web --owner: sound plays; sign in with your own Apple account ==");
        let options = Options {
            data_dir: data_dir("owner"),
            muted: false,
            sign_in_window: true,
            devtools: true,
        };
        println!(
            "Data folder (delete it to forget Apple's copy of the sign-in): {}",
            options.data_dir.display()
        );
        println!("Song: {song}. Close the window to quit.");
        let (player, events) = match Player::start(options) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("FAILED: {e}");
                return 1;
            }
        };
        player.configure(configure(token));

        let (hwnd, label) = match make_owner_window() {
            Ok(v) => v,
            Err(e) => {
                eprintln!("FAILED: window: {e}");
                return 1;
            }
        };
        let mut shown = Shown::default();
        let mut last_text = String::new();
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
            for id in CLICKS.with(|c| std::mem::take(&mut *c.borrow_mut())) {
                match id {
                    1 => player.authorize(),
                    2 => {
                        shown.error.clear();
                        player.load(song, SongKind::Song, None);
                        player.play();
                    }
                    3 => player.pause(),
                    4 => player.seek(60.0),
                    5 => player.unauthorize(),
                    6 => player.set_volume(0.5),
                    _ => {}
                }
            }
            while let Ok(ev) = events.try_recv() {
                if !matches!(ev, Event::Time { .. }) {
                    println!("{}", describe(&ev));
                }
                match ev {
                    Event::Ready { authorized, .. } => shown.signed_in = Some(authorized),
                    Event::Authorized { .. } => shown.signed_in = Some(true),
                    Event::SignedOut => shown.signed_in = Some(false),
                    Event::State {
                        state,
                        preview,
                        volume,
                        volume_applied,
                        ..
                    } => {
                        shown.state = format!("{state:?}").to_lowercase();
                        if let Some(p) = preview {
                            shown.preview = p;
                        }
                        if let (Some(v), Some(a)) = (volume, volume_applied) {
                            shown.volume = Some((v, a));
                        }
                    }
                    Event::Time {
                        position,
                        duration,
                        volume,
                        volume_applied,
                    } => {
                        shown.position = position;
                        shown.duration = duration;
                        if let (Some(v), Some(a)) = (volume, volume_applied) {
                            shown.volume = Some((v, a));
                        }
                    }
                    Event::Error {
                        code,
                        plain,
                        detail,
                    } => {
                        shown.error =
                            format!("{plain} ({code:?}, {})", detail.as_deref().unwrap_or("-"));
                    }
                    Event::HostError(e) => shown.error = format!("host: {e}"),
                    _ => {}
                }
            }
            let text = shown.line();
            if text != last_text {
                unsafe {
                    let _ = SetWindowTextW(label, &HSTRING::from(text.as_str()));
                }
                last_text = text;
            }
        }
        let _ = hwnd;
        drop(player);
        0
    }

    fn make_owner_window() -> windows::core::Result<(HWND, HWND)> {
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(owner_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _),
                lpszClassName: w!("NeedleAmWebOwnerTest"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("NeedleAmWebOwnerTest"),
                w!("Needle: Apple Music owner test"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                830,
                170,
                None,
                None,
                Some(instance),
                None,
            )?;
            for (i, (id, text)) in BUTTONS.iter().enumerate() {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    *text,
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                    12 + (i as i32) * 132,
                    14,
                    124,
                    34,
                    Some(hwnd),
                    Some(HMENU(*id as usize as *mut _)),
                    Some(instance),
                    None,
                )?;
            }
            let label = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Starting..."),
                WS_CHILD | WS_VISIBLE, // SS_LEFT is 0
                12,
                62,
                790,
                54,
                Some(hwnd),
                None,
                Some(instance),
                None,
            )?;
            // Wakes the loop 10 times a second so the time line moves.
            SetTimer(Some(hwnd), 1, 100, None);
            let _ = ShowWindow(hwnd, SW_SHOW);
            Ok((hwnd, label))
        }
    }

    unsafe extern "system" fn owner_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = (wparam.0 & 0xffff) as i32;
                CLICKS.with(|c| c.borrow_mut().push(id));
                LRESULT(0)
            }
            WM_TIMER => LRESULT(0),
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }
}
