use super::{
    AppView, pal,
    widgets::{artwork, faint, glyph},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Root,
    slider::{Slider, SliderEvent, SliderState},
};
use needle_core::{audio::Command, model::format_duration};

pub const COMPACT: Size<Pixels> = Size {
    width: px(360.),
    height: px(196.),
};
/// The cover view: the cover fills the mini player, the song and the controls over it.
pub const ART: Size<Pixels> = Size {
    width: px(360.),
    height: px(400.),
};
pub const EXPANDED: Size<Pixels> = Size {
    width: px(360.),
    height: px(640.),
};
/// The cover view with the lyrics or Up next open: the blurred cover fills the window as its
/// colour, a small cover with the song at the top, the list, the controls at the bottom.
pub const ART_EXPANDED: Size<Pixels> = Size {
    width: px(360.),
    height: px(720.),
};

/// The window size for `inside`: on Linux, where Needle draws its own frame, the window also
/// holds the frame's shadow around it.
fn window_size(inside: Size<Pixels>, window: Option<&Window>) -> Size<Pixels> {
    let edges = match window {
        Some(window) => gpui_component::window_paddings(window),
        // Before the window exists: the shadow gpui-component draws on Linux.
        None if cfg!(target_os = "linux") => Edges::all(px(12.)),
        None => Edges::all(px(0.)),
    };
    size(
        inside.width + edges.left + edges.right,
        inside.height + edges.top + edges.bottom,
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Next,
    Lyrics,
    History,
    Signal,
}

/// A small always-available window with the essentials, like Apple Music's mini player.
pub struct MiniView {
    app: WeakEntity<AppView>,
    main: AnyWindowHandle,
    expanded: bool,
    /// The cover view (see `ART`), switched by the button on the cover.
    art: bool,
    tab: Tab,
    pinned: bool,
    /// When the seek bar was last moved by hand: it is not pulled back while the jump lands.
    seek_moved: Option<std::time::Instant>,
    /// The seek bar is held: silent, and where to jump when it is let go.
    seek_held: bool,
    /// Where a held seek bar was left, and for which song.
    seek_to: Option<(String, f64)>,
    /// The cover view: when the cover was pressed (a long press switches the view).
    press: Option<std::time::Instant>,
    /// Linux: the title strip was pressed; moving the pointer now starts a window move.
    drag_armed: bool,
    glass_applied: Option<(super::glass::Material, bool)>,
    /// The mini player's own sliders. Sharing the main window's would mix up their sizes, so
    /// the thumb and the filled part drift apart when both windows are open.
    seek: Entity<SliderState>,
    volume: Entity<SliderState>,
    _observe: Option<Subscription>,
    _sliders: Vec<Subscription>,
}

impl AppView {
    pub(super) fn open_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.mini
            && handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
        {
            window.minimize_window();
            return;
        }
        let app = cx.entity();
        let main = window.window_handle();
        // Open after this update finishes: the new window's first frame reads this view.
        cx.defer(move |cx| {
            let bounds = Bounds::centered(None, window_size(COMPACT, None), cx);
            // Debug builds, for test copies: NEEDLE_TEST_QUIET keeps the mini player off the
            // screens too, with no focus and no taskbar button.
            #[cfg(debug_assertions)]
            let quiet = std::env::var_os("NEEDLE_TEST_QUIET").is_some();
            #[cfg(not(debug_assertions))]
            let quiet = false;
            let bounds = if quiet {
                Bounds::new(point(px(-6000.), px(-5000.)), bounds.size)
            } else {
                bounds
            };
            let options = WindowOptions {
                focus: !quiet,
                kind: if quiet {
                    WindowKind::PopUp
                } else {
                    WindowKind::Normal
                },
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Needle mini player".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: Some(size(px(300.), px(140.))),
                // The mini player sizes itself: compact, or expanded with a list.
                is_resizable: false,
                window_decorations: cfg!(target_os = "linux").then_some(WindowDecorations::Client),
                app_id: Some(super::APP_ID.into()),
                ..Default::default()
            };
            let weak = app.downgrade();
            let opened = cx.open_window(options, |window, cx| {
                window.set_window_title("Needle mini player");
                let view = cx.new(|cx| {
                    let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.));
                    let volume = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.01));
                    let sliders = vec![
                        cx.subscribe(&seek, |this: &mut MiniView, _, event: &SliderEvent, cx| {
                            let SliderEvent::Change(value) = event;
                            this.seek_moved = Some(std::time::Instant::now());
                            let Some(app) = this.app.upgrade() else {
                                return;
                            };
                            let a = app.read(cx);
                            if let Some(item) = &a.playback.current {
                                let to = value.start() as f64 / 1000.0 * item.track.duration;
                                // Held: the jump waits for the bar to be let go.
                                if this.seek_held {
                                    this.seek_to = Some((item.track.id.clone(), to));
                                } else {
                                    a.player.send(Command::Seek(to));
                                }
                            }
                        }),
                        cx.subscribe(
                            &volume,
                            |this: &mut MiniView, _, event: &SliderEvent, cx| {
                                let SliderEvent::Change(value) = event;
                                let volume = super::widgets::volume_gain(value.start());
                                if let Some(app) = this.app.upgrade() {
                                    app.read(cx).player.send(Command::Volume(volume));
                                }
                            },
                        ),
                    ];
                    MiniView {
                        seek,
                        volume,
                        _sliders: sliders,
                        _observe: Some(cx.observe(&app, |_, _, cx| cx.notify())),
                        app: weak.clone(),
                        main,
                        expanded: false,
                        art: false,
                        tab: Tab::Next,
                        pinned: false,
                        drag_armed: false,
                        press: None,
                        seek_moved: None,
                        seek_held: false,
                        seek_to: None,
                        glass_applied: None,
                    }
                });
                #[cfg(debug_assertions)]
                show_for_pictures(&view, window, cx);
                cx.new(|cx| Root::new(view, window, cx))
            });
            match opened {
                Ok(handle) => {
                    app.update(cx, |this, _| this.mini = Some(handle.into()));
                    let _ = main.update(cx, |_, window, _| window.minimize_window());
                }
                Err(e) => app.update(cx, |this, cx| {
                    this.fail(format!("The mini player could not open: {e:#}"));
                    cx.notify();
                }),
            }
        });
    }
}

/// Whether this system lets Needle keep a window above others: Windows, and X11 on Linux
/// (Wayland has no common way for an app to ask).
fn can_stay_on_top(window: &Window) -> bool {
    #[cfg(target_os = "linux")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        HasWindowHandle::window_handle(window).is_ok_and(|handle| {
            matches!(
                handle.as_raw(),
                RawWindowHandle::Xcb(_) | RawWindowHandle::Xlib(_)
            )
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        cfg!(windows)
    }
}

/// Keep a window above others (Windows, and X11 on Linux).
pub(super) fn set_topmost(window: &Window, on: bool) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        };
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            unsafe {
                SetWindowPos(
                    win32.hwnd.get() as _,
                    if on { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let id = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
            Ok(RawWindowHandle::Xlib(h)) => h.window as u32,
            _ => return,
        };
        let _ = x11_above(id, on);
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = (window, on);
}

/// Ask the X11 window manager to keep window `id` above others, the way `wmctrl -b add,above`
/// does: a _NET_WM_STATE message to the root window.
#[cfg(target_os = "linux")]
fn x11_above(id: u32, on: bool) -> anyhow::Result<()> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask},
    };
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let atom = |name: &[u8]| -> anyhow::Result<u32> {
        Ok(connection.intern_atom(false, name)?.reply()?.atom)
    };
    let (state, above) = (atom(b"_NET_WM_STATE")?, atom(b"_NET_WM_STATE_ABOVE")?);
    // 1 adds the state, 0 removes it; 1 again says a normal application asks.
    let event = ClientMessageEvent::new(32, id, state, [u32::from(on), above, 0, 1, 0]);
    connection.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?;
    connection.flush()?;
    Ok(())
}

/// After growing, move the window up so it stays inside the screen's work area (Windows only).
fn keep_on_screen(window: &Window, grow: f32) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::{
            Foundation::RECT,
            Graphics::Gdi::{
                GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
            },
            UI::WindowsAndMessaging::{GetWindowRect, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos},
        };
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(win32) = handle.as_raw()
        {
            let hwnd = win32.hwnd.get() as _;
            unsafe {
                let mut rect: RECT = std::mem::zeroed();
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetWindowRect(hwnd, &mut rect) == 0
                    || GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info)
                        == 0
                {
                    return;
                }
                // The resize has not happened yet, so measure with the height it is growing by.
                let grow = (grow * window.scale_factor()) as i32;
                let overflow = rect.bottom + grow - info.rcWork.bottom;
                if overflow > 0 {
                    let top = (rect.top - overflow).max(info.rcWork.top);
                    SetWindowPos(
                        hwnd,
                        0 as _,
                        rect.left,
                        top,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (window, grow);
}

/// Debug builds, for pictures: NEEDLE_SHOW_MINI=cycle shows the three sizes in turn, 3 s each
/// (the small bar, with lyrics, the cover view), then stays on the small bar.
#[cfg(debug_assertions)]
fn show_for_pictures(view: &Entity<MiniView>, window: &mut Window, cx: &mut App) {
    if std::env::var("NEEDLE_SHOW_MINI").ok().as_deref() != Some("cycle") {
        return;
    }
    let view = view.downgrade();
    window
        .spawn(cx, async move |cx| {
            for step in 0..3 {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(3))
                    .await;
                let _ = view.update_in(cx, |v, window, cx| {
                    match step {
                        0 => v.toggle(Tab::Lyrics, window),
                        1 => v.set_art(true, window),
                        _ => v.set_art(false, window),
                    }
                    cx.notify();
                });
            }
        })
        .detach();
}

impl MiniView {
    fn back_to_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main.update(cx, |_, main, _| main.activate_window());
        if let Some(app) = self.app.upgrade() {
            app.update(cx, |this, _| this.mini = None);
        }
        window.remove_window();
    }
    fn send(&self, command: Command, cx: &mut Context<Self>) {
        if let Some(app) = self.app.upgrade() {
            app.read(cx).player.send(command);
        }
    }
}

// The seek bar's style is drawn by the main window's code for the mini player, without the
// main window's own slider (the mini player has its own over it).
thread_local! {
    static PAINT_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the seek bar is being drawn for the mini player (see `PAINT_ONLY`).
pub(super) fn seek_paint_only() -> bool {
    PAINT_ONLY.with(std::cell::Cell::get)
}

/// A tooltip for an icon-only button.
fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| gpui_component::tooltip::Tooltip::new(text).build(window, cx)
}

/// A round button of the big player's glass, `size` across. It takes its own press (in the
/// title strip, Windows would take it as a drag).
fn glass_button(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    lit: bool,
    size: f32,
    cx: &App,
) -> Stateful<Div> {
    let p = pal(cx);
    // The cover view's palette has white for its accent: a lit button is filled white there.
    let solid = lit && p.accent == gpui::white();
    super::big_card::big_glass(div(), size / 2., cx)
        .when(solid, |el| el.bg(gpui::white().opacity(0.92)))
        .id(id)
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .occlude()
        .hover(|s| s.opacity(0.86))
        .active(move |s| super::glass::press_round(s, size))
        .child(glyph(icon).size(px(size * 0.5)).text_color(if solid {
            p.accent_ink
        } else if lit {
            p.accent
        } else {
            p.ink
        }))
        .tooltip(tip(label))
}

/// The palette for the cover view: white words and parts over the cover's dark colour `tone`.
fn cover_palette(p: &super::theme::Palette, tone: Hsla) -> super::theme::Palette {
    let w = gpui::white();
    super::theme::Palette {
        dark: true,
        chrome: tone,
        back: tone,
        canvas: tone,
        raised: w.opacity(0.08),
        raised_hover: w.opacity(0.12),
        line: w.opacity(0.14),
        line_soft: w.opacity(0.08),
        ink: w,
        ink_2: w.opacity(0.72),
        ink_3: w.opacity(0.5),
        accent: w,
        accent_ink: tone,
        accent_soft: w.opacity(0.16),
        selection: w.opacity(0.2),
        ..*p
    }
}

/// A plain round icon button (Previous, Next), as the big player's main buttons.
fn plain_button(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    cx: &App,
) -> Stateful<Div> {
    let p = pal(cx);
    div()
        .id(id)
        .size(px(36.))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(super::glass::hover_fill(&p)))
        .active(|s| s.bg(super::glass::active_fill(&p)))
        .child(glyph(icon).size(px(22.)).text_color(p.ink))
        .tooltip(tip(label))
}

/// What the mini player reads from the app for one frame.
struct Now {
    current: Option<needle_core::audio::QueueItem>,
    position: f64,
    volume: f32,
    /// The blurred cover and how strongly it may show; the cover's own colour.
    blur: Option<(std::path::PathBuf, f32)>,
    vivid: Option<Hsla>,
    material: super::glass::Material,
    style: String,
    format_chip: bool,
    /// The cover view's own look, whether or not colour from the music is on: the blurred
    /// cover and the cover's colour.
    cover_blur: Option<std::path::PathBuf>,
    cover_tone: Option<Hsla>,
    /// The song playing is a favorite.
    favorite: bool,
}

impl Render for MiniView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let Some(app) = self.app.upgrade() else {
            window.remove_window();
            return div().into_any_element();
        };
        let art = self.art;
        let now = app.update(cx, |a, _| {
            a.load_big_options();
            // Measured on first use, so the cover view has its colour with colour from the
            // music off too.
            let cover_look = art
                .then(|| {
                    a.playback
                        .current
                        .as_ref()
                        .and_then(|c| c.track.artwork.clone())
                })
                .flatten()
                .and_then(|path| a.look(&path));
            let favorite = a.playback.current.as_ref().is_some_and(|c| {
                a.tracks
                    .iter()
                    .find(|t| t.id == c.track.id)
                    .map_or(c.track.rating, |t| t.rating)
                    >= 4
            });
            let look = a
                .settings
                .music_colors
                .then(|| {
                    a.playback
                        .current
                        .as_ref()
                        .and_then(|c| c.track.artwork.as_ref())
                })
                .flatten()
                .and_then(|art| a.cached_look(art));
            Now {
                current: a.playback.current.clone(),
                position: a.playback.position,
                volume: a.playback.volume,
                blur: look
                    .as_ref()
                    .and_then(|l| l.blur.clone().map(|b| (b, l.strength(p.dark)))),
                vivid: look.as_ref().map(|l| l.vivid),
                material: a.material(),
                style: a.big_opts.style().to_string(),
                format_chip: a.big_opts.format_chip,
                cover_blur: cover_look.as_ref().and_then(|l| l.blur.clone()),
                cover_tone: cover_look.as_ref().map(|l| l.vivid),
                favorite,
            }
        });
        // Follow playback, changing the sliders only when they are off, so a frame is not
        // redrawn for nothing.
        let seek_value = match &now.current {
            Some(item) if item.track.duration > 0.0 => {
                (now.position / item.track.duration * 1000.0) as f32
            }
            _ => 0.,
        };
        let dragging = self.seek_held
            || self
                .seek_moved
                .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(600));
        if !dragging && (self.seek.read(cx).value().start() - seek_value).abs() > 0.5 {
            self.seek
                .update(cx, |s, cx| s.set_value(seek_value, window, cx));
        }
        let place = super::widgets::volume_place(now.volume);
        if (self.volume.read(cx).value().start() - place).abs() > 0.001 {
            let volume = place;
            self.volume
                .update(cx, |s, cx| s.set_value(volume, window, cx));
        }
        if self.expanded
            && self.tab == Tab::Lyrics
            && app.update(cx, |a, cx| a.glide_mini_lyrics(cx))
        {
            window.request_animation_frame();
        }
        if self.glass_applied != Some((now.material, p.dark)) {
            super::glass::apply(window, now.material, p.dark);
            self.glass_applied = Some((now.material, p.dark));
        }
        // No macOS glass region: on Windows the system's glass is behind the whole window
        // (`glass::apply`), and the body below lets it show (`glass::window_glass`).
        window.set_glass_region("mini", None);
        // The owner: "the mini player should also get the glass treatment". With a see-through
        // material the body is glass over the desktop: the cover's tone as a tint, half
        // see-through at the top and more solid under the words; else the solid backdrop.
        let glass_body = super::glass::window_glass(now.material);
        // The big player's backdrop: the cover's own tone at the top into the page's colour,
        // the blurred cover over it, under a veil so the parts always sit on a calm surface.
        let tone = match now.vivid {
            Some(c) if p.dark => hsla(c.h, (c.s * 0.8).min(0.45), 0.2, 1.),
            Some(c) => hsla(c.h, (c.s * 0.7).min(0.4), 0.86, 1.),
            None => p.raised,
        };
        let height = f32::from(window.viewport_size().height);
        let track = now.current.as_ref().map(|c| c.track.clone());
        // The cover view: everything is drawn in white over the cover's own dark colour, so
        // the parts read on any picture. The palette is swapped for this window's frame only.
        if self.art {
            let real = p;
            let dark_tone = now.cover_tone.map_or(hsla(0., 0., 0.08, 1.), |c| {
                hsla(c.h, (c.s * 0.8).min(0.5), 0.1, 1.)
            });
            cx.set_global(cover_palette(&real, dark_tone));
            let body = self.cover_body(&now, &app, track.as_ref(), dark_tone, height, window, cx);
            cx.set_global(real);
            return body;
        }
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            // A held seek bar is let go wherever the button comes up.
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, cx| {
                if event.button == MouseButton::Left {
                    this.release_seek(cx)
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release_seek(cx)),
            )
            .when(!glass_body, |el| {
                el.bg(linear_gradient(
                    180.,
                    linear_color_stop(tone, 0.),
                    linear_color_stop(p.canvas.opacity(1.), 0.85),
                ))
            })
            .when(glass_body, |el| {
                let (top, words) = if p.dark { (0.5, 0.74) } else { (0.55, 0.8) };
                el.bg(linear_gradient(
                    180.,
                    linear_color_stop(tone.opacity(top), 0.),
                    linear_color_stop(p.canvas.opacity(words), 0.4),
                ))
            })
            .text_color(p.ink)
            .flex()
            .flex_col()
            // The glass body: no blurred cover and no veil over it (they would hide the glass).
            .when_some(
                now.blur.clone().filter(|_| !glass_body),
                |el, (blur, fit)| {
                    el.child(
                        img(blur)
                            .absolute()
                            .top(px(-30.))
                            .left(px(-36.))
                            .w(px(432.))
                            .h(px(height + 60.))
                            .object_fit(ObjectFit::Cover)
                            .opacity(if p.dark { 0.85 } else { 0.55 } * fit),
                    )
                },
            )
            .when(!glass_body, |el| {
                el.child(div().absolute().inset_0().bg(linear_gradient(
                    180.,
                    linear_color_stop(p.canvas.opacity(0.25), 0.),
                    linear_color_stop(p.canvas.opacity(0.8), 1.),
                )))
            })
            .child(self.top_strip(window, cx))
            .child(self.song_row(track.as_ref(), cx))
            .child(self.seek_row(&now, &app, cx))
            .child(self.controls_row(&now, &app, cx))
            .when(self.expanded, |el| el.child(self.list(&app, cx)))
            .into_any_element()
    }
}

impl MiniView {
    /// The title strip (it moves the window): Lyrics and Up next at the left, round glass
    /// buttons; at the right one glass pill of the window's own: keep on top, back to the full
    /// window, minimise, close (red under the mouse).
    fn top_strip(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        const H: f32 = 30.;
        let tab = self.tab;
        let window_button =
            |id: &'static str, icon: &'static str, label: &'static str, lit: bool| {
                div()
                    .id(id)
                    .w(px(32.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    // Close turns red under the mouse (one hover style for each button).
                    .map(|el| {
                        if id == "mini-close" {
                            el.hover(|s| {
                                s.bg(hsla(356. / 360., 0.86, 0.5, 1.))
                                    .text_color(gpui::white())
                            })
                        } else {
                            el.hover(|s| s.bg(super::glass::hover_fill(&p)))
                        }
                    })
                    .active(|s| s.bg(super::glass::active_fill(&p)))
                    .child(
                        glyph(icon)
                            .size(px(14.))
                            .text_color(if lit { p.accent } else { p.ink }),
                    )
                    .tooltip(tip(label))
            };
        let pin = can_stay_on_top(window).then(|| {
            window_button(
                "mini-pin",
                if self.pinned { "pin-fill" } else { "pin" },
                "Keep on top",
                self.pinned,
            )
            .rounded_l(px(H / 2.))
            .on_click(cx.listener(|this, _, window, cx| {
                this.pinned = !this.pinned;
                set_topmost(window, this.pinned);
                cx.notify();
            }))
        });
        let first_round = pin.is_none();
        div()
            .id("mini-title")
            .h(px(46.))
            .flex_shrink_0()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .window_control_area(WindowControlArea::Drag)
            // Linux has no drag area: press, then move, to move the window (so the buttons
            // here still take clicks).
            .when(cfg!(target_os = "linux"), |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.drag_armed = true),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.drag_armed = false),
                )
                .on_mouse_move(cx.listener(|this, _, window, _| {
                    if this.drag_armed {
                        this.drag_armed = false;
                        window.start_window_move();
                    }
                }))
            })
            .child(
                glass_button(
                    "mini-lyrics",
                    "lyrics",
                    "Lyrics",
                    self.expanded && tab == Tab::Lyrics,
                    H,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle(Tab::Lyrics, window);
                    cx.notify();
                })),
            )
            .child(
                glass_button(
                    "mini-queue",
                    "queue",
                    "Playing next and history",
                    self.expanded && tab != Tab::Lyrics,
                    H,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle(Tab::Next, window);
                    cx.notify();
                })),
            )
            .child(div().flex_1())
            .child(
                super::big_card::big_glass(div(), H / 2., cx)
                    .id("mini-window-pill")
                    .h(px(H))
                    .flex()
                    .items_center()
                    .occlude()
                    .children(pin)
                    .child(
                        window_button("mini-full", "expand", "Back to the full window", false)
                            .when(first_round, |el| el.rounded_l(px(H / 2.)))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.back_to_main(window, cx)),
                            ),
                    )
                    .child(
                        window_button("mini-min", "minus", "Minimize", false)
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                    .child(
                        window_button("mini-close", "close", "Close the mini player", false)
                            .rounded_r(px(H / 2.))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.back_to_main(window, cx)),
                            ),
                    ),
            )
    }

    /// The song: its cover (a press opens the big player; a button on it switches to the
    /// cover view), the bold title with the "Video" sign before it as in the bar, and "artist
    /// — album" under it. In the cover view the cover is the window: the words, and the switch
    /// back while the pointer is over the window.
    fn song_row(&self, track: Option<&needle_core::model::Track>, cx: &mut Context<Self>) -> Div {
        div()
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(12.))
            .when(!self.art, |el| {
                el.child(self.small_cover(track, 52., 12., cx))
            })
            .child(self.words(track, if self.art { 21. } else { 16. }, cx))
            .when(self.art, |el| {
                el.child(
                    self.art_button(30., cx)
                        .opacity(0.)
                        .group_hover("mini-window", |s| s.opacity(1.)),
                )
            })
    }

    /// The song's title (`size`, bold, with the "Video" sign) and "artist — album" under it.
    fn words(
        &self,
        track: Option<&needle_core::model::Track>,
        size: f32,
        cx: &App,
    ) -> Stateful<Div> {
        let p = pal(cx);
        let sign = track
            .filter(|t| needle_core::video::is_video(t) && super::video_ui::offered())
            .map(|_| super::video_ui::video_sign(cx));
        div()
            .id("mini-song-info")
            .when_some(track, |el, t| {
                let info = format!(
                    "{} · {}",
                    needle_core::video::shown_title(t),
                    t.display_artist()
                );
                el.tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(info.clone()).build(w, cx)
                })
            })
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .children(sign)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(size))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                track
                                    .map(needle_core::video::shown_title)
                                    .unwrap_or_else(|| "Nothing playing".into()),
                            ),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(if self.art { 13. } else { 12.5 }))
                    .text_color(p.ink_2)
                    .child(
                        track
                            .map(|t| {
                                let artist = t.display_artist();
                                if t.album.is_empty() || t.album.eq_ignore_ascii_case(&t.title) {
                                    artist.to_string()
                                } else {
                                    format!("{artist} — {}", t.album)
                                }
                            })
                            .unwrap_or_default(),
                    ),
            )
    }

    /// The small cover, `size` across: a press opens the big player; the button on it (under
    /// the pointer) switches the cover view.
    fn small_cover(
        &self,
        track: Option<&needle_core::model::Track>,
        size: f32,
        radius: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = pal(cx);
        div()
            .id("mini-art")
            .group("mini-art")
            .relative()
            .flex_shrink_0()
            .cursor_pointer()
            .rounded(px(radius))
            .shadow(vec![BoxShadow {
                color: gpui::black().opacity(if p.dark { 0.4 } else { 0.14 }),
                offset: point(px(0.), px(4.)),
                blur_radius: px(10.),
                spread_radius: px(-2.),
            }])
            .child(
                div()
                    .rounded(px(radius))
                    .overflow_hidden()
                    .child(artwork(track, size, cx)),
            )
            .child(
                self.art_button(24., cx)
                    .absolute()
                    .left(px(3.))
                    .bottom(px(3.))
                    .opacity(0.)
                    .group_hover("mini-art", |s| s.opacity(1.)),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(app) = this.app.upgrade() {
                    app.update(cx, |a, _| a.big = true);
                }
                this.back_to_main(window, cx);
            }))
    }

    /// The seek bar in the listener's style (Settings › Appearance › Seek bar), drawn by the
    /// main window's code with the mini player's own slider over it (silent while held, one
    /// jump when let go); the time played and the time left beside it.
    fn seek_row(&self, now: &Now, app: &Entity<AppView>, cx: &mut Context<Self>) -> Div {
        let current = now.current.as_ref();
        let position = if current.is_some() { now.position } else { 0. };
        let duration = current.map_or(0., |c| c.track.duration);
        let (bar, unknown, painted) = app.update(cx, |a, cx| {
            let unknown = a.length_unknown();
            // The Shape style before the song's shape is known: the plain bar shows.
            let painted = a.settings.seek_style != "shape"
                || a.waveform.as_ref().is_some_and(|(id, _)| {
                    a.playback
                        .current
                        .as_ref()
                        .is_some_and(|c| &c.track.id == id)
                });
            PAINT_ONLY.with(|f| f.set(true));
            let bar = a.wave_seek_bar("mini-seek-paint", true, 24., cx);
            PAINT_ONLY.with(|f| f.set(false));
            (bar, unknown, painted)
        });
        let left = if duration > 0. && !unknown {
            format!("-{}", format_duration((duration - position).max(0.)))
        } else {
            String::new()
        };
        let disabled = current.is_none();
        let slider = div()
            .flex_1()
            .when(!disabled, |el| {
                el.capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.button == MouseButton::Left && !this.seek_held {
                        this.seek_held = true;
                        this.seek_to = None;
                        if let Some(app) = this.app.upgrade() {
                            app.read(cx).player.send(Command::Scrub(true));
                        }
                    }
                }))
            })
            .child(Slider::new(&self.seek).disabled(disabled));
        div()
            .px(px(14.))
            .pt(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                faint(format_duration(position), cx)
                    .text_size(px(11.))
                    .w(px(if duration >= 3600. { 54. } else { 36. })),
            )
            .child(
                div()
                    .flex_1()
                    .h(px(24.))
                    .relative()
                    .flex()
                    .items_center()
                    .child(bar)
                    .when(!unknown, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                // Seen only while the style has nothing to draw yet.
                                .when(painted, |el| el.opacity(0.))
                                .child(slider),
                        )
                    }),
            )
            .child(
                faint(left, cx)
                    .text_size(px(11.))
                    .w(px(if duration >= 3600. { 54. } else { 36. }))
                    .text_right(),
            )
    }

    /// The volume at the left; Previous, Play (in the listener's style: the big player's own
    /// Play) and Next in the middle; the quality badge at the right (Song format).
    fn controls_row(&self, now: &Now, app: &Entity<AppView>, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let style = now.style.clone();
        let play = app.update(cx, |a, cx| a.big_play(&style, 44., cx));
        let prev = plain_button("mini-prev", "previous", "Previous", cx)
            .on_click(cx.listener(|this, _, _, cx| this.send(Command::Previous, cx)));
        let next = plain_button("mini-next", "next", "Next", cx)
            .on_click(cx.listener(|this, _, _, cx| this.send(Command::Next, cx)));
        let trio = style == "trio";
        // Trio: Play and its two neighbours in one pill of glass.
        let transport = if trio {
            super::big_card::big_glass(div(), 22., cx)
                .h(px(44.))
                .px(px(4.))
        } else {
            div()
        }
        .flex()
        .items_center()
        .gap(px(if trio { 4. } else { 10. }))
        .child(prev)
        .child(play)
        .child(next);
        let badge = now
            .current
            .as_ref()
            .filter(|_| now.format_chip)
            .and_then(|c| super::badge::quality_badge("mini-badge", &c.track, 10.5, p.ink_2))
            .map(|b| {
                div()
                    .id("mini-audio-path")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle(Tab::Signal, window);
                        cx.notify();
                    }))
                    .px(px(7.))
                    .py(px(1.))
                    .rounded_full()
                    .border_1()
                    .border_color(p.accent.opacity(0.28))
                    .bg(p.accent_soft)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(b)
            });
        div()
            .h(px(60.))
            .flex_shrink_0()
            .px(px(14.))
            .flex()
            .items_center()
            .child(
                div()
                    .w(px(96.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("mini-mute")
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .h(px(26.))
                            .w(px(20.))
                            .hover(|el| el.bg(p.accent_soft))
                            .rounded(px(6.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(app) = this.app.upgrade() {
                                    let _ = this.main.update(cx, |_, main, cx| {
                                        app.update(cx, |a, cx| a.toggle_mute(main, cx))
                                    });
                                }
                            }))
                            .child(
                                glyph(if now.volume <= 0.001 {
                                    "volume-off"
                                } else {
                                    "volume-low"
                                })
                                .size(px(15.))
                                .text_color(p.ink_2),
                            ),
                    )
                    .child(
                        super::widgets::volume_line(
                            now.volume,
                            Slider::new(&self.volume).w_full(),
                            false,
                            cx,
                        )
                        .flex_1(),
                    ),
            )
            .child(div().flex_1().flex().justify_center().child(transport))
            .child(div().w(px(96.)).flex().justify_end().children(badge))
    }

    /// The lower part: lyrics or the queue, history and audio tabs (plain
    /// words in a quiet holder, the chosen one a filled pill).
    fn list(&self, app: &Entity<AppView>, cx: &mut Context<Self>) -> Div {
        let p = pal(cx);
        let tab = self.tab;
        let body = match tab {
            Tab::Lyrics => app.update(cx, |a, cx| {
                let kind = if self.art {
                    super::lyrics::LyricsKind::MiniCover
                } else {
                    super::lyrics::LyricsKind::Mini
                };
                a.lyrics_view(kind, cx).into_any_element()
            }),
            Tab::Next => app.update(cx, |a, cx| a.up_next(false, cx).into_any_element()),
            Tab::Signal => app.update(cx, |a, cx| {
                let mut details = Vec::new();
                if let Some(item) = &a.playback.current {
                    let t = &item.track;
                    if t.channels > 0 {
                        details.push((
                            "Channels",
                            match t.channels {
                                1 => "Mono".into(),
                                2 => "Stereo".into(),
                                n => format!("{n} channels"),
                            },
                        ));
                    }
                    if t.duration > 0. {
                        details.push(("Length", format_duration(t.duration)));
                    }
                    if let Some(bpm) = t.bpm.filter(|n| n.is_finite() && *n > 0.) {
                        details.push(("Tempo", format!("{bpm:.0} BPM")));
                    }
                    if t.file_size > 0 {
                        details.push((
                            "File size",
                            format!("{:.1} MB", t.file_size as f64 / 1_000_000.),
                        ));
                    }
                }
                div()
                    .id("mini-signal")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .child(a.signal_pane(true, cx))
                    .when(!details.is_empty(), |el| {
                        el.child(
                            div()
                                .mt_5()
                                .p_3()
                                .rounded(px(14.))
                                .bg(p.ink.opacity(0.05))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children(details.into_iter().map(|(label, value)| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(faint(label, cx).text_color(p.ink_2))
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(value),
                                        )
                                })),
                        )
                    })
                    .into_any_element()
            }),
            Tab::History => app.update(cx, |a, cx| a.recent_listens(cx).into_any_element()),
        };
        let tab_button =
            |id: &'static str, label: &'static str, which: Tab, cx: &mut Context<Self>| {
                let active = tab == which;
                div()
                    .id(id)
                    .flex_1()
                    .h(px(26.))
                    .rounded_full()
                    // Centre with layout: a hover style resets text alignment in GPUI.
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.5))
                    .cursor_pointer()
                    .when(active, |el| {
                        el.bg(p.ink.opacity(if p.dark { 0.16 } else { 0.1 }))
                            .text_color(p.ink)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!active, |el| {
                        el.text_color(p.ink_2).hover(|s| s.text_color(p.ink))
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = which;
                        cx.notify();
                    }))
            };
        // The cover view: plain words, the open one white with a short line under it.
        let plain_tab =
            |id: &'static str, label: &'static str, which: Tab, cx: &mut Context<Self>| {
                let active = tab == which;
                div()
                    .id(id)
                    .relative()
                    .pb(px(7.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(active, |el| {
                        el.text_color(p.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                div()
                                    .absolute()
                                    .bottom_0()
                                    .left(relative(0.5))
                                    .ml(px(-7.))
                                    .w(px(14.))
                                    .h(px(3.))
                                    .rounded(px(2.))
                                    .bg(p.ink),
                            )
                    })
                    .when(!active, |el| {
                        el.text_color(p.ink_2).hover(|s| s.text_color(p.ink))
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = which;
                        cx.notify();
                    }))
            };
        if self.art {
            return div()
                .flex_1()
                .min_h_0()
                .px(px(10.))
                .pt(px(6.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(tab != Tab::Lyrics, |el| {
                    el.child(
                        div()
                            .flex()
                            .gap(px(18.))
                            .px(px(8.))
                            .child(plain_tab("mini-tab-next", "Playing next", Tab::Next, cx))
                            .child(plain_tab("mini-tab-history", "History", Tab::History, cx))
                            .child(plain_tab("mini-tab-signal", "Audio", Tab::Signal, cx)),
                    )
                })
                .child(body);
        }
        div()
            .flex_1()
            .min_h_0()
            .px_3()
            .pt_2()
            .flex()
            .flex_col()
            .gap_3()
            .when(tab != Tab::Lyrics, |el| {
                el.child(
                    div()
                        .flex()
                        .p(px(3.))
                        .gap(px(2.))
                        .rounded_full()
                        .bg(p.ink.opacity(if p.dark { 0.06 } else { 0.045 }))
                        .child(tab_button("mini-tab-next", "Playing next", Tab::Next, cx))
                        .child(tab_button("mini-tab-history", "History", Tab::History, cx))
                        .child(tab_button("mini-tab-signal", "Audio", Tab::Signal, cx)),
                )
            })
            .child(body)
    }
}

impl MiniView {
    /// The cover view. Without a list: the cover fills the window and melts into its own dark
    /// colour under the song, the seek bar and the controls. With Lyrics or Up next: the
    /// blurred cover fills the window as a colour, a small cover with the song at the top, the
    /// list in the middle, the controls at the bottom. Drawn with `cover_palette`.
    #[allow(clippy::too_many_arguments)]
    fn cover_body(
        &mut self,
        now: &Now,
        app: &Entity<AppView>,
        track: Option<&needle_core::model::Track>,
        tone: Hsla,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = pal(cx);
        let root = div()
            .id("mini-cover-view")
            .group("mini-window")
            .size_full()
            .relative()
            .overflow_hidden()
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, cx| {
                if event.button == MouseButton::Left {
                    this.release_seek(cx);
                    this.press = None;
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.release_seek(cx)),
            )
            .bg(tone)
            .text_color(p.ink)
            .flex()
            .flex_col();
        if !self.expanded {
            let cover = track
                .and_then(|t| t.artwork.as_deref())
                .and_then(|path| super::thumbs::for_size(path, 320.));
            let fill = match cover {
                Some(file) => div()
                    .absolute()
                    .inset_0()
                    .child(img(file).size_full().object_fit(ObjectFit::Cover))
                    .into_any_element(),
                None => div()
                    .absolute()
                    .inset_0()
                    .child(artwork(track, ART.height.into(), cx))
                    .into_any_element(),
            };
            // The lower part melts into the cover's colour: clear, then most of the way, then
            // solid at the very bottom (two gradients, GPUI draws two stops each).
            let shade = div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(relative(0.62))
                .flex()
                .flex_col()
                .child(div().h(relative(0.38)).bg(linear_gradient(
                    180.,
                    linear_color_stop(tone.opacity(0.), 0.),
                    linear_color_stop(tone.opacity(0.72), 1.),
                )))
                .child(div().flex_1().bg(linear_gradient(
                    180.,
                    linear_color_stop(tone.opacity(0.72), 0.),
                    linear_color_stop(tone.opacity(0.98), 0.55),
                )));
            return root
                .child(fill)
                .child(shade)
                .child(self.top_strip(window, cx))
                // The cover itself: a long press switches back to the small cover.
                .child(self.cover_press_area(div().flex_1(), cx))
                .child(self.song_row(track, cx).px(px(18.)))
                .child(self.seek_row(now, app, cx).px(px(18.)))
                .child(self.controls_row(now, app, cx).px(px(18.)).mb(px(4.)))
                .into_any_element();
        }
        let blur = now.cover_blur.clone().map(|blur| {
            img(blur)
                .absolute()
                .top(px(-30.))
                .left(px(-36.))
                .w(px(432.))
                .h(px(height + 60.))
                .object_fit(ObjectFit::Cover)
        });
        // The blurred cover, darkened so white words read on it (brightness about 55 %).
        let veil = div().absolute().inset_0().bg(linear_gradient(
            180.,
            linear_color_stop(tone.opacity(0.42), 0.),
            linear_color_stop(tone.opacity(0.62), 1.),
        ));
        let heart = div()
            .id("mini-favorite")
            .size(px(32.))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(super::glass::hover_fill(&p)))
            .active(|s| super::glass::press_round(s, 32.))
            .child(
                glyph(if now.favorite { "heart-fill" } else { "heart" })
                    .size(px(18.))
                    .text_color(p.ink),
            )
            .tooltip(tip(if now.favorite {
                "Remove from favorites"
            } else {
                "Add to favorites"
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(app) = this.app.upgrade() {
                    app.update(cx, |a, cx| {
                        a.toggle_favorite_playing();
                        cx.notify();
                    });
                }
            }));
        let header = div()
            .px(px(16.))
            .pt(px(4.))
            .pb(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(self.small_cover(track, 58., 10., cx))
            .child(self.words(track, 16., cx))
            .child(heart);
        root.children(blur)
            .child(veil)
            .child(self.top_strip(window, cx))
            .child(header)
            .child(self.list(app, cx))
            .child(self.seek_row(now, app, cx).px(px(18.)))
            .child(self.controls_row(now, app, cx).px(px(18.)).mb(px(4.)))
            .into_any_element()
    }

    /// The cover view's cover: a long press (half a second) switches to the small cover.
    fn cover_press_area(&self, el: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        el.id("mini-cover-press").on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                let at = std::time::Instant::now();
                this.press = Some(at);
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        if this.press == Some(at) {
                            this.press = None;
                            this.set_art(!this.art, window);
                            cx.notify();
                        }
                    });
                })
                .detach();
            }),
        )
    }
}

impl MiniView {
    /// Lets go of a held seek bar: one jump, if the same song still plays, then the sound
    /// comes back.
    fn release_seek(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.seek_held) {
            if let Some(app) = self.app.upgrade() {
                let a = app.read(cx);
                if let Some((id, to)) = self.seek_to.take()
                    && a.playback
                        .current
                        .as_ref()
                        .is_some_and(|c| c.track.id == id)
                {
                    a.player.send(Command::Seek(to));
                }
                a.player.send(Command::Scrub(false));
            }
            self.seek_to = None;
            self.seek_moved = Some(std::time::Instant::now());
        }
    }

    /// Whether the cover view is on.
    pub(super) fn cover_view(&self) -> bool {
        self.art
    }

    /// The button that switches between the small cover and the cover view: a round glass
    /// button, `size` across.
    fn art_button(&self, size: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        glass_button(
            "mini-art-view",
            "mini",
            "Switch the cover view",
            self.art,
            size,
            cx,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            // Not the cover's own click (which opens the big player).
            cx.stop_propagation();
            this.set_art(!this.art, window);
            cx.notify();
        }))
    }

    /// The cover view on or off; the window takes its size.
    pub(super) fn set_art(&mut self, on: bool, window: &mut Window) {
        self.art = on;
        let inside = if on {
            // An open list stays open: the cover view has room for it under the cover.
            let size = if self.expanded { ART_EXPANDED } else { ART };
            keep_on_screen(window, f32::from(size.height - window.bounds().size.height));
            size
        } else if self.expanded {
            EXPANDED
        } else {
            COMPACT
        };
        window.resize(window_size(inside, Some(window)));
    }

    /// Open the lower panel on `tab`, or fold it away when it is already showing.
    fn toggle(&mut self, tab: Tab, window: &mut Window) {
        // The cover view keeps its cover: the list opens on its card, under the cover.
        let (open, closed) = if self.art {
            (ART_EXPANDED, ART)
        } else {
            (EXPANDED, COMPACT)
        };
        let same = self.expanded
            && (self.tab == tab
                || (tab == Tab::Next && matches!(self.tab, Tab::History | Tab::Signal)));
        if same {
            self.expanded = false;
            window.resize(window_size(closed, Some(window)));
        } else {
            self.expanded = true;
            self.tab = tab;
            keep_on_screen(window, f32::from(open.height - window.bounds().size.height));
            window.resize(window_size(open, Some(window)));
        }
    }
}
